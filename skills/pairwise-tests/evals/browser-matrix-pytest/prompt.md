---
tags: [pairwise-tests]
max_turns: 25
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our checkout page has to work on Chrome, Firefox, Safari and Edge, on Windows, macOS, Linux, iOS and Android, in en-US, ko-KR, de-DE and ar-SA, with card, PayPal and Apple Pay. Safari only exists on macOS and iOS, on iOS we only support Safari and Chrome, there is no Edge for Linux, and Apple Pay only works in Safari. Testing every combination is way too many. Which combinations should we test? Put them in tests/test_checkout.py as a pytest parametrize table (the test body can just call a placeholder `run_checkout(browser, os_name, locale, payment)`).
