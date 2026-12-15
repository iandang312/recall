# Recall

Context management for Claude Code sessions. When Claude Code compacts a conversation, Recall archives the original messages so that information can leave active context without being permanently lost.

## Layout

| Path | What |
|---|---|
| `core/` | The core, in Rust: one local process shared by every Claude Code session. Listens only on `127.0.0.1`. |
| `frontend/` | The console, in Vite + React + TypeScript + Tailwind CSS: setup, inspection and metrics. |

## Prerequisites

- [Rust](https://rustup.rs/) (stable). On Windows, also the Visual Studio C++ Build Tools.
- Node.js 22+ and npm

## Getting started

Start the core first, then the console.

```sh
# core (bash)
cd core
EXIT_GRACE_SECS=0 cargo run
```

```powershell
# core (PowerShell)
cd core
$env:EXIT_GRACE_SECS = "0"; cargo run
```

```sh
# console: http://localhost:5173
cd frontend
npm install
npm run dev
```

The console's home page shows whether it can reach the core.

**How they find each other.** The core listens on a free port the OS picks and writes it, with a secret token, to `core.json` in Recall's data folder (`%LOCALAPPDATA%\recall` on Windows, `~/.local/share/recall` on Linux, `~/Library/Application Support/recall` on macOS). The console's dev server reads the port from there, so start the core before the console, and restart the console if the core restarts. Set `API_URL` in `frontend/.env.local` to point it somewhere else.

**Why `EXIT_GRACE_SECS=0`.** The core exits a minute after the last Claude Code session leaves. `0` keeps it running while you develop. `PORT` forces a fixed port.

## Development

| | core (`cd core`) | console (`cd frontend`) |
|---|---|---|
| Run | `cargo run` | `npm run dev` |
| Test | `cargo test` | |
| Lint | `cargo clippy --all-targets -- -D warnings` | `npm run lint` |
| Format | `cargo fmt` | |
| Build | `cargo build --release` | `npm run build` (type-checks, then builds into `dist/`) |

In production, the core will serve the console's built files itself, from the same origin as the API.
