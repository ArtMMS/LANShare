//! Vídeo e som fora do stream confiável (conexão de transmissão).
//!
//! Vídeo: cada quadro num stream unidirecional próprio. Quem transmite abandona o quadro
//! (reset) se ele demorar demais ou se um keyframe mais novo já saiu. Quem assiste põe os
//! quadros em ordem; se um se perde, descarta o resto até o próximo keyframe (a imagem fica
//! parada no último quadro bom, sem borrão) e pede um keyframe novo.
//!
//! Som: cada pacote num datagrama. Pacote atrasado é descartado; um buraco pequeno vira
//! "pacote perdido" para o player preencher (Opus PLC).

use bytes::Bytes;
use lanshare_core::protocol::{
    decode_audio_datagram, decode_video_unit_header, encode_audio_datagram,
    encode_video_unit_header, AudioFrame, VideoFrame, AUDIO_PACKET_US, MAX_VIDEO_SIZE,
    VIDEO_UNIT_HEADER_SIZE,
};
use quinn::{Connection, VarInt};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

/// Um quadro que não terminou de ser entregue neste tempo é abandonado.
const VIDEO_DEADLINE: Duration = Duration::from_millis(1000);

/// Espera mínima por um quadro que falta antes de dá-lo por perdido
/// (o tempo real é o maior entre isto e 2x o ping: dá tempo de uma retransmissão chegar).
const MIN_GAP_WAIT: Duration = Duration::from_millis(150);

/// Quadros esperando um que falta, no máximo (passou disso, desiste dele).
const MAX_PENDING_FRAMES: usize = 120;

/// Buraco no som de até este tanto de pacotes é preenchido; maior = pausa ou recomeço.
const MAX_CONCEALED_PACKETS: u32 = 3;

/// Datagramas de som esperando para sair. Pequeno: som velho não serve (o quinn joga fora o mais antigo).
pub(crate) const DATAGRAM_SEND_BUFFER: usize = 8 * 1024;

/// Código do reset de um quadro abandonado.
const ABANDONED: u32 = 1;

// ───────────────────────────── Quem transmite ─────────────────────────────

/// Envio do vídeo e do som de uma conexão.
pub(crate) struct MediaSender {
    connection: Connection,
    next_video: u64,
    next_audio: u32,
    /// Número do keyframe mais recente: quadros mais velhos que ele são abandonados.
    newest_keyframe: watch::Sender<u64>,
}

impl MediaSender {
    pub fn new(connection: Connection) -> Self {
        Self {
            connection,
            next_video: 0,
            next_audio: 0,
            newest_keyframe: watch::channel(0).0,
        }
    }

    /// Manda um quadro no seu próprio stream (em segundo plano).
    pub fn send_video(&mut self, frame: VideoFrame) {
        let seq = self.next_video;
        self.next_video += 1;
        if frame.keyframe {
            self.newest_keyframe.send_replace(seq);
        }
        tokio::spawn(send_video_unit(
            self.connection.clone(),
            seq,
            frame,
            self.newest_keyframe.subscribe(),
        ));
    }

    /// Manda um pacote de som num datagrama. Devolve o pacote se não couber num datagrama
    /// (aí ele vai pelo stream confiável).
    pub fn send_audio(&mut self, frame: AudioFrame) -> Option<AudioFrame> {
        let bytes = encode_audio_datagram(self.next_audio, &frame);
        let fits = self
            .connection
            .max_datagram_size()
            .is_some_and(|max| bytes.len() <= max);
        if !fits {
            return Some(frame);
        }

        self.next_audio = self.next_audio.wrapping_add(1);
        match self.connection.send_datagram(Bytes::from(bytes)) {
            Ok(()) => None,
            Err(_) => Some(frame),
        }
    }
}

/// Os streams mais velhos saem primeiro (o decodificador precisa deles em ordem).
/// O stream confiável (sala, Ping/Pong, pedidos) tem prioridade máxima.
fn video_priority(seq: u64) -> i32 {
    (i32::MAX - 1) - (seq % 1_000_000_000) as i32
}

