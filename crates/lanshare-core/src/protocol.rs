//! Protocolo do LANShare. Formato na rede: [4 bytes: tamanho N][1 byte: tipo][N-1 bytes: conteúdo]
//!   tipo 0 = mensagem em JSON
//!   tipo 1 = pacote de vídeo, em binário: [1 byte: keyframe][8 bytes: timestamp em µs][bytes H.264]
//!   tipo 2 = pacote de áudio, em binário: [8 bytes: timestamp em µs][bytes Opus]
//!   tipo 3 = efeito sonoro, em binário: [8 bytes: id de quem tocou][2 bytes: tamanho do nome][nome UTF-8]
//!            [2 bytes: quantos pacotes][cada pacote: 2 bytes de tamanho + bytes Opus]
//!
//! Dois tipos de conexão usam este formato:
//! - SALA (Client <-> Host): entrar/sair, avatares, efeitos sonoros e a coordenação das
//!   transmissões (quem transmite, pedidos para assistir, ingressos).
//! - TRANSMISSÃO (espectador -> transmissor): aberta ao clicar no ícone de tela de alguém.
//!   Começa com WatchHello (com o ingresso) e depois leva Video, Audio e StreamStopped.
//!   Vai direto ao transmissor: o vídeo não passa pelo Host.
//!
//! v13: cada transmissão tem um tipo (`StreamKind`: tela ou câmera) e cada pessoa pode ter as
//! duas ao mesmo tempo. A câmera tem duas versões (`StreamQuality`): a pequena (720p, para os
//! quadrados da sala, em porta própria: `tile_port`) e a cheia (para quem abre ela grande).
//!
//! v14: as conexões são QUIC (UDP, criptografadas com TLS 1.3) em vez de TCP. O formato acima vai
//! no stream confiável de cada conexão; as portas (`port`, `tile_port`, DEFAULT_PORT) são UDP.
//! O Host ainda escuta TCP na DEFAULT_PORT só para responder "versão incompatível" a Clients antigos.
//!
//! Na conexão de transmissão, o vídeo e o som não vão pelo stream confiável (quem atrasa não
//! segura o resto):
//! - vídeo: cada quadro num stream QUIC unidirecional próprio, que pode ser abandonado:
//!   [8 bytes: número do quadro][1 byte: keyframe][8 bytes: timestamp em µs][bytes H.264]
//! - som: cada pacote num datagrama QUIC (pode se perder):
//!   [4 bytes: número do pacote][8 bytes: timestamp em µs][bytes Opus]
//! Se o espectador perde um quadro, ele pede um keyframe novo (KeyframeRequest).

use serde::{Deserialize, Serialize};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Aumente sempre que o formato das mensagens mudar de forma incompatível.
pub const PROTOCOL_VERSION: u16 = 14;
/// Porta padrão da sala (pode ser trocada nas Configurações: ports.rs).
pub const DEFAULT_PORT: u16 = 47800;

/// De quanto em quanto tempo enviamos um Ping.
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(2);

/// Sem receber nada por este tempo, o outro lado é considerado desconectado.
pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(6);

/// Id usado para o Host nos avatares e nas transmissões (os Clients começam em 1).
pub const HOST_USER_ID: u64 = 0;

/// Tamanho máximo de um avatar na rede (PNG em base64).
pub const MAX_AVATAR_LEN: usize = 256 * 1024;

/// Motivos de recusa (campo `code` do Rejected). O Client mostra o texto no idioma dele;
/// o `reason` em texto continua indo para Clients de versões antigas.
pub const REJECT_PROTOCOL_MISMATCH: &str = "protocol_mismatch";
pub const REJECT_ROOM_FULL: &str = "room_full";
pub const REJECT_WRONG_PASSWORD: &str = "wrong_password";
pub const REJECT_PASSWORD_TIMEOUT: &str = "password_timeout";
/// Conexão de transmissão: o ingresso não existe, já foi usado ou venceu.
pub const REJECT_INVALID_TICKET: &str = "invalid_ticket";
/// As tentativas de senha deste endereço acabaram nesta sala (só numa sala nova).
pub const REJECT_PASSWORD_LOCKED: &str = "password_locked";
/// Este endereço foi expulso vezes demais desta sala.
pub const REJECT_BANNED: &str = "banned";
/// Porta TCP do Host (v14+): este Client é novo, mas o QUIC (UDP) não chegou até o Host.
pub const REJECT_USE_QUIC: &str = "use_quic";

/// Motivos de um WatchDenied (campo `code`).
/// A pessoa não está transmitindo (parou, ou nunca começou).
pub const WATCH_NOT_STREAMING: &str = "not_streaming";
/// Pediu para assistir a si mesmo (a própria transmissão aparece pela prévia local).
pub const WATCH_SELF: &str = "self";
/// Quem está transmitindo não assiste outra pessoa ao mesmo tempo.
/// Só Hosts de versões anteriores mandam este código (hoje dá para transmitir e assistir).
pub const WATCH_BUSY_STREAMING: &str = "busy_streaming";
/// Pediu a versão pequena (`StreamQuality::Tile`) de uma transmissão que não tem.
pub const WATCH_NO_TILE: &str = "no_tile";

