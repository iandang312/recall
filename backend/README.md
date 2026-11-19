# recall-api

FastAPI backend for Recall. Python 3.13, managed with [uv](https://docs.astral.sh/uv/).

```sh
uv sync                  # install dependencies into .venv
uv run recall-api        # serve on http://127.0.0.1:8000 (RECALL_RELOAD=true for autoreload)
uv run pytest            # tests
uv run ruff check .      # lint
uv run ruff format .     # format
uv run mypy              # type check (strict)
```

Settings are read from `RECALL_*` environment variables or `backend/.env`. See `src/recall_api/config.py`.

Interactive API docs: http://127.0.0.1:8000/docs
