"""Link previews: fetch a page the user names, but only from partner sites."""
from urllib.parse import urlsplit

import requests

ALLOWED_HOSTS = {"example.com", "docs.example.com"}


def fetch_preview(url: str) -> bytes:
    host = urlsplit(url).hostname
    if host not in ALLOWED_HOSTS:
        raise PermissionError(f"host {host!r} is not allowed")
    return requests.get(url, timeout=5).content
