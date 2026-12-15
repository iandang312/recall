//! `GET /api/health`: is the core running, and which version is it?
//!
//! Used by the adapter (to decide whether to start the core, and to check it
//! speaks the same protocol), the terminal indicator and the console.

use axum::{Json, Router, routing::get};
use serde::Serialize;

/// Version of the adapter <-> core protocol. Bump it on incompatible changes,
/// so an adapter and core that were updated separately can detect a mismatch.
pub const PROTOCOL: u32 = 1;

#[derive(Serialize)]
struct Health {
    status: &'static str,
    version: &'static str,
    protocol: u32,
}

/// Generic over the app's state, since health needs none of it.
pub(crate) fn router<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route("/health", get(get_health))
}

async fn get_health() -> Json<Health> {
    Json(Health {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        protocol: PROTOCOL,
    })
}
