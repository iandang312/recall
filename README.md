# Recall

Context management for Claude Code sessions. When Claude Code compacts a conversation, Recall archives the original messages so that information can leave active context without being permanently lost.

## Layout

| Path | What |
|---|---|
| `core/` | The core: Rust, managed with cargo. See `core/README.md`. |
| `frontend/` | The console: Vite + React + TypeScript + Tailwind CSS, managed with npm. See `frontend/README.md`. |

## Prerequisites

- [Rust](https://rustup.rs/) (stable). On Windows, also the Visual Studio C++ Build Tools.
- Node.js 22+ and npm

## Getting started

```sh
# core: http://127.0.0.1:8000
cd core
cargo run

# frontend: http://localhost:5173 (proxies /api to the core)
cd frontend
npm install
npm run dev
```

The console's home page shows whether it can reach the core's `/api/health` endpoint.
