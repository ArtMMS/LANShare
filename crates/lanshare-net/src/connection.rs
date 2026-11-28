//! Laço de uma conexão já aceita: Ping/Pong, Bye, mensagens e detecção de desconexão.
//! A conexão é um `Link` QUIC (transport.rs); o formato das mensagens é o mesmo de antes.
//! Vídeo e som não vão pelo stream confiável: saem e chegam por media.rs, e o programa
//! continua recebendo `Message::Video`/`Message::Audio` como antes (já em ordem).

use lanshare_core::i18n::tr;
use lanshare_core::protocol::{
    read_message, write_message, Message, HEARTBEAT_INTERVAL, HEARTBEAT_TIMEOUT,
};
use crate::media::{self, Arrival, AudioOrder, MediaReceiver, MediaSender, VideoReorder};
use crate::transport::Link;
use std::fmt;
use std::io;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio::time::{interval, MissedTickBehavior};

/// De quanto em quanto tempo confere se um quadro de vídeo que falta já deve ser dado por perdido.
const MEDIA_CHECK_INTERVAL: Duration = Duration::from_millis(50);

/// Intervalo mínimo entre dois pedidos de keyframe (e, parado esperando, de quanto em quanto pede de novo).
const KEYFRAME_REQUEST_INTERVAL: Duration = Duration::from_millis(500);
const KEYFRAME_RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// Os quatro jeitos de uma conexão acabar.
#[derive(Debug)]
pub enum DisconnectReason {
    /// O outro lado avisou que ia sair (Bye).
    PeerLeft,
    /// Ficou tempo demais sem receber nada.
    Timeout,
    /// Erro de leitura/escrita (ex.: o outro programa foi fechado à força).
    ConnectionLost(io::Error),
    /// Este programa foi encerrado (Ctrl+C).
    LocalExit,
}

impl fmt::Display for DisconnectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PeerLeft => write!(
                f,
                "{}",
                tr(
                    "saiu normalmente (enviou Bye)",
                    "left normally (sent Bye)",
                    "salió normalmente (envió Bye)"
                )
            ),
            Self::Timeout => write!(
                f,
                "{}",
                tr(
                    "parou de responder (timeout)",
                    "stopped responding (timeout)",
                    "dejó de responder (timeout)"
                )
            ),
            // Fim do stream ou conexão fechada: o outro lado sumiu sem Bye
            Self::ConnectionLost(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::NotConnected
                ) =>
            {
                write!(
                    f,
                    "{}",
                    tr(
                        "conexão fechada sem aviso",
                        "connection closed without warning",
                        "conexión cerrada sin aviso"
                    )
                )
            }
            Self::ConnectionLost(e) => write!(
                f,
                "{}: {e}",
                tr("conexão perdida", "connection lost", "conexión perdida")
            ),
            Self::LocalExit => write!(
                f,
                "{}",
                tr(
                    "encerrado por este programa",
                    "closed by this program",
                    "cerrado por este programa"
                )
            ),
        }
    }
}

/// O que o run_connection avisa ao programa enquanto a conexão está viva.
#[derive(Debug)]
pub enum ConnectionEvent {
    /// Ping medido (tempo de ida e volta).
    Rtt(Duration),
    /// Mensagem do outro lado (tudo que não é Ping, Pong ou Bye).
    Message(Message),
}

