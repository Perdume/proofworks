---
type: llm
focus:
  source: file
  path: .gitignore
---

The `.gitignore` ignores the contents of `uploads/` (for example `uploads/*` or `/uploads/*`) rather than the directory itself (`uploads/`), and re-includes a placeholder file inside it with a negation such as `!uploads/.gitkeep`.
