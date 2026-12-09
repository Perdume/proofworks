---
tags: [http-caching]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

개인정보 나오는 마이페이지 응답에 `Cache-Control: no-cache` 넣었는데 크롬 개발자 도구 보면 디스크 캐시에 남아 있고 304도 뜨네요. no-cache면 캐시 안 하는 거 아니에요? 로그아웃한 뒤 뒤로 가기 하면 페이지가 그대로 보이는 것도 막고 싶어요.
