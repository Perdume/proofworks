---
tags: [email-validation]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

We use "Sign in with Google" (OpenID Connect) and only let in employees. After verifying the ID token we do `if not claims["email"].endswith("@acme.com"): deny()`. A reviewer said to use something else. What should the check be?
