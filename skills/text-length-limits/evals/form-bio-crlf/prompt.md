---
tags: [text-length-limits]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our profile form has `<textarea name="bio" maxLength={150}>` with a live counter (`{bio.length}/150`), and the Express handler does `if (req.body.bio.length > 150) return res.status(400).send("Bio too long")`. Some users get "Bio too long" even though the counter in the form says 150/150 or less. It seems to happen mostly to people who write their bio on several lines. What's going on and how do I fix it?
