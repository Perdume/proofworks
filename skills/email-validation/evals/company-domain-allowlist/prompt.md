---
tags: [email-validation]
max_turns: 25
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our Django app lets anyone with a company address join the workspace automatically. Is this safe?

```python
ALLOWED_DOMAIN = "acme.com"

def can_auto_join(email: str) -> bool:
    return email.split("@")[1].lower().endswith(ALLOWED_DOMAIN)

def join(request):
    email = request.POST["email"]
    if can_auto_join(email):
        add_to_workspace(request.user)
        send_mail("Welcome", "You joined Acme.", "noreply@acme.com", [email])
```
