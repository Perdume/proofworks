---
tags: [glob-dialects]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

I changed our Jest config to `testMatch: ["**/[!_]*.test.ts"]` so that helper files like `_setup.test.ts` are skipped. Now Jest runs ONLY `_setup.test.ts` and `_mocks.test.ts` and none of the real tests. The same glob works fine with fast-glob in our build script. What is going on?
