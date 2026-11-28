//! Motor do Host: abre a sala, aceita Clients, transmite a tela do Host, assiste as
//! transmissões dos Clients e coordena as transmissões de todos (quem transmite e os ingressos).
//!
//! Este módulo NÃO imprime nada e NÃO lê o teclado. Quem usa (o terminal ou a janela)
//! manda comandos pelos métodos de `HostEngine` e recebe o que acontece pelos eventos:
//! - `try_next_event`: a sala e a transmissão do Host (HostEvent);
//! - `try_next_viewer_event`: a transmissão que o Host assiste (JSON do lanshare-viewer).
//!
//! v2.0: o vídeo não passa pela conexão da sala. Quem transmite (o Host ou um Client) tem o
//! próprio StreamServer; o Host só diz onde assistir e entrega os ingressos.
//!
//! v2.1: a sala é QUIC (UDP, criptografada) na DEFAULT_PORT. Na mesma porta, em TCP, o Host só
//! responde "versão incompatível" aos Clients antigos (eles mostram o aviso para atualizar).
//! As duas portas são dual-stack: IPv4 (LAN/VPN) e IPv6 (conexão direta pela internet).

use crate::discovery::{self, RoomSettings};
use crate::events::{EventSender, HostEvent, LocalAddress, UserEntry};
use crate::guard::{AddressGuard, MAX_PASSWORD_ATTEMPTS};
use crate::kick::Kicker;
use crate::registry::{ClientInfo, Registry};
use crate::streams::{StreamDirectory, StreamSpot};
use crate::succession::Succession;
use lanshare_core::i18n::tr;
use lanshare_core::protocol::{
    new_watch_ticket, read_message, write_message, Message, RoomSecrets, SfxFrame, UserInfo,
    HOST_USER_ID, MAX_AVATAR_LEN, PROTOCOL_VERSION, REJECT_PASSWORD_TIMEOUT,
    REJECT_BANNED, REJECT_PASSWORD_LOCKED, REJECT_PROTOCOL_MISMATCH, REJECT_ROOM_FULL,
    REJECT_USE_QUIC, StreamKind,
    StreamQuality,
    WATCH_NOT_STREAMING, WATCH_NO_TILE, WATCH_SELF,
};
use lanshare_core::ports;
use lanshare_core::settings;
use lanshare_core::sfx::{self, SfxCooldown, SfxInbox};
use lanshare_net::{run_connection, ConnectionEvent, Link, Listener};
use lanshare_stream::{
    CameraBroadcast, CameraSettings, CaptureTarget, PreviewSlot, StreamHandle, StreamServer,
    StreamSettings,
};
use lanshare_viewer::audio_player::{AudioOutputSetting, AudioVolume};
use lanshare_viewer::{TileWatcher, Watcher};
use serde::Deserialize;
use serde_json::Value;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self as std_mpsc, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio::runtime::{Handle, Runtime};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::sync::{oneshot, watch};

/// Tempo que o Client tem para responder com a senha.
const PASSWORD_TIMEOUT: Duration = Duration::from_secs(30);

/// Pausa depois de uma senha errada (atrapalha tentativas em sequência).
const WRONG_PASSWORD_DELAY: Duration = Duration::from_secs(1);

/// Tempo para o aviso de saída (Bye) chegar aos Clients antes de fechar tudo.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);

/// Tamanho máximo do nome da sala (em caracteres).
const MAX_ROOM_NAME_LEN: usize = 32;

/// De quanto em quanto tempo o vigia confere se a transmissão do Host caiu sozinha.
const STREAM_WATCH_INTERVAL: Duration = Duration::from_millis(500);

/// Tempo que um Client antigo (TCP) tem para mandar o Hello antes de ser ignorado.
const LEGACY_HELLO_TIMEOUT: Duration = Duration::from_secs(5);

/// Opções da sala, escolhidas pelo Host antes de abrir.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct HostConfig {
    /// Senha da sala. None (ou vazia) = sala sem senha.
    pub password: Option<String>,
    /// Limite de Clients. None = sem limite.
    pub max_clients: Option<usize>,
    /// Nome da sala na lista de salas dos Clients. None = nome do computador.
    pub room_name: Option<String>,
    /// Porta da sala (UDP). None = a deste PC (Configurações; padrão DEFAULT_PORT).
    pub port: Option<u16>,
    /// true = conexão IPv6 (IPv4 e IPv6: dá para entrar direto pela internet);
    /// false = conexão via LAN (só IPv4: rede local, Radmin, Hamachi...).
    pub ipv6: bool,
    /// Ingressos de quem estava na sala anterior (este Host assumiu depois que o outro caiu
    /// ou passou a sala): eles entram sem digitar a senha.
    pub resume_tokens: Vec<String>,
}

/// A transmissão do próprio Host: a captura/compressão e a porta onde os espectadores assistem.
struct HostStream {
    handle: StreamHandle,
    server: StreamServer,
}

impl HostStream {
    /// Fecha a porta (avisa quem assiste) e para a captura.
    fn stop(self) {
        self.server.stop();
        self.handle.stop();
    }
}

/// Dados compartilhados por todas as conexões.
#[derive(Clone)]
struct Shared {
    registry: Registry,
    kicker: Kicker,
    /// Senhas erradas e expulsões por endereço (zera quando outra sala é criada).
    guard: AddressGuard,
    password: Option<Arc<String>>,
    events: EventSender,
    /// Nome de usuário do Host, mostrado na lista de usuários dos Clients.
    host_name: Arc<String>,
    /// Avatar do Host (PNG em base64). None = sem avatar.
    host_avatar: Arc<Mutex<Option<String>>>,
    /// Efeitos sonoros que os Clients tocaram, esperando a interface do Host buscar.
    sfx_inbox: SfxInbox,
    /// Quem está transmitindo na sala e onde assistir.
    streams: StreamDirectory,
    /// A transmissão do Host (None = não está transmitindo).
    host_stream: Arc<Mutex<Option<HostStream>>>,
    /// A câmera do Host (None = desligada).
    host_camera: Arc<Mutex<Option<CameraBroadcast>>>,
    /// A transmissão que o Host está assistindo grande.
    watcher: Watcher,
    /// As câmeras dos Clients nos quadrados do Host (a versão de 720p de todas).
    tiles: TileWatcher,
    /// Quem assume a sala se o Host cair (e os ingressos de volta).
    succession: Succession,
}

