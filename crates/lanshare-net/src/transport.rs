//! Transporte QUIC (quinn): a conexão vai por UDP, com entrega confiável e criptografia TLS 1.3.
//!
//! Cada conexão (sala ou transmissão) tem um stream bidirecional confiável, que se comporta como
//! o TCP de antes: `Link` implementa AsyncRead/AsyncWrite, então read_message/write_message
//! continuam iguais. O vídeo e o som vão por fora (streams descartáveis e datagramas: media.rs).
//!
//! As portas abertas são dual-stack: aceitam IPv4 (LAN, Radmin, Hamachi) e IPv6 (conexão direta
//! pela internet) ao mesmo tempo. Endereços IPv4 que chegam pelo IPv6 (::ffff:a.b.c.d) são
//! convertidos de volta para IPv4.
//!
//! Quem abre a porta (Host ou transmissor) gera um certificado autoassinado ao abrir o app.
//! Quem conecta aceita qualquer certificado: o tráfego fica criptografado, mas ainda não há
//! conferência de identidade (isso entra junto com a conexão direta pela internet).

use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{
    ClientConfig, Endpoint, EndpointConfig, IdleTimeout, ServerConfig, TokioRuntime,
    TransportConfig, VarInt,
};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{self, CryptoProvider};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use socket2::{Domain, Protocol, Socket, Type};
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::runtime::Handle;

/// Identifica o protocolo no TLS. Fica fixo: a versão é conferida no Hello (dá recusa com motivo).
const ALPN: &[u8] = b"lanshare";

/// Nome no certificado (quem conecta não confere, mas o TLS exige um).
const SERVER_NAME: &str = "lanshare";

/// Sem receber nada por este tempo, o QUIC fecha a conexão.
/// Maior que o HEARTBEAT_TIMEOUT: quem detecta a queda primeiro é o Ping/Pong (motivo "timeout").
const IDLE_TIMEOUT: Duration = Duration::from_secs(10);

/// Tempo para a conexão aceita terminar o handshake e abrir o stream.
const ESTABLISH_TIMEOUT: Duration = Duration::from_secs(10);

/// Ao fechar, espera até este tempo o outro lado confirmar o que ainda estava a caminho (ex.: Bye).
const CLOSE_LINGER: Duration = Duration::from_secs(3);

/// Quanto pode estar enviado e ainda sem confirmação. Pequeno de propósito: se a rede não dá
/// conta, a escrita espera e a fila de cada espectador cresce (é assim que o servidor percebe
/// o atraso e descarta vídeo). Com o padrão do quinn (10 MB) o atraso ficaria escondido.
const SEND_WINDOW: u64 = 1024 * 1024;

/// Quanto um stream pode receber sem o programa ler (um keyframe grande cabe com folga).
const STREAM_RECEIVE_WINDOW: u32 = 4 * 1024 * 1024;

/// Streams de vídeo abertos ao mesmo tempo (um por quadro; os velhos são fechados em ~1 s).
const MAX_VIDEO_STREAMS: u32 = 512;

/// Prioridade do stream confiável: sala, Ping/Pong e pedidos passam na frente do vídeo.
const CONTROL_PRIORITY: i32 = i32::MAX;

/// Uma conexão QUIC com o seu stream confiável (o vídeo e o som de uma transmissão vão por
/// fora dele: media.rs). Ao ser descartada, termina o envio,
/// espera o outro lado confirmar e fecha.
pub struct Link {
    endpoint: Endpoint,
    connection: quinn::Connection,
    send: Option<quinn::SendStream>,
    recv: quinn::RecvStream,
}

impl Link {
    fn new(
        endpoint: Endpoint,
        connection: quinn::Connection,
        send: quinn::SendStream,
        recv: quinn::RecvStream,
    ) -> Self {
        let _ = send.set_priority(CONTROL_PRIORITY);
        Self {
            endpoint,
            connection,
            send: Some(send),
            recv,
        }
    }

