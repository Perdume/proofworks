---
tags: [http-caching]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our Express API sits behind Fastly with the default VCL. Please give me the Cache-Control headers for these three and check them:

- `GET /api/products` — same for everyone, it is fine if it is up to 5 minutes old at the CDN and 1 minute in the browser
- `GET /api/me` — the current user's profile, the request carries `Authorization: Bearer ...`; right now we send `Cache-Control: no-cache` on it
- `/static/app.8c1e4f.js` — built files with a content hash in the name
