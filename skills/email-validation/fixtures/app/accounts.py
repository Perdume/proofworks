import re

from django.core.mail import send_mail

EMAIL_RE = re.compile(r"^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$")
COMPANY_DOMAIN = "corp.example"


def is_valid_email(email):
    return EMAIL_RE.match(email) is not None


def can_join(email):
    return email.split("@")[1].lower().endswith(COMPANY_DOMAIN)


def invite(email):
    if is_valid_email(email) and can_join(email):
        send_mail("You're invited", "Join the corp.example workspace.", "noreply@corp.example", [email])
