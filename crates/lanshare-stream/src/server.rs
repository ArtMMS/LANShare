//! Servidor de transmissão: quem transmite abre uma porta (QUIC/UDP) e quem tem ingresso assiste por ela.
//!
//! 1. O Host avisa quem vai chegar: `allow_viewer(id, ingresso)`.
//! 2. O espectador conecta e manda WatchHello com o ingresso (vale uma vez, por WATCH_TICKET_TTL).
//! 3. Aceito: WatchAccepted, e depois Video/Audio pela mesma conexão (com Ping/Pong e Bye).
//!    O vídeo e o som vão por fora do stream confiável (lanshare-net/media.rs); se o espectador
//!    perder um quadro, ele manda KeyframeRequest.
//!
//! É o StreamSink da transmissão: cada espectador tem a própria fila (quem atrasa perde vídeo,
//! nunca som) e só começa a receber num keyframe. O tamanho das filas e o ping de cada um
//! (PingTracker) dizem ao bitrate adaptativo (stream.rs) se alguém não está dando conta.
//!
//! Um servidor por transmissão. Sempre chame `stop()` ao terminar: é ele que fecha a porta.

use crate::events::StreamEvents;
use crate::sink::{Congestion, StreamSink};
use lanshare_core::protocol::{
    read_message, ticket_looks_valid, write_message, AudioFrame, Message, VideoFrame,
    PROTOCOL_VERSION, REJECT_INVALID_TICKET, REJECT_PROTOCOL_MISMATCH, WATCH_TICKET_TTL,
};
use lanshare_core::ports;
use lanshare_net::{run_connection, ConnectionEvent, Link, Listener, RttProbe};
use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

/// Quantos frames de vídeo podem esperar na fila de um espectador.
/// Passou disso, ele está atrasado: descartamos frames dele até o próximo keyframe.
const MAX_QUEUED_VIDEO_FRAMES: usize = 8;

/// Tempo que o espectador tem para mandar o WatchHello depois de conectar.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Tempo para o StreamStopped chegar aos espectadores antes de fechar as conexões.
const STOP_GRACE: Duration = Duration::from_millis(300);

// ── Ping de cada espectador (bitrate adaptativo) ──

/// O ping "normal" de um espectador é o menor visto nesta janela (acompanha mudanças de rota).
const PING_BASELINE_WINDOW: Duration = Duration::from_secs(30);

/// Ping acima do normal por pelo menos isto (ou por esta fração do normal, o que for maior)
/// = a rede está enchendo.
const PING_RISE_MIN: Duration = Duration::from_millis(40);
const PING_RISE_FRACTION: f64 = 0.5;

/// Ping até isto acima do normal (ou esta fração, o que for maior) = voltou ao normal.
const PING_SETTLED_MIN: Duration = Duration::from_millis(15);
const PING_SETTLED_FRACTION: f64 = 0.2;

/// Intervalo mínimo entre dois keyframes pedidos por espectadores que perderam quadros
/// (vários pedindo juntos geram um keyframe só; keyframe demais pesa na rede).
const KEYFRAME_REQUEST_COOLDOWN: Duration = Duration::from_millis(500);

/// Um espectador conectado.
struct Viewer {
    /// Número desta conexão (se o mesmo espectador reconectar, a antiga não apaga a nova).
    connection: u64,
    tx: mpsc::UnboundedSender<Message>,
    stop: watch::Sender<bool>,
    /// Quantos frames de vídeo estão esperando na fila dele.
    queued: Arc<AtomicUsize>,
    /// true = não manda nada até o próximo keyframe (acabou de entrar ou ficou para trás).
    waiting_keyframe: bool,
    /// Maior fila desde a última pergunta do bitrate adaptativo.
    peak_queued: usize,
    /// Encheu a fila (e perdeu imagens) desde a última pergunta.
    overflowed: bool,
    /// O ping desta conexão comparado com o normal dela.
    ping: PingTracker,
}

/// Como está o ping de um espectador, comparado com o normal dele.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PingState {
    Normal,
    /// Acima do normal, mas pouco: não sobe a qualidade ainda.
    Unsettled,
    /// Bem acima do normal: a rede está enchendo.
    Rising,
}