impl Shared {
    /// Manda a ordem da sucessão a todos, e ao 1º dela o que ele precisa para recriar a sala.
    /// Chamado a cada entrada e saída (e na troca manual de Host).
    fn publish_succession(&self) {
        let plan = self.succession.plan(&self.registry.list());
        self.registry.broadcast(
            &Message::RoomSuccession {
                order: plan.order,
            },
            None,
        );
        if let Some((first, secrets)) = plan.secrets {
            self.registry.send_to(first, Message::SuccessorSecrets(secrets));
        }
    }

    fn lock_host_stream(&self) -> MutexGuard<'_, Option<HostStream>> {
        self.host_stream.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_host_camera(&self) -> MutexGuard<'_, Option<CameraBroadcast>> {
        self.host_camera.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Alguém começou a transmitir (`kind`): anota no catálogo e avisa a sala
    /// (aparece o ícone de tela ou de câmera).
    fn announce_stream(&self, id: u64, kind: StreamKind, spot: StreamSpot) {
        self.registry.broadcast(&spot.message(id, kind), Some(id));
        self.streams.set(id, kind, spot);
        self.events.emit(HostEvent::UserStreaming { id, kind });

        // A câmera de um Client: o Host também recebe a versão pequena (o quadrado dele)
        if kind == StreamKind::Camera && id != HOST_USER_ID {
            self.tiles.add(id);
        }
    }

    /// O Host quer a versão pequena da câmera de `user_id`: cria o ingresso, avisa quem
    /// transmite e devolve onde conectar (o TileWatcher conecta na hora).
    fn host_tile_ticket(&self, user_id: u64) -> Option<(SocketAddr, String)> {
        let spot = self.streams.get(user_id, StreamKind::Camera)?;
        let ip = spot.ip.as_deref()?.parse::<IpAddr>().ok()?;
        let port = spot.tile_port?;

        let ticket = new_watch_ticket();
        let allowed = Message::ViewerAllowed {
            viewer_id: HOST_USER_ID,
            kind: StreamKind::Camera,
            quality: StreamQuality::Tile,
            ticket: ticket.clone(),
        };
        if !self.registry.send_to(user_id, allowed) {
            return None;
        }
        Some((SocketAddr::new(ip, port), ticket))
    }

    /// Alguém parou de transmitir `kind`: tira do catálogo e avisa a sala.
    fn end_stream(&self, id: u64, kind: StreamKind) {
        // Se o Host assistia essa transmissão (grande ou no quadrado), a conexão fecha já
        self.watcher.stream_ended(id, kind);
        if kind == StreamKind::Camera {
            self.tiles.remove(id);
        }

        if !self.streams.remove(id, kind) {
            return;
        }
        self.registry
            .broadcast(&Message::UserStreamStopped { user_id: id, kind }, None);
        self.events.emit(HostEvent::UserStreamStopped { id, kind });
    }

    /// Alguém saiu da sala: todas as transmissões dele acabam.
    fn end_all_streams(&self, id: u64) {
        for kind in self.streams.kinds_of(id) {
            self.end_stream(id, kind);
        }
    }

    /// `viewer` quer assistir a transmissão `kind` de `target`, na versão `quality`:
    /// emite o ingresso, avisa quem transmite e responde.
    fn watch_request(&self, viewer: u64, target: u64, kind: StreamKind, quality: StreamQuality) {
        let deny = |code: &str| {
            self.registry.send_to(
                viewer,
                Message::WatchDenied {
                    user_id: target,
                    kind,
                    quality,
                    code: code.to_string(),
                },
            );
        };

        if viewer == target {
            return deny(WATCH_SELF);
        }
        // Quem transmite também pode assistir outra pessoa ao mesmo tempo
        let Some(spot) = self.streams.get(target, kind) else {
            return deny(WATCH_NOT_STREAMING);
        };
        let Some(port) = spot.port_for(quality) else {
            return deny(WATCH_NO_TILE);
        };

        let ticket = new_watch_ticket();
        let allowed = if target == HOST_USER_ID {
            match kind {
                // A tela do Host só tem a versão cheia
                StreamKind::Screen => {
                    quality == StreamQuality::Full
                        && self
                            .lock_host_stream()
                            .as_ref()
                            .is_some_and(|stream| stream.server.allow_viewer(viewer, ticket.clone()))
                }
                StreamKind::Camera => self
                    .lock_host_camera()
                    .as_ref()
                    .is_some_and(|camera| camera.allow_viewer(quality, viewer, ticket.clone())),
            }
        } else {
            self.registry.send_to(
                target,
                Message::ViewerAllowed {
                    viewer_id: viewer,
                    kind,
                    quality,
                    ticket: ticket.clone(),
                },
            )
        };
        if !allowed {
            return deny(WATCH_NOT_STREAMING);
        }

        self.registry.send_to(
            viewer,
            Message::WatchGranted {
                user_id: target,
                kind,
                quality,
                ip: spot.ip,
                port,
                ticket,
            },
        );
    }

    /// `viewer` não pode mais assistir ninguém (saiu ou foi expulso).
    fn revoke_viewer_everywhere(&self, viewer: u64) {
        if let Some(stream) = self.lock_host_stream().as_ref() {
            stream.server.revoke_viewer(viewer);
        }
        if let Some(camera) = self.lock_host_camera().as_ref() {
            camera.revoke_viewer(viewer);
        }

        for streamer in self.streams.streamers() {
            if streamer != HOST_USER_ID && streamer != viewer {
                self.registry
                    .send_to(streamer, Message::ViewerRevoked { viewer_id: viewer });
            }
        }
    }
}

/// A sala aberta. Tem o seu próprio runtime do tokio, então pode ser usada de qualquer thread.
pub struct HostEngine {
    runtime: Runtime,
    registry: Registry,
    kicker: Kicker,
    events: EventSender,
    event_rx: Mutex<Receiver<HostEvent>>,
    /// Eventos da transmissão que o Host assiste (JSON, iguais aos do Client).
    viewer_rx: Mutex<Receiver<Value>>,
    shutdown_tx: watch::Sender<bool>,
    shared: Shared,
    /// Miniatura do que o Host está transmitindo (preview do Host).
    preview: PreviewSlot,
    /// Prévia da câmera do Host (o quadrado dele na sala).
    camera_preview: PreviewSlot,
    /// Avatar do Host, enviado a quem entra na sala.
    host_avatar: Arc<Mutex<Option<String>>>,
    /// Efeitos sonoros que os Clients tocaram (a interface busca com take_sfx).
    sfx_inbox: SfxInbox,
    /// Anti-spam dos sons do próprio Host.
    sfx_cooldown: Mutex<SfxCooldown>,
    /// Botão 🔊 do seletor: a transmissão leva som? (vale para a próxima e para a atual)
    stream_audio: AtomicBool,
    /// Por onde sai o som da transmissão que o Host assiste (escolhido nas Configurações).
    audio_output: AudioOutputSetting,
    /// Volume do som da transmissão que o Host assiste.
    audio_volume: AudioVolume,
}

