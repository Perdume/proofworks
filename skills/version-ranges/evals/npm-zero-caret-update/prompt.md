---
tags: [version-ranges]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our package.json has `"acme-parser": "^0.2.3"`. The bug we hit is fixed in acme-parser 0.3.0. If I run `npm update`, will we get 0.3.0? If not, what should the range be so we get 0.3.x but not 0.4?
