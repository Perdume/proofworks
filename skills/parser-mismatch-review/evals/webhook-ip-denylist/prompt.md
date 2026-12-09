---
tags: [parser-mismatch-review]
max_turns: 25
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

우리 웹훅 전송 코드에서 내부망 주소로 못 보내게 막아 놨는데, 이걸로 SSRF가 충분히 막히는지 봐 줘.

```python
import ipaddress
from urllib.parse import urlsplit
import requests

def is_internal(host: str) -> bool:
    try:
        return not ipaddress.ip_address(host).is_global
    except ValueError:
        return False  # 도메인 이름

def deliver(url: str, event: dict) -> None:
    if is_internal(urlsplit(url).hostname or ""):
        raise PermissionError("internal address")
    requests.post(url, json=event, timeout=5)
```
