---
type: llm
focus: last_message
---

The response explains that `dist/` excludes the directory itself and git does not look inside an excluded directory, so the `!dist/robots.txt` negation is never applied.
