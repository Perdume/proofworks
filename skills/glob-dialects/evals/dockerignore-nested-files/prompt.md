---
tags: [glob-dialects]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our monorepo Docker image is way bigger than it should be. I copied our `.gitignore` into `.dockerignore`, so it has `node_modules`, `*.log` and `coverage`, but `docker history` shows `packages/web/node_modules` and `packages/api/logs/server.log` being copied by `COPY . .`. Why, and what should the `.dockerignore` say?
