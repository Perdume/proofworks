---
name: email-validation
description: Writes and reviews email address checks by running emailguard, which judges a string against RFC 5321, RFC 5322 and the HTML input type=email rule and shows what twelve real libraries read from it (Python email.utils, email-validator, Django, Go net/mail, validator.js, PHP filter_var, Jakarta Mail, Ruby, Chromium), instead of writing a new regex or guessing which mailbox a string is. Separates a form typo check, proof that the user receives mail, and access by domain, and gives a plain-address gate in Python, JavaScript, Go, Java, PHP and Ruby that every modeled library reads the same way. Use when writing or reviewing an email regex or validator, sign-up or invitation code, a domain allow-list or deny-list ("only @company.com can join", SSO domain restriction, tenant by email domain), code that splits an address at the @, or "a valid address is rejected" (plus signs, apostrophes, new TLDs, IDN). Also for Korean requests about 이메일 검증, 이메일 정규식, 이메일 유효성 검사, 회사 도메인만 가입, 도메인 허용목록, 초대 메일 주소 확인.
---

# Email address validation

"Is this a valid email address?" hides three different questions, and the code that answers
one does not answer the others:

| Question | Answered by | Not by |
|---|---|---|
| Did the user mistype it? (form check) | `<input type=email>` and the framework's validator | a regex written for the occasion |
| Does the user receive mail there? | a confirmation link that is opened | MX lookups, SMTP `VRFY`, "verification" APIs |
| May this address get access? (allow-list, deny-list, tenant, invitation) | the plain-address gate below, then the confirmation link; with SSO, the identity provider's claims | `endswith`, `includes`, `split("@")` on the raw string |

Guessing goes wrong in both directions. The regex most often written rejects
`o'brien@corp.example`, which is valid. `alice@evilcorp.example` passes
`endswith("corp.example")`, `alice@corp.example.evil.example` passes
`includes("@corp.example")`, and `"alice@corp.example" <mallory@evil.example>` passes a
substring check while every library that accepts it delivers to `mallory@evil.example`.

**Never write a new email regex, and never decide from memory what a library accepts or
which mailbox a string reaches. Run the string through emailguard, then report what it
printed.**

## Tools, in order of preference

1. **No MCP tool carries these checks yet**: the proofkit MCP server that the plugin registers
   has none for email addresses. Use the CLI.