/// O que está sendo transmitido. Uma pessoa pode ter as duas ao mesmo tempo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamKind {
    /// Monitor ou janela.
    #[default]
    Screen,
    /// Webcam.
    Camera,
}

/// Qual versão da transmissão assistir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamQuality {
    /// A transmissão do jeito que foi escolhida (tela; câmera aberta grande).
    #[default]
    Full,
    /// A versão pequena (720p) da câmera, para os quadrados da sala e da sobreposição.
    Tile,
}

/// Um ingresso vale por este tempo depois de emitido (e só uma vez).
pub const WATCH_TICKET_TTL: Duration = Duration::from_secs(30);

/// Tamanho máximo de um ingresso na rede (os nossos têm 32 caracteres).
pub const MAX_TICKET_LEN: usize = 64;

/// Tipos de mensagem na rede.
const KIND_JSON: u8 = 0;
const KIND_VIDEO: u8 = 1;
const KIND_AUDIO: u8 = 2;
const KIND_SFX: u8 = 3;

/// Tamanho máximo de uma mensagem JSON (1 MiB).
const MAX_JSON_SIZE: usize = 1024 * 1024;

/// Tamanho máximo dos bytes de vídeo de um pacote (8 MiB).
pub const MAX_VIDEO_SIZE: usize = 8 * 1024 * 1024;

/// Cabeçalho do vídeo: 1 byte (keyframe) + 8 bytes (timestamp).
const VIDEO_HEADER_SIZE: usize = 9;

/// Tamanho máximo dos bytes de áudio de um pacote (um pacote Opus tem no máximo ~1,3 KB).
const MAX_AUDIO_SIZE: usize = 64 * 1024;

/// Cabeçalho do áudio: 8 bytes (timestamp).
const AUDIO_HEADER_SIZE: usize = 8;

/// Cabeçalho de um quadro de vídeo no stream próprio: número (8) + keyframe (1) + timestamp (8).
pub const VIDEO_UNIT_HEADER_SIZE: usize = 17;

/// Cabeçalho de um pacote de som no datagrama: número (4) + timestamp (8).
const AUDIO_DATAGRAM_HEADER_SIZE: usize = 12;

/// Duração de um pacote de som (Opus, 20 ms).
pub const AUDIO_PACKET_US: u64 = 20_000;

/// Maior efeito sonoro aceito: 10,4 s em pacotes Opus de 20 ms.
pub const MAX_SFX_PACKETS: usize = 520;

/// Maior pacote Opus de um efeito sonoro (o Opus nunca passa de 1275 bytes).
pub const MAX_SFX_PACKET_BYTES: usize = 1500;

/// Maior nome de efeito sonoro na rede, em bytes UTF-8 (o nome tem no máximo 32 caracteres).
const MAX_SFX_NAME_BYTES: usize = 256;

/// Tamanho máximo de um efeito sonoro na rede (um som de 10 s fica perto de 120 KB).
const MAX_SFX_SIZE: usize = 1024 * 1024;

/// Um usuário conectado, como os Clients o enxergam.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserInfo {
    pub id: u64,
    pub name: String,
}

/// Um pacote de vídeo H.264 (transmissor -> espectadores). Não passa pelo JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoFrame {
    /// true = quadro completo (dá para começar a decodificar a partir dele).
    pub keyframe: bool,
    /// Momento da captura, em microssegundos desde o início da transmissão.
    pub timestamp_us: u64,
    /// Bytes H.264 (compartilhados entre os espectadores, sem copiar).
    pub data: Arc<Vec<u8>>,
    queue_ticket: QueueTicket,
}

impl AudioFrame {
    /// Marca de "pacote perdido" (sem bytes): o player preenche o buraco (Opus PLC).
    pub fn lost(timestamp_us: u64) -> Self {
        Self {
            timestamp_us,
            data: Arc::new(Vec::new()),
        }
    }

    pub fn is_lost(&self) -> bool {
        self.data.is_empty()
    }
}

impl VideoFrame {
    pub fn new(keyframe: bool, timestamp_us: u64, data: Arc<Vec<u8>>) -> Self {
        Self {
            keyframe,
            timestamp_us,
            data,
            queue_ticket: QueueTicket(None),
        }
    }

    /// Usado por quem transmite: ligado a um contador de "frames esperando na fila de um espectador".
    /// O contador diminui sozinho quando este frame deixa de existir
    /// (foi enviado pela rede ou descartado).
    pub fn with_queue_counter(mut self, counter: Arc<AtomicUsize>) -> Self {
        self.queue_ticket = QueueTicket(Some(counter));
        self
    }
}

