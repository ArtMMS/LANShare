//! O IPv6 público deste PC, para a conexão direta pela internet (sem VPN).
//!
//! O Windows costuma ter vários IPv6 globais na mesma placa: o "público" (estável) e os
//! "temporários" (de privacidade, trocados com frequência). Para convidar alguém, o temporário
//! não serve: ele deixa de valer em alguns dias.
//!
//! O Windows não diz diretamente qual é qual, então a escolha é assim:
//! 1. ignora endereços que não são globais (fe80::, fd00::, Teredo, 6to4) e os vencidos;
//! 2. prefere um endereço com final fixo (MAC/manual/DHCP) a um com final aleatório;
//! 3. entre os de final aleatório, fica com o de maior validade: o público é renovado pelo
//!    roteador, o temporário só envelhece (no máximo 7 dias).

use std::net::Ipv6Addr;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_UNICAST_ADDRESS_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{
    IpDadStatePreferred, IpSuffixOriginRandom, ADDRESS_FAMILY, AF_INET6, SOCKADDR_IN6,
};

/// Um IPv6 global encontrado numa placa ligada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Candidate {
    ip: Ipv6Addr,
    /// Final do endereço aleatório (pode ser o temporário).
    random_suffix: bool,
    /// Por quantos segundos ainda vale.
    valid_secs: u32,
}

/// O IPv6 público que dá para usar num convite. None = este PC não tem IPv6 global.
pub fn public_ipv6() -> Option<Ipv6Addr> {
    pick(&candidates())
}

fn pick(candidates: &[Candidate]) -> Option<Ipv6Addr> {
    candidates
        .iter()
        .max_by_key(|c| (!c.random_suffix, c.valid_secs))
        .map(|c| c.ip)
}

/// Endereço global de verdade (2000::/3), fora dos túneis automáticos que não recebem conexão.
fn is_global(ip: Ipv6Addr) -> bool {
    let segments = ip.segments();
    let global_unicast = segments[0] & 0xe000 == 0x2000;
    let teredo = segments[0] == 0x2001 && segments[1] == 0;
    let six_to_four = segments[0] == 0x2002;
    global_unicast && !teredo && !six_to_four
}

/// O tipo do parâmetro "family" mudou entre versões do crate `windows` (u32 ou ADDRESS_FAMILY):
/// assim funciona com as duas.
trait FamilyParam {
    fn ipv6() -> Self;
}

impl FamilyParam for u32 {
    fn ipv6() -> Self {
        AF_INET6.0 as u32
    }
}

impl FamilyParam for ADDRESS_FAMILY {
    fn ipv6() -> Self {
        AF_INET6
    }
}

fn candidates() -> Vec<Candidate> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;

    // A lista pode crescer entre a pergunta do tamanho e a leitura: tenta algumas vezes
    for _ in 0..3 {
        // u64: a lista precisa de memória alinhada em 8 bytes
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;

        let result = unsafe {
            GetAdaptersAddresses(FamilyParam::ipv6(), flags, None, Some(first), &mut size)
        };
        if result == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if result != ERROR_SUCCESS.0 {
            return Vec::new();
        }
        return unsafe { collect(first) };
    }
    Vec::new()
}

/// Percorre a lista de placas e os endereços de cada uma.
unsafe fn collect(first: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Candidate> {
    let mut found = Vec::new();
    let mut adapter = first;

    while let Some(current) = adapter.as_ref() {
        if current.OperStatus == IfOperStatusUp {
            let mut unicast = current.FirstUnicastAddress as *const IP_ADAPTER_UNICAST_ADDRESS_LH;

            while let Some(address) = unicast.as_ref() {
                let sockaddr = address.Address.lpSockaddr;
                // Só endereços já confirmados na rede (não os vencidos nem os em teste)
                if !sockaddr.is_null()
                    && (*sockaddr).sa_family == AF_INET6
                    && address.DadState == IpDadStatePreferred
                {
                    let v6 = &*(sockaddr as *const SOCKADDR_IN6);
                    let ip = Ipv6Addr::from(v6.sin6_addr.u.Byte);
                    if is_global(ip) {
                        found.push(Candidate {
                            ip,
                            random_suffix: address.SuffixOrigin == IpSuffixOriginRandom,
                            valid_secs: address.ValidLifetime,
                        });
                    }
                }
                unicast = address.Next;
            }
        }
        adapter = current.Next;
    }

    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> Ipv6Addr {
        text.parse().unwrap()
    }

    #[test]
    fn so_enderecos_globais_de_verdade() {
        assert!(is_global(ip("2804:14c:1:2::10")));
        assert!(!is_global(ip("fe80::1"))); // só na rede local
        assert!(!is_global(ip("fd12::1"))); // privado
        assert!(!is_global(ip("::1")));
        assert!(!is_global(ip("2001:0:4136:e378::1"))); // Teredo
        assert!(!is_global(ip("2002:c000:204::1"))); // 6to4
    }

    #[test]
    fn prefere_o_publico_ao_temporario() {
        let fixed = Candidate {
            ip: ip("2804::1"),
            random_suffix: false,
            valid_secs: 100,
        };
        let public = Candidate {
            ip: ip("2804::2"),
            random_suffix: true,
            valid_secs: 2_592_000,
        };
        let temporary = Candidate {
            ip: ip("2804::3"),
            random_suffix: true,
            valid_secs: 400_000,
        };

        // Final fixo ganha sempre
        assert_eq!(pick(&[temporary, public, fixed]), Some(ip("2804::1")));
        // Entre os aleatórios, o de maior validade (o público)
        assert_eq!(pick(&[temporary, public]), Some(ip("2804::2")));
        assert_eq!(pick(&[]), None);
    }
}
