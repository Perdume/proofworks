---
tags: [version-ranges]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

requirements.txt에 `django~=4.2.0` 이라고 적었는데, 이러면 4.3이나 5.0이 나와도 올라가? 4.x는 다 받게 하고 싶으면 뭐라고 써야 해? 그리고 같은 파일의 `tomli>=1.1; python_version < "3.11"` 줄은 파이썬 3.12 서버에서 설치되는 거 맞지?
