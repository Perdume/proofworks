---
tags: [version-ranges]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

We publish acme-sdk to both npm and PyPI. The security advisory says the hole is fixed in 2.4.0. A customer's lockfile shows acme-sdk 2.4.0-1 (our build team tagged a rebuild that way). Is that customer patched? And does `>=2.4.0` in our requirements.txt and in package.json let 2.4.0-1 in?
