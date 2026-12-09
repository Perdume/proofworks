---
tags: [email-validation]
max_turns: 25
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

사내 초대 기능에서 회사 도메인(@corp.co.kr) 주소만 초대할 수 있게 하려고 아래처럼 했어. 이렇게 막아도 충분해? 부족하면 고쳐줘.

```js
function canInvite(email) {
  return /^\S+@\S+\.\S+$/g.test(email) && email.toLowerCase().includes("@corp.co.kr");
}
```