fn classify_ping(rtt: Duration, baseline: Duration) -> PingState {
    let rise = PING_RISE_MIN.max(baseline.mul_f64(PING_RISE_FRACTION));
    let settled = PING_SETTLED_MIN.max(baseline.mul_f64(PING_SETTLED_FRACTION));

    if rtt > baseline + rise {
        PingState::Rising
    } else if rtt > baseline + settled {
        PingState::Unsettled
    } else {
        PingState::Normal
    }
}

/// Guarda o ping de um espectador ao longo do tempo (uma amostra por pergunta do bitrate).
struct PingTracker {
    probe: Option<RttProbe>,
    samples: VecDeque<(Instant, Duration)>,
}

impl PingTracker {
    fn new(probe: Option<RttProbe>) -> Self {
        Self {
            probe,
            samples: VecDeque::new(),
        }
    }

    /// Lê o ping agora e compara com o normal (o menor da janela). None = sem medida.
    fn sample(&mut self, now: Instant) -> Option<(PingState, Duration)> {
        let rtt = self.probe.as_ref()?.rtt();
        Some((self.record(now, rtt), rtt))
    }

    fn record(&mut self, now: Instant, rtt: Duration) -> PingState {
        self.samples.push_back((now, rtt));
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) > PING_BASELINE_WINDOW)
        {
            self.samples.pop_front();
        }

        let baseline = self.samples.iter().map(|(_, rtt)| *rtt).min().unwrap_or(rtt);
        classify_ping(rtt, baseline)
    }
}

struct Inner {
    runtime: Handle,
    events: StreamEvents,
    /// Ingresso -> (id do espectador, quando foi emitido).
    tickets: Mutex<HashMap<String, (u64, Instant)>>,
    viewers: Mutex<HashMap<u64, Viewer>>,
    next_connection: AtomicU64,
    keyframe_requested: AtomicBool,
    /// Último keyframe pedido por perda de quadro (limita os pedidos).
    last_loss_keyframe: Mutex<Option<Instant>>,
    closed: AtomicBool,
    /// Para o laço que aceita conexões.
    shutdown: watch::Sender<bool>,
}

impl Inner {
    fn lock_tickets(&self) -> MutexGuard<'_, HashMap<String, (u64, Instant)>> {
        self.tickets.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_viewers(&self) -> MutexGuard<'_, HashMap<u64, Viewer>> {
        self.viewers.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Usa o ingresso (some da lista). Devolve o id do espectador se ele valia.
    fn redeem(&self, ticket: &str) -> Option<u64> {
        if self.closed.load(Ordering::SeqCst) || !ticket_looks_valid(ticket) {
            return None;
        }
        let (viewer_id, issued) = self.lock_tickets().remove(ticket)?;
        (issued.elapsed() < WATCH_TICKET_TTL).then_some(viewer_id)
    }

    /// Registra o espectador. Se ele já estava conectado, a conexão antiga é encerrada.
    fn add_viewer(
        &self,
        viewer_id: u64,
        tx: mpsc::UnboundedSender<Message>,
        stop: watch::Sender<bool>,
        probe: Option<RttProbe>,
    ) -> u64 {
        let connection = self.next_connection.fetch_add(1, Ordering::Relaxed);
        let old = self.lock_viewers().insert(
            viewer_id,
            Viewer {
                connection,
                tx,
                stop,
                queued: Arc::new(AtomicUsize::new(0)),
                waiting_keyframe: true,
                peak_queued: 0,
                overflowed: false,
                ping: PingTracker::new(probe),
            },
        );
        if let Some(old) = old {
            let _ = old.stop.send(true);
        }

        // Quem entra só consegue assistir a partir de um keyframe
        self.keyframe_requested.store(true, Ordering::Relaxed);
        connection
    }

    /// Um espectador perdeu um quadro: pede um keyframe (no máximo um a cada KEYFRAME_REQUEST_COOLDOWN).
    fn loss_keyframe_request(&self) {
        let mut last = self.last_loss_keyframe.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|at| at.elapsed() < KEYFRAME_REQUEST_COOLDOWN) {
            return;
        }
        *last = Some(Instant::now());
        self.keyframe_requested.store(true, Ordering::Relaxed);
    }

    /// Tira o espectador da lista, se ainda for esta conexão.
    fn remove_viewer(&self, viewer_id: u64, connection: u64) {
        let mut viewers = self.lock_viewers();
        if viewers.get(&viewer_id).is_some_and(|v| v.connection == connection) {
            viewers.remove(&viewer_id);
        }
    }
}

