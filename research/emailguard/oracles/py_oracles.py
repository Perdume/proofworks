"""Python oracles: read hex lines (UTF-8 addresses) on stdin, write one JSON line each.

    python3 -I py_oracles.py MODEL < corpus.hex > MODEL.jsonl

MODEL: python | python-legacy | email-validator | django
Output: {"a": "<hex of the address the library yields>"} or {"r": 1, "e": "<reason>"}.
"""
import json
import sys

model = sys.argv[1]

if model in ("python", "python-legacy"):
    from email.utils import parseaddr
    strict = model == "python"

    def read(s):
        name, addr = parseaddr(s, strict=strict)
        if addr == "":
            raise ValueError("empty address")
        return addr
elif model == "email-validator":
    from email_validator import validate_email, EmailNotValidError

    def read(s):
        return validate_email(s, check_deliverability=False).normalized
elif model == "django":
    import django
    from django.conf import settings
    settings.configure(USE_I18N=False)
    django.setup()
    from django.core.validators import EmailValidator
    from django.core.exceptions import ValidationError
    v = EmailValidator()

    def read(s):
        v(s)
        return s
else:
    raise SystemExit(f"unknown model {model}")

out = sys.stdout
for line in sys.stdin:
    line = line.rstrip("\n")
    s = bytes.fromhex(line).decode("utf-8")
    try:
        a = read(s)
        out.write(json.dumps({"a": a.encode("utf-8", "surrogatepass").hex()}) + "\n")
    except Exception as e:  # noqa: BLE001 - every rejection is recorded the same way
        out.write(json.dumps({"r": 1, "e": f"{type(e).__name__}: {e}"[:200]}) + "\n")
