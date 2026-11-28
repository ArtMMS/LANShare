//! lanshare-net: cuida da conexão entre Host e Client depois do handshake.

pub mod connection;
mod media;
pub mod transport;

// Atalhos, para usar "lanshare_net::run_connection" direto.
pub use connection::{run_connection, ConnectionEvent, DisconnectReason};
pub use transport::{connect, resolve, Incoming, Link, Listener, RttProbe};