/// A porta de uma transmissão. Clonar NÃO cria outro servidor: todos os clones são o mesmo.
#[derive(Clone)]
pub struct StreamServer {
    inner: Arc<Inner>,
    port: u16,
}

impl StreamServer {
    /// Abre a porta (a primeira livre na faixa das transmissões deste PC, em IPv4 e IPv6)
    /// e começa a aceitar espectadores. `runtime`: o runtime do tokio de quem transmite.
    pub fn start(runtime: &Handle, events: StreamEvents) -> io::Result<Self> {
        let _guard = runtime.enter();
        let listener = bind_stream_port()?;
        let port = listener.local_addr()?.port();

        let (shutdown, shutdown_rx) = watch::channel(false);
        let inner = Arc::new(Inner {
            runtime: runtime.clone(),
            events,
            tickets: Mutex::new(HashMap::new()),
            viewers: Mutex::new(HashMap::new()),
            next_connection: AtomicU64::new(1),
            keyframe_requested: AtomicBool::new(false),
            last_loss_keyframe: Mutex::new(None),
            closed: AtomicBool::new(false),
            shutdown,
        });

        runtime.spawn(accept_loop(listener, inner.clone(), shutdown_rx));
        inner.events.debug(format!("servidor de transmissao na porta {port}"));

        Ok(Self { inner, port })
    }

    /// Porta (UDP) onde os espectadores conectam (vai no StreamAnnounce).
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Autoriza um espectador: ele vai chegar com este ingresso.
    /// false = ingresso com formato inválido ou servidor já parado.
    pub fn allow_viewer(&self, viewer_id: u64, ticket: String) -> bool {
        if self.inner.closed.load(Ordering::SeqCst) || !ticket_looks_valid(&ticket) {
            return false;
        }

        let mut tickets = self.inner.lock_tickets();
        tickets.retain(|_, (_, issued)| issued.elapsed() < WATCH_TICKET_TTL);
        tickets.insert(ticket, (viewer_id, Instant::now()));
        true
    }

    /// Derruba um espectador (saiu da sala ou foi expulso) e invalida os ingressos dele.
    pub fn revoke_viewer(&self, viewer_id: u64) {
        self.inner.lock_tickets().retain(|_, (id, _)| *id != viewer_id);
        if let Some(viewer) = self.inner.lock_viewers().remove(&viewer_id) {
            let _ = viewer.stop.send(true);
        }
    }

    /// Quem está assistindo agora (ids).
    pub fn viewers(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self.inner.lock_viewers().keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Para de aceitar espectadores, avisa quem assiste (StreamStopped) e fecha as conexões.
    pub fn stop(&self) {
        if self.inner.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = self.inner.shutdown.send(true);
        self.inner.lock_tickets().clear();

        let viewers: Vec<Viewer> = self.inner.lock_viewers().drain().map(|(_, v)| v).collect();
        for viewer in &viewers {
            let _ = viewer.tx.send(Message::StreamStopped);
        }

        // Dá tempo para o aviso chegar antes de fechar
        self.inner.runtime.spawn(async move {
            tokio::time::sleep(STOP_GRACE).await;
            for viewer in viewers {
                let _ = viewer.stop.send(true);
            }
        });
    }
}

impl StreamSink for StreamServer {
    fn has_viewers(&self) -> bool {
        !self.inner.lock_viewers().is_empty()
    }

    fn viewer_count(&self) -> usize {
        self.inner.lock_viewers().len()
    }

    fn take_keyframe_request(&self) -> bool {
        self.inner.keyframe_requested.swap(false, Ordering::Relaxed)
    }

