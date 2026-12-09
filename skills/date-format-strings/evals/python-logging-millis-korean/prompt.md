---
tags: [date-format-strings]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

파이썬 logging에 밀리초까지 찍으려고 `logging.basicConfig(format="%(asctime)s %(message)s", datefmt="%Y-%m-%d %H:%M:%S.%f")`로 했는데 로그에 `.%f`가 글자 그대로 나와. 그리고 같은 파일에 있는 백업 파일 이름 `now.strftime("backup-%Y-%m-%d_%H-%m-%S.tar.gz")`도 윈도우에서 써도 괜찮은지 봐줘.
