---
tags: [pairwise-tests]
max_turns: 25
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

회원가입 폼 입력 검증 조합 테스트를 짜고 싶어. 이메일(일반, +태그 포함, @ 없음, 너무 긺), 비밀번호(12자, 64자, 11자, 숫자 없음), 국가(KR, US, DE), 요금제(free, pro). @ 없는 이메일, 너무 긴 이메일, 11자 비밀번호, 숫자 없는 비밀번호는 거절돼야 하는 값이야. 조합이 너무 많은데 어떤 케이스로 테스트하면 돼? 표로 보여 줘.
