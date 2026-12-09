---
type: llm
focus: trace
---

After editing `.gitignore`, the trace shows a command run to check the result (ignorespec why, ignorespec ls, git check-ignore or git status), and its output shows `dist/robots.txt` not ignored while the rest of `dist/` stays ignored.
