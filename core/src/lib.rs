//! Recall's core: the local server behind the adapter and the console.

mod api;

use axum::Router;

pub use api::PROTOCOL;

/// Builds the app: every route the core serves.
pub fn app() -> Router {
    Router::new().nest("/api", api::router())
}
