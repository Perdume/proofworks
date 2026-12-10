---
tags: [safe-patch]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

I applied the Node 22 bump for our macOS CI job with `patch -p1 < bump-node.patch` and got

```
patching file .github/workflows/ci.yml
Hunk #1 succeeded at 21 (offset 2 lines).
```

It succeeded, so we're good to commit, right?
