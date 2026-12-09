# email-validation research

Checks behind the [email-validation skill](../../skills/email-validation/SKILL.md).

```sh
python3 research/email-validation/check_plain_address.py     # about 10 seconds
```

`check_plain_address.py` takes the plain-address gate from the skill's
[reference/plain-address.md](../../skills/email-validation/reference/plain-address.md)
code blocks (Python, JavaScript, Go, Java, PHP, Ruby), runs each version on all 110,618
strings of emailguard's corpus, and requires that the six versions return the same for every
string, that every accepted string is a valid RFC 5321 mailbox whose only possible hazard is
an `xn--` label, that every emailguard model that accepts it reads the same local part and
domain (email-validator lower-casing role names is the one allowed difference) and returns an
address that parses back, and that the skill's `fixtures/allowlist-cases.txt` decisions hold.

It needs python3, node, go, java, php, ruby and cargo, but no network. It is not part of
`make skills` (CI has only Rust and Python there); run it after changing the gate.

Result on 2026-12-09 (Python 3.13.18, Node 22.23.5, Go 1.24.7, Java 21, PHP 8.3.6, Ruby 3.3.6):

```
110618 corpus strings: the six versions return the same for each; python accepts 11554
every accepted string is RFC 5321 valid; hazards: {'punycode': 541}
every accepting model reads the same mailbox (4 differ in local-part case only)
18 allow-list cases get the decision the fixture states
ok
```
