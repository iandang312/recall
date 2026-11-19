# backend

FastAPI backend for Recall. Python 3.13, managed with [uv](https://docs.astral.sh/uv/).

```sh
uv sync                  # install dependencies into .venv
uv run fastapi dev       # serve on http://127.0.0.1:8000 with autoreload
uv run pytest            # tests
uv run ruff check .      # lint
uv run ruff format .     # format
uv run mypy              # type check (strict)
```

Code lives in `app/`: `main.py` builds the app, `config.py` holds settings, and `api/` holds the routes.

Settings are read from environment variables or `backend/.env` (for example `CORS_ORIGINS`). See `app/config.py`.

Interactive API docs: http://127.0.0.1:8000/docs
