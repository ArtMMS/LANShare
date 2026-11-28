//! Motor do Client: procura salas, conecta num Host, assiste transmissões e transmite a própria tela.
//!
//! Não imprime nada e não lê o teclado. Quem usa (a interface) manda comandos pelos métodos de
//! `ClientEngine` e recebe o que acontece como eventos em JSON.
//!
//! v2.0: a conexão com o Host é só a sala (usuários, avatares, efeitos sonoros e a coordenação).
//! Assistir alguém abre uma conexão direta com quem transmite (Watcher, do lanshare-viewer);
//! transmitir abre o próprio StreamServer (streaming.rs).
//!
//! v2.1: as conexões são QUIC (UDP, criptografadas). Se o Host não responde no QUIC, o Client
//! confere pela porta TCP se ele é de uma versão antiga ou se o UDP está bloqueado.
//!
//! Troca de Host: o Host manda a cada um o ingresso de volta e a ordem da sucessão.
//! - O Host passou a sala (HostHandoff): todos vão para a sala nova sozinhos.
//! - O Host caiu (sem Bye): tenta voltar ao mesmo Host por alguns segundos (pode ter sido a
//!   minha internet); se não der, o 1º da sucessão vira Host ("become_host") e os outros
//!   entram na sala dele, sem digitar a senha.

use crate::discovery;
use crate::normalize_address;
use crate::streaming::{OwnCamera, OwnStream};
use lanshare_core::i18n::tr;
use lanshare_core::protocol::{
    read_message, write_message, Message, RoomSecrets, SfxFrame, StreamKind, StreamQuality,
    SuccessorInfo, UserInfo,
    MAX_AVATAR_LEN, PROTOCOL_VERSION,
    REJECT_BANNED, REJECT_PASSWORD_LOCKED, REJECT_PASSWORD_TIMEOUT, REJECT_PROTOCOL_MISMATCH,
    REJECT_ROOM_FULL, REJECT_USE_QUIC, REJECT_WRONG_PASSWORD,
};
use lanshare_core::settings;
use lanshare_core::sfx::{self, SfxCooldown, SfxInbox};
use lanshare_net::{run_connection, ConnectionEvent, DisconnectReason, Link};
use lanshare_stream::{CameraSettings, CaptureTarget, PreviewSlot, StreamSettings};
use lanshare_viewer::audio_player::{AudioOutputSetting, AudioVolume};
use lanshare_viewer::{EventTx, TileRequester, TileWatcher, Watcher};
use serde_json::{json, Value};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self as std_mpsc, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Host caiu: por quanto tempo tenta voltar ao mesmo Host antes de ir para o próximo.
const REJOIN_WINDOW: Duration = Duration::from_secs(4);

/// Indo para a sala de outro Host: por quanto tempo tenta (ele precisa de um tempo para abrir).
const MIGRATE_WINDOW: Duration = Duration::from_secs(25);

/// Pausa entre as tentativas de entrar na sala nova.
const RETRY_DELAY: Duration = Duration::from_millis(1500);

/// Tempo para conferir, por TCP, por que o Host não respondeu no QUIC.
const LEGACY_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Tempo para o Bye chegar ao Host antes de fechar tudo.
const STOP_GRACE: Duration = Duration::from_millis(300);

/// Nome usado enquanto o usuário não tiver um salvo no settings.json.
const FALLBACK_USERNAME: &str = "Usuário";

fn send(events: &EventTx, event: Value) {
    let _ = events.send(event);
}

/// Controles da conexão em andamento.
struct Session {
    shutdown_tx: watch::Sender<bool>,
    password_tx: mpsc::UnboundedSender<String>,
    /// Caixa de saída: o que for posto aqui vai para o Host (depois de entrar na sala).
    outgoing_tx: mpsc::UnboundedSender<Message>,
}

/// O Client em execução. Tem o seu próprio runtime do tokio, então pode ser usado de qualquer thread.
pub struct ClientEngine {
    runtime: Runtime,
    events: EventTx,
    event_rx: Mutex<Receiver<Value>>,
    session: Arc<Mutex<Option<Session>>>,
    scanning: Arc<AtomicBool>,
    /// O meu avatar (PNG em base64), enviado ao entrar numa sala. None = sem avatar.
    avatar: Arc<Mutex<Option<String>>>,
    /// Por onde sai o som das transmissões (escolhido nas Configurações).
    audio_output: AudioOutputSetting,
    /// Volume do som das transmissões (o botão sobre o vídeo).
    audio_volume: AudioVolume,
    /// Efeitos sonoros que chegaram da sala, esperando a interface buscar.
    sfx_inbox: SfxInbox,
    /// Anti-spam dos meus sons (o Host também confere: isto só evita mandar à toa).
    sfx_cooldown: Mutex<SfxCooldown>,
    /// Quem estou assistindo grande (no máximo uma transmissão por vez).
    watcher: Watcher,
    /// As câmeras da sala nos quadrados (a versão de 720p de todas).
    tiles: TileWatcher,
    /// A minha transmissão.
    own_stream: OwnStream,
    /// Miniatura da minha transmissão (a prévia).
    preview: PreviewSlot,
    /// A minha câmera.
    own_camera: OwnCamera,
    /// Prévia da minha câmera (o meu quadrado na sala).
    camera_preview: PreviewSlot,
    /// Botão 🔊 do seletor: a minha transmissão leva som?
    stream_audio: AtomicBool,
}

impl ClientEngine {
    pub fn start() -> io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(2)
            .thread_name("lanshare-client")
            .build()?;

        let (events, event_rx) = std_mpsc::channel();
        let audio_output = AudioOutputSetting::default();
        let audio_volume = AudioVolume::default();
        let watcher = Watcher::new(
            runtime.handle().clone(),
            events.clone(),
            audio_output.clone(),
            audio_volume.clone(),
        );

        // Os pedidos de câmera (720p) saem pela conexão da sala que estiver ativa
        let session: Arc<Mutex<Option<Session>>> = Arc::new(Mutex::new(None));
        let tiles = TileWatcher::new(runtime.handle().clone());
        tiles.set_requester(tile_requester(session.clone()));