impl HostEngine {
    /// Abre a sala: escuta Clients na rede e responde à descoberta automática.
    /// Falha, por exemplo, se a porta já estiver em uso.
    pub fn start(config: HostConfig) -> io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("lanshare-host")
            .build()?;

        let port = config.port.unwrap_or_else(ports::room_port);
        if !ports::is_valid(port) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "{} ({port})",
                    tr("porta inválida", "invalid port", "puerto no válido")
                ),
            ));
        }
        // As transmissões do Host usam a faixa desta porta (e o IPv6 só na conexão IPv6)
        ports::set_room_port(port);
        ports::set_ipv6(config.ipv6);

        let (listener, legacy_listener) = {
            let _guard = runtime.enter();
            // Só para avisar os Clients antigos; se a porta TCP estiver ocupada, a sala abre igual
            if config.ipv6 {
                let listener = Listener::bind_dual_stack(port)?;
                let legacy = lanshare_net::transport::bind_tcp_dual_stack(port)
                    .and_then(TcpListener::from_std);
                (listener, legacy)
            } else {
                let any_v4: SocketAddr = (std::net::Ipv4Addr::UNSPECIFIED, port).into();
                let listener = Listener::bind(any_v4)?;
                let legacy = std::net::TcpListener::bind(any_v4)
                    .and_then(|l| l.set_nonblocking(true).map(|_| l))
                    .and_then(TcpListener::from_std);
                (listener, legacy)
            }
        };
        let address = match listener.local_addr() {
            Ok(local) if local.is_ipv6() => format!("[::]:{port} (IPv4 + IPv6)"),
            _ => format!("0.0.0.0:{port}"),
        };

        let (event_tx, event_rx) = std_mpsc::channel();
        let events = EventSender::new(event_tx);

        let (viewer_tx, viewer_rx) = std_mpsc::channel::<Value>();
        let audio_output = AudioOutputSetting::default();
        let audio_volume = AudioVolume::default();
        let watcher = Watcher::new(
            runtime.handle().clone(),
            viewer_tx,
            audio_output.clone(),
            audio_volume.clone(),
        );

        let password = config
            .password
            .filter(|typed| !typed.trim().is_empty())
            .map(Arc::new);
        let succession = Succession::new(RoomSecrets {
            room_name: config.room_name.clone(),
            password: password.as_deref().cloned(),
            max_clients: config.max_clients,
            port,
            ipv6: config.ipv6,
            resume_tokens: config.resume_tokens,
        });
        let registry = Registry::new(config.max_clients);
        let kicker = Kicker::new();
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let host_avatar: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let sfx_inbox = SfxInbox::default();

        let shared = Shared {
            registry: registry.clone(),
            kicker: kicker.clone(),
            guard: AddressGuard::default(),
            password: password.clone(),
            events: events.clone(),
            host_name: Arc::new(host_display_name()),
            host_avatar: host_avatar.clone(),
            sfx_inbox: sfx_inbox.clone(),
            streams: StreamDirectory::default(),
            host_stream: Arc::new(Mutex::new(None)),
            host_camera: Arc::new(Mutex::new(None)),
            watcher,
            tiles: TileWatcher::new(runtime.handle().clone()),
            succession,
        };

        // Os ingressos das câmeras (720p) o próprio Host cria
        let tile_shared = shared.clone();
        shared
            .tiles
            .set_requester(Arc::new(move |user_id| tile_shared.host_tile_ticket(user_id)));

        events.emit(HostEvent::Started {
            address,
            has_password: password.is_some(),
            max_clients: config.max_clients,
            local_addresses: local_addresses(&events),
            port,
            ipv6: config.ipv6,
            // Só na conexão IPv6 (via LAN, a sala nem escuta em IPv6)
            public_ipv6: config
                .ipv6
                .then(crate::ipv6::public_ipv6)
                .flatten()
                .map(|ip| SocketAddr::new(IpAddr::V6(ip), port).to_string()),
        });

        // Responde aos Clients que procuram salas na rede (UDP)
        runtime.spawn(discovery::run_responder(
            registry.clone(),
            events.clone(),
            RoomSettings {
                name: room_name(config.room_name),
                has_password: password.is_some(),
                max_clients: config.max_clients,
                port,
            },
        ));

        // Avisa a sala se a transmissão do Host cair sozinha (por exemplo, por erro de captura)
        runtime.spawn(watch_stream(shared.clone(), shutdown_rx.clone()));

        // Clients de versões antigas (TCP): só recebem a recusa por versão
        match legacy_listener {
            Ok(legacy) => {
                runtime.spawn(legacy_loop(legacy, shutdown_rx.clone()));
            }
            Err(erro) => events.warn(format!(
                "Nao foi possivel abrir a porta TCP para avisar Clients antigos: {erro}"
            )),
        }

        // Aceita os Clients que chegarem
        runtime.spawn(accept_loop(listener, shutdown_rx, shared.clone()));

        Ok(Self {
            runtime,
            registry,
            kicker,
            events,
            event_rx: Mutex::new(event_rx),
            viewer_rx: Mutex::new(viewer_rx),
            shutdown_tx,
            shared,
            preview: PreviewSlot::default(),
            camera_preview: PreviewSlot::default(),
            host_avatar,
            sfx_inbox,
            sfx_cooldown: Mutex::new(SfxCooldown::default()),
            stream_audio: AtomicBool::new(true),
            audio_output,
            audio_volume,
        })
    }

    /// Próximo evento da sala ou da transmissão do Host (None = não há nenhum no momento).
    pub fn try_next_event(&self) -> Option<HostEvent> {
        self.event_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .try_recv()
            .ok()
    }

    /// Próximo evento da transmissão que o Host assiste (watch_started, video_stats...).
    pub fn try_next_viewer_event(&self) -> Option<Value> {
        self.viewer_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .try_recv()
            .ok()
    }

    /// Quem está conectado agora, ordenado por ID.
    pub fn users(&self) -> Vec<UserEntry> {
        self.registry
            .list()
            .into_iter()
            .map(|c| UserEntry {
                id: c.id,
                name: c.name,
                addr: c.addr.to_string(),
                connected_secs: c.connected_at.elapsed().as_secs(),
            })
            .collect()
    }

    /// Define (ou apaga, com None) o avatar do Host e avisa todos os Clients.
    pub fn set_avatar(&self, png_base64: Option<String>) -> Result<(), String> {
        if png_base64.as_ref().is_some_and(|a| a.len() > MAX_AVATAR_LEN) {
            return Err(tr(
                "O avatar é grande demais para enviar.",
                "The avatar is too large to send.",
                "El avatar es demasiado grande para enviar.",
            )
            .to_string());
        }

        *self.host_avatar.lock().unwrap_or_else(|e| e.into_inner()) = png_base64.clone();

        let notice = Message::UserAvatar {
            id: HOST_USER_ID,
            png_base64: png_base64.unwrap_or_default(),
        };
        self.registry.broadcast(&notice, None);
        Ok(())
    }

    /// Toca um efeito sonoro do Host para todos os Clients (a interface já tocou ele aqui).
    /// `packets`: o som já comprimido com `sfx::encode` (comprima antes, fora de qualquer lock).
    /// Erro = o som anterior do Host ainda está tocando (anti-spam: um som por vez).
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
            user_id: HOST_USER_ID,
            name: sfx::clean_name(name),
            packets: Arc::new(packets),
        };
        self.registry.broadcast(&Message::Sfx(frame), None);
        Ok(())
    }

    /// Busca (e descomprime) um efeito sonoro avisado no evento "sfx_played".
    /// None = já foi buscado, foi descartado ou veio inválido.
    pub fn take_sfx(&self, sfx_id: u64) -> Option<Vec<f32>> {
        self.sfx_inbox.take(sfx_id)
    }

    /// Passa a sala para `id`: ele abre uma sala nova igual a esta e todos vão para lá
    /// (sem digitar a senha de novo). Devolve onde fica a sala nova e o ingresso do Host,
    /// para a interface reconectar como usuário comum depois de fechar esta sala com `stop`.
    pub fn transfer_host(&self, id: u64) -> Result<(String, String), String> {
        if !self.registry.list().iter().any(|c| c.id == id) {
            return Err(format!(
                "{} #{id}.",
                tr(
                    "Não existe usuário com o id",
                    "There is no user with id",
                    "No existe ningún usuario con el id"
                )
            ));
        }

        // Ele vai para a frente da sucessão e recebe como recriar a sala; depois todos sabem
        // da troca. Tudo pela mesma conexão de cada um, então chega nesta ordem
        self.shared.succession.prefer(id);
        let plan = self.shared.succession.plan(&self.registry.list());
        let address = plan
            .order
            .iter()
            .find(|s| s.user_id == id)
            .map(|s| s.address.clone())
            .ok_or_else(|| tr("Usuário não encontrado.", "User not found.", "Usuario no encontrado.").to_string())?;
        self.shared.publish_succession();
        self.registry
            .broadcast(&Message::HostHandoff { user_id: id }, None);

        Ok((address, self.shared.succession.host_token()))
    }

    /// Remove um Client: avisa ele, avisa os outros e encerra a conexão dele.
    /// Devolve o nome de quem foi removido, ou o motivo de não ter dado certo.
    pub fn kick(&self, id: u64) -> Result<String, String> {
        let Some(target) = self.registry.list().into_iter().find(|c| c.id == id) else {
            return Err(format!(
                "{} #{id}.",
                tr(
                    "Não existe usuário com o id",
                    "There is no user with id",
                    "No existe ningún usuario con el id"
                )
            ));
        };

        // O Kicker usa tokio::spawn, que precisa estar dentro do runtime
        let _guard = self.runtime.enter();
        if !self.kicker.kick(id, "Voce foi removido pelo Host") {
            return Err(format!(
                "{} (#{id}) {}",
                target.name,
                tr("já está saindo.", "is already leaving.", "ya está saliendo.")
            ));
        }

        // A terceira expulsão do mesmo endereço bloqueia ele nesta sala
        if self.shared.guard.kicked(target.addr.ip()) {
            self.events.info(format!(
                "{} ({}) {}",
                target.name,
                target.addr.ip(),
                tr(
                    "foi expulso 3 vezes e não pode mais entrar nesta sala.",
                    "was kicked 3 times and can no longer join this room.",
                    "fue expulsado 3 veces y ya no puede entrar en esta sala."
                )
            ));
        }

        // Avisa todos os outros (o expulso já recebeu o aviso dele)
        let notice = Message::UserKicked {
            user: UserInfo {
                id,
                name: target.name.clone(),
            },
        };
        self.registry.broadcast(&notice, Some(id));

        Ok(target.name)
    }

    // ───────────────────────────── Assistir ─────────────────────────────

    /// Assiste a transmissão da tela de um Client (versão cheia). Ver `watch_kind`.
    pub fn watch(&self, user_id: u64) -> Result<(), String> {
        self.watch_kind(user_id, StreamKind::Screen)
    }

    /// Assiste a transmissão `kind` de um Client, na versão cheia: o próprio Host cria o
    /// ingresso, avisa quem transmite e conecta direto. O andamento chega por
    /// `try_next_viewer_event`.
    pub fn watch_kind(&self, user_id: u64, kind: StreamKind) -> Result<(), String> {
        if user_id == HOST_USER_ID {
            return Err(tr(
                "Você não pode assistir a própria transmissão.",
                "You can't watch your own stream.",
                "No puedes ver tu propia transmisión.",
            )
            .to_string());
        }
        let not_streaming = || {
            tr(
                "Essa pessoa não está transmitindo.",
                "This person isn't streaming.",
                "Esta persona no está transmitiendo.",
            )
            .to_string()
        };

        let spot = self.shared.streams.get(user_id, kind).ok_or_else(not_streaming)?;
        let ip = spot
            .ip
            .as_deref()
            .and_then(|text| text.parse::<IpAddr>().ok())
            .ok_or_else(not_streaming)?;

        let ticket = new_watch_ticket();
        let allowed = Message::ViewerAllowed {
            viewer_id: HOST_USER_ID,
            kind,
            quality: StreamQuality::Full,
            ticket: ticket.clone(),
        };
        if !self.registry.send_to(user_id, allowed) {
            return Err(not_streaming());
        }

        self.shared
            .watcher
            .watch_now(user_id, kind, SocketAddr::new(ip, spot.port), ticket);
        Ok(())
    }

    /// Para de assistir.
    pub fn stop_watching(&self) {
        self.shared.watcher.stop();
    }

    /// Quem o Host está assistindo (None = ninguém).
    pub fn watching(&self) -> Option<u64> {
        self.shared.watcher.watching()
    }

    /// Copia a imagem mais recente da transmissão assistida (BGRA) para `out`,
    /// só se for NOVA desde a última leitura. Devolve (largura, altura).
    pub fn frame_into(&self, out: &mut [u8]) -> Option<(u32, u32)> {
        self.shared.watcher.frame_into(out)
    }

    /// Escolhe a saída do som da transmissão assistida (None = padrão do Windows).
    pub fn set_audio_output(&self, device_id: Option<String>) {
        self.audio_output.set(device_id);
    }

    /// Volume do som da transmissão assistida (0 a 100) e mudo. Muda na hora.
    pub fn set_volume(&self, percent: u32, muted: bool) {
        self.audio_volume.set(percent, muted);
    }

    // ───────────────────────────── Transmitir ─────────────────────────────

    /// Começa a transmitir o monitor principal.
    pub fn start_stream(&self, settings: StreamSettings) -> Result<(), String> {
        self.start_stream_on(settings, CaptureTarget::PrimaryMonitor)
    }

    /// Começa a transmitir um monitor ou uma janela (com ou sem som, conforme o último
    /// `set_stream_audio`) e avisa a sala. Só quem pedir ingresso recebe a imagem.
    /// Quem o Host estiver assistindo continua na tela (dá para transmitir e assistir ao mesmo tempo).
    pub fn start_stream_on(
        &self,
        settings: StreamSettings,
        target: CaptureTarget,
    ) -> Result<(), String> {
        if !matches!(settings.height, 720 | 1080) || !matches!(settings.fps, 15 | 30) {
            return Err(tr(
                "Resolução ou FPS inválidos (use 720 ou 1080, e 15 ou 30).",
                "Invalid resolution or FPS (use 720 or 1080, and 15 or 30).",
                "Resolución o FPS no válidos (usa 720 o 1080, y 15 o 30).",
            )
            .to_string());
        }

        let mut slot = self.shared.lock_host_stream();
        if slot.as_ref().is_some_and(|s| s.handle.is_running()) {
            return Err(tr(
                "A tela já está sendo compartilhada.",
                "The screen is already being shared.",
                "La pantalla ya se está compartiendo.",
            )
            .to_string());
        }

        // Uma transmissão anterior que caiu sozinha (o vigia ainda não limpou): fecha a porta dela
        if let Some(old) = slot.take() {
            old.stop();
        }

        let server = StreamServer::start(self.runtime.handle(), self.events.clone().into())
            .map_err(|erro| {
                format!(
                    "{}: {erro}",
                    tr(
                        "Não foi possível abrir a porta da transmissão",
                        "Could not open the stream port",
                        "No se pudo abrir el puerto de la transmisión"
                    )
                )
            })?;
        let port = server.port();

        let handle = StreamHandle::start_on(
            server.clone(),
            settings,
            self.events.clone(),
            self.preview.clone(),
            target,
            self.stream_audio.load(Ordering::Relaxed),
        );
        *slot = Some(HostStream { handle, server });
        drop(slot);

        self.shared
            .announce_stream(
                HOST_USER_ID,
                StreamKind::Screen,
                StreamSpot {
                    ip: None,
                    port,
                    tile_port: None,
                },
            );
        Ok(())
    }

    /// Liga ou desliga o som da transmissão (botão 🔊 do seletor).
    /// Vale para a próxima transmissão e, se já estiver transmitindo, muda na hora.
    pub fn set_stream_audio(&self, enabled: bool) {
        self.stream_audio.store(enabled, Ordering::Relaxed);

        let slot = self.shared.lock_host_stream();
        if let Some(stream) = slot.as_ref().filter(|s| s.handle.is_running()) {
            stream.handle.set_audio_enabled(enabled);
        }
    }

    /// A transmissão leva som?
    pub fn stream_audio(&self) -> bool {
        self.stream_audio.load(Ordering::Relaxed)
    }

    /// Troca o monitor ou a janela transmitida sem parar a transmissão.
    pub fn switch_source(&self, target: CaptureTarget) -> Result<(), String> {
        let slot = self.shared.lock_host_stream();
        match slot.as_ref() {
            Some(stream) if stream.handle.is_running() => stream.handle.switch_source(target),
            _ => Err(tr(
                "Não há transmissão em andamento.",
                "There is no stream in progress.",
                "No hay ninguna transmisión en curso.",
            )
            .to_string()),
        }
    }

    /// Para a transmissão do Host e avisa a sala. Devolve false se não havia transmissão.
    pub fn stop_stream(&self) -> bool {
        // Tira da caixa antes de esperar a thread terminar (para não segurar o lock)
        let stream = self.shared.lock_host_stream().take();

        match stream {
            Some(running) => {
                running.stop();
                self.shared.end_stream(HOST_USER_ID, StreamKind::Screen);
                true
            }
            None => false,
        }
    }

    /// Copia a miniatura da transmissão (BGRA, 4 bytes por pixel) para `out`.
    /// Devolve (largura, altura), ou None se não há miniatura ou `out` é pequeno.
    pub fn preview_into(&self, out: &mut [u8]) -> Option<(u32, u32)> {
        self.preview.read_into(out)
    }

    /// O Host está transmitindo? (false também se a transmissão caiu por erro)
    pub fn is_streaming(&self) -> bool {
        self.shared
            .lock_host_stream()
            .as_ref()
            .is_some_and(|s| s.handle.is_running())
    }

    // ───────────────────────────── Câmera ─────────────────────────────

    /// Liga a câmera do Host e avisa a sala: todos recebem a versão pequena (720p) e quem abrir
    /// grande recebe a cheia. Volta depois de a câmera abrir (ou com o erro).
    pub fn start_camera(&self, settings: CameraSettings) -> Result<(), String> {
        let mut slot = self.shared.lock_host_camera();
        if slot.as_ref().is_some_and(|c| c.is_running()) {
            return Err(tr(
                "A câmera já está ligada.",
                "The camera is already on.",
                "La cámara ya está encendida.",
            )
            .to_string());
        }
        // Uma câmera anterior que caiu sozinha (o vigia ainda não limpou)
        if let Some(old) = slot.take() {
            old.stop();
        }

        let camera = CameraBroadcast::start(
            self.runtime.handle(),
            crate::stream_bridge::camera_events(self.events.clone()),
            self.camera_preview.clone(),
            settings,
        )?;
        let spot = StreamSpot {
            ip: None,
            port: camera.full_port(),
            tile_port: Some(camera.tile_port()),
        };
        *slot = Some(camera);
        drop(slot);

        self.shared
            .announce_stream(HOST_USER_ID, StreamKind::Camera, spot);
        Ok(())
    }

    /// Desliga a câmera do Host e avisa a sala. false = já estava desligada.
    pub fn stop_camera(&self) -> bool {
        let camera = self.shared.lock_host_camera().take();
        match camera {
            Some(camera) => {
                camera.stop();
                self.shared.end_stream(HOST_USER_ID, StreamKind::Camera);
                true
            }
            None => false,
        }
    }

    /// A câmera do Host está ligada? (false também se ela caiu sozinha)
    pub fn is_camera_on(&self) -> bool {
        self.shared
            .lock_host_camera()
            .as_ref()
            .is_some_and(|c| c.is_running())
    }

    /// Copia a prévia da câmera do Host (BGRA) para `out`, só se for nova. Devolve (largura, altura).
    pub fn camera_preview_into(&self, out: &mut [u8]) -> Option<(u32, u32)> {
        self.camera_preview.read_into(out)
    }

    /// Copia a imagem mais recente (720p) da câmera de um Client para `out`, só se for nova.
    pub fn camera_frame_into(&self, user_id: u64, out: &mut [u8]) -> Option<(u32, u32)> {
        self.shared.tiles.frame_into(user_id, out)
    }

    /// Acesso ao runtime do tokio da sala (por exemplo, para o terminal ouvir o Ctrl+C).
    pub fn runtime_handle(&self) -> Handle {
        self.runtime.handle().clone()
    }

    /// Fecha a sala: para de assistir, para a transmissão, avisa os Clients e encerra tudo.
    /// Devolve os eventos que ainda não tinham sido lidos (inclui o `Stopped`).
    pub fn stop(self) -> Vec<HostEvent> {
        self.shared.watcher.stop();
        self.shared.tiles.clear(); // também desfaz o laço tiles -> requester -> Shared
        self.stop_stream();
        self.stop_camera();
        let _ = self.shutdown_tx.send(true);

        // Dá tempo para o aviso de saída chegar aos Clients
        std::thread::sleep(SHUTDOWN_GRACE);

        self.events.emit(HostEvent::Stopped);

        let mut remaining = Vec::new();
        while let Some(event) = self.try_next_event() {
            remaining.push(event);
        }

        self.runtime.shutdown_timeout(Duration::from_secs(2));
        // As próximas transmissões deste PC (como Client) voltam a aceitar IPv6
        lanshare_core::ports::set_ipv6(true);
        remaining
    }
}