    fn take_congestion(&self) -> Congestion {
        let mut congestion = Congestion::default();
        let now = Instant::now();

        for viewer in self.inner.lock_viewers().values_mut() {
            if let Some((state, rtt)) = viewer.ping.sample(now) {
                congestion.ping_rising |= state == PingState::Rising;
                congestion.ping_unsettled |= state != PingState::Normal;
                congestion.worst_ping = congestion.worst_ping.max(rtt);
            }

            let now = viewer.queued.load(Ordering::Relaxed);
            congestion.max_queued = congestion.max_queued.max(viewer.peak_queued.max(now));
            congestion.overflowed |= viewer.overflowed;

            // Começa a contar de novo até a próxima pergunta
            viewer.peak_queued = now;
            viewer.overflowed = false;
        }

        congestion
    }

    fn send_video(&self, keyframe: bool, timestamp_us: u64, data: Arc<Vec<u8>>) {
        let mut viewers = self.inner.lock_viewers();

        for viewer in viewers.values_mut() {
            if viewer.waiting_keyframe {
                if !keyframe {
                    continue;
                }
                viewer.waiting_keyframe = false;
            }

            // Fila cheia: ele está atrasado. Pula este frame e pede um keyframe para ele voltar
            if viewer.queued.load(Ordering::Relaxed) >= MAX_QUEUED_VIDEO_FRAMES {
                viewer.waiting_keyframe = true;
                viewer.overflowed = true;
                self.inner.keyframe_requested.store(true, Ordering::Relaxed);
                continue;
            }

            let queued = viewer.queued.fetch_add(1, Ordering::Relaxed) + 1;
            viewer.peak_queued = viewer.peak_queued.max(queued);

            let frame = VideoFrame::new(keyframe, timestamp_us, data.clone())
                .with_queue_counter(viewer.queued.clone());

            // Erro = a conexão já terminou; o frame é descartado e o contador desce sozinho
            let _ = viewer.tx.send(Message::Video(frame));
        }
    }