        Ok(Self {
            runtime,
            events,
            event_rx: Mutex::new(event_rx),
            session,
            scanning: Arc::new(AtomicBool::new(false)),
            avatar: Arc::new(Mutex::new(None)),
            audio_output,
            audio_volume,
            sfx_inbox: SfxInbox::default(),
            sfx_cooldown: Mutex::new(SfxCooldown::default()),
            watcher,
            tiles,
            own_stream: OwnStream::default(),
            preview: PreviewSlot::default(),
            own_camera: OwnCamera::default(),
            camera_preview: PreviewSlot::default(),
            stream_audio: AtomicBool::new(true),
        })
    }

    /// Próximo evento que ainda não foi lido (None = não há nenhum no momento).
    pub fn try_next_event(&self) -> Option<Value> {
        self.event_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .try_recv()
            .ok()
    }

    /// Define (ou apaga, com None) o meu avatar. Se já estiver numa sala, avisa o Host na hora.
    pub fn set_avatar(&self, png_base64: Option<String>) -> Result<(), String> {
        if png_base64.as_ref().is_some_and(|a| a.len() > MAX_AVATAR_LEN) {
            return Err(tr(
                "O avatar é grande demais para enviar.",
                "The avatar is too large to send.",
                "El avatar es demasiado grande para enviar.",
            )
            .to_string());
        }

        *self.avatar.lock().unwrap_or_else(|e| e.into_inner()) = png_base64.clone();

        if let Some(session) = self.lock_session().as_ref() {
            let _ = session.outgoing_tx.send(Message::Avatar {
                png_base64: png_base64.unwrap_or_default(),
            });
        }
        Ok(())
    }

    /// Escolhe a saída do som das transmissões (id do dispositivo; None = padrão do Windows).
    /// Se já houver som tocando, ele muda de saída na hora.
    pub fn set_audio_output(&self, device_id: Option<String>) {
        self.audio_output.set(device_id);
    }

    /// Volume do som das transmissões (0 a 100) e mudo. Muda na hora, mesmo tocando.
    pub fn set_volume(&self, percent: u32, muted: bool) {
        self.audio_volume.set(percent, muted);
    }

    /// Toca um efeito sonoro para a sala: vai ao Host, que repassa a todos (a interface já tocou ele aqui).
    /// `packets`: o som já comprimido com `sfx::encode` (comprima antes, fora de qualquer lock).
    /// Erro = não está numa sala, ou o som anterior ainda está tocando (anti-spam: um som por vez).
    pub fn play_sfx(&self, name: &str, packets: Vec<Vec<u8>>) -> Result<(), String> {
        let allowed = self
            .sfx_cooldown
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .try_start(sfx::play_time(packets.len()), sfx::COOLDOWN_SLACK);
        if !allowed {
            return Err(sfx::too_soon_message());
        }

        let frame = SfxFrame {
            user_id: 0, // o Host troca pelo meu id
            name: sfx::clean_name(name),
            packets: Arc::new(packets),
        };

        let sent = self
            .lock_session()
            .as_ref()
            .is_some_and(|session| session.outgoing_tx.send(Message::Sfx(frame)).is_ok());

        if sent {
            Ok(())
        } else {
            Err(not_in_room())
        }
    }

    /// Busca (e descomprime) um efeito sonoro avisado no evento "sfx_played".
    /// None = já foi buscado, foi descartado ou veio inválido.
    pub fn take_sfx(&self, sfx_id: u64) -> Option<Vec<f32>> {
        self.sfx_inbox.take(sfx_id)
    }

    /// Procura salas na rede (~2 s, em segundo plano). O resultado chega no evento "rooms".
    pub fn scan_rooms(&self) -> Result<(), String> {
        if self.scanning.swap(true, Ordering::SeqCst) {
            return Err(tr(
                "Já está procurando salas.",
                "Already searching for rooms.",
                "Ya se están buscando salas.",
            )
            .to_string());
        }

        let scanning = self.scanning.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let event = match discovery::scan().await {
                Ok(rooms) => json!({
                    "type": "rooms",
                    "rooms": rooms.iter().map(room_json).collect::<Vec<_>>(),
                }),
                Err(erro) => json!({
                    "type": "scan_failed",
                    "error": format!(
                        "{}: {erro}",
                        tr(
                            "Não foi possível procurar salas",
                            "Could not search for rooms",
                            "No se pudieron buscar salas"
                        )
                    ),
                }),
            };
            scanning.store(false, Ordering::SeqCst);
            send(&events, event);
        });
        Ok(())
    }

    /// Conecta numa sala ("192.168.0.10" ou "192.168.0.10:47800"). O andamento vem por eventos.
    pub fn connect(&self, address: &str) -> Result<(), String> {
        self.connect_with(address, None, Vec::new())
    }

    /// Entra pela sala de um link de convite: o convite traz todos os endereços do Host
    /// (LAN, Radmin, Hamachi, IPv6...). Tenta primeiro os da mesma rede que este PC e,
    /// se um não responder, passa para o próximo.
    pub fn connect_invite(&self, addresses: Vec<String>) -> Result<(), String> {
        let mut ordered = invite_order(addresses);
        if ordered.is_empty() {
            return Err(tr(
                "O convite não tem nenhum endereço.",
                "The invite has no address.",
                "La invitación no tiene ninguna dirección.",
            )
            .to_string());
        }
        let first = ordered.remove(0);
        self.connect_with(&first, None, ordered)
    }

    /// Entra na sala de outro Host com o ingresso de volta (sem senha), tentando por alguns
    /// segundos enquanto a sala abre. Usado pelo Host que acabou de passar a sala para alguém.
    pub fn connect_resume(&self, address: &str, token: &str) -> Result<(), String> {
        self.connect_with(address, Some(token.to_string()), Vec::new())
    }

    /// `alternatives`: outros endereços da mesma sala, tentados em ordem se este não responder.
    fn connect_with(
        &self,
        address: &str,
        token: Option<String>,
        alternatives: Vec<String>,
    ) -> Result<(), String> {
        let address = address.trim();
        if address.is_empty() {
            return Err(tr(
                "Informe o endereço da sala.",
                "Enter the room address.",
                "Introduce la dirección de la sala.",
            )
            .to_string());
        }
        let address = normalize_address(address);

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (password_tx, password_rx) = mpsc::unbounded_channel();
        let (outgoing_tx, outgoing_rx) = mpsc::unbounded_channel::<Message>();

        // O avatar sai logo depois que o Host aceitar (a caixa de saída só é lida após o handshake)
        queue_avatar(&self.avatar, &outgoing_tx);

        {
            let mut session = self.lock_session();
            if session.is_some() {
                return Err(tr(
                    "Já existe uma conexão em andamento.",
                    "There is already a connection in progress.",
                    "Ya hay una conexión en curso.",
                )
                .to_string());
            }
            *session = Some(Session {
                shutdown_tx,
                password_tx,
                outgoing_tx,
            });
        }

        // Sem nome salvo, usa um provisório (sem salvar, para não atrapalhar a primeira execução)
        let username = settings::load()
            .map(|s| s.username)
            .unwrap_or_else(|| FALLBACK_USERNAME.to_string());

        let session_slot = self.session.clone();
        let events = self.events.clone();
        let sfx_inbox = self.sfx_inbox.clone();
        let watcher = self.watcher.clone();
        let tiles = self.tiles.clone();
        let own_stream = self.own_stream.clone();
        let own_camera = self.own_camera.clone();
        let avatar = self.avatar.clone();

        self.runtime.spawn(async move {
            let mut shutdown = shutdown_rx;
            let mut password_rx = password_rx;
            let mut outgoing_rx = Some(outgoing_rx);

            // Com ingresso (sala de outro Host abrindo agora): tenta por um tempo
            let resuming = token.is_some();
            let mut attempt = Attempt {
                until: resuming.then(|| Instant::now() + MIGRATE_WINDOW),
                address,
                token,
                migrating: resuming,
            };
            // O Host caiu: se não der para voltar a ele, vai para o próximo da sucessão
            let mut fallback: Option<Migration> = None;
            // Convite: os outros endereços da sala, se este não responder
            let mut alternatives: std::collections::VecDeque<String> = alternatives
                .iter()
                .map(|a| normalize_address(a))
                .collect();

            let end = loop {
                let outgoing = outgoing_rx
                    .take()
                    .unwrap_or_else(|| new_outgoing(&session_slot, &avatar));

                let end = run_session(
                    attempt.address.clone(),
                    username.clone(),
                    attempt.token.clone(),
                    shutdown.clone(),
                    &mut password_rx,
                    outgoing,
                    events.clone(),
                    sfx_inbox.clone(),
                    watcher.clone(),
                    tiles.clone(),
                    own_stream.clone(),
                    own_camera.clone(),
                )
                .await;

                // Fora da sala: para de assistir, de transmitir e a câmera (parar espera as threads)
                leave_room(&watcher, &tiles, &own_stream, &own_camera).await;

                let next = match end {
                    // A troca de Host: decide para onde ir
                    SessionEnd::Moved(migration) => match migration.handoff_to {
                        Some(new_host) => go_to_successor(migration, new_host, &events),
                        None => {
                            // O Host caiu: primeiro tenta voltar a ele (pode ter sido a minha internet)
                            send(&events, json!({ "type": "host_lost" }));
                            let back = Attempt {
                                address: migration.address.clone(),
                                token: migration.token.clone(),
                                until: Some(Instant::now() + REJOIN_WINDOW),
                                migrating: true,
                            };
                            fallback = Some(migration);
                            Next::Try(back)
                        }
                    },

                    // Ainda dentro do tempo: tenta de novo daqui a pouco
                    SessionEnd::Failed(error) => match attempt.until {
                        Some(until) if Instant::now() < until => {
                            tokio::select! {
                                _ = tokio::time::sleep(RETRY_DELAY) => Next::Try(attempt.clone()),
                                _ = shutdown.changed() => Next::Finish(SessionEnd::Cancelled),
                            }
                        }
                        // Não deu para voltar ao Host antigo: vai para o próximo da sucessão
                        _ => match fallback.take() {
                            Some(migration) => match migration.order.first().map(|s| s.user_id) {
                                Some(first) => go_to_successor(migration, first, &events),
                                None => Next::Finish(SessionEnd::Failed(error)),
                            },
                            None if attempt.migrating => {
                                Next::Finish(SessionEnd::Failed(migration_failed_text(&error)))
                            }
                            // Convite: este endereço não respondeu, tenta o próximo
                            None => match alternatives.pop_front() {
                                Some(address) => Next::Try(Attempt {
                                    address,
                                    token: None,
                                    until: None,
                                    migrating: false,
                                }),
                                None => Next::Finish(SessionEnd::Failed(error)),
                            },
                        },
                    },

                    other => Next::Finish(other),
                };

                match next {
                    Next::Try(next_attempt) => attempt = next_attempt,
                    Next::Finish(end) => break end,
                }
            };

            // Libera a sessão ANTES de avisar: quem recebe o aviso já pode conectar de novo
            *session_slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
            send(&events, end.into_event());
        });
        Ok(())
    }

    /// Responde ao pedido de senha ("password_required").
    pub fn submit_password(&self, password: String) -> Result<(), String> {
        let session = self.lock_session();
        match session.as_ref() {
            Some(s) => s.password_tx.send(password).map_err(|_| {
                tr(
                    "A conexão já foi encerrada.",
                    "The connection has already ended.",
                    "La conexión ya terminó.",
                )
                .to_string()
            }),
            None => Err(tr(
                "Não há conexão em andamento.",
                "There is no connection in progress.",
                "No hay ninguna conexión en curso.",
            )
            .to_string()),
        }
    }

    /// Desconecta (ou cancela a tentativa). O fim vem no evento "disconnected".
    /// Devolve false se não havia conexão.
    pub fn disconnect(&self) -> bool {
        let session = self.lock_session();
        match session.as_ref() {
            Some(s) => {
                let _ = s.shutdown_tx.send(true);
                true
            }
            None => false,
        }
    }

    // ───────────────────────────── Assistir ─────────────────────────────

    /// Pede ao Host para assistir a tela de alguém (o id da lista da sala; 0 = o Host).
    pub fn watch(&self, user_id: u64) -> Result<(), String> {
        self.watch_kind(user_id, StreamKind::Screen)
    }

    /// Pede ao Host para assistir grande a transmissão `kind` (tela ou câmera, versão cheia)
    /// de alguém. O andamento chega por eventos: watch_connecting, watch_started, watch_denied,
    /// watch_failed e watch_ended.
    pub fn watch_kind(&self, user_id: u64, kind: StreamKind) -> Result<(), String> {
        let session = self.lock_session();
        let Some(session) = session.as_ref() else {
            return Err(not_in_room());
        };

        self.watcher.request(user_id, kind);
        session
            .outgoing_tx
            .send(Message::WatchRequest {
                user_id,
                kind,
                quality: StreamQuality::Full,
            })
            .map_err(|_| not_in_room())
    }

    /// Para de assistir.
    pub fn stop_watching(&self) {
        self.watcher.stop();
    }

    /// Quem estou assistindo (ou pedi para assistir). None = ninguém.
    pub fn watching(&self) -> Option<u64> {
        self.watcher.watching()
    }

    /// Copia a imagem mais recente da transmissão assistida (BGRA) para `out`,
    /// só se for NOVA desde a última leitura. Devolve (largura, altura).
    pub fn frame_into(&self, out: &mut [u8]) -> Option<(u32, u32)> {
        self.watcher.frame_into(out)
    }

    // ───────────────────────────── Transmitir ─────────────────────────────

    /// Começa a transmitir um monitor ou uma janela e avisa a sala.
    /// Quem eu estiver assistindo continua na tela (dá para transmitir e assistir ao mesmo tempo).
    pub fn start_stream_on(&self, settings: StreamSettings, target: CaptureTarget) -> Result<(), String> {
        check_settings(settings)?;

        let room = self
            .lock_session()
            .as_ref()
            .map(|session| session.outgoing_tx.clone())
            .ok_or_else(not_in_room)?;

        self.own_stream.start(
            self.runtime.handle(),
            &self.events,
            room,
            self.preview.clone(),
            settings,
            target,
            self.stream_audio.load(Ordering::Relaxed),
        )
    }

    /// Liga ou desliga o som da minha transmissão (botão 🔊 do seletor).
    /// Vale para a próxima transmissão e, se já estiver transmitindo, muda na hora.
    pub fn set_stream_audio(&self, enabled: bool) {
        self.stream_audio.store(enabled, Ordering::Relaxed);
        self.own_stream.set_audio_enabled(enabled);
    }

    /// Troca o monitor ou a janela transmitida sem parar a transmissão.
    pub fn switch_source(&self, target: CaptureTarget) -> Result<(), String> {
        self.own_stream.switch_source(target)
    }

    /// Para a minha transmissão e avisa a sala. Devolve false se não estava transmitindo.
    pub fn stop_stream(&self) -> bool {
        self.own_stream.stop()
    }

    /// Estou transmitindo? (false também se a transmissão caiu por erro)
    pub fn is_streaming(&self) -> bool {
        self.own_stream.is_running()
    }

    /// Copia a prévia da minha transmissão (BGRA) para `out`. Devolve (largura, altura).
    pub fn preview_into(&self, out: &mut [u8]) -> Option<(u32, u32)> {
        self.preview.read_into(out)
    }

    // ───────────────────────────── Câmera ─────────────────────────────

    /// Liga a minha câmera e avisa a sala: todos recebem a versão pequena (720p) e quem abrir
    /// grande recebe a cheia. Volta depois de a câmera abrir (ou com o erro).
    pub fn start_camera(&self, settings: CameraSettings) -> Result<(), String> {
        let room = self
            .lock_session()
            .as_ref()
            .map(|session| session.outgoing_tx.clone())
            .ok_or_else(not_in_room)?;

        self.own_camera.start(
            self.runtime.handle(),
            &self.events,
            room,
            self.camera_preview.clone(),
            settings,
        )
    }

    /// Desliga a minha câmera e avisa a sala. false = já estava desligada.
    pub fn stop_camera(&self) -> bool {
        self.own_camera.stop()
    }

    /// A minha câmera está ligada? (false também se ela caiu sozinha)
    pub fn is_camera_on(&self) -> bool {
        self.own_camera.is_running()
    }

    /// Copia a prévia da minha câmera (BGRA) para `out`, só se for nova. Devolve (largura, altura).
    pub fn camera_preview_into(&self, out: &mut [u8]) -> Option<(u32, u32)> {
        self.camera_preview.read_into(out)
    }

    /// Copia a imagem mais recente (720p) da câmera de alguém da sala para `out`, só se for nova.
    pub fn camera_frame_into(&self, user_id: u64, out: &mut [u8]) -> Option<(u32, u32)> {
        self.tiles.frame_into(user_id, out)
    }

    /// Desconecta e encerra o motor.
    pub fn stop(self) {
        if self.disconnect() {
            std::thread::sleep(STOP_GRACE);
        }
        self.watcher.stop();
        self.tiles.clear();
        self.own_stream.stop();
        self.own_camera.stop();
        self.runtime.shutdown_timeout(Duration::from_secs(2));
    }

    fn lock_session(&self) -> MutexGuard<'_, Option<Session>> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Ordena os endereços de um convite: primeiro os da mesma rede que este PC (mais octetos