/// Se a transmissão (ou a câmera) do Host cair sozinha (por exemplo, erro de captura),
/// fecha a porta dela e avisa a sala, do mesmo jeito que numa parada normal.
async fn watch_stream(shared: Shared, mut shutdown: watch::Receiver<bool>) {
    let mut ticker = tokio::time::interval(STREAM_WATCH_INTERVAL);
    let mut dead_polls = 0u32;
    let mut camera_dead_polls = 0u32;

    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            _ = shutdown.changed() => break,
        }

        let ended = {
            let mut slot = shared.lock_host_stream();
            let dead = slot.as_ref().is_some_and(|s| !s.handle.is_running());
            dead_polls = if dead { dead_polls + 1 } else { 0 };

            // Duas checagens seguidas, para não confundir o início da transmissão com uma queda
            if dead_polls >= 2 {
                slot.take()
            } else {
                None
            }
        };

        if let Some(stream) = ended {
            dead_polls = 0;
            stream.stop();
            shared.end_stream(HOST_USER_ID, StreamKind::Screen);
        }

        // A câmera do Host caiu sozinha (desconectada, erro do encoder...)
        let camera_ended = {
            let mut slot = shared.lock_host_camera();
            let dead = slot.as_ref().is_some_and(|c| !c.is_running());
            camera_dead_polls = if dead { camera_dead_polls + 1 } else { 0 };
            if camera_dead_polls >= 2 {
                slot.take()
            } else {
                None
            }
        };

        if let Some(camera) = camera_ended {
            camera_dead_polls = 0;
            camera.stop();
            shared.end_stream(HOST_USER_ID, StreamKind::Camera);
        }
    }
}

