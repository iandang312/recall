//! The one error shape every API route returns: a status code and `{"error": "<message>"}`.

use axum::Json;
use axum::http::header::WWW_AUTHENTICATE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// An error response. The message is a `&'static str`, so it is always a fixed string
/// written in this crate and can never carry request data such as the token.
#[derive(Debug)]
pub(crate) struct ApiError {
    status: StatusCode,
    message: &'static str,
}

/// The JSON body of an error response.
#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
}

impl ApiError {
    /// `401`: the bearer token is missing or wrong.
    pub(crate) fn unauthorized() -> ApiError {
        ApiError {
            status: StatusCode::UNAUTHORIZED,
            message: "missing or invalid token",
        }
    }

    /// `400`: the session id in the path is not a valid id.
    pub(crate) fn invalid_session_id() -> ApiError {
        ApiError {
            status: StatusCode::BAD_REQUEST,
            message: "invalid session id",
        }
    }
}

/// JSON `{"error": message}`. A `401` also carries `WWW-Authenticate: Bearer`, which
/// HTTP requires to name the expected scheme; adding it here means no 401 can lack it.
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(ErrorBody {
            error: self.message,
        });
        let mut response = (self.status, body).into_response();
        if self.status == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}
