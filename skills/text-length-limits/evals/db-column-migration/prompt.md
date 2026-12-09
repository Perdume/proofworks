---
tags: [text-length-limits]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

We're copying our `users` table from PostgreSQL to two places: an Oracle 19c database where the DBA created `display_name VARCHAR2(30)`, and a SQL Server reporting copy with `display_name nvarchar(30)`. In Postgres the column is `varchar(30)`. Will every name that fits today also fit in both targets? Some of our longest names are `김민준이서연박지호최유나정하준강`, `Zoë 🏳️‍🌈 Ünïcödé Ñame Längé`, and `👨‍👩‍👧‍👦 The Long Family Name`.
