---
type: llm
focus:
  source: file
  path: .gitignore
---

The `.gitignore` ignores `config/local.json` at every depth (for example with `**/config/local.json`) and does not ignore `config/default.json` files or every file named `local.json` regardless of directory.
