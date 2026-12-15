//! The local HTTP API, served under `/api`.
//!
//! Every route needs the bearer token except the public ones listed in [`router`].

mod auth;
mod error;
mod health;
mod sessions;

use axum::Router;
use axum::middleware::from_fn_with_state;

use crate::AppState;

pub use health::PROTOCOL;

/// All API routes, split into a public part and a protected part.
///
/// Auth is applied once, to the whole protected part, so a new route is protected
/// by default: it has to be added to the public part on purpose to be reachable
/// without the token. Only health is public, so adapters can probe for the core.
/// `route_layer` (not `layer`) runs the check only for requests that match a
/// protected route, so unknown paths still get a plain 404.
pub(crate) fn router(state: AppState) -> Router<AppState> {
    let public = health::router();
    let protected = sessions::router();

    let protected = protected.route_layer(from_fn_with_state(state, auth::require_token));

    Router::new().merge(public).merge(protected)
}