    /// Endereço do outro lado.
    pub fn remote_address(&self) -> SocketAddr {
        canonical(self.connection.remote_address())
    }

    /// A conexão QUIC (para os caminhos não confiáveis de vídeo e áudio).
    pub fn connection(&self) -> &quinn::Connection {
        &self.connection
    }

    /// Ping desta conexão, medido pelo próprio QUIC (continua valendo depois que o Link
    /// vai para o run_connection).
    pub fn rtt_probe(&self) -> RttProbe {
        RttProbe(self.connection.clone())
    }
}

/// Lê o ping (RTT) de uma conexão a qualquer momento. O QUIC mede em todo pacote confirmado,
/// então o valor acompanha a rede quase em tempo real (já suavizado).
#[derive(Clone)]
pub struct RttProbe(quinn::Connection);

impl RttProbe {
    pub fn rtt(&self) -> Duration {
        self.0.rtt()
    }
}

impl AsyncRead for Link {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        AsyncRead::poll_read(Pin::new(&mut self.get_mut().recv), cx, buf)
    }
}

impl AsyncWrite for Link {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut().send.as_mut() {
            Some(send) => AsyncWrite::poll_write(Pin::new(send), cx, buf),
            None => Poll::Ready(Err(io::ErrorKind::NotConnected.into())),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut().send.as_mut() {
            Some(send) => AsyncWrite::poll_flush(Pin::new(send), cx),
            None => Poll::Ready(Ok(())),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut().send.as_mut() {
            Some(send) => AsyncWrite::poll_shutdown(Pin::new(send), cx),
            None => Poll::Ready(Ok(())),
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let Some(mut send) = self.send.take() else {
            return;
        };
        let connection = self.connection.clone();
        let endpoint = self.endpoint.clone();

        // Fechar na hora jogaria fora o que ainda não chegou (ex.: o Bye ou um Rejected)
        match Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn(async move {
                    let _ = send.finish();
                    let _ = tokio::time::timeout(CLOSE_LINGER, send.stopped()).await;
                    connection.close(VarInt::from_u32(0), b"bye");
                    drop(endpoint);
                });
            }
            Err(_) => connection.close(VarInt::from_u32(0), b"bye"),
        }
    }
}

/// Porta aberta esperando conexões (sala do Host ou servidor de transmissão).
pub struct Listener {
    endpoint: Endpoint,
}

impl Listener {
    /// Abre a porta UDP. Precisa ser chamado dentro do runtime do tokio.
    pub fn bind(addr: SocketAddr) -> io::Result<Self> {
        let endpoint = Endpoint::server(server_config()?, addr)?;
        Ok(Self { endpoint })
    }

    /// Abre a porta UDP em IPv6 e IPv4 ao mesmo tempo (`port` 0 = o Windows escolhe).
    /// Sem IPv6 neste PC, abre só em IPv4. Precisa ser chamado dentro do runtime do tokio.
    pub fn bind_dual_stack(port: u16) -> io::Result<Self> {
        let socket = match dual_stack_udp(port) {
            Ok(socket) => socket,
            Err(_) => return Self::bind((Ipv4Addr::UNSPECIFIED, port).into()),
        };
        let endpoint = Endpoint::new(
            EndpointConfig::default(),
            Some(server_config()?),
            socket,
            Arc::new(TokioRuntime),
        )?;
        Ok(Self { endpoint })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.endpoint.local_addr()
    }

    /// Próxima conexão chegando. None = a porta foi fechada.
    pub async fn accept(&self) -> Option<Incoming> {
        let incoming = self.endpoint.accept().await?;
        Some(Incoming {
            incoming,
            endpoint: self.endpoint.clone(),
        })
    }

    /// Recusa conexões novas (as que já existem continuam).
    pub fn stop_accepting(&self) {
        self.endpoint.set_server_config(None);
    }
}

/// Uma conexão chegando, ainda sem handshake.
pub struct Incoming {
    incoming: quinn::Incoming,
    endpoint: Endpoint,
}

