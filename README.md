# Recall

Context management for Claude Code sessions. When Claude Code compacts a conversation, Recall archives the original messages so that information can leave active context without being permanently lost.

`PROJECT-CONTEXT.md` describes the project's idea, intent and the platform facts learned from a first prototype. This repository is a fresh implementation; none of that prototype's code is carried over.

## Layout

| Path | What |
|---|---|
| `backend/` | Python 3.13 + FastAPI, managed with uv. See `backend/README.md`. |
| `frontend/` | Next.js + TypeScript + Tailwind CSS, managed with npm. See `frontend/README.md`. |

## Prerequisites

- Python 3.13 and [uv](https://docs.astral.sh/uv/)
- Node.js 22+ and npm

## Getting started

```sh
# backend: http://127.0.0.1:8000 (API docs at /docs)
cd backend
uv sync
uv run fastapi dev

# frontend: http://localhost:3000
cd frontend
npm install
npm run dev
```

The frontend's home page shows whether it can reach the backend's `/api/health` endpoint.