/// iguais a algum IPv4 daqui: LAN, Radmin 26.x, Hamachi 25.x); o IPv6 vem antes dos que não
/// combinam se este PC tiver IPv6 público, e por último se não tiver.
fn invite_order(addresses: Vec<String>) -> Vec<String> {
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    let local_v4: Vec<[u8; 4]> = interfaces
        .iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.ip() {
            IpAddr::V4(v4) => Some(v4.octets()),
            IpAddr::V6(_) => None,
        })
        .collect();
    let has_public_v6 = interfaces.iter().any(|i| match i.ip() {
        IpAddr::V6(v6) => v6.segments()[0] & 0xe000 == 0x2000,
        IpAddr::V4(_) => false,
    });

    let score = |address: &String| -> i32 {
        match normalize_address(address).parse::<SocketAddr>().map(|a| a.ip()) {
            Ok(IpAddr::V4(v4)) => {
                let octets = v4.octets();
                local_v4
                    .iter()
                    .map(|local| local.iter().zip(octets.iter()).take_while(|(a, b)| a == b).count() as i32)
                    .max()
                    .unwrap_or(0)
                    * 10
            }
            Ok(IpAddr::V6(_)) if has_public_v6 => 5,
            Ok(IpAddr::V6(_)) => -10,
            Err(_) => 0, // nome de PC: no meio
        }
    };

    let mut unique: Vec<String> = Vec::new();
    for address in addresses {
        let address = address.trim().to_string();
        if !address.is_empty() && !unique.contains(&address) {
            unique.push(address);
        }
    }
    // Ordenação estável: empatados ficam na ordem do convite (a que o Host escolheu)
    unique.sort_by_key(|a| -score(a));
    unique
}

