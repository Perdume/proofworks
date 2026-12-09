---
tags: [glob-dialects]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

ESLint 10 업그레이드 후에 생성된 파일까지 다시 린트하기 시작했어요. `.eslintignore`에는 이렇게 있어요:

```
dist
*.min.js
src/generated/
```

`eslint.config.js`에 뭘 옮겨 적어야 같은 파일들이 무시되나요?