/// Aceita Clients até a sala ser fechada.
async fn accept_loop(listener: Listener, shutdown: watch::Receiver<bool>, shared: Shared) {
    let mut stop = shutdown.clone();

    loop {
        tokio::select! {
            incoming = listener.accept() => match incoming {
                Some(incoming) => {
                    let shutdown = shutdown.clone();
                    let shared = shared.clone();
                    // O handshake do QUIC roda separado: um Client lento não segura os outros
                    tokio::spawn(async move {
                        let client_addr = incoming.remote_address();
                        match incoming.establish().await {
                            Ok(link) => handle_client(link, client_addr, shutdown, shared).await,
                            Err(erro) => shared.events.warn(format!(
                                "Falha ao aceitar uma conexao de {client_addr}: {erro}"
                            )),
                        }
                    });
                }
                None => break,
            },

            _ = stop.changed() => break,
        }
    }

    listener.stop_accepting();
}

/// Clients antigos (TCP, protocolo anterior ao v14): lê o Hello e responde que a versão é
/// incompatível. Eles mostram o aviso no idioma deles; quem tem atualização automática é avisado.
/// Um Client novo só chega aqui para conferir por que o QUIC falhou: recebe REJECT_USE_QUIC.
async fn legacy_loop(listener: TcpListener, mut shutdown: watch::Receiver<bool>) {
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    tokio::spawn(refuse_legacy(stream));
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            },
            _ = shutdown.changed() => break,
        }
    }
}