/// Uma tentativa de entrar numa sala.
#[derive(Clone)]
struct Attempt {
    address: String,
    /// Ingresso de volta (entra sem senha).
    token: Option<String>,
    /// Até quando tentar de novo se falhar (None = uma vez só).
    until: Option<Instant>,
    /// Faz parte de uma troca de Host (a mensagem de erro final diz isso).
    migrating: bool,
}

/// O que fazer depois que uma sessão acabou.
enum Next {
    Try(Attempt),
    Finish(SessionEnd),
}

/// O que a sala avisou sobre a troca de Host, para decidir o que fazer quando ela acabar.
#[derive(Default)]
struct MigrationNotes {
    token: Option<String>,
    order: Vec<SuccessorInfo>,
    secrets: Option<RoomSecrets>,
    handoff_to: Option<u64>,
    kicked: bool,
}

/// A sala acabou e o Host mudou (ou caiu).
struct Migration {
    /// Endereço do Host antigo.
    address: String,
    token: Option<String>,
    my_id: u64,
    order: Vec<SuccessorInfo>,
    secrets: Option<RoomSecrets>,
    /// Troca manual: quem é o Host novo. None = o Host caiu.
    handoff_to: Option<u64>,
}

/// Vai para a sala de `new_host`. Se for eu: a interface vira Host ("become_host").
fn go_to_successor(migration: Migration, new_host: u64, events: &EventTx) -> Next {
    if new_host == migration.my_id {
        return match migration.secrets {
            Some(secrets) => Next::Finish(SessionEnd::BecomeHost(secrets)),
            None => Next::Finish(SessionEnd::Failed(migration_failed_text(tr(
                "faltaram os dados da sala",
                "the room details were missing",
                "faltaron los datos de la sala",
            )))),
        };
    }

    let Some(address) = migration
        .order
        .iter()
        .find(|s| s.user_id == new_host)
        .map(|s| s.address.clone())
    else {
        return Next::Finish(SessionEnd::Failed(migration_failed_text(tr(
            "o endereço do novo Host é desconhecido",
            "the new Host's address is unknown",
            "la dirección del nuevo Host es desconocida",
        ))));
    };

    send(events, json!({ "type": "host_changed", "user_id": new_host }));
    Next::Try(Attempt {
        address,
        token: migration.token,
        until: Some(Instant::now() + MIGRATE_WINDOW),
        migrating: true,
    })
}

