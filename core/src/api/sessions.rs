//! Session registration routes.
//!
//! Adapters call `start` when a Claude Code session opens and `end` when it closes;
//! the console and the core itself read the list. Auth is not applied here: the
//! parent module wraps these routes, so they are protected by default.

use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;

use super::error::ApiError;
use crate::AppState;
use crate::sessions::{Registration, Session, is_valid_session_id};

/// Response to `start`: the registered session and whether this call created it.
#[derive(Serialize)]
struct Started {
    session: Session,
    /// False when the session was already registered and was only refreshed.
    created: bool,
    /// The count when this response was built, so it can include a concurrent
    /// request's change.
    active_sessions: usize,
}

/// Response to `end`: whether a session was removed.
#[derive(Serialize)]
struct Ended {
    /// False when the id was not registered; that is not an error.
    removed: bool,
    /// The count when this response was built, so it can include a concurrent
    /// request's change.
    active_sessions: usize,
}

/// Response to `list`: every open session, in the order they joined.
#[derive(Serialize)]
struct SessionList {
    /// Front to back; the front session owns the core.
    sessions: Vec<Session>,
}

/// A session id taken from the `{id}` path segment and checked to be valid.
///
/// As an extractor it rejects a bad id before any later extractor runs, so the id
/// is checked before the request body is read, and both handlers share one check.
/// Any path problem (such as undecodable percent-escapes) is also a bad id.
struct SessionId(String);

impl<S: Send + Sync> FromRequestParts<S> for SessionId {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        let Path(id) = Path::<String>::from_request_parts(parts, state)
            .await
            .map_err(|_| ApiError::invalid_session_id())?;

        if is_valid_session_id(&id) {
            Ok(SessionId(id))
        } else {
            Err(ApiError::invalid_session_id())
        }
    }
}

/// `POST /sessions/{id}/start`, `POST /sessions/{id}/end` and `GET /sessions`.
///
/// Does not apply auth itself; the caller layers it over the whole protected set.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/sessions", get(list_sessions))
        .route("/sessions/{id}/start", post(start_session))
        .route("/sessions/{id}/end", post(end_session))
}

/// Registers a session (or refreshes it, keeping its place in the queue).
///
/// `SessionId` comes before `Json` on purpose: extractors run in argument order and
/// only the last may consume the body, so a bad id is reported before the body is read.
async fn start_session(
    State(state): State<AppState>,
    SessionId(id): SessionId,
    Json(registration): Json<Registration>,
) -> Json<Started> {
    let (session, created) = state.registry.register(&id, registration);
    Json(Started {
        session,
        created,
        active_sessions: state.registry.len(),
    })
}

/// Unregisters a session; an unknown id is not an error, so adapters can retry safely.
async fn end_session(State(state): State<AppState>, SessionId(id): SessionId) -> Json<Ended> {
    let removed = state.registry.unregister(&id);
    Json(Ended {
        removed,
        active_sessions: state.registry.len(),
    })
}

/// Lists open sessions front to back.
async fn list_sessions(State(state): State<AppState>) -> Json<SessionList> {
    Json(SessionList {
        sessions: state.registry.list(),
    })
}
