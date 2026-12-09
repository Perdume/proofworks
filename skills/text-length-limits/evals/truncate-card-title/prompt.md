---
tags: [text-length-limits]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our post cards shorten titles like this:

```js
export const shortTitle = (t) => (t.length > 40 ? t.slice(0, 39) + "…" : t);
```

Some cards end in a `�` or a broken emoji, and a few titles with Korean and family emoji look much shorter than 40 characters but still get cut. Can you rewrite it properly?