impl Incoming {
    pub fn remote_address(&self) -> SocketAddr {
        canonical(self.incoming.remote_address())
    }

    /// Termina o handshake (TLS) e espera o stream que quem conectou abre.
    pub async fn establish(self) -> io::Result<Link> {
        let Self { incoming, endpoint } = self;

        let establish = async move {
            let connection = incoming.await.map_err(io::Error::from)?;
            let (send, recv) = connection.accept_bi().await.map_err(io::Error::from)?;
            Ok(Link::new(endpoint, connection, send, recv))
        };

        tokio::time::timeout(ESTABLISH_TIMEOUT, establish)
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "handshake QUIC demorou demais"))?
    }
}

/// Conecta em `addr` e abre o stream confiável.
/// Quem conecta deve mandar a primeira mensagem logo (o outro lado só vê o stream quando chega algo).
pub async fn connect(addr: SocketAddr) -> io::Result<Link> {
    let bind: SocketAddr = if addr.is_ipv6() {
        (Ipv6Addr::UNSPECIFIED, 0).into()
    } else {
        (Ipv4Addr::UNSPECIFIED, 0).into()
    };

    let mut endpoint = Endpoint::client(bind)?;
    endpoint.set_default_client_config(client_config()?);

    let connection = endpoint
        .connect(addr, SERVER_NAME)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?
        .await
        .map_err(io::Error::from)?;
    let (send, recv) = connection.open_bi().await.map_err(io::Error::from)?;

    Ok(Link::new(endpoint, connection, send, recv))
}

/// Uma porta TCP em IPv6 e IPv4 ao mesmo tempo (sem IPv6 neste PC, só IPv4).
/// Devolve o listener do std já em modo não bloqueante (para o `TcpListener::from_std` do tokio).
pub fn bind_tcp_dual_stack(port: u16) -> io::Result<std::net::TcpListener> {
    let listener = match dual_stack_socket(Type::STREAM, Protocol::TCP, port) {
        Ok(socket) => {
            socket.listen(128)?;
            std::net::TcpListener::from(socket)
        }
        Err(_) => std::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?,
    };
    listener.set_nonblocking(true)?;
    Ok(listener)
}

fn dual_stack_udp(port: u16) -> io::Result<std::net::UdpSocket> {
    let socket = dual_stack_socket(Type::DGRAM, Protocol::UDP, port)?;
    let socket = std::net::UdpSocket::from(socket);
    socket.set_nonblocking(true)?;
    Ok(socket)
}

/// Socket IPv6 que também aceita IPv4 (no Windows o padrão é só IPv6: precisa desligar).
fn dual_stack_socket(kind: Type, protocol: Protocol, port: u16) -> io::Result<Socket> {
    let socket = Socket::new(Domain::IPV6, kind, Some(protocol))?;
    socket.set_only_v6(false)?;
    let addr: SocketAddr = (Ipv6Addr::UNSPECIFIED, port).into();
    socket.bind(&addr.into())?;
    Ok(socket)
}

/// IPv4 que chegou por um socket IPv6 (::ffff:a.b.c.d) volta a ser IPv4.
fn canonical(addr: SocketAddr) -> SocketAddr {
    SocketAddr::new(addr.ip().to_canonical(), addr.port())
}

/// Transforma "ip:porta" (ou "nome:porta") em endereço.
pub async fn resolve(address: &str) -> io::Result<SocketAddr> {
    tokio::net::lookup_host(address)
        .await?
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "endereço não encontrado"))
}

fn tls_error(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::Other, format!("TLS: {error}"))
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(crypto::ring::default_provider())
}

fn transport_config() -> TransportConfig {
    let mut config = TransportConfig::default();
    config.max_idle_timeout(IdleTimeout::try_from(IDLE_TIMEOUT).ok());
    config.send_window(SEND_WINDOW);
    config.stream_receive_window(VarInt::from_u32(STREAM_RECEIVE_WINDOW));
    config.max_concurrent_uni_streams(VarInt::from_u32(MAX_VIDEO_STREAMS));
    config.datagram_send_buffer_size(crate::media::DATAGRAM_SEND_BUFFER);
    config
}

