__version__ = "0.1.0"


def main() -> None:
    """Entry point for `uv run recall-api`."""
    import uvicorn

    from recall_api.config import get_settings

    settings = get_settings()
    uvicorn.run(
        "recall_api.main:app",
        host=settings.host,
        port=settings.port,
        reload=settings.reload,
    )
