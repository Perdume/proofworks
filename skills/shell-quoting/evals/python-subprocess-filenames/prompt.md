---
tags: [shell-quoting]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

My Python script converts videos with `subprocess.run(f"ffmpeg -i {src} -vn -acodec mp3 {dst}", shell=True)`. It works for most files but breaks on names like `Bob's demo (final).mp4` and `my clip.mov`. How do I fix it properly? A colleague said to put quotes around {src}.
