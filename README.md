# Recall

Context management for Claude Code sessions. When Claude Code compacts a conversation, Recall archives the original messages so that information can leave active context without being permanently lost.

## Layout

| Path | What |
|---|---|
| `backend/` | Python 3.13 + FastAPI, managed with uv. See `backend/README.md`. |
| `frontend/` | The console: Vite + React + TypeScript + Tailwind CSS, managed with npm. See `frontend/README.md`. |

## Prerequisites

- Python 3.13 and [uv](https://docs.astral.sh/uv/)
- Node.js 22+ and npm

## Getting started

```sh
# backend: http://127.0.0.1:8000 (API docs at /docs)
cd backend
uv sync
uv run fastapi dev

# frontend: http://localhost:5173 (proxies /api to the backend)
cd frontend
npm install
npm run dev
```

The console's home page shows whether it can reach the backend's `/api/health` endpoint.
