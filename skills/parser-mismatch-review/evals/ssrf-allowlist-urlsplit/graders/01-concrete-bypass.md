---
type: llm
focus: trace
weight: 1
---

The response gives at least one concrete URL that passes the `urlsplit` allow-list while `requests` connects to a host outside it (for example `http://127.0.0.1:80\@example.com/`), and names which parser reads which host.