2. **`proofkit emailguard`.** One binary without dependencies. If `proofkit` is not on
   `PATH` and `cargo` is:

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   `proofkit emailguard check [-x] [--smtputf8] [--json] ADDRESS...` gives the RFC 5321
   verdict and canonical form, the RFC 5322 form, the HTML verdict and the hazards (22 kinds
   of syntax that mail software routes, rewrites or displays in surprising ways); exit 0 only
   for a valid RFC 5321 mailbox without hazards.
   `proofkit emailguard desync [-x] [--json] ADDRESS...` shows what each of the twelve
   libraries reads (local part and domain, or rejected), and `proofkit emailguard models`
   lists them with versions. With no address, both read one per line from standard input;
   `-x` reads `\r`, `\n`, `\t`, `\xHH` and `\\` escapes. Each model equals the real library
   at a pinned version on 110,618 strings
   ([README](https://github.com/Perdume/proofworks/blob/main/crates/emailguard/README.md)).
   A standalone `emailguard` binary from an earlier install behaves the same.
3. **A library emailguard does not model** (Zod, Yup, Hibernate Validator, Laravel,
   .NET `MailAddress`): run that validator on [should-accept.txt](fixtures/should-accept.txt),
   [should-reject.txt](fixtures/should-reject.txt) and
   [allowlist-cases.txt](fixtures/allowlist-cases.txt) in a unit test and compare with
   `proofkit emailguard check`.
4. **Nothing can run**: say that the verdicts are unverified, give the install command, and
   apply the gate below, which needs no tool.

## Procedure

### 1. Find every check, and what happens to the address afterwards

```console
$ grep -rnE 'EMAIL|split\("@"\)|endswith|endsWith|includes\("@|isEmail|EmailValidator|validate_email|FILTER_VALIDATE_EMAIL|ParseAddress|InternetAddress|parseaddr|type="email"' . | sort -t: -k1,1 -k2,2n
./app/accounts.py:5:EMAIL_RE = re.compile(r"^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$")
./app/accounts.py:10:    return EMAIL_RE.match(email) is not None
./app/accounts.py:14:    return email.split("@")[1].lower().endswith(COMPANY_DOMAIN)
./web/src/invite.ts:1:const EMAIL = /^\S+@\S+\.\S+$/g;
./web/src/invite.ts:4:  return EMAIL.test(email) && email.toLowerCase().includes("@corp.example");
```

For each hit, follow the value to where it is **used**: the `To:` of a mail, the database
key, the tenant lookup. The question is always whether the string that was checked is the
string that is used, read by the same parser.

### 2. Name the question each check answers

Put each check in a row of the table above. A check that decides access (it gates a sign-up,
an invitation, a role or a tenant) is a security control and goes through step 4, however
simple it looks. A form check goes through step 3. Neither proves the user owns the address:
step 5.

### 3. Form checks: the platform's validator, never a new regex

Use what the stack already has: `<input type=email>` in the browser, and on the server
email-validator or Django's `EmailValidator` (Python), validator.js `isEmail` (Node),
`filter_var(..., FILTER_VALIDATE_EMAIL)` (PHP), `URI::MailTo::EMAIL_REGEXP` (Ruby, the HTML
rule), Jakarta Mail `InternetAddress.validate()` (Java). They disagree with each other at the
edges; [reference/libraries.md](reference/libraries.md) shows where, by running them.
A form check should not reject real addresses. Test the one in the code with the fixture
lists:

```console
$ proofkit emailguard check < should-accept.txt > /dev/null; echo "exit=$?"
exit=0
$ grep -Exv '[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}' should-accept.txt
o'brien@corp.example
$ proofkit emailguard check < should-reject.txt | grep rfc5321
  rfc5321: invalid: a dot must sit between two atoms (at byte 0)
  rfc5321: invalid: a dot must sit between two atoms (at byte 6)
  rfc5321: invalid: a dot must sit between two atoms (at byte 5)
  rfc5321: invalid: a dot must sit between two atoms (at byte 11)
  rfc5321: invalid: domain labels are letters, digits and inner hyphens (at byte 6)
$ grep -Exc '[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}' should-reject.txt
5
```

The regex in `app/accounts.py` rejects a valid apostrophe and accepts all five invalid
addresses (`.alice@`, `alice..smith@`, `alice.@`, `corp..example`, `-corp.example`). If a
pattern is truly required (a database constraint, a JSON Schema), use the HTML Standard's,
which is the one in [reference/plain-address.md](reference/plain-address.md), matched
against the whole string (trap below).

### 4. Access by domain: one plain string, checked and sent to

An allow-list is safe only if the domain it checks is the domain the mail goes to. Do not
take the domain apart by hand; accept only addresses so plain that every library reads the
same mailbox, and use the returned string everywhere afterwards:

```python
import re

# The HTML Standard's "valid email address" (html.spec.whatwg.org), unchanged.
HTML_EMAIL = re.compile(
    r"[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?"
    r"(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*"
)


def plain_address(raw: str) -> str | None:
    """The address to check and to send to, or None if raw is not a plain address."""
    if len(raw) > 254 or not HTML_EMAIL.fullmatch(raw):
        return None
    local, domain = raw.split("@")
    if len(local) > 64 or local.startswith(".") or local.endswith(".") or ".." in local:
        return None
    if "%" in local or "!" in local or "=?" in local:  # relay routing, RFC 2047 encoded words
        return None
    return local + "@" + domain.lower()


def company_address(raw: str) -> str | None:
    address = plain_address(raw)
    if address is None or address.split("@")[1] != "corp.example":
        return None
    return address  # send the confirmation to this string and store this string
```

The same gate in JavaScript/TypeScript, Go, Java, PHP and Ruby is in
[reference/plain-address.md](reference/plain-address.md). The six versions were run on
emailguard's 110,618-string corpus: they accept the same 11,554 strings, every one a valid
RFC 5321 mailbox, and all twelve modeled libraries that accept one read the same local part
and domain (the one exception is email-validator lower-casing role names like
`Postmaster@`). If subdomains belong to the company, also allow
`domain.endswith(".corp.example")`, with the dot.

When the input may carry a display name (`Alice <alice@corp.example>`), parse it with the
library that sends the mail, put the parser's address through the gate, and send to what the
gate returns, never to the raw text. Checking one string and sending another is the shape of
CVE-2023-27043:

```console
$ proofkit emailguard desync 'alice@example.org)<bob@example.org>'
alice@example.org)<bob@example.org>: agree
  local "alice" domain "example.org"  python-legacy
  rejected  python email-validator django go validator-js php php-unicode jakarta jakarta-validate ruby chromium
```

Python's `email.utils.parseaddr` before the CVE-2023-27043 fix (and with `strict=False`
after it) pulls `alice@example.org` out of a string that no library accepts as an address;
code that approves that domain and then hands the raw string to a mailer approves one
address and sends to another.

Then run every address the user is worried about, and the
[allow-list cases](fixtures/allowlist-cases.txt), through `emailguard`; each case with its
output is in [reference/allow-list-tests.md](reference/allow-list-tests.md), ready to copy
into a unit test.

### 5. Prove ownership by sending

Syntax says nothing about who reads the mailbox. Before an address grants anything, send a
single-use link to the string the gate returned and grant access when it is opened. Check
deliverability (email-validator's `check_deliverability`, an MX lookup) only to catch typos
in the domain, never as proof.

### 6. Report

For each check: the question it answers, the library or pattern it uses, the strings it
gets wrong (from `proofkit emailguard check`/`desync`, quoted), whether the checked string is the
string used afterwards, and the fix. Say which verdicts came from emailguard models and
which from running the project's own code.

## Traps, each shown by running it

### Suffix and substring checks on the domain

```console
$ proofkit emailguard check alice@evilcorp.example alice@corp.example.evil.example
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
```

Both are perfectly ordinary addresses at someone else's domain: `endswith("corp.example")`
admits the first, `includes("@corp.example")` the second. Compare the whole domain for
equality, or the suffix with its leading dot.

### `@` inside quotes, display names and comments

```console
$ proofkit emailguard check '"alice@corp.example"@evil.example'
"alice@corp.example"@evil.example
  rfc5321: valid, "alice@corp.example"@evil.example
  rfc5322: addr-spec
  html: invalid
  hazards: quoted-local (byte 0), quoted-at (byte 6)
$ proofkit emailguard desync '"alice@corp.example" <mallory@evil.example>'
"alice@corp.example" <mallory@evil.example>: agree
  local "mallory" domain "evil.example"  python python-legacy go jakarta jakarta-validate
  rejected  email-validator django validator-js php php-unicode ruby chromium
```

The first is a valid address at `evil.example`; `split("@")[1]` returns `corp.example"`
and `split("@", 1)[1]` returns `corp.example"@evil.example`. The second is a display name:
the parsers deliver to `mallory@evil.example`. `/^\S+@\S+\.\S+$/` accepts the first, and
`includes("@corp.example")` passes both.

### Encoded words and relay routing in the local part

```console
$ proofkit emailguard check '=?utf-8?q?mallory=40evil.example=3e=20?=@corp.example' 'alice%mallory.example@corp.example'
=?utf-8?q?mallory=40evil.example=3e=20?=@corp.example
  rfc5321: valid, =?utf-8?q?mallory=40evil.example=3e=20?=@corp.example
  rfc5322: addr-spec
  html: valid
  hazards: encoded-word (byte 0)
alice%mallory.example@corp.example
  rfc5321: valid, alice%mallory.example@corp.example
  rfc5322: addr-spec
  html: valid
  hazards: percent-hack (byte 5)
```

Both are valid, at `corp.example`, and every modeled validator accepts them. But a mailer
that decodes RFC 2047 words in addresses turns the first local part into
`mallory@evil.example> ` (with the `>` and the space), so the address it writes ends after
`evil.example` (PortSwigger,
[Splitting the email atom](https://portswigger.net/research/splitting-the-email-atom)); a
relay that honours the percent hack forwards the second to `alice@mallory.example`. The gate
rejects `=?`, `%` and `!`.

### `$` matches before a final newline

```console
$ python3 -c 'import re; print(bool(re.match(r"^[a-z]+@corp\.example$", "alice@corp.example\n")))'
True
```

In Python and PHP (`preg_match` without the `D` flag) `$` also matches before a final `\n`;
in Ruby `^` and `$` match at every line, so `"x\nalice@corp.example"` passes. Use
`re.fullmatch`, `\z` (PHP, Ruby: `\A...\z`), Java's `matches()`. In JavaScript a `g` flag
makes `test()` keep `lastIndex`, so the same address passes and fails on alternate calls
(the bug in `web/src/invite.ts`).

### Line breaks and header injection

```console
$ proofkit emailguard check -x 'alice@corp.example\r\nBcc: mallory@evil.example'; echo "exit=$?"
alice@corp.example\r\nBcc: mallory@evil.example
  rfc5321: invalid: character not allowed here (at byte 18)
  rfc5322: invalid: character not allowed here (at byte 5)
  html: invalid
  hazards: line-break (byte 18), source-route (byte 23), whitespace (byte 24)
exit=1
```

Code that builds headers or SMTP commands by hand must reject CR and LF; Chromium removes
them from an `<input type=email>` value before it validates, so the server sees a different
string from the one the browser checked, and must check again.

### Case, and the Turkish I

Domains are case-insensitive, so lower-case the domain (ASCII) before comparing; a deny-list
that compares as typed lets `EVIL.example` through. In Java, `toLowerCase()` uses the default
locale, and in a Turkish locale `MAIL.IBM.COM` becomes `maıl.ıbm.com`: use
`toLowerCase(Locale.ROOT)`. Local parts are case-sensitive in the RFCs and case-insensitive at
nearly every provider: keep the local part as typed for sending, and decide deliberately
whether the uniqueness key lower-cases it. Do not strip dots or `+tags` for everyone; that is
one provider's rule.

### Look-alike characters, IDN and non-ASCII

```console
$ proofkit emailguard check 'alice＠corp.example' 'alice@corp。example' > /dev/null; echo "exit=$?"
exit=1
$ proofkit emailguard check --smtputf8 'ünal@bücher.de'
ünal@bücher.de
  rfc5321 (smtputf8): valid, ünal@bücher.de
  rfc5322: addr-spec
  html: invalid
  hazards: non-ascii (byte 0)
```

The full-width `＠` and the ideographic `。` become `@` and `.` after NFKC or IDNA mapping.
Non-ASCII addresses are valid only where every hop speaks SMTPUTF8; an IDN domain should be
compared in its `xn--` form after the mailer's own IDNA conversion. The gate accepts ASCII
only, which suits an allow-list.

### Trailing dot and length

`alice@corp.example.` is rejected by every library except Python's `email.utils`, which
returns the domain `corp.example.` (DNS treats it as `corp.example`), so a deny-list compared
with `==` misses it. An address is at most 254 octets and its local part 64 (RFC 5321
§4.5.3.1); `proofkit emailguard check` reports both.

### SSO: let the identity provider answer

With "Sign in with Google", restrict to a Workspace domain by the verified ID token's `hd`
claim, not by the email's domain, and key users by `sub`
([Google OpenID Connect reference](https://developers.google.com/identity/openid-connect/reference)).
With Microsoft Entra ID, never authorize on the `email` claim
([MSRC, 2023](https://msrc.microsoft.com/blog/2023/06/potential-risk-of-privilege-escalation-in-azure-ad-applications));
restrict by the tenant ID and key users by their object ID. Any other provider: use only an
email whose `email_verified` is true, and still pass it through the gate.

## More in the reference

- [reference/plain-address.md](reference/plain-address.md): the gate in Python,
  JavaScript/TypeScript, Go, Java/Kotlin, PHP and Ruby, how it was tested, display names and
  internationalized addresses.
- [reference/libraries.md](reference/libraries.md): what each validator and parser accepts,
  run through emailguard's models, and which call to use for a form check in each stack.
- [reference/allow-list-tests.md](reference/allow-list-tests.md): the allow-list cases with
  emailguard's verdict for each, to copy into unit tests.