async fn send_video_unit(
    connection: Connection,
    seq: u64,
    frame: VideoFrame,
    mut newest_keyframe: watch::Receiver<u64>,
) {
    let Ok(mut stream) = connection.open_uni().await else {
        return;
    };
    let _ = stream.set_priority(video_priority(seq));

    let header = encode_video_unit_header(seq, &frame);
    let deadline = tokio::time::sleep(VIDEO_DEADLINE);
    tokio::pin!(deadline);

    // 1) Escreve o quadro. Enquanto a rede não dá conta, a escrita espera: o `frame` continua
    //    vivo e a fila do espectador cresce (é assim que o servidor percebe o atraso).
    let written = {
        let write = async {
            stream.write_all(&header).await.ok()?;
            stream.write_all(&frame.data).await.ok()?;
            stream.finish().ok()
        };
        tokio::select! {
            done = write => done.is_some(),
            _ = &mut deadline => false,
            _ = newer_keyframe(&mut newest_keyframe, seq) => false,
        }
    };
    drop(frame);

    if !written {
        let _ = stream.reset(VarInt::from_u32(ABANDONED));
        return;
    }

    // 2) Já está com o quinn: espera chegar. Se demorar ou ficar velho, para de retransmitir.
    let abandon = {
        let delivered = stream.stopped();
        tokio::select! {
            _ = delivered => false,
            _ = &mut deadline => true,
            _ = newer_keyframe(&mut newest_keyframe, seq) => true,
        }
    };
    if abandon {
        let _ = stream.reset(VarInt::from_u32(ABANDONED));
    }
}

/// Termina quando sair um keyframe mais novo que o quadro `seq`.
async fn newer_keyframe(newest: &mut watch::Receiver<u64>, seq: u64) {
    loop {
        if *newest.borrow_and_update() > seq {
            return;
        }
        if newest.changed().await.is_err() {
            // A conexão acabou: quem encerra é o outro ramo
            std::future::pending::<()>().await;
        }
    }
}

// ───────────────────────────── Quem assiste ─────────────────────────────

/// O que chega da rede, já separado.
pub(crate) enum Arrival {
    /// Um quadro inteiro.
    Video(u64, VideoFrame),
    /// Um quadro que quem transmite abandonou (ou que chegou quebrado).
    VideoLost(u64),
    /// Um pacote de som.
    Audio(u32, AudioFrame),
}

/// As tarefas que recebem os streams de vídeo e os datagramas de som.
pub(crate) struct MediaReceiver {
    tasks: Vec<JoinHandle<()>>,
}

impl MediaReceiver {
    pub fn start(connection: Connection, tx: mpsc::UnboundedSender<Arrival>) -> Self {
        let video = tokio::spawn(accept_video(connection.clone(), tx.clone()));
        let audio = tokio::spawn(read_audio(connection, tx));
        Self {
            tasks: vec![video, audio],
        }
    }
}

