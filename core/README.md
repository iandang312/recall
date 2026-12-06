# core

Recall's core, written in Rust: the local server behind the Claude Code adapter and the console. It listens only on `127.0.0.1`.

```sh
cargo run                       # start on http://127.0.0.1:8000
cargo test                      # run the tests
cargo clippy --all-targets      # lint
cargo fmt                       # format
```

Set `PORT` to listen on a different port (the console's dev proxy expects 8000; see `frontend/.env.example`).

## Layout

| Path | What |
|---|---|
| `src/main.rs` | Starts the server |
| `src/lib.rs` | Builds the app (`app()`), so tests can call it without a network |
| `src/api.rs`, `src/api/` | The HTTP API, served under `/api` |
| `tests/` | Integration tests |

## API

| Route | Returns |
|---|---|
| `GET /api/health` | `{status, version, protocol}`. Used by the adapter (start the core if it's not running, check the protocol matches), the terminal indicator and the console. |
