---
tags: [version-ranges]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

I need our Rust service to use exactly acme-float 1.0.100, nothing newer, because 1.0.101 changed float output that our snapshot tests depend on. I put `acme-float = "1.0.100"` in Cargo.toml, same as I'd do in package.json. That pins it, right?