/// Um pacote de áudio Opus (transmissor -> espectadores): 20 ms de som estéreo a 48 kHz. Não passa pelo JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioFrame {
    /// Quando o som tocou no transmissor, em microssegundos desde o início da transmissão
    /// (o mesmo relógio do vídeo).
    pub timestamp_us: u64,
    /// Bytes Opus (compartilhados entre os espectadores, sem copiar).
    pub data: Arc<Vec<u8>>,
}

/// Quem assume a sala se o Host cair (um por linha, na ordem da sucessão).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SuccessorInfo {
    pub user_id: u64,
    /// Onde a sala nova vai abrir: o IP dele (como o Host o enxerga) + a porta da sala.
    pub address: String,
}

/// O que o próximo Host precisa para recriar a sala igual (só vai para o 1º da sucessão).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RoomSecrets {
    pub room_name: Option<String>,
    pub password: Option<String>,
    pub max_clients: Option<usize>,
    pub port: u16,
    pub ipv6: bool,
    /// Os ingressos de volta de todos (inclusive o do Host atual): quem já estava na sala
    /// entra na nova sem digitar a senha de novo.
    pub resume_tokens: Vec<String>,
}

/// Um efeito sonoro (soundboard), já comprimido em Opus: 48 kHz, estéreo, pacotes de 20 ms.
/// Client -> Host: `user_id` vai 0 (o Host troca pelo id real de quem tocou).
/// Host -> Clients: `user_id` = quem tocou (0 = o próprio Host). Não passa pelo JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct SfxFrame {
    pub user_id: u64,
    /// Nome do som (pode ter emoji).
    pub name: String,
    /// Pacotes Opus, em ordem (compartilhados entre os Clients, sem copiar).
    pub packets: Arc<Vec<Vec<u8>>>,
}

/// Diminui o contador da fila quando o frame some. Copiar o frame NÃO copia o ticket.
#[derive(Debug, Default)]
struct QueueTicket(Option<Arc<AtomicUsize>>);

impl Clone for QueueTicket {
    fn clone(&self) -> Self {
        QueueTicket(None)
    }
}

