//! The core's life from start to stop: `core.json`, the single-instance lock, idle exit.
//! These run the real `recall::run` on a real port, with a throwaway data folder.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

use recall::DRAIN_TIMEOUT;
use recall::config::Config;
use recall::instance::{self, Acquire, CoreInfo, Instance};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

/// Long enough for a slow machine, short enough that a hung test fails quickly.
const WAIT: Duration = Duration::from_secs(5);

fn config(data_dir: &Path, exit_grace: Option<Duration>) -> Config {
    Config {
        data_dir: data_dir.to_path_buf(),
        port: 0,
        exit_grace,
    }
}

/// Starts the core in the background, like `main` would.
fn spawn_core(config: Config) -> JoinHandle<io::Result<()>> {
    tokio::spawn(recall::run(config))
}

/// Polls until the core has published `core.json`; panics if it never does.
/// A half-written or missing file just means "not yet".
async fn wait_for_core_info(data_dir: &Path) -> CoreInfo {
    timeout(WAIT, async {
        loop {
            if let Ok(Some(info)) = instance::read_core_info(data_dir) {
                return info;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("core.json never appeared")
}

/// A minimal HTTP/1.1 request over a raw TCP connection; returns the whole response text.
/// `Connection: close` makes the server end the stream, so reading to the end gets it all.
///
/// Plain blocking sockets keep the tests free of extra tokio features; running them on a
/// blocking thread leaves the core's tasks free to answer. The timeouts turn a core that
/// never answers into a failed test instead of a hung one.
async fn http_request(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> String {
    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
    if let Some(token) = token {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if let Some(body) = body {
        request.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    request.push_str("\r\n");
    request.push_str(body.unwrap_or(""));

    tokio::task::spawn_blocking(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to the core");
        stream
            .set_read_timeout(Some(WAIT))
            .expect("set the read timeout");
        stream
            .set_write_timeout(Some(WAIT))
            .expect("set the write timeout");
        stream
            .write_all(request.as_bytes())
            .expect("send the request");
        let mut response = String::new();
        stream
            .read_to_string(&mut response)
            .expect("read the response");
        response
    })
    .await
    .expect("the request thread panicked")
}

/// The first line of a response, e.g. `HTTP/1.1 200 OK`.
fn status_line(response: &str) -> &str {
    response.lines().next().unwrap_or("")
}

/// Everything after the headers of a response.
fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").map_or("", |(_, body)| body)
}

fn sample_info() -> CoreInfo {
    CoreInfo {
        port: 8123,
        pid: 4242,
        version: "0.0.1".to_string(),
        protocol: 1,
        token: "ab".repeat(32),
        started_at: 1_765_700_000,
    }
}

/// Also checks that aborting `run` mid-serve still cleans up through the instance guard.
#[tokio::test]
async fn core_publishes_core_json_and_serves_on_that_port() {
    let dir = tempfile::tempdir().unwrap();
    let core = spawn_core(config(dir.path(), None));

    let info = wait_for_core_info(dir.path()).await;

    assert_ne!(info.port, 0, "port 0 must be replaced by the real port");
    assert_eq!(info.token.len(), 64);
    assert!(
        info.token
            .chars()
            .all(|c| matches!(c, '0'..='9' | 'a'..='f'))
    );
    assert_eq!(info.pid, std::process::id());
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(info.protocol, recall::PROTOCOL);

    let response = http_request(info.port, "GET", "/api/health", None, None).await;
    assert!(
        status_line(&response).starts_with("HTTP/1.1 200"),
        "got: {response}"
    );
    let health: serde_json::Value =
        serde_json::from_str(body(&response)).expect("health body is JSON");
    assert_eq!(health["status"], "ok");

    core.abort();
    let _ = core.await;
    assert_eq!(instance::read_core_info(dir.path()).unwrap(), None);
}

#[tokio::test]
async fn core_exits_after_the_grace_period_and_cleans_up() {
    let dir = tempfile::tempdir().unwrap();
    let grace = Duration::from_millis(300);

    let started = Instant::now();
    let outcome = timeout(WAIT, recall::run(config(dir.path(), Some(grace)))).await;

    assert!(matches!(outcome, Ok(Ok(()))), "run did not exit cleanly");
    assert!(
        started.elapsed() >= grace,
        "core exited before the grace period ended"
    );
    assert_eq!(instance::read_core_info(dir.path()).unwrap(), None);
    assert!(matches!(
        Instance::acquire(dir.path()).unwrap(),
        Acquire::Acquired(_)
    ));
}

/// Deliberately timing-based: real time has to pass to show that an open session
/// holds the core up past the grace period, and that leaving starts a fresh one.
#[tokio::test]
async fn registering_during_the_grace_period_keeps_the_core_running() {
    let dir = tempfile::tempdir().unwrap();
    let grace = Duration::from_millis(1500);
    let mut core = spawn_core(config(dir.path(), Some(grace)));

    let info = wait_for_core_info(dir.path()).await;
    let session = "/api/sessions/test-session";
    let start = http_request(
        info.port,
        "POST",
        &format!("{session}/start"),
        Some(&info.token),
        Some(r#"{"harness":"test"}"#),
    )
    .await;
    assert!(
        status_line(&start).starts_with("HTTP/1.1 200"),
        "got: {start}"
    );

    sleep(grace + Duration::from_secs(1)).await;
    assert!(!core.is_finished(), "core exited with a session open");
    assert!(instance::read_core_info(dir.path()).unwrap().is_some());

    let end = http_request(
        info.port,
        "POST",
        &format!("{session}/end"),
        Some(&info.token),
        None,
    )
    .await;
    assert!(status_line(&end).starts_with("HTTP/1.1 200"), "got: {end}");

    let outcome = timeout(WAIT, &mut core).await;
    assert!(
        matches!(outcome, Ok(Ok(Ok(())))),
        "core did not exit cleanly"
    );
    assert_eq!(instance::read_core_info(dir.path()).unwrap(), None);
}

/// The request line is sent but the headers never finish, so the server waits for the
/// rest; the socket stays open for the whole test. The idle grace ends first, then the
/// stuck connection gets `DRAIN_TIMEOUT`; the margin covers a slow machine without
/// letting "waits forever" pass.
#[tokio::test]
async fn a_half_sent_request_cannot_keep_the_core_alive() {
    let dir = tempfile::tempdir().unwrap();
    let grace = Duration::from_secs(1);
    let mut core = spawn_core(config(dir.path(), Some(grace)));
    let info = wait_for_core_info(dir.path()).await;

    let mut stuck = TcpStream::connect(("127.0.0.1", info.port)).expect("connect to the core");
    stuck
        .write_all(b"GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\n")
        .expect("send half a request");

    let margin = Duration::from_secs(3);
    let started = Instant::now();
    let outcome = timeout(grace + DRAIN_TIMEOUT + margin, &mut core).await;

    assert!(
        matches!(outcome, Ok(Ok(Ok(())))),
        "core did not stop with a request still open"
    );
    assert!(
        started.elapsed() >= DRAIN_TIMEOUT,
        "core did not wait for the open request at all"
    );
    assert_eq!(instance::read_core_info(dir.path()).unwrap(), None);
    assert!(matches!(
        Instance::acquire(dir.path()).unwrap(),
        Acquire::Acquired(_)
    ));
    drop(stuck);
}

/// The test stands in for the already-running core by holding the lock and publishing.
#[tokio::test]
async fn a_second_core_exits_cleanly_and_leaves_core_json_alone() {
    let dir = tempfile::tempdir().unwrap();
    let Acquire::Acquired(first) = Instance::acquire(dir.path()).unwrap() else {
        panic!("a fresh data folder should be lockable");
    };
    first.publish(&sample_info()).unwrap();

    let outcome = timeout(WAIT, recall::run(config(dir.path(), None))).await;

    assert!(
        matches!(outcome, Ok(Ok(()))),
        "second core should exit with success"
    );
    assert_eq!(
        instance::read_core_info(dir.path()).unwrap(),
        Some(sample_info())
    );
    drop(first);
}