fn migration_failed_text(error: &str) -> String {
    format!(
        "{} ({error})",
        tr(
            "Não foi possível entrar na sala do novo Host",
            "Could not join the new Host's room",
            "No se pudo entrar en la sala del nuevo Host"
        )
    )
}

/// Põe o meu avatar na caixa de saída (ele sai logo depois de o Host aceitar).
fn queue_avatar(avatar: &Arc<Mutex<Option<String>>>, outgoing: &mpsc::UnboundedSender<Message>) {
    let avatar = avatar.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(png_base64) = avatar {
        let _ = outgoing.send(Message::Avatar { png_base64 });
    }
}

/// Uma caixa de saída nova para a próxima sala (a anterior acabou com a sessão).
fn new_outgoing(
    session: &Arc<Mutex<Option<Session>>>,
    avatar: &Arc<Mutex<Option<String>>>,
) -> mpsc::UnboundedReceiver<Message> {
    let (tx, rx) = mpsc::unbounded_channel();
    queue_avatar(avatar, &tx);
    if let Some(session) = session.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        session.outgoing_tx = tx;
    }
    rx
}

/// Fora da sala: para de assistir, de transmitir e a câmera (parar espera as threads).
async fn leave_room(watcher: &Watcher, tiles: &TileWatcher, own_stream: &OwnStream, own_camera: &OwnCamera) {
    watcher.stop();
    for user_id in tiles.users() {
        tiles.remove(user_id);
    }
    let own_stream = own_stream.clone();
    let own_camera = own_camera.clone();
    let _ = tokio::task::spawn_blocking(move || {
        own_stream.stop();
        own_camera.stop();
    })
    .await;
}

/// Pede ao Host a versão pequena (720p) da câmera de alguém, pela conexão da sala ativa.
/// O ingresso chega depois no WatchGranted (por isso devolve None).
fn tile_requester(session: Arc<Mutex<Option<Session>>>) -> TileRequester {
    Arc::new(move |user_id| {
        if let Some(session) = session.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = session.outgoing_tx.send(Message::WatchRequest {
                user_id,
                kind: StreamKind::Camera,
                quality: StreamQuality::Tile,
            });
        }
        None
    })
}

fn not_in_room() -> String {
    tr(
        "Você não está numa sala.",
        "You are not in a room.",
        "No estás en ninguna sala.",
    )
    .to_string()
}

/// Resolução 720/1080 e FPS 15/30.
fn check_settings(settings: StreamSettings) -> Result<(), String> {
    if matches!(settings.height, 720 | 1080) && matches!(settings.fps, 15 | 30) {
        Ok(())
    } else {
        Err(tr(
            "Resolução ou FPS inválidos (use 720 ou 1080, e 15 ou 30).",
            "Invalid resolution or FPS (use 720 or 1080, and 15 or 30).",
            "Resolución o FPS no válidos (usa 720 o 1080, y 15 o 30).",
        )
        .to_string())
    }
}

/// Uma sala encontrada, no formato que a interface recebe.
fn room_json(room: &discovery::FoundRoom) -> Value {
    let info = &room.info;
    json!({
        "name": info.name,
        "address": room.address(),
        "users": info.users,
        "max_users": info.max_users,
        "has_password": info.has_password,
        "compatible": info.protocol_version == PROTOCOL_VERSION,
    })
}

/// Como uma tentativa de conexão terminou.
enum SessionEnd {
    Cancelled,
    Failed(String),
    Rejected(String),
    Ended { reason: String, local: bool },
    /// O Host mudou ou caiu (tratado no laço de `connect_with`, nunca vira evento direto).
    Moved(Migration),
    /// Eu sou o novo Host: a interface fecha o Client e abre a sala com estes dados.
    BecomeHost(RoomSecrets),
}