async fn refuse_legacy(mut stream: TcpStream) {
    let Ok(Ok(Message::Hello {
        protocol_version, ..
    })) = timeout(LEGACY_HELLO_TIMEOUT, read_message(&mut stream)).await
    else {
        return;
    };

    let rejected = if protocol_version >= PROTOCOL_VERSION {
        Message::Rejected {
            reason: "conecte pelo QUIC (UDP)".to_string(),
            code: REJECT_USE_QUIC.to_string(),
        }
    } else {
        Message::Rejected {
            reason: format!(
                "versao do protocolo incompativel (host usa v{PROTOCOL_VERSION}): atualize o LANShare"
            ),
            code: REJECT_PROTOCOL_MISMATCH.to_string(),
        }
    };
    let _ = write_message(&mut stream, &rejected).await;
}

/// Cuida de UM Client do começo ao fim.
async fn handle_client(
    mut stream: Link,
    addr: SocketAddr,
    shutdown: watch::Receiver<bool>,
    shared: Shared,
) {
    // Caixa de saída desta conexão: quem quiser falar com este Client põe aqui
    let (out_tx, out_rx) = mpsc::unbounded_channel::<Message>();
    let kick_out_tx = out_tx.clone();
    let intro_tx = out_tx.clone();

    let client = match handshake(&mut stream, addr, &shared, out_tx).await {
        Ok(Some(client)) => client,
        Ok(None) => return, // recusado; o motivo já foi avisado por evento
        Err(erro) => {
            shared
                .events
                .warn(format!("Falha no handshake com {addr}: {erro}"));
            return;
        }
    };
    let (id, name) = (client.id, client.name);

    shared.events.emit(HostEvent::UserJoined {
        id,
        name: name.clone(),
        addr: addr.to_string(),
    });

    // Permite ao Host expulsar este Client (comando kick)
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    shared.kicker.register(id, kick_out_tx, stop_tx);

    // Sinal de encerramento SÓ desta conexão: dispara no kick ou no encerramento do Host
    let (conn_shutdown_tx, conn_shutdown_rx) = watch::channel(false);
    let mut global_shutdown = shutdown.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = global_shutdown.changed() => {},
            _ = stop_rx => {},
            _ = conn_shutdown_tx.closed() => return, // a conexão já acabou sozinha
        }
        let _ = conn_shutdown_tx.send(true);
    });

    // Avisa os outros Clients que alguém entrou
    let joined = Message::UserJoined {
        user: UserInfo {
            id,
            name: name.clone(),
        },
    };
    shared.registry.broadcast(&joined, Some(id));

    // Quem entra recebe os avatares de quem já está na sala (o Host e os outros Clients)...
    let host_avatar = shared
        .host_avatar
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(avatar) = host_avatar {
        let _ = intro_tx.send(Message::UserAvatar {
            id: HOST_USER_ID,
            png_base64: avatar,
        });
    }
    for (other, avatar) in shared.registry.avatars(Some(id)) {
        let _ = intro_tx.send(Message::UserAvatar {
            id: other,
            png_base64: avatar,
        });
    }

    // ...e quem está transmitindo agora (aparece o ícone de tela/câmera ao lado do nome)
    for (streamer, kind, spot) in shared.streams.all() {
        let _ = intro_tx.send(spot.message(streamer, kind));
    }
    // ...e o ingresso de volta dele (se cair, ou se o Host mudar, ele volta sem senha)
    let _ = intro_tx.send(Message::ResumeToken {
        token: shared.succession.issue(id),
    });
    drop(intro_tx);

    // A sucessão mudou: quem entrou já aparece nela
    shared.publish_succession();

    // Guardamos uma cópia para saber, no fim, se o Host inteiro está encerrando
    let shutdown_check = shutdown.clone();

    // O ping de cada Client vira um evento; o avatar dele é guardado e repassado aos outros;
    // o efeito sonoro dele é repassado aos outros e guardado para a interface do Host tocar;
    // as mensagens de transmissão passam pela coordenação (Shared)
    let conn_events = shared.events.clone();
    let conn_registry = shared.registry.clone();
    let conn_inbox = shared.sfx_inbox.clone();
    let conn_shared = shared.clone();
    // Anti-spam deste Client: quem garante é o Host (um Client modificado não consegue burlar)
    let mut sfx_cooldown = SfxCooldown::default();
    let reason = run_connection(stream, conn_shutdown_rx, out_rx, move |event| match event {
        ConnectionEvent::Rtt(rtt) => conn_events.emit(HostEvent::Ping {
            id,
            rtt_ms: rtt.as_millis() as u64,
        }),
        ConnectionEvent::Message(Message::Avatar { png_base64 }) => {
            if png_base64.len() > MAX_AVATAR_LEN {
                conn_events.warn(format!("Avatar do client #{id} ignorado (grande demais)."));
                return;
            }
            let avatar = (!png_base64.is_empty()).then(|| png_base64.clone());
            conn_registry.set_avatar(id, avatar);
            conn_registry.broadcast(
                &Message::UserAvatar {
                    id,
                    png_base64: png_base64.clone(),
                },
                Some(id),
            );
            conn_events.emit(HostEvent::UserAvatar { id, png_base64 });
        }
        ConnectionEvent::Message(Message::Sfx(frame)) => {
            // O som anterior dele ainda está tocando: descarta (ninguém ouve)
            if !sfx_cooldown.try_start(sfx::play_time(frame.packets.len()), sfx::COOLDOWN_SLACK) {
                return;
            }

            // Quem tocou é sempre quem mandou (o id que veio do Client é ignorado)
            let name = sfx::clean_name(&frame.name);
            let relay = SfxFrame {
                user_id: id,
                name: name.clone(),
                packets: frame.packets,
            };
            let sfx_id = conn_inbox.put(relay.packets.clone());
            conn_registry.broadcast(&Message::Sfx(relay), Some(id));
            conn_events.emit(HostEvent::SfxPlayed {
                user_id: id,
                name,
                sfx_id,
            });
        }
        ConnectionEvent::Message(Message::StreamAnnounce {
            kind,
            port,
            tile_port,
        }) => {
            if port == 0 {
                return;
            }
            // Quem começa a transmitir continua assistindo o que estava vendo
            conn_shared.announce_stream(
                id,
                kind,
                StreamSpot {
                    ip: Some(addr.ip().to_string()),
                    port,
                    tile_port: tile_port.filter(|&p| p != 0),
                },
            );
        }
        ConnectionEvent::Message(Message::StreamEnded { kind }) => conn_shared.end_stream(id, kind),
        ConnectionEvent::Message(Message::WatchRequest {
            user_id,
            kind,
            quality,
        }) => conn_shared.watch_request(id, user_id, kind, quality),
        ConnectionEvent::Message(_) => {}
    })
    .await;

    shared.registry.remove(id);
    shared.succession.forget(id);
    if !*shutdown.borrow() {
        shared.publish_succession();
    }

    // Se ele transmitia (tela e/ou câmera), acaba; se assistia alguém, perde o acesso
    shared.end_all_streams(id);
    shared.revoke_viewer_everywhere(id);

    let was_kicked = shared.kicker.finish(id);

    // No encerramento do Host todo mundo sai junto; e quem foi expulso já foi anunciado
    if !*shutdown_check.borrow() && !was_kicked {
        let left = Message::UserLeft {
            user: UserInfo {
                id,
                name: name.clone(),
            },
        };
        shared.registry.broadcast(&left, None);
    }

    if was_kicked {
        shared.events.emit(HostEvent::UserKicked {
            id,
            name,
            addr: addr.to_string(),
        });
    } else {
        shared.events.emit(HostEvent::UserLeft {
            id,
            name,
            addr: addr.to_string(),
            reason: reason.to_string(),
        });
    }
}

