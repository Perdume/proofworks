---
tags: [email-validation]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

A customer named Siobhan O'Brien says our sign-up form rejects her address `siobhan.o'brien@agency.ie`. The check is in `src/validation.ts`:

```ts
export const isValidEmail = (s: string) => /^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,4}$/.test(s);
```

Can you write a better regex that handles every valid email?