impl SessionEnd {
    fn into_event(self) -> Value {
        match self {
            Self::Cancelled => json!({
                "type": "disconnected",
                "reason": tr("Conexão cancelada.", "Connection cancelled.", "Conexión cancelada."),
                "local": true,
            }),
            Self::Failed(error) => json!({ "type": "connect_failed", "error": error }),
            Self::Rejected(reason) => json!({ "type": "rejected", "reason": reason }),
            Self::Ended { reason, local } => json!({
                "type": "disconnected",
                "reason": reason,
                "local": local,
            }),
            Self::Moved(_) => json!({
                "type": "disconnected",
                "reason": tr("O Host saiu.", "The Host left.", "El Host salió."),
                "local": false,
            }),
            Self::BecomeHost(room) => json!({
                "type": "become_host",
                "room": {
                    "room_name": room.room_name,
                    "password": room.password,
                    "max_clients": room.max_clients,
                    "port": room.port,
                    "ipv6": room.ipv6,
                    "resume_tokens": room.resume_tokens,
                },
            }),
        }
    }
}

/// Resultado do handshake com o Host.
enum Handshake {
    Welcome {
        client_id: u64,
        display_name: String,
        users: Vec<UserInfo>,
        host_name: String,
    },
    Rejected { reason: String, code: String },
    Cancelled,
}

/// Motivo da recusa no idioma do app. Código desconhecido (Host antigo) = o texto que veio do Host.
fn rejection_text(code: &str, reason: String) -> String {
    let text = match code {
        REJECT_ROOM_FULL => tr("sala cheia", "the room is full", "la sala está llena"),
        REJECT_WRONG_PASSWORD => tr("senha incorreta", "wrong password", "contraseña incorrecta"),
        REJECT_PASSWORD_LOCKED => tr(
            "senha incorreta. As tentativas acabaram: para tentar de novo, o Host precisa criar outra sala.",
            "wrong password. No attempts left: to try again, the Host needs to create another room.",
            "contraseña incorrecta. No quedan intentos: para intentarlo de nuevo, el Host debe crear otra sala.",
        ),
        REJECT_BANNED => tr(
            "você foi expulso desta sala 3 vezes e não pode mais entrar nela.",
            "you were kicked from this room 3 times and can no longer join it.",
            "te expulsaron de esta sala 3 veces y ya no puedes entrar.",
        ),
        REJECT_PASSWORD_TIMEOUT => tr(
            "tempo esgotado esperando a senha",
            "timed out waiting for the password",
            "tiempo agotado esperando la contraseña",
        ),
        REJECT_PROTOCOL_MISMATCH => tr(
            "a sala usa uma versão diferente do LANShare. Atualizem os dois para a mesma versão.",
            "the room uses a different version of LANShare. Both need to update to the same version.",
            "la sala usa una versión diferente de LANShare. Actualicen ambos a la misma versión.",
        ),
        _ => return reason,
    };
    text.to_string()
}