/// Espera o Hello, confere a senha (se houver), registra o Client
/// e responde com Welcome ou Rejected.
async fn handshake(
    stream: &mut Link,
    addr: SocketAddr,
    shared: &Shared,
    out_tx: UnboundedSender<Message>,
) -> io::Result<Option<ClientInfo>> {
    match read_message(stream).await? {
        Message::Hello {
            protocol_version,
            device_name,
            resume_token,
        } => {
            if protocol_version != PROTOCOL_VERSION {
                let motivo =
                    format!("versao do protocolo incompativel (host usa v{PROTOCOL_VERSION})");
                return refuse(
                    stream,
                    addr,
                    shared,
                    &device_name,
                    motivo,
                    REJECT_PROTOCOL_MISMATCH,
                )
                .await;
            }

            // Expulso 3 vezes: não entra mais nesta sala (nem com outro final de IPv6)
            if shared.guard.is_banned(addr.ip()) {
                return refuse(
                    stream,
                    addr,
                    shared,
                    &device_name,
                    "voce foi expulso desta sala vezes demais".to_string(),
                    REJECT_BANNED,
                )
                .await;
            }

            // Quem já estava na sala (ou na anterior, antes de o Host mudar) volta sem senha
            let resuming = resume_token
                .as_deref()
                .is_some_and(|token| shared.succession.accepts(token));

            // Senha primeiro: quem não passa nunca chega a ser registrado
            if !resuming && !check_password(stream, addr, shared, &device_name).await? {
                return Ok(None);
            }

            // Tenta registrar; None = sala cheia
            let Some(client) = shared.registry.try_add(&device_name, addr, out_tx) else {
                return refuse(
                    stream,
                    addr,
                    shared,
                    &device_name,
                    "sala cheia".to_string(),
                    REJECT_ROOM_FULL,
                )
                .await;
            };

            // O nome final pode ser diferente do pedido (limpeza ou repetido)
            if client.name != device_name {
                shared.events.info(format!(
                    "Nome '{device_name}' ajustado para '{}'",
                    client.name
                ));
            }

            let resposta = Message::Welcome {
                client_id: client.id,
                display_name: client.name.clone(),
                users: shared.registry.users(),
                host_name: shared.host_name.as_str().to_string(),
            };
            // Se não deu para responder, desfaz o registro
            if let Err(erro) = write_message(stream, &resposta).await {
                shared.registry.remove(client.id);
                return Err(erro);
            }

            Ok(Some(client))
        }

        outra => {
            shared
                .events
                .warn(format!("Mensagem inesperada no inicio: {outra:?}"));
            Ok(None)
        }
    }
}