impl Drop for MediaReceiver {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

async fn accept_video(connection: Connection, tx: mpsc::UnboundedSender<Arrival>) {
    while let Ok(stream) = connection.accept_uni().await {
        tokio::spawn(read_video_unit(stream, tx.clone()));
    }
}

async fn read_video_unit(mut stream: quinn::RecvStream, tx: mpsc::UnboundedSender<Arrival>) {
    let mut header = [0u8; VIDEO_UNIT_HEADER_SIZE];
    if stream.read_exact(&mut header).await.is_err() {
        return; // abandonado antes de chegar o número: a falta aparece pela ordem
    }
    let (seq, keyframe, timestamp_us) = decode_video_unit_header(&header);

    let arrival = match stream.read_to_end(MAX_VIDEO_SIZE).await {
        Ok(data) if !data.is_empty() => {
            Arrival::Video(seq, VideoFrame::new(keyframe, timestamp_us, Arc::new(data)))
        }
        _ => Arrival::VideoLost(seq),
    };
    let _ = tx.send(arrival);
}

async fn read_audio(connection: Connection, tx: mpsc::UnboundedSender<Arrival>) {
    while let Ok(datagram) = connection.read_datagram().await {
        if let Some((seq, frame)) = decode_audio_datagram(&datagram) {
            if tx.send(Arrival::Audio(seq, frame)).is_err() {
                break;
            }
        }
    }
}

/// Quanto esperar por um quadro que falta, com este ping.
pub(crate) fn gap_wait(rtt: Duration) -> Duration {
    MIN_GAP_WAIT.max(rtt * 2)
}

/// Põe os quadros em ordem e decide o que vai para o decodificador.
#[derive(Default)]
pub(crate) struct VideoReorder {
    /// Próximo número esperado (a conexão começa no 0).
    next: u64,
    /// Chegaram fora de ordem; None = perdido.
    pending: BTreeMap<u64, Option<VideoFrame>>,
    /// Desde quando o `next` falta, com quadros depois dele já esperando.
    gap_since: Option<Instant>,
    /// true = descarta até um keyframe (perdeu um quadro do meio).
    waiting_keyframe: bool,
    /// Perdeu um quadro desde a última pergunta: é hora de pedir keyframe.
    lost: bool,
}

impl VideoReorder {
    /// Um quadro (ou a notícia de que se perdeu) chegou. Devolve o que já pode ser decodificado.
    pub fn push(&mut self, seq: u64, frame: Option<VideoFrame>, now: Instant) -> Vec<VideoFrame> {
        if seq < self.next {
            return Vec::new(); // atrasado: já seguimos sem ele
        }

        // Um keyframe torna inútil tudo o que veio antes dele: pula direto para ele
        if frame.as_ref().is_some_and(|f| f.keyframe) && seq > self.next {
            self.pending = self.pending.split_off(&seq);
            self.next = seq;
        }

        self.pending.insert(seq, frame);
        if self.pending.len() > MAX_PENDING_FRAMES {
            self.skip_missing();
        }
        self.drain(now)
    }

    /// Chamado de tempos em tempos: desiste de um quadro que falta há tempo demais.
    pub fn poll(&mut self, now: Instant, wait: Duration) -> Vec<VideoFrame> {
        match self.gap_since {
            Some(since) if now.duration_since(since) >= wait => {
                self.skip_missing();
                self.drain(now)
            }
            _ => Vec::new(),
        }
    }

    /// Está descartando à espera de um keyframe?
    pub fn waiting_keyframe(&self) -> bool {
        self.waiting_keyframe
    }

    /// Perdeu algo desde a última pergunta? (Lê e zera.)
    pub fn take_lost(&mut self) -> bool {
        std::mem::take(&mut self.lost)
    }

    /// Dá o `next` por perdido. Se já houver um keyframe esperando, pula direto para ele.
    fn skip_missing(&mut self) {
        let keyframe = self
            .pending
            .iter()
            .find(|(_, frame)| frame.as_ref().is_some_and(|f| f.keyframe))
            .map(|(seq, _)| *seq);

        match keyframe {
            Some(seq) => {
                self.pending = self.pending.split_off(&seq);
                self.next = seq;
            }
            None => {
                self.mark_lost();
                self.next += 1;
            }
        }
        self.gap_since = None;
    }

    fn mark_lost(&mut self) {
        self.waiting_keyframe = true;
        self.lost = true;
    }

