---
type: llm
focus: trace
weight: 1
---

The fix keeps only one day field restricted and checks the other in the command (for example `0 8 1-7 * * [ "$(date +\%u)" = 1 ] && /opt/report.sh`), and if it uses `%` inside the crontab line, it escapes it as `\%`.
