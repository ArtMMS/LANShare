//! As portas do LANShare neste PC (UDP; a sala também abre TCP só para avisar versões antigas).
//!
//! Tudo fica numa faixa de 10 portas a partir da porta da sala (padrão 47800-47809):
//! - porta da sala: a escolhida nas Configurações;
//! - porta + 2 até porta + 9: as transmissões (tela, câmera e câmera pequena);
//! - a descoberta de salas na LAN é sempre a DISCOVERY_PORT (47801).
//!
//! Na conexão direta por IPv6, é esta faixa que precisa ser liberada no roteador.

use crate::discovery::DISCOVERY_PORT;
use crate::protocol::DEFAULT_PORT;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

/// Quantas portas a faixa tem (sala, descoberta ou folga, e 8 transmissões).
pub const RANGE_LEN: u16 = 10;

/// Primeira porta das transmissões, contando a partir da porta da sala.
const STREAM_OFFSET: u16 = 2;

/// Menor porta aceita (abaixo disso são portas do sistema).
const MIN_PORT: u16 = 1024;

static ROOM_PORT: AtomicU16 = AtomicU16::new(DEFAULT_PORT);

/// As transmissões deste PC também escutam em IPv6? (Na sala "via LAN" o Host desliga.)
static IPV6: AtomicBool = AtomicBool::new(true);

/// Liga/desliga o IPv6 nas próximas transmissões deste PC.
pub fn set_ipv6(enabled: bool) {
    IPV6.store(enabled, Ordering::Relaxed);
}

/// As transmissões deste PC escutam em IPv6 (além do IPv4)?
pub fn ipv6() -> bool {
    IPV6.load(Ordering::Relaxed)
}

/// A porta pode ser usada? A faixa inteira precisa caber e não pode pegar a porta da descoberta
/// (só a faixa padrão, que já foi pensada em volta dela).
pub fn is_valid(port: u16) -> bool {
    if port == DEFAULT_PORT {
        return true;
    }
    let Some(last) = port.checked_add(RANGE_LEN - 1) else {
        return false;
    };
    port >= MIN_PORT && !(port..=last).contains(&DISCOVERY_PORT)
}

/// Troca a porta da sala (vale para a próxima sala e as próximas transmissões).
/// false = porta inválida (fica a anterior).
pub fn set_room_port(port: u16) -> bool {
    if !is_valid(port) {
        return false;
    }
    ROOM_PORT.store(port, Ordering::Relaxed);
    true
}

/// A porta da sala neste PC.
pub fn room_port() -> u16 {
    ROOM_PORT.load(Ordering::Relaxed)
}

/// As portas das transmissões para uma porta de sala.
pub fn stream_ports_for(room_port: u16) -> RangeInclusive<u16> {
    let first = room_port.saturating_add(STREAM_OFFSET);
    first..=room_port.saturating_add(RANGE_LEN - 1)
}

/// As portas das transmissões deste PC.
pub fn stream_ports() -> RangeInclusive<u16> {
    stream_ports_for(room_port())
}

/// Texto da faixa para as mensagens ("47800-47809").
pub fn range_text(room_port: u16) -> String {
    format!("{room_port}-{}", room_port.saturating_add(RANGE_LEN - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portas_validas_e_faixa_das_transmissoes() {
        assert!(is_valid(47800));
        assert!(is_valid(50000));
        assert!(!is_valid(80)); // do sistema
        assert!(!is_valid(47795)); // a faixa pegaria a 47801 (descoberta)
        assert!(!is_valid(65530)); // a faixa não cabe

        assert_eq!(stream_ports_for(47800), 47802..=47809);
        assert_eq!(stream_ports_for(50000), 50002..=50009);
        assert_eq!(range_text(50000), "50000-50009");
    }
}
