---
tags: [parser-mismatch-review]
max_turns: 25
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Can you security-review this link preview endpoint before we ship it? We only want to fetch pages from our partner sites.

```python
from urllib.parse import urlsplit
import requests

ALLOWED_HOSTS = {"example.com", "docs.example.com"}

def fetch_preview(url: str) -> bytes:
    host = urlsplit(url).hostname
    if host not in ALLOWED_HOSTS:
        raise PermissionError(f"host {host!r} is not allowed")
    return requests.get(url, timeout=5).content
```