    fn drain(&mut self, now: Instant) -> Vec<VideoFrame> {
        let mut ready = Vec::new();

        while let Some(entry) = self.pending.remove(&self.next) {
            self.next += 1;
            match entry {
                None => self.mark_lost(),
                Some(frame) if self.waiting_keyframe && !frame.keyframe => {}
                Some(frame) => {
                    self.waiting_keyframe = false;
                    ready.push(frame);
                }
            }
        }

        // Ainda falta o `next`, mas já tem quadro depois dele: começa (ou continua) a contar
        self.gap_since = if self.pending.is_empty() {
            None
        } else {
            Some(self.gap_since.unwrap_or(now))
        };
        ready
    }
}

/// Põe o som em ordem: atrasado é descartado; buraco pequeno vira "pacote perdido".
#[derive(Default)]
pub(crate) struct AudioOrder {
    next: Option<u32>,
}

impl AudioOrder {
    pub fn push(&mut self, seq: u32, frame: AudioFrame) -> Vec<AudioFrame> {
        let Some(next) = self.next else {
            self.next = Some(seq.wrapping_add(1));
            return vec![frame];
        };

        let ahead = seq.wrapping_sub(next) as i32;
        if ahead < 0 {
            return Vec::new(); // atrasado ou repetido
        }

        let mut out = Vec::new();
        let missing = ahead as u32;
        if (1..=MAX_CONCEALED_PACKETS).contains(&missing) {
            for index in (1..=missing as u64).rev() {
                let timestamp = frame.timestamp_us.saturating_sub(index * AUDIO_PACKET_US);
                out.push(AudioFrame::lost(timestamp));
            }
        }

        self.next = Some(seq.wrapping_add(1));
        out.push(frame);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(keyframe: bool, ts: u64) -> VideoFrame {
        VideoFrame::new(keyframe, ts, Arc::new(vec![ts as u8]))
    }

    fn stamps(frames: &[VideoFrame]) -> Vec<u64> {
        frames.iter().map(|f| f.timestamp_us).collect()
    }

    #[test]
    fn quadros_fora_de_ordem_saem_em_ordem() {
        let now = Instant::now();
        let mut order = VideoReorder::default();

        assert!(order.push(1, Some(frame(false, 1)), now).is_empty());
        assert_eq!(stamps(&order.push(0, Some(frame(true, 0)), now)), vec![0, 1]);
        assert_eq!(stamps(&order.push(2, Some(frame(false, 2)), now)), vec![2]);
        assert!(!order.take_lost());
    }

    #[test]
    fn quadro_perdido_congela_ate_o_proximo_keyframe() {
        let now = Instant::now();
        let mut order = VideoReorder::default();

        assert_eq!(stamps(&order.push(0, Some(frame(true, 0)), now)), vec![0]);
        assert!(order.push(1, None, now).is_empty()); // abandonado por quem transmite
        assert!(order.waiting_keyframe());
        assert!(order.take_lost());

        // Depois da perda, quadros comuns não decodificam: descartados
        assert!(order.push(2, Some(frame(false, 2)), now).is_empty());
        assert_eq!(stamps(&order.push(3, Some(frame(true, 3)), now)), vec![3]);
        assert!(!order.waiting_keyframe());
    }

    #[test]
    fn falta_que_demora_vira_perda() {
        let now = Instant::now();
        let mut order = VideoReorder::default();
        let wait = Duration::from_millis(150);

        order.push(0, Some(frame(true, 0)), now);
        // O 1 nunca chega; o 2 fica esperando
        assert!(order.push(2, Some(frame(false, 2)), now).is_empty());
        assert!(order.poll(now + Duration::from_millis(100), wait).is_empty());
        assert!(!order.take_lost());

        // Passou da espera: dá o 1 por perdido (e o 2 não decodifica sem ele)
        assert!(order.poll(now + Duration::from_millis(200), wait).is_empty());
        assert!(order.take_lost());
        assert!(order.waiting_keyframe());
    }

    #[test]
    fn keyframe_novo_pula_o_que_faltava() {
        let now = Instant::now();
        let mut order = VideoReorder::default();

        order.push(0, Some(frame(true, 0)), now);
        // 1 e 2 ainda não chegaram, mas o keyframe 3 sim: segue direto dele
        assert_eq!(stamps(&order.push(3, Some(frame(true, 3)), now)), vec![3]);
        // O 1 chegando agora já é velho
        assert!(order.push(1, Some(frame(false, 1)), now).is_empty());
    }

    #[test]
    fn som_atrasado_some_e_buraco_pequeno_vira_perda() {
        let mut order = AudioOrder::default();
        let audio = |ts: u64| AudioFrame {
            timestamp_us: ts,
            data: Arc::new(vec![1]),
        };

        assert_eq!(order.push(10, audio(0)).len(), 1);
        // 11 e 12 perdidos: chegam duas marcas de perda antes do 13
        let out = order.push(13, audio(60_000));
        assert_eq!(out.len(), 3);
        assert!(out[0].is_lost() && out[1].is_lost() && !out[2].is_lost());
        assert_eq!(out[0].timestamp_us, 20_000);

        // O 12 chegando depois é descartado
        assert!(order.push(12, audio(40_000)).is_empty());

        // Buraco grande (pausa): não inventa som
        assert_eq!(order.push(100, audio(2_000_000)).len(), 1);
    }
}