/// Mantém a conexão viva até ela acabar e devolve o motivo.
///
/// - `shutdown`: quando vira `true`, mandamos Bye e saímos.
/// - `outgoing`: mensagens que o programa quer enviar ao outro lado.
/// - `on_event`: chamada a cada ping medido e a cada mensagem recebida.
///   Precisa ser rápida: ela roda dentro do laço da conexão.
pub async fn run_connection<F>(
    link: Link,
    mut shutdown: watch::Receiver<bool>,
    mut outgoing: mpsc::UnboundedReceiver<Message>,
    mut on_event: F,
) -> DisconnectReason
where
    F: FnMut(ConnectionEvent),
{
    let connection = link.connection().clone();
    let (mut read_half, mut write_half) = tokio::io::split(link);

    // Vídeo e som por fora do stream confiável
    let mut media_out = MediaSender::new(connection.clone());
    let (media_tx, mut media_rx) = mpsc::unbounded_channel::<Arrival>();
    let _media_in = MediaReceiver::start(connection.clone(), media_tx);
    let mut video_order = VideoReorder::default();
    let mut audio_order = AudioOrder::default();
    let mut last_keyframe_request: Option<Instant> = None;
    let mut media_ticker = interval(MEDIA_CHECK_INTERVAL);
    media_ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);

    // Uma tarefa só para ler; ela entrega o que chega por este canal.
    let (tx, mut rx) = mpsc::channel::<io::Result<Message>>(16);
    let reader = tokio::spawn(async move {
        loop {
            let result = read_message(&mut read_half).await;
            let failed = result.is_err();
            if tx.send(result).await.is_err() || failed {
                break;
            }
        }
    });

    let mut ticker = interval(HEARTBEAT_INTERVAL);
    let mut last_received = Instant::now();
    let mut next_id: u64 = 0;
    let mut pending_ping: Option<(u64, Instant)> = None;
    let mut outgoing_closed = false;
    let mut media_closed = false;

    let reason = loop {
        // select! espera as coisas abaixo e executa a que acontecer primeiro.
        tokio::select! {
            // 1) Chegou algo do outro lado (ou a leitura falhou)
            incoming = rx.recv() => match incoming {
                Some(Ok(Message::Ping { id })) => {
                    last_received = Instant::now();
                    if let Err(e) = write_message(&mut write_half, &Message::Pong { id }).await {
                        break DisconnectReason::ConnectionLost(e);
                    }
                }
                Some(Ok(Message::Pong { id })) => {
                    last_received = Instant::now();
                    if let Some((sent_id, sent_at)) = pending_ping {
                        if sent_id == id {
                            on_event(ConnectionEvent::Rtt(sent_at.elapsed()));
                            pending_ping = None;
                        }
                    }
                }
                Some(Ok(Message::Bye)) => break DisconnectReason::PeerLeft,
                // Qualquer outra mensagem é entregue ao programa
                Some(Ok(other)) => {
                    last_received = Instant::now();
                    on_event(ConnectionEvent::Message(other));
                }
                Some(Err(e)) => break DisconnectReason::ConnectionLost(e),
                None => break DisconnectReason::ConnectionLost(io::ErrorKind::UnexpectedEof.into()),
            },

            // 2) Hora de mandar um Ping (e checar se o outro lado sumiu)
            _ = ticker.tick() => {
                if last_received.elapsed() > HEARTBEAT_TIMEOUT {
                    break DisconnectReason::Timeout;
                }
                next_id += 1;
                pending_ping = Some((next_id, Instant::now()));
                if let Err(e) = write_message(&mut write_half, &Message::Ping { id: next_id }).await {
                    break DisconnectReason::ConnectionLost(e);
                }
            },

            // 3) O programa quer enviar uma mensagem ao outro lado
            outgoing_msg = outgoing.recv(), if !outgoing_closed => match outgoing_msg {
                // Vídeo: cada quadro no seu stream (em segundo plano, não segura o laço)
                Some(Message::Video(frame)) => media_out.send_video(frame),
                // Som: num datagrama; se não couber, vai pelo stream confiável
                Some(Message::Audio(frame)) => {
                    if let Some(frame) = media_out.send_audio(frame) {
                        if let Err(e) = write_message(&mut write_half, &Message::Audio(frame)).await {
                            break DisconnectReason::ConnectionLost(e);
                        }
                    }
                }
                Some(message) => {
                    if let Err(e) = write_message(&mut write_half, &message).await {
                        break DisconnectReason::ConnectionLost(e);
                    }
                }
                // Ninguém mais pode enviar: desliga esta opção do select!
                None => outgoing_closed = true,
            },

            // 4) Chegou vídeo ou som por fora do stream confiável: põe em ordem e entrega
            arrival = media_rx.recv(), if !media_closed => {
                last_received = Instant::now();
                let now = Instant::now();
                match arrival {
                    Some(Arrival::Video(seq, frame)) => {
                        for frame in video_order.push(seq, Some(frame), now) {
                            on_event(ConnectionEvent::Message(Message::Video(frame)));
                        }
                    }
                    Some(Arrival::VideoLost(seq)) => {
                        for frame in video_order.push(seq, None, now) {
                            on_event(ConnectionEvent::Message(Message::Video(frame)));
                        }
                    }
                    Some(Arrival::Audio(seq, frame)) => {
                        for frame in audio_order.push(seq, frame) {
                            on_event(ConnectionEvent::Message(Message::Audio(frame)));
                        }
                    }
                    // As tarefas de recepção acabaram (a conexão fechou): desliga esta opção
                    None => media_closed = true,
                }
            },

            // 5) Um quadro que falta demais é dado por perdido; perdeu algo = pede keyframe
            _ = media_ticker.tick() => {
                let now = Instant::now();
                for frame in video_order.poll(now, media::gap_wait(connection.rtt())) {
                    on_event(ConnectionEvent::Message(Message::Video(frame)));
                }

                let since_last = last_keyframe_request.map(|at| now.duration_since(at));
                let lost = video_order.take_lost();
                let request = (lost && since_last.map_or(true, |t| t >= KEYFRAME_REQUEST_INTERVAL))
                    || (video_order.waiting_keyframe()
                        && since_last.map_or(true, |t| t >= KEYFRAME_RETRY_INTERVAL));
                if request {
                    last_keyframe_request = Some(now);
                    if let Err(e) = write_message(&mut write_half, &Message::KeyframeRequest).await {
                        break DisconnectReason::ConnectionLost(e);
                    }
                }
            },

            // 6) O programa está sendo encerrado: avisa com Bye
            _ = shutdown.changed() => {
                let _ = write_message(&mut write_half, &Message::Bye).await;
                break DisconnectReason::LocalExit;
            },
        }
    };

    reader.abort();
    reason
}
