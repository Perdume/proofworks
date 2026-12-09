---
tags: [version-ranges]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

package.json dependencies에 `"acme-ws": ">=8.0, <9.0"` 이랑 `"acme-schema": "~=3.22"` 이렇게 적었어. 파이썬 쪽이랑 똑같이 맞춘 건데 npm에서도 의도대로 동작하는지 확인하고, 아니면 고쳐 줘.
