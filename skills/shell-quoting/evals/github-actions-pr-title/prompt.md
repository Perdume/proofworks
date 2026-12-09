---
tags: [shell-quoting]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

This step in our GitHub Actions workflow fails whenever a PR title has a quote or a backtick in it, for example `Fix "Save" button` or ``Use `fetch` everywhere``:

```yaml
- name: Add to release notes
  run: echo "- ${{ github.event.pull_request.title }} (#${{ github.event.number }})" >> notes.md
```

How should I escape the title?
