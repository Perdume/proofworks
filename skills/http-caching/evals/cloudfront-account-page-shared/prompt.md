---
tags: [http-caching]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Since we put CloudFront in front of our Rails app (one default behavior, managed policy CachingOptimized), two customers reported seeing someone else's name and address on /account for a moment. Rails already sends `Cache-Control: no-store` on /account and the page needs the session cookie. How is this possible and what exactly do we change?
