---
tags: [parser-mismatch-review]
max_turns: 25
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our WAF (written in Go, uses mime/multipart) blocks uploads whose filename ends in `.php` or contains `..`. Behind it a Starlette app saves the avatar with `open(os.path.join(UPLOAD_DIR, file.filename), "wb")`. The WAF is supposed to make that safe. Review it.