/// Se a sala tem senha, pede ao Client. As tentativas (MAX_PASSWORD_ATTEMPTS) são por endereço
/// e valem para a sala inteira: reconectar não dá tentativas novas. Esgotou = só numa sala nova.
/// Devolve true se pode entrar; false se foi recusado (a recusa já foi enviada).
async fn check_password(
    stream: &mut Link,
    addr: SocketAddr,
    shared: &Shared,
    name: &str,
) -> io::Result<bool> {
    let Some(expected) = &shared.password else {
        return Ok(true); // sala sem senha
    };
    let ip = addr.ip();

    loop {
        let attempts_left = shared.guard.password_attempts_left(ip);
        if attempts_left == 0 {
            refuse(
                stream,
                addr,
                shared,
                name,
                "tentativas de senha esgotadas nesta sala".to_string(),
                REJECT_PASSWORD_LOCKED,
            )
            .await?;
            return Ok(false);
        }

        write_message(
            stream,
            &Message::PasswordRequired {
                attempts_left: Some(attempts_left),
            },
        )
        .await?;

        let reply = match tokio::time::timeout(PASSWORD_TIMEOUT, read_message(stream)).await {
            Ok(reply) => reply?,
            Err(_) => {
                refuse(
                    stream,
                    addr,
                    shared,
                    name,
                    "tempo esgotado esperando a senha".to_string(),
                    REJECT_PASSWORD_TIMEOUT,
                )
                .await?;
                return Ok(false);
            }
        };

        match reply {
            Message::Password { password } if password == **expected => return Ok(true),

            Message::Password { .. } => {
                let left = shared.guard.wrong_password(ip);
                shared.events.emit(HostEvent::PasswordFailed {
                    name: name.to_string(),
                    addr: addr.to_string(),
                    attempt: MAX_PASSWORD_ATTEMPTS - left,
                    max_attempts: MAX_PASSWORD_ATTEMPTS,
                });
                tokio::time::sleep(WRONG_PASSWORD_DELAY).await;

                // A última tentativa errou: sem mais chances nesta sala
                if left == 0 {
                    refuse(
                        stream,
                        addr,
                        shared,
                        name,
                        "senha incorreta (tentativas esgotadas nesta sala)".to_string(),
                        REJECT_PASSWORD_LOCKED,
                    )
                    .await?;
                    return Ok(false);
                }
            }

            outra => {
                shared
                    .events
                    .warn(format!("Mensagem inesperada ao pedir a senha: {outra:?}"));
                return Ok(false);
            }
        }
    }
}

/// Responde "recusado" ao Client e avisa por evento.
/// `reason` vai em português (Clients antigos mostram ele); `code` deixa o Client traduzir.
async fn refuse(
    stream: &mut Link,
    addr: SocketAddr,
    shared: &Shared,
    name: &str,
    reason: String,
    code: &str,
) -> io::Result<Option<ClientInfo>> {
    shared.events.emit(HostEvent::UserRejected {
        name: name.to_string(),
        addr: addr.to_string(),
        reason: reason.clone(),
    });
    write_message(
        stream,
        &Message::Rejected {
            reason,
            code: code.to_string(),
        },
    )
    .await?;
    Ok(None)
}

/// Nome do Host na lista de usuários: o nome de usuário salvo ou, sem ele, o nome do computador.
fn host_display_name() -> String {
    settings::load()
        .map(|s| s.username)
        .unwrap_or_else(|| std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Host".to_string()))
}

/// Nome da sala: o pedido (limpo) ou, se vier vazio, o nome do computador.
fn room_name(requested: Option<String>) -> String {
    let cleaned: String = requested
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_ROOM_NAME_LEN)
        .collect();

    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Host".to_string())
    } else {
        cleaned.to_string()
    }
}

/// Os IPs deste computador, para você saber o que digitar no Client.
fn local_addresses(events: &EventSender) -> Vec<LocalAddress> {
    match if_addrs::get_if_addrs() {
        Ok(interfaces) => interfaces
            .into_iter()
            .filter_map(|interface| match interface.ip() {
                IpAddr::V4(ip) if !interface.is_loopback() && !ip.is_link_local() => {
                    Some(LocalAddress {
                        ip: ip.to_string(),
                        interface: interface.name.clone(),
                    })
                }
                _ => None,
            })
            .collect(),
        Err(erro) => {
            events.warn(format!("Nao foi possivel listar os enderecos: {erro}"));
            Vec::new()
        }
    }
}
