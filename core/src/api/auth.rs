//! Bearer-token check, applied to every route except the public ones.
//!
//! The token lives in `core.json`, which only the local user can read, so holding
//! it proves the caller is the user's adapter and not some other local program.

use std::hint::black_box;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, header::AUTHORIZATION};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::error::ApiError;
use crate::AppState;

/// Middleware: lets a request through only with `Authorization: Bearer <token>`
/// matching the core's token; otherwise answers `401` without running the handler.
pub(crate) async fn require_token(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    if has_valid_token(request.headers(), &state.token) {
        next.run(request).await
    } else {
        ApiError::unauthorized().into_response()
    }
}

/// True when the header is exactly `Bearer <token>`: the scheme is case-sensitive and
/// a single space separates it from the token, so anything looser is rejected.
fn has_valid_token(headers: &HeaderMap, token: &str) -> bool {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|presented| constant_time_eq(presented.as_bytes(), token.as_bytes()))
}

/// Compares two byte strings without stopping at the first difference, so the time
/// taken doesn't reveal how much of a guessed token was right. It ORs together the
/// XOR of every byte pair (zero only if all match), and `black_box` keeps the optimizer
/// from turning that fold into an early exit.
///
/// Best effort: the compiler gives no guarantee that it keeps this branch-free. That
/// is acceptable here, since the only callers are other programs on the same machine.
///
/// The length check may return early: it only reveals the token's length, which is
/// fixed and not secret.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let differences = black_box(a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)));
    differences == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_bytes_match() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn different_bytes_do_not_match() {
        assert!(!constant_time_eq(b"secret", b"secreT"));
        assert!(!constant_time_eq(b"Xecret", b"secret"));
    }

    #[test]
    fn different_lengths_do_not_match() {
        assert!(!constant_time_eq(b"secret", b"secre"));
        assert!(!constant_time_eq(b"", b"secret"));
    }
}
