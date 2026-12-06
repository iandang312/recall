use std::io;
use std::net::{Ipv4Addr, SocketAddr};

/// The console's dev proxy expects this port (see `frontend/.env.example`).
const DEFAULT_PORT: u16 = 8000;

#[tokio::main]
async fn main() -> io::Result<()> {
    // Local-only (D6): listen on 127.0.0.1, never on 0.0.0.0, so nothing
    // outside this machine can reach the core.
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port_from_env()?));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("Recall core listening on http://{addr}");

    axum::serve(listener, recall::app()).await
}

/// Reads `PORT`, falling back to [`DEFAULT_PORT`] when it isn't set.
fn port_from_env() -> io::Result<u16> {
    match std::env::var("PORT") {
        Ok(value) => value.parse().map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("PORT must be a number from 0 to 65535, got {value:?}"),
            )
        }),
        Err(_) => Ok(DEFAULT_PORT),
    }
}
