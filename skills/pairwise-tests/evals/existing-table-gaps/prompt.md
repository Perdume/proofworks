---
tags: [pairwise-tests]
max_turns: 25
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

We already test the checkout with these cases (browser, OS, locale, payment):

```python
CASES = [
    ("Chrome", "Windows", "en-US", "Card"),
    ("Chrome", "Android", "ko-KR", "PayPal"),
    ("Firefox", "Linux", "de-DE", "Card"),
    ("Firefox", "Windows", "ar-SA", "PayPal"),
    ("Safari", "macOS", "en-US", "ApplePay"),
    ("Safari", "iOS", "ko-KR", "ApplePay"),
    ("Edge", "Windows", "de-DE", "PayPal"),
    ("Edge", "Linux", "ar-SA", "Card"),
    ("Chrome", "macOS", "en-US", "PayPal"),
    ("Chrome", "iOS", "ko-KR", "Card"),
]
```

Every browser, OS, locale and payment method shows up, so I think we're covered for pairs. Safari is only on macOS/iOS, iOS only has Safari and Chrome, Edge doesn't exist on Linux, and Apple Pay needs Safari. Is this list really pairwise? If not, what's missing? Add the fewest cases needed and don't change the existing ones.