impl PartialEq for QueueTicket {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Drop for QueueTicket {
    fn drop(&mut self) {
        if let Some(counter) = &self.0 {
            counter.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Message {
    // ───────────── Conexão da sala ─────────────

    /// Client -> Host: primeira mensagem.
    /// `resume_token`: quem já estava na sala (ou na sala anterior, antes de o Host mudar)
    /// volta sem digitar a senha.
    Hello {
        protocol_version: u16,
        device_name: String,
        #[serde(default)]
        resume_token: Option<String>,
    },

    /// Host -> Client: esta sala tem senha; envie um Password.
    /// `attempts_left`: quantas tentativas este endereço ainda tem nesta sala.
    PasswordRequired {
        #[serde(default)]
        attempts_left: Option<u32>,
    },

    /// Client -> Host: a senha digitada pelo usuário.
    Password { password: String },

    /// Host -> Client: aceito. Diz quem o Client é, quem está na sala (inclui ele mesmo)
    /// e o nome de usuário do Host.
    Welcome {
        client_id: u64,
        display_name: String,
        users: Vec<UserInfo>,
        /// Vazio quando o Host é de uma versão que ainda não envia o nome.
        #[serde(default)]
        host_name: String,
    },

    /// Recusado, com o motivo (texto) e o código do motivo (REJECT_*).
    /// Host -> Client na sala; transmissor -> espectador na conexão de transmissão.
    Rejected {
        reason: String,
        /// Vazio quando o outro lado é de uma versão que ainda não envia o código.
        #[serde(default)]
        code: String,
    },

    /// Host -> Clients: alguém entrou na sala.
    UserJoined { user: UserInfo },

    /// Host -> Clients: alguém saiu da sala.
    UserLeft { user: UserInfo },

    /// Host -> Client: você foi removido da sala (a conexão vai ser encerrada).
    Kicked { reason: String },

    /// Host -> Clients: alguém foi removido da sala pelo Host.
    UserKicked { user: UserInfo },

    /// Client -> Host: o meu avatar (PNG em base64). Vazio = sem avatar (usar o padrão).
    Avatar { png_base64: String },

    /// Host -> Clients: o avatar de alguém (id 0 = o Host). Vazio = sem avatar.
    UserAvatar { id: u64, png_base64: String },

    // ───────────── Troca de Host ─────────────

    /// Host -> Client: o seu ingresso de volta (vale nesta sala e na próxima, se o Host mudar).
    ResumeToken { token: String },

    /// Host -> Clients: quem assume a sala se o Host cair, em ordem (atualizado a cada entrada/saída).
    RoomSuccession { order: Vec<SuccessorInfo> },

    /// Host -> o 1º da sucessão: como recriar a sala.
    SuccessorSecrets(RoomSecrets),

    /// Host -> Clients: o Host passou a sala para `user_id`; todos vão para a sala nova
    /// (o Host atual também, como usuário comum).
    HostHandoff { user_id: u64 },

    // ───────────── Transmissões (sala) ─────────────

    /// Client -> Host: comecei a transmitir (`kind`); quem tiver ingresso me assiste nesta
    /// porta (UDP). A câmera também abre a porta da versão pequena (`tile_port`).
    StreamAnnounce {
        kind: StreamKind,
        port: u16,
        #[serde(default)]
        tile_port: Option<u16>,
    },

    /// Client -> Host: parei de transmitir (`kind`).
    StreamEnded { kind: StreamKind },

    /// Host -> Clients: alguém está transmitindo (aparece o ícone de tela ou de câmera ao lado
    /// do nome). `ip` None = o IP do próprio Host (o mesmo em que você está conectado).
    UserStreaming {
        user_id: u64,
        kind: StreamKind,
        ip: Option<String>,
        port: u16,
        #[serde(default)]
        tile_port: Option<u16>,
    },

    /// Host -> Clients: alguém parou de transmitir (`kind`).
    UserStreamStopped { user_id: u64, kind: StreamKind },

    /// Client -> Host: quero assistir a transmissão `kind` de `user_id`, na versão `quality`.
    WatchRequest {
        user_id: u64,
        kind: StreamKind,
        quality: StreamQuality,
    },

    /// Host -> Client: pode assistir. Conecte em ip:port e mande o WatchHello com o ingresso.
    /// `ip` None = o IP do próprio Host. `port` já é a porta da versão pedida.
    WatchGranted {
        user_id: u64,
        kind: StreamKind,
        quality: StreamQuality,
        ip: Option<String>,
        port: u16,
        ticket: String,
    },

    /// Host -> Client: não dá para assistir (código WATCH_*).
    WatchDenied {
        user_id: u64,
        kind: StreamKind,
        quality: StreamQuality,
        code: String,
    },

    /// Host -> Client que transmite: vai chegar `viewer_id` com este ingresso, na transmissão
    /// `kind` (versão `quality`); aceite.
    ViewerAllowed {
        viewer_id: u64,
        kind: StreamKind,
        quality: StreamQuality,
        ticket: String,
    },

    /// Host -> Client que transmite: derrube `viewer_id` de todas as suas transmissões
    /// (saiu da sala ou foi expulso).
    ViewerRevoked { viewer_id: u64 },

    // ───────────── Conexão de transmissão ─────────────

    /// Espectador -> transmissor: primeira mensagem, com o ingresso que o Host deu.
    WatchHello {
        protocol_version: u16,
        ticket: String,
    },

    /// Transmissor -> espectador: ingresso aceito; o vídeo e o som começam em seguida.
    WatchAccepted,

    /// Transmissor -> espectador: parei de transmitir (a conexão vai ser encerrada).
    StreamStopped,

    /// Espectador -> transmissor: perdi um quadro; mande um keyframe para eu voltar a decodificar.
    KeyframeRequest,

    // ───────────── Nas duas conexões ─────────────

    /// "Você está aí?" O outro lado responde com um Pong do mesmo id.
    Ping { id: u64 },

    /// Resposta ao Ping.
    Pong { id: u64 },

    /// Aviso de saída limpa.
    Bye,

    /// Transmissor -> espectador: um pacote de vídeo da tela.
    /// Não vai em JSON: tem formato binário próprio (ver write_message).
    #[serde(skip)]
    Video(VideoFrame),

    /// Transmissor -> espectador: um pacote de áudio do som do PC.
    /// Não vai em JSON: tem formato binário próprio (ver write_message).
    #[serde(skip)]
    Audio(AudioFrame),

    /// Client -> Host e Host -> Clients: alguém tocou um efeito sonoro na sala.
    /// Não vai em JSON: tem formato binário próprio (ver write_message).
    #[serde(skip)]
    Sfx(SfxFrame),
}

/// Um ingresso novo: 32 caracteres hexadecimais aleatórios (128 bits).
/// A aleatoriedade vem do RandomState do Rust, semeado pelo sistema operacional.
pub fn new_watch_ticket() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    // Cada RandomState novo tem chaves diferentes; o contador e o relógio só garantem entradas distintas
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);

    let high = RandomState::new().hash_one((count, nanos));
    let low = RandomState::new().hash_one((nanos, count));
    format!("{high:016x}{low:016x}")
}

/// O ingresso que chegou da rede tem um formato aceitável? (Não confere se ele existe.)
pub fn ticket_looks_valid(ticket: &str) -> bool {
    !ticket.is_empty()
        && ticket.len() <= MAX_TICKET_LEN
        && ticket.chars().all(|c| c.is_ascii_hexdigit())
}

pub async fn write_message<W>(writer: &mut W, message: &Message) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    match message {
        Message::Video(frame) => return write_video(writer, frame).await,
        Message::Audio(frame) => return write_audio(writer, frame).await,
        Message::Sfx(frame) => return write_sfx(writer, frame).await,
        _ => {}
    }