/// Conecta, entra na sala e mantém a conexão até ela acabar.
#[allow(clippy::too_many_arguments)]
async fn run_session(
    address: String,
    username: String,
    resume_token: Option<String>,
    mut shutdown: watch::Receiver<bool>,
    password_rx: &mut mpsc::UnboundedReceiver<String>,
    outgoing_rx: mpsc::UnboundedReceiver<Message>,
    events: EventTx,
    sfx_inbox: SfxInbox,
    watcher: Watcher,
    tiles: TileWatcher,
    own_stream: OwnStream,
    own_camera: OwnCamera,
) -> SessionEnd {
    send(&events, json!({ "type": "connecting", "address": address }));

    let target = match lanshare_net::resolve(&address).await {
        Ok(target) => target,
        Err(erro) => {
            return SessionEnd::Failed(format!(
                "{}: {erro}",
                tr("Endereço inválido", "Invalid address", "Dirección no válida")
            ))
        }
    };

    let connected = tokio::select! {
        result = timeout(CONNECT_TIMEOUT, lanshare_net::connect(target)) => result,
        _ = shutdown.changed() => return SessionEnd::Cancelled,
    };
    let mut stream = match connected {
        Ok(Ok(stream)) => stream,
        Ok(Err(erro)) => {
            if let Some(text) = probe_failed_host(target, &username).await {
                return SessionEnd::Failed(text);
            }
            if target.is_ipv6() {
                return SessionEnd::Failed(format!(
                    "{}: {erro}",
                    tr(
                        "Não foi possível usar o IPv6 deste PC (a sua internet pode não ter IPv6)",
                        "Could not use this PC's IPv6 (your internet may not have IPv6)",
                        "No se pudo usar el IPv6 de este PC (tu internet puede no tener IPv6)"
                    )
                ));
            }
            return SessionEnd::Failed(format!(
                "{}: {erro}",
                tr(
                    "Não foi possível conectar",
                    "Could not connect",
                    "No se pudo conectar"
                )
            ));
        }
        Err(_) => {
            if let Some(text) = probe_failed_host(target, &username).await {
                return SessionEnd::Failed(text);
            }
            // Pela internet, o mais comum é o roteador do Host barrar conexões de fora
            if target.is_ipv6() {
                return SessionEnd::Failed(ipv6_unreachable_text(target.port()));
            }
            return SessionEnd::Failed(format!(
                "{} ({} s). {}",
                tr("Tempo esgotado", "Timed out", "Tiempo agotado"),
                CONNECT_TIMEOUT.as_secs(),
                tr(
                    "Confira o IP, o Firewall do Host e se a sala está aberta.",
                    "Check the IP, the Host's firewall and whether the room is open.",
                    "Revisa la IP, el firewall del Host y si la sala está abierta."
                )
            ));
        }
    };

    // O IP do Host como eu o enxergo: é onde fica a transmissão dele ("ip: None" no protocolo)
    let host_ip: Option<IpAddr> = Some(stream.remote_address().ip());

    let (client_id, display_name, users, host_name) = match handshake(
        &mut stream,
        &username,
        resume_token,
        &mut shutdown,
        password_rx,
        &events,
    )
    .await
    {
        Ok(Handshake::Welcome {
            client_id,
            display_name,
            users,
            host_name,
        }) => (client_id, display_name, users, host_name),
        Ok(Handshake::Rejected { reason, code }) => {
            return SessionEnd::Rejected(rejection_text(&code, reason))
        }
        Ok(Handshake::Cancelled) => return SessionEnd::Cancelled,
        Err(erro) => {
            return SessionEnd::Failed(format!(
                "{}: {erro}",
                tr("Falha na conexão", "Connection failed", "Fallo en la conexión")
            ))
        }
    };

    send(
        &events,
        json!({
            "type": "connected",
            "client_id": client_id,
            "display_name": display_name,
            "host_name": host_name,
            "users": users
                .iter()
                .map(|u| json!({ "id": u.id, "name": u.name }))
                .collect::<Vec<_>>(),
        }),
    );

    let cb_events = events.clone();
    let cb_watcher = watcher.clone();
    let cb_tiles = tiles.clone();
    let cb_stream = own_stream.clone();
    let cb_camera = own_camera.clone();
    // O que a sala avisar sobre a troca de Host (lido quando a conexão acabar)
    let notes = Arc::new(Mutex::new(MigrationNotes::default()));
    let cb_notes = notes.clone();
    let note = move |change: &dyn Fn(&mut MigrationNotes)| {
        change(&mut cb_notes.lock().unwrap_or_else(|e| e.into_inner()));
    };

    let reason = run_connection(stream, shutdown.clone(), outgoing_rx, move |event| match event {
        ConnectionEvent::Rtt(rtt) => send(
            &cb_events,
            json!({ "type": "ping", "rtt_ms": rtt.as_millis() as u64 }),
        ),
        ConnectionEvent::Message(message) => match message {
            Message::UserJoined { user } => send(
                &cb_events,
                json!({ "type": "user_joined", "id": user.id, "name": user.name }),
            ),
            Message::UserLeft { user } => send(
                &cb_events,
                json!({ "type": "user_left", "id": user.id, "name": user.name }),
            ),
            Message::UserKicked { user } => send(
                &cb_events,
                json!({ "type": "user_kicked", "id": user.id, "name": user.name }),
            ),
            Message::UserAvatar { id, png_base64 } => send(
                &cb_events,
                json!({ "type": "user_avatar", "id": id, "png_base64": png_base64 }),
            ),

            // Alguém tocou um efeito sonoro: guarda o som e avisa quem foi (a interface busca e toca)
            Message::Sfx(SfxFrame {
                user_id,
                name,
                packets,
            }) => {
                let sfx_id = sfx_inbox.put(packets);
                send(
                    &cb_events,
                    json!({
                        "type": "sfx_played",
                        "user_id": user_id,
                        "name": sfx::clean_name(&name),
                        "sfx_id": sfx_id,
                    }),
                );
            }

            // ── Transmissões ──
            Message::UserStreaming { user_id, kind, .. } => {
                // Câmera ligada: todo mundo recebe a versão pequena (quadrados) sozinho
                if kind == StreamKind::Camera {
                    cb_tiles.add(user_id);
                }
                send(
                    &cb_events,
                    json!({ "type": "user_streaming", "id": user_id, "kind": kind }),
                );
            }
            Message::UserStreamStopped { user_id, kind } => {
                cb_watcher.stream_ended(user_id, kind);
                if kind == StreamKind::Camera {
                    cb_tiles.remove(user_id);
                }
                send(
                    &cb_events,
                    json!({ "type": "user_stream_stopped", "id": user_id, "kind": kind }),
                );
            }
            // A versão pequena da câmera: vai para o quadrado da pessoa
            Message::WatchGranted {
                user_id,
                kind: StreamKind::Camera,
                quality: StreamQuality::Tile,
                ip,
                port,
                ticket,
            } => {
                let ip = match ip {
                    Some(text) => text.parse::<IpAddr>().ok(),
                    None => host_ip,
                };
                match ip {
                    Some(ip) => {
                        cb_tiles.granted(user_id, SocketAddr::new(ip, port), ticket);
                    }
                    None => cb_tiles.denied(user_id),
                }
            }
            Message::WatchGranted { quality, .. } if quality != StreamQuality::Full => {}
            Message::WatchGranted {
                user_id,
                kind,
                ip,
                port,
                ticket,
                ..
            } => {
                let ip = match ip {
                    Some(text) => text.parse::<IpAddr>().ok(),
                    None => host_ip,
                };
                match ip {
                    Some(ip) => {
                        cb_watcher.granted(user_id, kind, SocketAddr::new(ip, port), ticket);
                    }
                    None => send(
                        &cb_events,
                        json!({
                            "type": "watch_failed",
                            "user_id": user_id,
                            "watch_id": 0,
                            "error": tr(
                                "Endereço de quem transmite inválido.",
                                "Invalid streamer address.",
                                "Dirección de quien transmite no válida.",
                            ),
                        }),
                    ),
                }
            }
            Message::WatchDenied {
                user_id,
                kind,
                quality,
                code,
            } => {
                if quality == StreamQuality::Tile {
                    cb_tiles.denied(user_id);
                } else if cb_watcher.denied(user_id, kind) {
                    send(
                        &cb_events,
                        json!({ "type": "watch_denied", "user_id": user_id, "kind": kind, "code": code }),
                    );
                }
            }
            // Pedidos do Host para a MINHA transmissão (tela: só a versão cheia) e a MINHA câmera
            Message::ViewerAllowed {
                viewer_id,
                kind: StreamKind::Screen,
                quality: StreamQuality::Full,
                ticket,
            } => cb_stream.allow_viewer(viewer_id, ticket),
            Message::ViewerAllowed {
                viewer_id,
                kind: StreamKind::Camera,
                quality,
                ticket,
            } => cb_camera.allow_viewer(quality, viewer_id, ticket),
            Message::ViewerAllowed { .. } => {}
            Message::ViewerRevoked { viewer_id } => {
                cb_stream.revoke_viewer(viewer_id);
                cb_camera.revoke_viewer(viewer_id);
            }

            // ── Troca de Host ──
            Message::ResumeToken { token } => note(&|n| n.token = Some(token.clone())),
            Message::RoomSuccession { order } => note(&|n| n.order = order.clone()),
            Message::SuccessorSecrets(secrets) => note(&|n| n.secrets = Some(secrets.clone())),
            Message::HostHandoff { user_id } => {
                note(&|n| n.handoff_to = Some(user_id));
                send(&cb_events, json!({ "type": "host_handoff", "user_id": user_id }));
            }

            // O motivo que vem da rede está no idioma do Host: usa o texto no idioma deste app
            Message::Kicked { .. } => {
                note(&|n| n.kicked = true);
                send(
                    &cb_events,
                    json!({
                        "type": "kicked",
                        "reason": tr(
                            "Você foi removido pelo Host.",
                            "You were removed by the Host.",
                            "El Host te ha expulsado de la sala.",
                        ),
                    }),
                )
            }
            _ => {}
        },
    })
    .await;

    // O Host passou a sala, ou caiu sem avisar (sem Bye): a troca de Host decide para onde ir.
    // Saí eu, fui expulso ou o Host fechou a sala normalmente: acabou.
    let local = *shutdown.borrow();
    let notes = std::mem::take(&mut *notes.lock().unwrap_or_else(|e| e.into_inner()));
    let host_lost = matches!(
        reason,
        DisconnectReason::Timeout | DisconnectReason::ConnectionLost(_)
    );
    if !local && !notes.kicked && notes.token.is_some() && (notes.handoff_to.is_some() || host_lost) {
        return SessionEnd::Moved(Migration {
            address,
            token: notes.token,
            my_id: client_id,
            order: notes.order,
            secrets: notes.secrets,
            handoff_to: notes.handoff_to,
        });
    }

    SessionEnd::Ended {
        reason: reason.to_string(),
        local,
    }
}