/// Certificado autoassinado deste app (gerado uma vez, na primeira porta aberta).
struct Identity {
    cert: CertificateDer<'static>,
    key: Vec<u8>,
}

fn identity() -> io::Result<&'static Identity> {
    static IDENTITY: OnceLock<Identity> = OnceLock::new();

    if let Some(identity) = IDENTITY.get() {
        return Ok(identity);
    }

    let generated = rcgen::generate_simple_self_signed(vec![SERVER_NAME.to_string()])
        .map_err(tls_error)?;
    let _ = IDENTITY.set(Identity {
        cert: generated.cert.der().clone(),
        key: generated.key_pair.serialize_der(),
    });

    Ok(IDENTITY.get().expect("o certificado acabou de ser guardado"))
}

fn server_config() -> io::Result<ServerConfig> {
    let identity = identity()?;
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key.clone()));

    let mut tls = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(tls_error)?
        .with_no_client_auth()
        .with_single_cert(vec![identity.cert.clone()], key)
        .map_err(tls_error)?;
    tls.alpn_protocols = vec![ALPN.to_vec()];

    let crypto = QuicServerConfig::try_from(tls).map_err(tls_error)?;
    let mut config = ServerConfig::with_crypto(Arc::new(crypto));
    config.transport_config(Arc::new(transport_config()));
    Ok(config)
}

fn client_config() -> io::Result<ClientConfig> {
    let provider = provider();

    let mut tls = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(tls_error)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptSelfSigned(provider)))
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN.to_vec()];

    let crypto = QuicClientConfig::try_from(tls).map_err(tls_error)?;
    let mut config = ClientConfig::new(Arc::new(crypto));
    config.transport_config(Arc::new(transport_config()));
    Ok(config)
}

/// Aceita o certificado autoassinado de quem abriu a porta.
/// As assinaturas do handshake continuam sendo conferidas (a criptografia é de verdade).
#[derive(Debug)]
struct AcceptSelfSigned(Arc<CryptoProvider>);

impl ServerCertVerifier for AcceptSelfSigned {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    // Porta dual-stack: o mesmo servidor atende por IPv4 e por IPv6 (se o PC tiver IPv6).
    #[tokio::test]
    async fn porta_dual_stack_aceita_ipv4() {
        let listener = Listener::bind_dual_stack(0).unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = tokio::spawn(async move {
            let incoming = listener.accept().await.unwrap();
            // O endereço de quem chegou por IPv4 aparece como IPv4 (não ::ffff:...)
            assert!(incoming.remote_address().is_ipv4());
            let mut link = incoming.establish().await.unwrap();
            let _ = link.read_u8().await;
        });

        let mut link = connect((Ipv4Addr::LOCALHOST, port).into()).await.unwrap();
        link.write_all(b"x").await.unwrap();
        link.flush().await.unwrap();
        drop(link);
        server.await.unwrap();
    }

    // Conecta pela porta QUIC local, manda bytes nos dois sentidos e confere que chegam iguais.
    #[tokio::test]
    async fn link_quic_leva_bytes_nos_dois_sentidos() {
        let listener = Listener::bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let incoming = listener.accept().await.unwrap();
            let mut link = incoming.establish().await.unwrap();
            let mut buffer = [0u8; 5];
            link.read_exact(&mut buffer).await.unwrap();
            assert_eq!(&buffer, b"hello");
            link.write_all(b"world").await.unwrap();
            link.flush().await.unwrap();
            // Segura a conexão até o outro lado ler
            let _ = link.read_u8().await;
        });

        let mut link = connect(addr).await.unwrap();
        link.write_all(b"hello").await.unwrap();
        link.flush().await.unwrap();

        let mut buffer = [0u8; 5];
        link.read_exact(&mut buffer).await.unwrap();
        assert_eq!(&buffer, b"world");

        drop(link);
        server.await.unwrap();
    }
}