    let payload = serde_json::to_vec(message)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    if payload.len() > MAX_JSON_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "mensagem grande demais",
        ));
    }

    // Tudo num buffer só: uma escrita na rede em vez de várias pequenas
    let mut buffer = Vec::with_capacity(5 + payload.len());
    buffer.extend_from_slice(&((payload.len() + 1) as u32).to_be_bytes());
    buffer.push(KIND_JSON);
    buffer.extend_from_slice(&payload);

    writer.write_all(&buffer).await?;
    writer.flush().await?;

    Ok(())
}

async fn write_video<W>(writer: &mut W, frame: &VideoFrame) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    let data = frame.data.as_slice();

    if data.len() > MAX_VIDEO_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "pacote de video grande demais",
        ));
    }

    let body_len = 1 + VIDEO_HEADER_SIZE + data.len();

    let mut buffer = Vec::with_capacity(4 + body_len);
    buffer.extend_from_slice(&(body_len as u32).to_be_bytes());
    buffer.push(KIND_VIDEO);
    buffer.push(frame.keyframe as u8);
    buffer.extend_from_slice(&frame.timestamp_us.to_be_bytes());
    buffer.extend_from_slice(data);

    writer.write_all(&buffer).await?;
    writer.flush().await?;

    Ok(())
}

async fn write_audio<W>(writer: &mut W, frame: &AudioFrame) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    let data = frame.data.as_slice();

    if data.len() > MAX_AUDIO_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "pacote de audio grande demais",
        ));
    }

    let body_len = 1 + AUDIO_HEADER_SIZE + data.len();

    let mut buffer = Vec::with_capacity(4 + body_len);
    buffer.extend_from_slice(&(body_len as u32).to_be_bytes());
    buffer.push(KIND_AUDIO);
    buffer.extend_from_slice(&frame.timestamp_us.to_be_bytes());
    buffer.extend_from_slice(data);

    writer.write_all(&buffer).await?;
    writer.flush().await?;

    Ok(())
}

async fn write_sfx<W>(writer: &mut W, frame: &SfxFrame) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    let body = encode_sfx(frame)?;

    let mut buffer = Vec::with_capacity(5 + body.len());
    buffer.extend_from_slice(&((body.len() + 1) as u32).to_be_bytes());
    buffer.push(KIND_SFX);
    buffer.extend_from_slice(&body);

    writer.write_all(&buffer).await?;
    writer.flush().await?;

    Ok(())
}

/// Cabeçalho de um quadro de vídeo no stream próprio (os bytes H.264 vão logo depois).
pub fn encode_video_unit_header(seq: u64, frame: &VideoFrame) -> [u8; VIDEO_UNIT_HEADER_SIZE] {
    let mut header = [0u8; VIDEO_UNIT_HEADER_SIZE];
    header[..8].copy_from_slice(&seq.to_be_bytes());
    header[8] = frame.keyframe as u8;
    header[9..].copy_from_slice(&frame.timestamp_us.to_be_bytes());
    header
}

/// Lê o cabeçalho de um quadro de vídeo: (número, keyframe, timestamp).
pub fn decode_video_unit_header(header: &[u8; VIDEO_UNIT_HEADER_SIZE]) -> (u64, bool, u64) {
    let mut seq = [0u8; 8];
    seq.copy_from_slice(&header[..8]);
    let mut timestamp = [0u8; 8];
    timestamp.copy_from_slice(&header[9..]);
    (u64::from_be_bytes(seq), header[8] != 0, u64::from_be_bytes(timestamp))
}

/// Um pacote de som num datagrama.
pub fn encode_audio_datagram(seq: u32, frame: &AudioFrame) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(AUDIO_DATAGRAM_HEADER_SIZE + frame.data.len());
    bytes.extend_from_slice(&seq.to_be_bytes());
    bytes.extend_from_slice(&frame.timestamp_us.to_be_bytes());
    bytes.extend_from_slice(&frame.data);
    bytes
}

