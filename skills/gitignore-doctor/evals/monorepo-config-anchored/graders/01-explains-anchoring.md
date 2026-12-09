---
type: llm
focus: last_message
---

The response explains that because `config/local.json` contains a slash in the middle, git matches it only relative to the directory of the `.gitignore` (the repository root), so the files under `apps/*/config/` are not matched.
