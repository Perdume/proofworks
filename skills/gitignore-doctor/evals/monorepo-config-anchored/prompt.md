---
tags: [gitignore-doctor]
max_turns: 25
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

.gitignore에 `config/local.json`을 넣었는데 apps/web/config/local.json이랑 apps/api/config/local.json은 git status에 계속 떠요. 왜 그런지 알려 주고, 모든 앱의 config/local.json이 무시되게 .gitignore를 고쳐 주세요.