/// Lê um datagrama de som. None = lixo (curto demais, vazio ou grande demais).
pub fn decode_audio_datagram(bytes: &[u8]) -> Option<(u32, AudioFrame)> {
    if bytes.len() <= AUDIO_DATAGRAM_HEADER_SIZE
        || bytes.len() - AUDIO_DATAGRAM_HEADER_SIZE > MAX_AUDIO_SIZE
    {
        return None;
    }
    let mut seq = [0u8; 4];
    seq.copy_from_slice(&bytes[..4]);
    let mut timestamp = [0u8; 8];
    timestamp.copy_from_slice(&bytes[4..12]);

    Some((
        u32::from_be_bytes(seq),
        AudioFrame {
            timestamp_us: u64::from_be_bytes(timestamp),
            data: Arc::new(bytes[AUDIO_DATAGRAM_HEADER_SIZE..].to_vec()),
        },
    ))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

/// Corpo binário de um efeito sonoro (sem o cabeçalho de tamanho e tipo).
fn encode_sfx(frame: &SfxFrame) -> io::Result<Vec<u8>> {
    let name = frame.name.as_bytes();
    if name.len() > MAX_SFX_NAME_BYTES {
        return Err(invalid("nome do efeito sonoro grande demais"));
    }
    if frame.packets.is_empty() || frame.packets.len() > MAX_SFX_PACKETS {
        return Err(invalid("efeito sonoro vazio ou longo demais"));
    }

    let mut body = Vec::with_capacity(12 + name.len() + frame.packets.iter().map(|p| p.len() + 2).sum::<usize>());
    body.extend_from_slice(&frame.user_id.to_be_bytes());
    body.extend_from_slice(&(name.len() as u16).to_be_bytes());
    body.extend_from_slice(name);
    body.extend_from_slice(&(frame.packets.len() as u16).to_be_bytes());
    for packet in frame.packets.iter() {
        if packet.is_empty() || packet.len() > MAX_SFX_PACKET_BYTES {
            return Err(invalid("pacote de efeito sonoro inválido"));
        }
        body.extend_from_slice(&(packet.len() as u16).to_be_bytes());
        body.extend_from_slice(packet);
    }

    if body.len() > MAX_SFX_SIZE {
        return Err(invalid("efeito sonoro grande demais"));
    }
    Ok(body)
}

/// Lê um corpo binário aos pedaços, sem nunca passar do fim.
struct ByteReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    fn take(&mut self, len: usize) -> io::Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|end| *end <= self.data.len())
            .ok_or_else(|| invalid("efeito sonoro incompleto"))?;
        let part = &self.data[self.pos..end];
        self.pos = end;
        Ok(part)
    }

    fn u16(&mut self) -> io::Result<u16> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u64(&mut self) -> io::Result<u64> {
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(self.take(8)?);
        Ok(u64::from_be_bytes(bytes))
    }

    fn finished(&self) -> bool {
        self.pos == self.data.len()
    }
}

/// Lê o corpo binário de um efeito sonoro, conferindo cada tamanho antes de usar.
fn decode_sfx(body: &[u8]) -> io::Result<SfxFrame> {
    let mut reader = ByteReader { data: body, pos: 0 };

    let user_id = reader.u64()?;

    let name_len = reader.u16()? as usize;
    if name_len > MAX_SFX_NAME_BYTES {
        return Err(invalid("nome do efeito sonoro grande demais"));
    }
    let name = String::from_utf8_lossy(reader.take(name_len)?).into_owned();

    let count = reader.u16()? as usize;
    if count == 0 || count > MAX_SFX_PACKETS {
        return Err(invalid("efeito sonoro vazio ou longo demais"));
    }

    let mut packets = Vec::with_capacity(count);
    for _ in 0..count {
        let len = reader.u16()? as usize;
        if len == 0 || len > MAX_SFX_PACKET_BYTES {
            return Err(invalid("pacote de efeito sonoro inválido"));
        }
        packets.push(reader.take(len)?.to_vec());
    }

    if !reader.finished() {
        return Err(invalid("efeito sonoro com bytes sobrando"));
    }

    Ok(SfxFrame {
        user_id,
        name,
        packets: Arc::new(packets),
    })
}

