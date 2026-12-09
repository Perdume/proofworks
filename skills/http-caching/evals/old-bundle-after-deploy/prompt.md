---
tags: [http-caching]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

After every deploy of our Vite + React app some users get a blank page with "Failed to fetch dynamically imported module" for a day or two, until they clear the cache. nginx serves the build directly, no CDN. This is what `curl -sI` shows today:

```
$ curl -sI https://shop.example.com/
HTTP/2 200
server: nginx
date: Wed, 09 Dec 2026 10:00:00 GMT
content-type: text/html
last-modified: Mon, 09 Nov 2026 10:00:00 GMT
etag: "6930f0a0-2a1"

$ curl -sI https://shop.example.com/assets/index-3f9c2b7e.js
HTTP/2 200
server: nginx
date: Wed, 09 Dec 2026 10:00:00 GMT
content-type: application/javascript
last-modified: Mon, 09 Nov 2026 10:00:00 GMT
expires: Thu, 09 Dec 2027 10:00:00 GMT
cache-control: max-age=31536000
cache-control: public, immutable
```

Why does this happen and what should nginx send?