    fn send_audio(&self, timestamp_us: u64, data: Arc<Vec<u8>>) {
        // Aqui o som nunca é descartado (um buraco incomoda mais que um frame perdido).
        // Na rede ele vai em datagrama: se um se perder, o player preenche o buraco
        for viewer in self.inner.lock_viewers().values() {
            let _ = viewer.tx.send(Message::Audio(AudioFrame {
                timestamp_us,
                data: data.clone(),
            }));
        }
    }
}

/// A primeira porta fixa livre; todas ocupadas (ex.: dois LANShare no mesmo PC) = o Windows escolhe.
/// Na sala "via LAN" (ports::ipv6() desligado), só IPv4.
fn bind_stream_port() -> io::Result<Listener> {
    let bind = |port: u16| {
        if ports::ipv6() {
            Listener::bind_dual_stack(port)
        } else {
            Listener::bind((std::net::Ipv4Addr::UNSPECIFIED, port).into())
        }
    };

    for port in ports::stream_ports() {
        if let Ok(listener) = bind(port) {
            return Ok(listener);
        }
    }
    bind(0)
}

/// Aceita espectadores até o servidor parar.
async fn accept_loop(listener: Listener, inner: Arc<Inner>, mut shutdown: watch::Receiver<bool>) {
    loop {
        tokio::select! {
            incoming = listener.accept() => match incoming {
                Some(incoming) => {
                    let inner = inner.clone();
                    tokio::spawn(async move {
                        let addr = incoming.remote_address();
                        match incoming.establish().await {
                            Ok(link) => handle_viewer(link, addr, inner).await,
                            Err(erro) => inner
                                .events
                                .debug(format!("falha ao aceitar um espectador ({addr}): {erro}")),
                        }
                    });
                }
                None => break,
            },
            _ = shutdown.changed() => break,
        }
    }

    // Quem já assiste continua até o StreamStopped; ninguém novo entra
    listener.stop_accepting();
}

/// Cuida de UM espectador: confere o ingresso e mantém a conexão até ela acabar.
async fn handle_viewer(mut stream: Link, addr: SocketAddr, inner: Arc<Inner>) {
    let Ok(Ok(Message::WatchHello { protocol_version, ticket })) =
        timeout(HANDSHAKE_TIMEOUT, read_message(&mut stream)).await
    else {
        return; // não mandou o WatchHello a tempo (ou mandou outra coisa)
    };

    if protocol_version != PROTOCOL_VERSION {
        let _ = refuse(&mut stream, "versao do protocolo incompativel", REJECT_PROTOCOL_MISMATCH).await;
        return;
    }

    let Some(viewer_id) = inner.redeem(&ticket) else {
        inner.events.debug(format!("ingresso invalido vindo de {addr}"));
        let _ = refuse(&mut stream, "ingresso invalido", REJECT_INVALID_TICKET).await;
        return;
    };

    // Registra antes de responder: o que chegar no meio já fica na fila, depois do WatchAccepted
    let (tx, rx) = mpsc::unbounded_channel();
    let (stop_tx, stop_rx) = watch::channel(false);
    let connection = inner.add_viewer(viewer_id, tx, stop_tx, Some(stream.rtt_probe()));

    if write_message(&mut stream, &Message::WatchAccepted).await.is_err() {
        inner.remove_viewer(viewer_id, connection);
        return;
    }
    inner.events.debug(format!("espectador #{viewer_id} conectado ({addr})"));

    // Além de Ping/Pong/Bye, o espectador só manda pedidos de keyframe
    let requests = inner.clone();
    let reason = run_connection(stream, stop_rx, rx, move |event| {
        if let ConnectionEvent::Message(Message::KeyframeRequest) = event {
            requests.loss_keyframe_request();
        }
    })
    .await;

    inner.remove_viewer(viewer_id, connection);
    inner.events.debug(format!("espectador #{viewer_id} saiu: {reason}"));
}

async fn refuse(stream: &mut Link, reason: &str, code: &str) -> io::Result<()> {
    write_message(
        stream,
        &Message::Rejected {
            reason: reason.to_string(),
            code: code.to_string(),
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanshare_core::protocol::new_watch_ticket;
    use lanshare_net::connect as quic_connect;
    use std::net::Ipv4Addr;

    fn new_server(runtime: &tokio::runtime::Runtime) -> StreamServer {
        StreamServer::start(runtime.handle(), StreamEvents::new(|_| {})).unwrap()
    }

    /// Conecta como espectador e devolve a resposta ao WatchHello.
    async fn connect(port: u16, ticket: &str) -> (Link, Message) {
        let mut stream = quic_connect((Ipv4Addr::LOCALHOST, port).into()).await.unwrap();
        let hello = Message::WatchHello {
            protocol_version: PROTOCOL_VERSION,
            ticket: ticket.to_string(),
        };
        write_message(&mut stream, &hello).await.unwrap();
        let reply = read_message(&mut stream).await.unwrap();
        (stream, reply)
    }

    /// Próxima mensagem que não seja Ping/Pong. None = a conexão acabou (Bye ou fechada).
    async fn next_message(stream: &mut Link) -> Option<Message> {
        loop {
            match read_message(stream).await {
                Ok(Message::Ping { .. } | Message::Pong { .. }) => continue,
                Ok(Message::Bye) | Err(_) => return None,
                Ok(other) => return Some(other),
            }
        }
    }

    fn is_rejected_ticket(message: &Message) -> bool {
        matches!(message, Message::Rejected { code, .. } if code == REJECT_INVALID_TICKET)
    }

    #[test]
    fn espectador_com_ingresso_recebe_video_e_aviso_de_fim() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let server = new_server(&runtime);
        let ticket = new_watch_ticket();
        assert!(server.allow_viewer(7, ticket.clone()));

        runtime.block_on(async {
            let (stream, reply) = connect(server.port(), &ticket).await;
            assert_eq!(reply, Message::WatchAccepted);
            assert!(server.has_viewers());
            assert_eq!(server.viewers(), vec![7]);
            assert!(server.take_keyframe_request()); // quem entra pede keyframe

            // O vídeo e o som chegam por fora do stream confiável: quem assiste usa o run_connection
            let (received_tx, mut received) = mpsc::unbounded_channel();
            let (_shutdown_tx, shutdown_rx) = watch::channel(false);
            let (_out_tx, out_rx) = mpsc::unbounded_channel();
            let viewer = tokio::spawn(run_connection(stream, shutdown_rx, out_rx, move |event| {
                if let ConnectionEvent::Message(message) = event {
                    let _ = received_tx.send(message);
                }
            }));

            // Antes do primeiro keyframe nada é enviado
            server.send_video(false, 1, Arc::new(vec![1]));
            server.send_video(true, 2, Arc::new(vec![2]));
            server.send_audio(3, Arc::new(vec![3]));

            let mut got_video = false;
            let mut got_audio = false;
            while !(got_video && got_audio) {
                match timeout(Duration::from_secs(5), received.recv()).await {
                    Ok(Some(Message::Video(frame))) => {
                        assert!(frame.keyframe);
                        assert_eq!(frame.timestamp_us, 2);
                        got_video = true;
                    }
                    Ok(Some(Message::Audio(frame))) => {
                        assert_eq!(frame.timestamp_us, 3);
                        got_audio = true;
                    }
                    outra => panic!("esperava video e audio, veio {outra:?}"),
                }
            }

            // A fila chegou a ter pelo menos 1 imagem; a segunda pergunta já vem zerada
            assert!(server.take_congestion().max_queued >= 1);
            assert!(!server.take_congestion().overflowed);

            // O mesmo ingresso não vale duas vezes
            let (_other, reply) = connect(server.port(), &ticket).await;
            assert!(is_rejected_ticket(&reply));

            // Parar avisa quem assiste e encerra a conexão
            server.stop();
            match timeout(Duration::from_secs(5), received.recv()).await {
                Ok(Some(Message::StreamStopped)) => {}
                outra => panic!("esperava o StreamStopped, veio {outra:?}"),
            }
            let reason = timeout(Duration::from_secs(5), viewer).await.unwrap().unwrap();
            assert!(matches!(reason, lanshare_net::DisconnectReason::PeerLeft));
        });
    }

    #[test]
    fn ingresso_desconhecido_e_recusado_e_revogar_derruba() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let server = new_server(&runtime);

        runtime.block_on(async {
            let (_stream, reply) = connect(server.port(), &new_watch_ticket()).await;
            assert!(is_rejected_ticket(&reply));
            assert!(!server.has_viewers());

            let ticket = new_watch_ticket();
            assert!(server.allow_viewer(3, ticket.clone()));
            let (mut stream, reply) = connect(server.port(), &ticket).await;
            assert_eq!(reply, Message::WatchAccepted);

            server.revoke_viewer(3);
            assert!(!server.has_viewers());
            assert_eq!(next_message(&mut stream).await, None); // a conexão foi encerrada
        });

        server.stop();
    }

    #[test]
    fn ping_comparado_com_o_normal_do_espectador() {
        let ms = Duration::from_millis;

        // LAN (2 ms): precisa subir 40 ms para contar como "enchendo"
        assert_eq!(classify_ping(ms(10), ms(2)), PingState::Normal);
        assert_eq!(classify_ping(ms(30), ms(2)), PingState::Unsettled);
        assert_eq!(classify_ping(ms(50), ms(2)), PingState::Rising);

        // Ping normal alto (200 ms): a margem acompanha (metade = 100 ms)
        assert_eq!(classify_ping(ms(260), ms(200)), PingState::Unsettled);
        assert_eq!(classify_ping(ms(320), ms(200)), PingState::Rising);

        // O normal é o menor da janela de 30 s
        let mut tracker = PingTracker::new(None);
        let start = Instant::now();
        assert_eq!(tracker.record(start, ms(30)), PingState::Normal);
        assert_eq!(tracker.record(start + ms(1000), ms(120)), PingState::Rising);
        assert_eq!(tracker.record(start + ms(2000), ms(32)), PingState::Normal);
        // Passou a janela: o normal vira o ping novo (rota mudou)
        assert_eq!(tracker.record(start + ms(40_000), ms(120)), PingState::Normal);
    }

    #[test]
    fn pedido_de_keyframe_tem_limite() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let server = new_server(&runtime);

        server.inner.loss_keyframe_request();
        assert!(server.take_keyframe_request());
        // Logo em seguida: ignorado (limite)
        server.inner.loss_keyframe_request();
        assert!(!server.take_keyframe_request());

        server.stop();
    }

    #[test]
    fn servidor_parado_nao_aceita_ingresso() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let server = new_server(&runtime);
        server.stop();
        assert!(!server.allow_viewer(1, new_watch_ticket()));
        assert!(!server.allow_viewer(1, "nao-e-hex".to_string()));
    }
}
