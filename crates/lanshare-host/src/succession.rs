//! Troca de Host: quem assume a sala se o Host cair (ou quando ele passa a sala para alguém).
//!
//! - Cada Client recebe um ingresso de volta (ResumeToken). Com ele, quem cai volta sem digitar
//!   a senha, nesta sala ou na sala nova de outro Host.
//! - Todos recebem a ordem da sucessão (RoomSuccession): a ordem de entrada na sala, com quem o
//!   Host escolheu (troca manual) na frente. Cada um sabe o endereço do próximo Host.
//! - Só o 1º da ordem recebe o que precisa para recriar a sala igual (SuccessorSecrets):
//!   nome, senha, limite, porta, tipo de conexão e os ingressos de todos.

use crate::registry::ClientInfo;
use lanshare_core::protocol::{new_watch_ticket, ticket_looks_valid, RoomSecrets, SuccessorInfo};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};

struct State {
    /// Como recriar esta sala (sem os ingressos, que mudam o tempo todo).
    room: RoomSecrets,
    /// Ingresso do próprio Host: ele volta com ele depois de passar a sala.
    host_token: String,
    /// Ingresso de cada Client que está na sala.
    by_client: HashMap<u64, String>,
    /// Todos os ingressos aceitos nesta sala (os de agora e os que vieram da sala anterior).
    valid: HashSet<String>,
    /// Quem o Host escolheu para assumir (vai na frente da ordem).
    preferred: Option<u64>,
}

/// Clonar NÃO copia: todos os clones veem o mesmo estado.
#[derive(Clone)]
pub struct Succession {
    state: Arc<Mutex<State>>,
}

/// O que mandar para a sala depois de uma mudança.
pub struct SuccessionPlan {
    /// A ordem, para todos.
    pub order: Vec<SuccessorInfo>,
    /// Para o 1º da ordem: (id, como recriar a sala).
    pub secrets: Option<(u64, RoomSecrets)>,
}

impl Succession {
    /// `room.resume_tokens`: ingressos que vieram da sala anterior (quem estava lá entra sem senha).
    pub fn new(mut room: RoomSecrets) -> Self {
        let valid: HashSet<String> = room
            .resume_tokens
            .drain(..)
            .filter(|token| ticket_looks_valid(token))
            .collect();

        Self {
            state: Arc::new(Mutex::new(State {
                room,
                host_token: new_watch_ticket(),
                by_client: HashMap::new(),
                valid,
                preferred: None,
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// O ingresso do próprio Host.
    pub fn host_token(&self) -> String {
        self.lock().host_token.clone()
    }

    /// Este ingresso deixa entrar sem senha?
    pub fn accepts(&self, token: &str) -> bool {
        ticket_looks_valid(token) && self.lock().valid.contains(token)
    }

    /// Um ingresso novo para quem acabou de entrar.
    pub fn issue(&self, client_id: u64) -> String {
        let token = new_watch_ticket();
        let mut state = self.lock();
        state.valid.insert(token.clone());
        state.by_client.insert(client_id, token.clone());
        token
    }

    /// Alguém saiu: deixa de estar na sucessão (o ingresso continua valendo para ele voltar).
    pub fn forget(&self, client_id: u64) {
        let mut state = self.lock();
        state.by_client.remove(&client_id);
        if state.preferred == Some(client_id) {
            state.preferred = None;
        }
    }

    /// O Host escolheu quem assume (troca manual).
    pub fn prefer(&self, client_id: u64) {
        self.lock().preferred = Some(client_id);
    }

    /// A ordem atual e o que mandar ao 1º dela. `clients` = quem está na sala (por ordem de id).
    pub fn plan(&self, clients: &[ClientInfo]) -> SuccessionPlan {
        let state = self.lock();

        let mut ordered: Vec<&ClientInfo> = clients.iter().collect();
        if let Some(preferred) = state.preferred {
            if let Some(index) = ordered.iter().position(|c| c.id == preferred) {
                let chosen = ordered.remove(index);
                ordered.insert(0, chosen);
            }
        }

        let order: Vec<SuccessorInfo> = ordered
            .iter()
            .map(|client| SuccessorInfo {
                user_id: client.id,
                address: SocketAddr::new(client.addr.ip(), state.room.port).to_string(),
            })
            .collect();

        let secrets = order.first().map(|first| {
            let mut room = state.room.clone();
            room.resume_tokens = state.valid.iter().cloned().collect();
            if !room.resume_tokens.contains(&state.host_token) {
                room.resume_tokens.push(state.host_token.clone());
            }
            (first.user_id, room)
        });

        SuccessionPlan { order, secrets }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn client(id: u64, ip: &str) -> ClientInfo {
        ClientInfo {
            id,
            name: format!("user{id}"),
            addr: SocketAddr::new(ip.parse().unwrap(), 50000),
            connected_at: Instant::now(),
        }
    }

    fn room() -> RoomSecrets {
        RoomSecrets {
            room_name: Some("Sala".to_string()),
            password: Some("segredo".to_string()),
            max_clients: None,
            port: 47800,
            ipv6: false,
            resume_tokens: Vec::new(),
        }
    }

    #[test]
    fn ordem_de_entrada_e_o_escolhido_vai_na_frente() {
        let succession = Succession::new(room());
        let clients = vec![client(1, "26.0.0.1"), client(2, "26.0.0.2"), client(3, "26.0.0.3")];
        for c in &clients {
            succession.issue(c.id);
        }

        let plan = succession.plan(&clients);
        let ids: Vec<u64> = plan.order.iter().map(|s| s.user_id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        // O endereço é o IP dele com a porta da sala
        assert_eq!(plan.order[0].address, "26.0.0.1:47800");

        // Só o 1º recebe a senha e os ingressos de todos (mais o do Host)
        let (first, secrets) = plan.secrets.unwrap();
        assert_eq!(first, 1);
        assert_eq!(secrets.password.as_deref(), Some("segredo"));
        assert_eq!(secrets.resume_tokens.len(), 4);
        assert!(secrets.resume_tokens.contains(&succession.host_token()));

        // Troca manual: o escolhido vai na frente
        succession.prefer(3);
        let ids: Vec<u64> = succession.plan(&clients).order.iter().map(|s| s.user_id).collect();
        assert_eq!(ids, vec![3, 1, 2]);

        // O escolhido saiu: volta a ordem de entrada
        succession.forget(3);
        let ids: Vec<u64> = succession.plan(&clients[..2]).order.iter().map(|s| s.user_id).collect();
        assert_eq!(ids, vec![1, 2]);
    }

    #[test]
    fn ingressos_da_sala_anterior_e_os_novos_valem() {
        let old = new_watch_ticket();
        let succession = Succession::new(RoomSecrets {
            resume_tokens: vec![old.clone(), "lixo!".to_string()],
            ..room()
        });

        assert!(succession.accepts(&old));
        assert!(!succession.accepts("lixo!"));

        let issued = succession.issue(7);
        assert!(succession.accepts(&issued));
        // Saiu, mas pode voltar com o mesmo ingresso
        succession.forget(7);
        assert!(succession.accepts(&issued));
        assert!(!succession.accepts(&new_watch_ticket()));
    }
}
