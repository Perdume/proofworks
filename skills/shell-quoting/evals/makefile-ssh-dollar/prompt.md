---
tags: [shell-quoting]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

In my Makefile:

```make
backup:
	ssh $(HOST) "tar czf /tmp/backup-$(date +%F).tgz /srv/data && echo saved in $HOME"
```

`make backup HOST=db1` creates `/tmp/backup-.tgz` on the server and prints `saved in OME`. I want the server's date and the server's HOME. What's wrong?
