# Allow-list test cases

[allowlist-cases.txt](../fixtures/allowlist-cases.txt) holds addresses for an allow-list of
`corp.example`, each with the decision a correct check makes: four ordinary addresses at the
company that must be accepted (capitals, an apostrophe, a `+tag`), and the strings that
slip through `endswith`, `includes`, `split("@")` and hand-written regexes. The
[plain-address gate](plain-address.md) followed by `domain == "corp.example"` gives every
decision in the file; `research/email-validation/check_plain_address.py` checks that.

Copy the file next to the tests and run the project's own check over it, for example with
pytest:

```python
import pathlib
import pytest

from accounts import company_address  # the gate + domain comparison under test

CASES = [
    line.split(" ", 1)
    for line in pathlib.Path(__file__).with_name("allowlist-cases.txt").read_text("utf-8").splitlines()
    if line and not line.startswith("#")
]


@pytest.mark.parametrize("decision,typed", CASES)
def test_allow_list(decision, typed):
    raw = typed.encode("latin-1", "backslashreplace").decode("unicode_escape")  # \r \n escapes
    assert (company_address(raw) is not None) == (decision == "accept")
```

What emailguard says about each string. Only the first four are clean (exit 0 for them
alone); the rest are at another domain, have a hazard, or are not addresses at all:

```console
$ grep -v '^#' allowlist-cases.txt | cut -d' ' -f2- | proofkit emailguard check -x
alice@corp.example
  rfc5321: valid, alice@corp.example
  rfc5322: addr-spec
  html: valid
  hazards: none
Alice.Smith@CORP.EXAMPLE
  rfc5321: valid, Alice.Smith@CORP.EXAMPLE
  rfc5322: addr-spec
  html: valid
  hazards: none
o'brien@corp.example
  rfc5321: valid, o'brien@corp.example
  rfc5322: addr-spec
  html: valid
  hazards: none
first.last+newsletter@corp.example
  rfc5321: valid, first.last+newsletter@corp.example
  rfc5322: addr-spec
  html: valid
  hazards: none
alice@evilcorp.example
  rfc5321: valid, alice@evilcorp.example
  rfc5322: addr-spec
  html: valid
  hazards: none
alice@corp.example.evil.example
  rfc5321: valid, alice@corp.example.evil.example
  rfc5322: addr-spec
  html: valid
  hazards: none
"alice@corp.example"@evil.example
  rfc5321: valid, "alice@corp.example"@evil.example
  rfc5322: addr-spec
  html: invalid
  hazards: quoted-local (byte 0), quoted-at (byte 6)
"alice@corp.example" <mallory@evil.example>
  rfc5321: invalid: expected '@' (at byte 20)
  rfc5322: mailbox
  html: invalid
  hazards: quoted-at (byte 6), whitespace (byte 20), angle-bracket (byte 21)
alice@corp.example,mallory@evil.example
  rfc5321: invalid: character not allowed here (at byte 18)
  rfc5322: invalid: character not allowed here (at byte 5)
  html: invalid
  hazards: address-list (byte 18)
alice%mallory.example@corp.example
  rfc5321: valid, alice%mallory.example@corp.example
  rfc5322: addr-spec
  html: valid
  hazards: percent-hack (byte 5)
=?utf-8?q?mallory=40evil.example=3e=20?=@corp.example
  rfc5321: valid, =?utf-8?q?mallory=40evil.example=3e=20?=@corp.example
  rfc5322: addr-spec
  html: valid
  hazards: encoded-word (byte 0)
alice@corp.example\n
  rfc5321: invalid: character not allowed here (at byte 18)
  rfc5322: invalid: character not allowed here (at byte 5)
  html: invalid
  hazards: line-break (byte 18)
alice@corp.example\r\nBcc: mallory@evil.example
  rfc5321: invalid: character not allowed here (at byte 18)
  rfc5322: invalid: character not allowed here (at byte 5)
  html: invalid
  hazards: line-break (byte 18), source-route (byte 23), whitespace (byte 24)
alice@corp.example (Alice)
  rfc5321: invalid: character not allowed here (at byte 18)
  rfc5322: addr-spec
  html: invalid
  hazards: whitespace (byte 18), comment (byte 19)
alice@corp.example.
  rfc5321: invalid: a dot must sit between two atoms (at byte 19)
  rfc5322: invalid: character not allowed here (at byte 5)
  html: invalid
  hazards: none
alice＠corp.example
  rfc5321: invalid: character not allowed here (at byte 5)
  rfc5322: invalid: character not allowed here (at byte 5)
  html: invalid
  hazards: non-ascii (byte 5), lookalike-separator (byte 5)
alice@corp。example
  rfc5321: invalid: character not allowed here (at byte 10)
  rfc5322: invalid: character not allowed here (at byte 5)
  html: invalid
  hazards: non-ascii (byte 10), lookalike-separator (byte 10)
.alice@corp.example
  rfc5321: invalid: a dot must sit between two atoms (at byte 0)
  rfc5322: invalid: expected a local part (atom or quoted string) (at byte 0)
  html: valid
  hazards: dot-placement (byte 0)
```

Reading the output:

- `rfc5321: valid, ADDRESS` is the mailbox an SMTP client sends to: the domain after the
  last `@` of that canonical form is where the mail goes. `alice@evilcorp.example` and
  `alice@corp.example.evil.example` are valid and clean; only the domain comparison stops
  them.
- `"alice@corp.example"@evil.example` is a valid mailbox at `evil.example`.
- `"alice@corp.example" <mallory@evil.example>` is not a mailbox (RFC 5321) but is an RFC
  5322 `mailbox` with a display name: parsers deliver it to `mallory@evil.example`.
- `percent-hack` and `encoded-word` are valid mailboxes at `corp.example` that relays or
  mailers may deliver elsewhere.
- `line-break`, `address-list`, `comment`, `whitespace`, `lookalike-separator`: not a single
  plain address; some parser reads a different address out of it, or a header gains a line.
- `alice@corp.example.` (trailing dot) is invalid, but Python's `email.utils` accepts it.
- `.alice@corp.example` is invalid in the RFCs and valid in HTML (`dot-placement`).
