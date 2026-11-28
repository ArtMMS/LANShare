//! Proteções da sala por endereço, enquanto ela estiver aberta (uma sala nova começa do zero):
//! - senha: 3 tentativas erradas no total, somando todas as conexões do mesmo endereço;
//! - expulsão: quem foi expulso 3 vezes não entra mais.
//!
//! "Mesmo endereço": no IPv4, o IP inteiro. No IPv6, os primeiros 64 bits (a rede da casa da
//! pessoa): o Windows troca o final do IPv6 sozinho, e qualquer um pode inventar outro final,
//! então contar pelo IPv6 inteiro não seguraria ninguém.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};

/// Tentativas de senha erradas por endereço, somando todas as conexões.
pub const MAX_PASSWORD_ATTEMPTS: u32 = 3;

/// Expulsões até o endereço ser bloqueado.
pub const MAX_KICKS: u32 = 3;

/// A "identidade" de um endereço para as contagens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum AddressKey {
    V4([u8; 4]),
    /// Os 64 primeiros bits do IPv6.
    V6Prefix([u8; 8]),
}

fn key(ip: IpAddr) -> AddressKey {
    match ip.to_canonical() {
        IpAddr::V4(v4) => AddressKey::V4(v4.octets()),
        IpAddr::V6(v6) => {
            let mut prefix = [0u8; 8];
            prefix.copy_from_slice(&v6.octets()[..8]);
            AddressKey::V6Prefix(prefix)
        }
    }
}

#[derive(Default)]
struct Counts {
    wrong_passwords: u32,
    kicks: u32,
}

/// Clonar NÃO copia: todos os clones veem as mesmas contagens.
#[derive(Clone, Default)]
pub struct AddressGuard {
    counts: Arc<Mutex<HashMap<AddressKey, Counts>>>,
}

impl AddressGuard {
    fn lock(&self) -> MutexGuard<'_, HashMap<AddressKey, Counts>> {
        self.counts.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Quantas tentativas de senha este endereço ainda tem.
    pub fn password_attempts_left(&self, ip: IpAddr) -> u32 {
        let used = self.lock().get(&key(ip)).map_or(0, |c| c.wrong_passwords);
        MAX_PASSWORD_ATTEMPTS.saturating_sub(used)
    }

    /// Anota uma senha errada. Devolve quantas tentativas ainda restam.
    pub fn wrong_password(&self, ip: IpAddr) -> u32 {
        let mut counts = self.lock();
        let entry = counts.entry(key(ip)).or_default();
        entry.wrong_passwords += 1;
        MAX_PASSWORD_ATTEMPTS.saturating_sub(entry.wrong_passwords)
    }

    /// Anota uma expulsão. Devolve true se o endereço acabou de ser bloqueado.
    pub fn kicked(&self, ip: IpAddr) -> bool {
        let mut counts = self.lock();
        let entry = counts.entry(key(ip)).or_default();
        entry.kicks += 1;
        entry.kicks == MAX_KICKS
    }

    /// Foi expulso vezes demais (não entra mais nesta sala)?
    pub fn is_banned(&self, ip: IpAddr) -> bool {
        self.lock().get(&key(ip)).is_some_and(|c| c.kicks >= MAX_KICKS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn senha_conta_todas_as_conexoes_do_endereco() {
        let guard = AddressGuard::default();
        let pc = ip("26.10.0.5");

        assert_eq!(guard.password_attempts_left(pc), 3);
        assert_eq!(guard.wrong_password(pc), 2);
        assert_eq!(guard.wrong_password(pc), 1);
        // Reconectar não zera
        assert_eq!(guard.password_attempts_left(pc), 1);
        assert_eq!(guard.wrong_password(pc), 0);
        assert_eq!(guard.password_attempts_left(pc), 0);

        // Outro PC não é afetado
        assert_eq!(guard.password_attempts_left(ip("26.10.0.6")), 3);
    }

    #[test]
    fn ipv6_conta_pela_rede_da_casa_e_ipv4_mapeado_e_o_mesmo_ipv4() {
        let guard = AddressGuard::default();

        // Trocar o final do IPv6 não dá tentativas novas
        guard.wrong_password(ip("2804:14c:1:2::10"));
        assert_eq!(guard.password_attempts_left(ip("2804:14c:1:2:abcd::99")), 2);
        // Outra rede (outra casa) começa do zero
        assert_eq!(guard.password_attempts_left(ip("2804:14c:1:3::10")), 3);

        // O mesmo IPv4 chegando pelo socket IPv6 (::ffff:...)
        guard.wrong_password(ip("192.168.0.20"));
        assert_eq!(guard.password_attempts_left(ip("::ffff:192.168.0.20")), 2);
    }

    #[test]
    fn tres_expulsoes_bloqueiam_inclusive_com_outro_final_de_ipv6() {
        let guard = AddressGuard::default();

        assert!(!guard.kicked(ip("2804:14c:1:2::10")));
        assert!(!guard.kicked(ip("2804:14c:1:2::11")));
        assert!(!guard.is_banned(ip("2804:14c:1:2::12")));
        assert!(guard.kicked(ip("2804:14c:1:2::12"))); // a terceira bloqueia
        assert!(guard.is_banned(ip("2804:14c:1:2:ffff::1")));
        assert!(!guard.is_banned(ip("2804:14c:9:9::1")));
    }
}
