//! The local HTTP API, served under `/api`.

mod health;

use axum::Router;

pub use health::PROTOCOL;

pub(crate) fn router() -> Router {
    Router::new().merge(health::router())
}
