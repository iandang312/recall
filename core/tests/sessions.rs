//! The session API end to end: requests go through `recall::app`, like a real client's would.

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt;
use recall::AppState;
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "test-token";

fn state() -> AppState {
    AppState::new(TOKEN)
}

/// The `Authorization` header value a correct client sends.
fn bearer() -> String {
    format!("Bearer {TOKEN}")
}

/// Everything a response carries that the tests look at. The body is kept as raw text so
/// a non-JSON body (such as axum's plain-text rejections) is never silently turned into `null`.
struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    text: String,
}

impl Reply {
    /// The body as JSON: `Null` if empty, and a panic (showing the text) if it is not JSON.
    fn json(&self) -> Value {
        if self.text.is_empty() {
            return Value::Null;
        }
        serde_json::from_str(&self.text)
            .unwrap_or_else(|err| panic!("body is not JSON ({err}): {}", self.text))
    }
}

/// Sends one request with exactly the given headers and raw body text. `app` is built
/// per request; clones of the state share one registry.
async fn send_raw(
    state: &AppState,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Reply {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }

    let response = recall::app(state.clone())
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();

    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    Reply {
        status,
        headers,
        text: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// Sends one request and returns the full reply. `authorization` is the raw header
/// value, or `None` to send no header; a `body` is sent as JSON.
async fn reply(
    state: &AppState,
    method: Method,
    uri: &str,
    authorization: Option<&str>,
    body: Option<Value>,
) -> Reply {
    let mut headers = Vec::new();
    if let Some(value) = authorization {
        headers.push(("authorization", value));
    }
    let text = match body {
        Some(json) => {
            headers.push(("content-type", "application/json"));
            json.to_string()
        }
        None => String::new(),
    };
    send_raw(state, method, uri, &headers, &text).await
}

/// The same, returning just the status and the JSON body (`Null` if the body is empty).
async fn send(
    state: &AppState,
    method: Method,
    uri: &str,
    authorization: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let reply = reply(state, method, uri, authorization, body).await;
    (reply.status, reply.json())
}

/// The same, with the correct token.
async fn authed(
    state: &AppState,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    send(state, method, uri, Some(&bearer()), body).await
}

/// A request with the correct token and a raw (possibly malformed) body; `content_type`
/// is sent only when given.
async fn authed_raw(state: &AppState, uri: &str, content_type: Option<&str>, body: &str) -> Reply {
    let bearer = bearer();
    let mut headers = vec![("authorization", bearer.as_str())];
    if let Some(content_type) = content_type {
        headers.push(("content-type", content_type));
    }
    send_raw(state, Method::POST, uri, &headers, body).await
}

async fn start(state: &AppState, id: &str) -> (StatusCode, Value) {
    let registration = json!({ "harness": "claude-code" });
    authed(
        state,
        Method::POST,
        &format!("/api/sessions/{id}/start"),
        Some(registration),
    )
    .await
}

async fn end(state: &AppState, id: &str) -> (StatusCode, Value) {
    authed(
        state,
        Method::POST,
        &format!("/api/sessions/{id}/end"),
        None,
    )
    .await
}

async fn listed_ids(state: &AppState) -> Vec<String> {
    let (status, body) = authed(state, Method::GET, "/api/sessions", None).await;
    assert_eq!(status, StatusCode::OK);
    body["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|session| session["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn start_registers_a_session_and_reports_created() {
    let state = state();
    let registration = json!({
        "harness": "claude-code",
        "harness_version": "2.1.337",
        "cwd": "C:\\work"
    });

    let (status, body) = authed(
        &state,
        Method::POST,
        "/api/sessions/abc-123/start",
        Some(registration),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["created"], true);
    assert_eq!(body["active_sessions"], 1);
    assert_eq!(body["session"]["id"], "abc-123");
    assert_eq!(body["session"]["harness"], "claude-code");
    assert_eq!(body["session"]["harness_version"], "2.1.337");
    assert_eq!(body["session"]["cwd"], "C:\\work");
    assert!(body["session"]["registered_at"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn optional_registration_fields_come_back_null() {
    let state = state();

    let (_, body) = start(&state, "a").await;

    assert_eq!(body["session"]["harness_version"], Value::Null);
    assert_eq!(body["session"]["cwd"], Value::Null);
}

/// axum's own JSON rejections: the start route adds no error handling of its own.
#[tokio::test]
async fn start_with_a_wrong_shaped_body_is_422() {
    let state = state();

    let reply = authed_raw(
        &state,
        "/api/sessions/a/start",
        Some("application/json"),
        r#"{ "cwd": "C:\\work" }"#,
    )
    .await;

    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(state.registry.is_empty());
}

#[tokio::test]
async fn start_with_malformed_json_is_400() {
    let state = state();

    let reply = authed_raw(
        &state,
        "/api/sessions/a/start",
        Some("application/json"),
        "{ not json",
    )
    .await;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert!(state.registry.is_empty());
}

#[tokio::test]
async fn start_without_a_content_type_is_415() {
    let state = state();

    let reply = authed_raw(&state, "/api/sessions/a/start", None, r#"{"harness":"x"}"#).await;

    assert_eq!(reply.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert!(state.registry.is_empty());
}

#[tokio::test]
async fn start_twice_keeps_queue_position_and_reports_not_created() {
    let state = state();
    start(&state, "a").await;
    start(&state, "b").await;

    let (status, body) = start(&state, "a").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["created"], false);
    assert_eq!(body["active_sessions"], 2);
    assert_eq!(listed_ids(&state).await, ["a", "b"]);
}

#[tokio::test]
async fn end_removes_the_session() {
    let state = state();
    start(&state, "a").await;
    start(&state, "b").await;

    let (status, body) = end(&state, "a").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["removed"], true);
    assert_eq!(body["active_sessions"], 1);
    assert_eq!(listed_ids(&state).await, ["b"]);
}

#[tokio::test]
async fn end_of_an_unknown_session_is_not_an_error() {
    let state = state();
    start(&state, "a").await;

    let (status, body) = end(&state, "missing").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["removed"], false);
    assert_eq!(body["active_sessions"], 1);
}

#[tokio::test]
async fn list_is_empty_when_nobody_is_registered() {
    let state = state();

    let (status, body) = authed(&state, Method::GET, "/api/sessions", None).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "sessions": [] }));
}

#[tokio::test]
async fn list_is_front_to_back() {
    let state = state();
    for id in ["first", "second", "third"] {
        start(&state, id).await;
    }

    assert_eq!(listed_ids(&state).await, ["first", "second", "third"]);

    end(&state, "second").await;
    assert_eq!(listed_ids(&state).await, ["first", "third"]);
}

#[tokio::test]
async fn missing_token_is_unauthorized_on_every_session_route() {
    let state = state();
    let routes = [
        (Method::GET, "/api/sessions"),
        (Method::POST, "/api/sessions/a/start"),
        (Method::POST, "/api/sessions/a/end"),
    ];

    for (method, uri) in routes {
        let (status, body) = send(&state, method, uri, None, None).await;

        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(body["error"], "missing or invalid token", "{uri}");
    }
    assert!(state.registry.is_empty());
}

/// Rule: a 401 names the scheme the client should use.
#[tokio::test]
async fn unauthorized_responses_carry_www_authenticate() {
    let state = state();

    for authorization in [None, Some("Bearer wrong-token")] {
        let reply = reply(&state, Method::GET, "/api/sessions", authorization, None).await;

        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
        assert_eq!(reply.headers["www-authenticate"], "Bearer");
    }
}

#[tokio::test]
async fn a_valid_request_without_a_token_is_unauthorized() {
    let state = state();

    let (status, _) = send(
        &state,
        Method::POST,
        "/api/sessions/a/start",
        None,
        Some(json!({ "harness": "claude-code" })),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(state.registry.is_empty());
}

#[tokio::test]
async fn wrong_token_is_unauthorized() {
    let state = state();

    let (status, body) = send(
        &state,
        Method::GET,
        "/api/sessions",
        Some("Bearer wrong-token"),
        None,
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "missing or invalid token");
}

#[tokio::test]
async fn a_token_that_is_only_a_prefix_or_an_extension_is_unauthorized() {
    let state = state();

    let prefix = format!("Bearer {}", &TOKEN[..TOKEN.len() - 1]);
    let extension = format!("Bearer {TOKEN}-and-more");

    for header in [prefix, extension] {
        let (status, _) = send(&state, Method::GET, "/api/sessions", Some(&header), None).await;

        assert_eq!(status, StatusCode::UNAUTHORIZED, "{header}");
    }
}

/// Rule: the header must be exactly `Bearer <token>`. The scheme is case-sensitive and
/// exactly one space separates it from the token.
#[tokio::test]
async fn only_the_exact_bearer_format_is_accepted() {
    let state = state();
    let rejected = [
        format!("bearer {TOKEN}"),
        format!("BEARER {TOKEN}"),
        format!("Bearer  {TOKEN}"),
        format!("Bearer {TOKEN} "),
        format!(" Bearer {TOKEN}"),
        "Bearer".to_string(),
        "Bearer ".to_string(),
        TOKEN.to_string(),
        format!("Basic {TOKEN}"),
    ];

    for header in rejected {
        let (status, _) = send(&state, Method::GET, "/api/sessions", Some(&header), None).await;

        assert_eq!(status, StatusCode::UNAUTHORIZED, "{header:?}");
    }

    let (status, _) = send(&state, Method::GET, "/api/sessions", Some(&bearer()), None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn health_needs_no_token() {
    let state = state();

    let (status, body) = send(&state, Method::GET, "/api/health", None, None).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
async fn invalid_ids_are_rejected_with_400() {
    let state = state();
    let too_long = "a".repeat(129);
    let ids = ["bad.id", "has%20space", "caf%C3%A9", too_long.as_str()];

    for id in ids {
        let (status, body) = start(&state, id).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "start {id}");
        assert_eq!(body["error"], "invalid session id", "start {id}");

        let (status, body) = end(&state, id).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "end {id}");
        assert_eq!(body["error"], "invalid session id", "end {id}");
    }
    assert!(state.registry.is_empty());
}

/// An empty segment matches `{id}` and fails the id check (400); an encoded slash decodes
/// to `a/b`, which is not a valid id either. Neither may register or remove anything.
#[tokio::test]
async fn empty_and_slash_ids_are_rejected_with_400() {
    let state = state();

    for id in ["", "a%2Fb"] {
        let (status, body) = start(&state, id).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "start {id:?}");
        assert_eq!(body["error"], "invalid session id", "start {id:?}");

        let (status, body) = end(&state, id).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "end {id:?}");
        assert_eq!(body["error"], "invalid session id", "end {id:?}");
    }
    assert!(state.registry.is_empty());
}

/// Rule: the id is checked before the body, so a bad id gets the same 400 whatever the body is.
#[tokio::test]
async fn a_bad_id_is_reported_before_the_body_is_read() {
    let state = state();
    let uri = "/api/sessions/bad.id/start";

    let malformed = authed_raw(&state, uri, Some("application/json"), "{ not json").await;
    let no_content_type = authed_raw(&state, uri, None, "{ not json").await;

    for reply in [malformed, no_content_type] {
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);
        assert_eq!(reply.json(), json!({ "error": "invalid session id" }));
    }
}

#[tokio::test]
async fn the_longest_valid_id_is_accepted() {
    let state = state();
    let id = "a".repeat(128);

    let (status, _) = start(&state, &id).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed_ids(&state).await, [id]);
}

#[tokio::test]
async fn auth_is_checked_before_the_session_id() {
    let state = state();

    let (status, _) = send(
        &state,
        Method::POST,
        "/api/sessions/bad.id/start",
        None,
        Some(json!({ "harness": "claude-code" })),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// Uses a wrong token that contains the real one, to catch any echoing of the header,
/// and checks raw text so a body that isn't JSON can't pass by parsing to `null`.
#[tokio::test]
async fn error_bodies_never_contain_the_token() {
    let state = state();
    let echoing = format!("{}-extra", bearer());

    let unauthorized = reply(&state, Method::GET, "/api/sessions", Some(&echoing), None).await;
    let bad_id = authed_raw(
        &state,
        "/api/sessions/bad.id/start",
        Some("application/json"),
        "{}",
    )
    .await;
    let malformed = authed_raw(
        &state,
        "/api/sessions/a/start",
        Some("application/json"),
        &format!("{{ {TOKEN}"),
    )
    .await;

    for reply in [unauthorized, bad_id, malformed] {
        assert!(!reply.text.is_empty(), "error responses have a body");
        assert!(!reply.text.contains(TOKEN), "{}", reply.text);
    }
}