/// Conexão direta (IPv6) sem resposta: o roteador do Host quase sempre bloqueia o que vem de
/// fora. `port` = a porta da sala (a faixa a liberar é ela até ela + 9).
fn ipv6_unreachable_text(port: u16) -> String {
    format!(
        "{} {} {}",
        tr(
            "Não foi possível alcançar o Host pelo IPv6. O roteador dele provavelmente bloqueia conexões vindas da internet: no roteador, libere as portas UDP",
            "Could not reach the Host over IPv6. Their router is probably blocking connections from the internet: in the router, allow UDP ports",
            "No se pudo alcanzar al Host por IPv6. Su router probablemente bloquea las conexiones desde internet: en el router, permite los puertos UDP"
        ),
        lanshare_core::ports::range_text(port),
        tr(
            "para o PC dele (firewall IPv6). Na LAN ou pela VPN isso não é necessário.",
            "for their PC (IPv6 firewall). This is not needed on a LAN or VPN.",
            "para su PC (firewall IPv6). En la LAN o por VPN no es necesario."
        )
    )
}

/// O Host não respondeu no QUIC: pergunta pela porta TCP o que houve.
/// - Host antigo: recusa pela versão (ele ainda é TCP) -> é preciso atualizar.
/// - Host novo: responde REJECT_USE_QUIC -> o UDP está sendo bloqueado no caminho.
/// None = nem o TCP respondeu (IP errado, sala fechada ou tudo bloqueado).
async fn probe_failed_host(target: SocketAddr, username: &str) -> Option<String> {
    let probe = async {
        let mut stream = TcpStream::connect(target).await.ok()?;
        let hello = Message::Hello {
            protocol_version: PROTOCOL_VERSION,
            device_name: username.to_string(),
            resume_token: None,
        };
        write_message(&mut stream, &hello).await.ok()?;
        read_message(&mut stream).await.ok()
    };

    let reply = timeout(LEGACY_PROBE_TIMEOUT, probe).await.ok().flatten()?;
    let text = match reply {
        Message::Rejected { code, .. } if code == REJECT_USE_QUIC => tr(
            "O Host está aberto, mas a conexão UDP não chega até ele. Confira o Firewall do Host (o LANShare precisa de UDP liberado).",
            "The Host is open, but the UDP connection does not reach it. Check the Host's firewall (LANShare needs UDP allowed).",
            "El Host está abierto, pero la conexión UDP no llega. Revisa el firewall del Host (LANShare necesita UDP permitido).",
        ),
        _ => tr(
            "O Host está usando uma versão antiga do LANShare. Peça para ele atualizar.",
            "The Host is using an old version of LANShare. Ask them to update.",
            "El Host está usando una versión antigua de LANShare. Pídele que lo actualice.",
        ),
    };
    Some(text.to_string())
}

/// Manda o Hello e responde ao pedido de senha até o Host aceitar ou recusar.
async fn handshake(
    stream: &mut Link,
    username: &str,
    resume_token: Option<String>,
    shutdown: &mut watch::Receiver<bool>,
    password_rx: &mut mpsc::UnboundedReceiver<String>,
    events: &EventTx,
) -> io::Result<Handshake> {
    let hello = Message::Hello {
        protocol_version: PROTOCOL_VERSION,
        device_name: username.to_string(),
        resume_token,
    };
    write_message(stream, &hello).await?;

    let mut asked_before = false;

    loop {
        let message = tokio::select! {
            message = read_message(stream) => message?,
            _ = shutdown.changed() => return Ok(Handshake::Cancelled),
        };

        match message {
            Message::Welcome {
                client_id,
                display_name,
                users,
                host_name,
            } => {
                return Ok(Handshake::Welcome {
                    client_id,
                    display_name,
                    users,
                    host_name,
                })
            }

            Message::PasswordRequired { attempts_left } => {
                // A interface mostra o campo de senha só agora (com as tentativas que restam)
                send(
                    events,
                    json!({
                        "type": "password_required",
                        "retry": asked_before,
                        "attempts_left": attempts_left,
                    }),
                );
                asked_before = true;

                let password = tokio::select! {
                    password = password_rx.recv() => match password {
                        Some(password) => password,
                        None => return Ok(Handshake::Cancelled),
                    },
                    _ = shutdown.changed() => return Ok(Handshake::Cancelled),
                };
                write_message(stream, &Message::Password { password }).await?;
            }

            Message::Rejected { reason, code } => {
                return Ok(Handshake::Rejected { reason, code })
            }

            outra => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "{}: {outra:?}",
                        tr(
                            "resposta inesperada do Host",
                            "unexpected reply from the Host",
                            "respuesta inesperada del Host"
                        )
                    ),
                ))
            }
        }
    }
}
