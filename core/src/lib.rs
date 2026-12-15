//! Recall's core: the local server behind the adapter and the console.

mod api;
pub mod config;
pub mod instance;
pub mod lifecycle;
pub mod sessions;

use std::future::{Future, IntoFuture, pending};
use std::io;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::time::sleep;

pub use api::PROTOCOL;
use config::Config;
use instance::{Acquire, CoreInfo, Instance};
use sessions::Registry;

/// What every request handler can reach. Cloning is cheap: clones share the registry.
#[derive(Clone)]
pub struct AppState {
    pub registry: Registry,
    /// The secret every route except health requires (see `core.json`).
    pub token: Arc<str>,
}

impl AppState {
    /// A fresh state with an empty registry.
    pub fn new(token: impl Into<Arc<str>>) -> AppState {
        AppState {
            registry: Registry::new(),
            token: token.into(),
        }
    }
}

/// Builds the app: every route the core serves.
pub fn app(state: AppState) -> Router {
    Router::new()
        .nest("/api", api::router(state.clone()))
        .with_state(state)
}

/// How long requests already in flight get to finish once the core decides to stop.
/// A stuck or half-open connection must not keep the core alive (with `core.json`
/// published and the lock held) forever, so after this the core stops anyway.
pub const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Runs the core: become the one instance, publish `core.json`, serve, then clean up
/// on Ctrl+C (or SIGTERM on Unix) or once no session has been open for the grace period.
///
/// The lock is taken first, so a second core never touches the port or `core.json`.
/// Once shutdown begins, in-flight requests get up to [`DRAIN_TIMEOUT`]; anything still
/// open after that is left to end with the process. On every exit path, including
/// errors, dropping the instance removes `core.json` and frees the lock; it's dropped
/// explicitly before "stopped" is printed, so the message is only shown once that's done.
pub async fn run(config: Config) -> io::Result<()> {
    let instance = match Instance::acquire(&config.data_dir)? {
        Acquire::Acquired(instance) => instance,
        Acquire::AlreadyRunning(info) => {
            print_already_running(info.as_ref());
            return Ok(());
        }
    };

    let listener = bind_localhost(config.port).await?;
    let port = listener.local_addr()?.port();

    let token = instance::new_token();
    publish_core_info(&instance, port, &token)?;

    let state = AppState::new(token);
    let idle = lifecycle::idle_exit(state.registry.subscribe(), config.exit_grace);

    println!("Recall core listening on http://127.0.0.1:{port}");

    let stopping = Arc::new(Notify::new());
    let serve = axum::serve(listener, app(state))
        .with_graceful_shutdown(shutdown_signal(idle, Arc::clone(&stopping)))
        .into_future();

    tokio::select! {
        result = serve => result?,
        () = drain_deadline(&stopping) => println!("Recall core stopping with requests still open"),
    }

    drop(instance);
    println!("Recall core stopped");
    Ok(())
}

/// Binds the loopback address only (never all interfaces), with an error that says which port.
async fn bind_localhost(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|err| {
            io::Error::new(
                err.kind(),
                format!("could not listen on 127.0.0.1:{port}: {err}"),
            )
        })
}

/// Tells the user another core already owns this machine, and where it listens if known.
fn print_already_running(info: Option<&CoreInfo>) {
    match info {
        Some(info) => println!("Recall core already running on port {}", info.port),
        None => println!("Recall core already running"),
    }
}

/// Writes `core.json` so adapters can find this core and authenticate to it.
fn publish_core_info(instance: &Instance, port: u16, token: &str) -> io::Result<()> {
    instance.publish(&CoreInfo {
        port,
        pid: std::process::id(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        protocol: PROTOCOL,
        token: token.to_string(),
        started_at: unix_now(),
    })
}

/// The current time as Unix seconds, the format `core.json` uses; 0 if the clock is
/// set before 1970, which isn't worth failing over.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Resolves when the core should stop: Ctrl+C, SIGTERM (Unix), or `idle` (no sessions
/// for the grace period). Announces on `stopping` so `run` can start the drain deadline.
///
/// axum runs this in a task of its own, so it signals `run` through a shared [`Notify`]
/// rather than a borrow; `notify_one` stores a permit, so the order doesn't matter.
/// `idle`'s grace timer starts when this is first polled, right as serving begins.
async fn shutdown_signal(idle: impl Future<Output = ()>, stopping: Arc<Notify>) {
    tokio::select! {
        () = ctrl_c() => {}
        () = terminate() => {}
        () = idle => {}
    }
    stopping.notify_one();
}

/// Resolves once shutdown has begun and `DRAIN_TIMEOUT` has passed since.
async fn drain_deadline(stopping: &Notify) {
    stopping.notified().await;
    sleep(DRAIN_TIMEOUT).await;
}

/// Resolves on Ctrl+C. Without a console it can fail; that must not shut the core down,
/// so a failure means "Ctrl+C never arrives".
async fn ctrl_c() {
    if tokio::signal::ctrl_c().await.is_err() {
        pending::<()>().await;
    }
}

/// Resolves on SIGTERM, which is how service managers and `kill` ask a process to stop.
/// If the handler cannot be installed, it never fires, like a failed Ctrl+C.
#[cfg(unix)]
async fn terminate() {
    use tokio::signal::unix::{SignalKind, signal};

    if let Ok(mut sigterm) = signal(SignalKind::terminate())
        && sigterm.recv().await.is_some()
    {
        return;
    }
    pending::<()>().await;
}

/// Windows has no SIGTERM; Ctrl+C is the only interrupt there.
#[cfg(not(unix))]
async fn terminate() {
    pending::<()>().await;
}