/// Lê UMA mensagem. Se o outro lado fechar a conexão, devolve UnexpectedEof.
pub async fn read_message<R>(reader: &mut R) -> io::Result<Message>
where
    R: AsyncRead + Unpin,
{
    let length = reader.read_u32().await? as usize;

    if length == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "mensagem vazia"));
    }

    let kind = reader.read_u8().await?;
    let body_len = length - 1;

    match kind {
        KIND_JSON => {
            if body_len > MAX_JSON_SIZE {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "mensagem grande demais",
                ));
            }

            let mut buffer = vec![0u8; body_len];
            reader.read_exact(&mut buffer).await?;

            serde_json::from_slice(&buffer)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        }

        KIND_VIDEO => {
            if body_len < VIDEO_HEADER_SIZE || body_len - VIDEO_HEADER_SIZE > MAX_VIDEO_SIZE {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "tamanho de video invalido",
                ));
            }

            let keyframe = reader.read_u8().await? != 0;
            let timestamp_us = reader.read_u64().await?;

            let mut data = vec![0u8; body_len - VIDEO_HEADER_SIZE];
            reader.read_exact(&mut data).await?;

            Ok(Message::Video(VideoFrame::new(
                keyframe,
                timestamp_us,
                Arc::new(data),
            )))
        }

        KIND_AUDIO => {
            if body_len < AUDIO_HEADER_SIZE || body_len - AUDIO_HEADER_SIZE > MAX_AUDIO_SIZE {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "tamanho de audio invalido",
                ));
            }

            let timestamp_us = reader.read_u64().await?;

            let mut data = vec![0u8; body_len - AUDIO_HEADER_SIZE];
            reader.read_exact(&mut data).await?;

            Ok(Message::Audio(AudioFrame {
                timestamp_us,
                data: Arc::new(data),
            }))
        }

        KIND_SFX => {
            if body_len > MAX_SFX_SIZE {
                return Err(invalid("efeito sonoro grande demais"));
            }

            let mut body = vec![0u8; body_len];
            reader.read_exact(&mut body).await?;

            Ok(Message::Sfx(decode_sfx(&body)?))
        }

        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "tipo de mensagem desconhecido",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Manda cada tipo de mensagem por um "cano" em memória e confere que chega igual.
    #[tokio::test]
    async fn todas_as_mensagens_chegam_iguais() {
        let (mut a, mut b) = tokio::io::duplex(4096);

        let ana = UserInfo {
            id: 1,
            name: "Ana".to_string(),
        };
        let beto = UserInfo {
            id: 2,
            name: "Beto".to_string(),
        };
        let ticket = new_watch_ticket();

        let mensagens = [
            Message::Hello {
                protocol_version: PROTOCOL_VERSION,
                device_name: "pc-de-teste".to_string(),
                resume_token: Some(ticket.clone()),
            },
            Message::ResumeToken {
                token: ticket.clone(),
            },
            Message::RoomSuccession {
                order: vec![SuccessorInfo {
                    user_id: 2,
                    address: "26.10.0.5:47800".to_string(),
                }],
            },
            Message::SuccessorSecrets(RoomSecrets {
                room_name: Some("Sala".to_string()),
                password: Some("segredo".to_string()),
                max_clients: None,
                port: 47800,
                ipv6: false,
                resume_tokens: vec![ticket.clone()],
            }),
            Message::HostHandoff { user_id: 2 },
            Message::PasswordRequired {
                attempts_left: Some(2),
            },
            Message::Password {
                password: "segredo".to_string(),
            },
            Message::Welcome {
                client_id: 2,
                display_name: "Beto".to_string(),
                users: vec![ana.clone(), beto.clone()],
                host_name: "Carla".to_string(),
            },
            Message::Rejected {
                reason: "sala cheia".to_string(),
                code: REJECT_ROOM_FULL.to_string(),
            },
            Message::UserJoined { user: beto.clone() },
            Message::UserLeft { user: ana },
            Message::Kicked {
                reason: "Voce foi removido pelo Host".to_string(),
            },
            Message::UserKicked { user: beto },
            Message::Avatar {
                png_base64: "iVBORw0KGgo=".to_string(),
            },
            Message::UserAvatar {
                id: HOST_USER_ID,
                png_base64: String::new(),
            },
            Message::StreamAnnounce {
                kind: StreamKind::Screen,
                port: 51234,
                tile_port: None,
            },
            Message::StreamAnnounce {
                kind: StreamKind::Camera,
                port: 51300,
                tile_port: Some(51301),
            },
            Message::StreamEnded {
                kind: StreamKind::Camera,
            },
            Message::UserStreaming {
                user_id: 2,
                kind: StreamKind::Screen,
                ip: Some("26.10.0.5".to_string()),
                port: 51234,
                tile_port: None,
            },
            Message::UserStreaming {
                user_id: HOST_USER_ID,
                kind: StreamKind::Camera,
                ip: None,
                port: 51000,
                tile_port: Some(51001),
            },
            Message::UserStreamStopped {
                user_id: 2,
                kind: StreamKind::Screen,
            },
            Message::WatchRequest {
                user_id: 2,
                kind: StreamKind::Camera,
                quality: StreamQuality::Tile,
            },
            Message::WatchGranted {
                user_id: 2,
                kind: StreamKind::Camera,
                quality: StreamQuality::Tile,
                ip: Some("26.10.0.5".to_string()),
                port: 51301,
                ticket: ticket.clone(),
            },
            Message::WatchDenied {
                user_id: 2,
                kind: StreamKind::Screen,
                quality: StreamQuality::Full,
                code: WATCH_NOT_STREAMING.to_string(),
            },
            Message::ViewerAllowed {
                viewer_id: 1,
                kind: StreamKind::Camera,
                quality: StreamQuality::Full,
                ticket: ticket.clone(),
            },
            Message::ViewerRevoked { viewer_id: 1 },
            Message::WatchHello {
                protocol_version: PROTOCOL_VERSION,
                ticket,
            },
            Message::WatchAccepted,
            Message::StreamStopped,
            Message::KeyframeRequest,
            Message::Ping { id: 7 },
            Message::Pong { id: 7 },
            Message::Bye,
            Message::Video(VideoFrame::new(true, 123_456, Arc::new(vec![0, 0, 0, 1, 0x65, 9, 8, 7]))),
            Message::Video(VideoFrame::new(false, 987_654, Arc::new(vec![1, 2, 3]))),
            Message::Audio(AudioFrame {
                timestamp_us: 20_000,
                data: Arc::new(vec![0xFC, 0xFF, 0xFE]),
            }),
            Message::Sfx(SfxFrame {
                user_id: 3,
                name: "Quack 🦆".to_string(),
                packets: Arc::new(vec![vec![0xFC, 1, 2], vec![0xFC, 3]]),
            }),
        ];

        for enviada in mensagens {
            write_message(&mut a, &enviada).await.unwrap();
            let recebida = read_message(&mut b).await.unwrap();
            assert_eq!(enviada, recebida);
        }
    }

    // Quadro de vídeo e datagrama de som: o que sai é o que volta.
    #[test]
    fn video_e_som_fora_do_stream_voltam_iguais() {
        let frame = VideoFrame::new(true, 123_456, Arc::new(vec![1, 2, 3]));
        let header = encode_video_unit_header(42, &frame);
        assert_eq!(decode_video_unit_header(&header), (42, true, 123_456));

        let audio = AudioFrame {
            timestamp_us: 20_000,
            data: Arc::new(vec![0xFC, 0xFF]),
        };
        let bytes = encode_audio_datagram(7, &audio);
        assert_eq!(decode_audio_datagram(&bytes), Some((7, audio)));

        // Curto demais ou sem som: recusado
        assert_eq!(decode_audio_datagram(&bytes[..12]), None);
        assert_eq!(decode_audio_datagram(&[1, 2, 3]), None);
    }

    // Um Welcome de um Host antigo (sem host_name) ainda é entendido.
    #[test]
    fn welcome_sem_host_name_ainda_funciona() {
        let json = r#"{"Welcome":{"client_id":1,"display_name":"Ana","users":[]}}"#;
        let message: Message = serde_json::from_str(json).unwrap();
        match message {
            Message::Welcome { host_name, .. } => assert!(host_name.is_empty()),
            outra => panic!("mensagem inesperada: {outra:?}"),
        }
    }

    // Um Rejected de um Host antigo (sem code) ainda é entendido.
    #[test]
    fn rejected_sem_code_ainda_funciona() {
        let json = r#"{"Rejected":{"reason":"sala cheia"}}"#;
        let message: Message = serde_json::from_str(json).unwrap();
        match message {
            Message::Rejected { reason, code } => {
                assert_eq!(reason, "sala cheia");
                assert!(code.is_empty());
            }
            outra => panic!("mensagem inesperada: {outra:?}"),
        }
    }

    // Ingressos: formato certo, nunca repetidos, e a conferência recusa lixo.
    #[test]
    fn ingressos_sao_unicos_e_validos() {
        let mut vistos = std::collections::HashSet::new();
        for _ in 0..1000 {
            let ticket = new_watch_ticket();
            assert_eq!(ticket.len(), 32);
            assert!(ticket_looks_valid(&ticket));
            assert!(vistos.insert(ticket), "ingresso repetido");
        }

        assert!(!ticket_looks_valid(""));
        assert!(!ticket_looks_valid("nao-e-hex!"));
        assert!(!ticket_looks_valid(&"a".repeat(MAX_TICKET_LEN + 1)));
    }

    // Um efeito sonoro cortado no meio, com bytes sobrando ou sem pacotes é recusado (nunca trava nem estoura).
    #[test]
    fn efeito_sonoro_malformado_e_recusado() {
        let frame = SfxFrame {
            user_id: 1,
            name: "Airhorn".to_string(),
            packets: Arc::new(vec![vec![1, 2, 3]]),
        };
        let body = encode_sfx(&frame).unwrap();
        assert_eq!(decode_sfx(&body).unwrap(), frame);

        // Cortado em qualquer ponto
        for cut in 0..body.len() {
            assert!(decode_sfx(&body[..cut]).is_err(), "aceitou cortado em {cut}");
        }

        // Bytes sobrando
        let mut extra = body.clone();
        extra.push(0);
        assert!(decode_sfx(&extra).is_err());

        // Sem pacotes
        let empty = SfxFrame {
            packets: Arc::new(Vec::new()),
            ..frame.clone()
        };
        assert!(encode_sfx(&empty).is_err());

        // Pacotes demais
        let long = SfxFrame {
            packets: Arc::new(vec![vec![1]; MAX_SFX_PACKETS + 1]),
            ..frame
        };
        assert!(encode_sfx(&long).is_err());
    }

    // O contador da fila diminui quando o frame some.
    #[test]
    fn contador_da_fila_diminui_quando_o_frame_some() {
        let contador = Arc::new(AtomicUsize::new(1));
        let frame = VideoFrame::new(false, 0, Arc::new(vec![1])).with_queue_counter(contador.clone());

        // Copiar o frame não mexe no contador
        let copia = frame.clone();
        drop(copia);
        assert_eq!(contador.load(Ordering::Relaxed), 1);

        drop(frame);
        assert_eq!(contador.load(Ordering::Relaxed), 0);
    }
}
