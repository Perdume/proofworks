# What each library accepts

emailguard's models are the libraries below, each equal to the real library at the pinned
version on 110,618 strings (exhaustive short strings, generated addresses, header forms,
length limits, grammar edge cases, published research strings). Run them instead of
recalling what a validator accepts:

```console
$ proofkit emailguard models
python           parser    Python 3.13 email.utils.parseaddr(s) [only comments and groups nested at most 100 deep (CPython raises RecursionError past its recursion limit)]
python-legacy    parser    Python 3.13 email.utils.parseaddr(s, strict=False) (= Python <= 3.12.5) [only comments and groups nested at most 100 deep (CPython raises RecursionError past its recursion limit)]
email-validator  validator email-validator 2.4.0 validate_email(s).normalized [only ASCII inputs without "xn--" (Unicode input goes through NFC and IDNA 2008)]
django           validator Django 6.1.4 EmailValidator()(s)
go               parser    Go 1.24 net/mail.ParseAddress(s).Address
validator-js     validator validator.js 13.15.35 isEmail(s)
php              validator PHP 8.3 filter_var(s, FILTER_VALIDATE_EMAIL)
php-unicode      validator PHP 8.3 filter_var(s, FILTER_VALIDATE_EMAIL, FILTER_FLAG_EMAIL_UNICODE)
jakarta          parser    Jakarta Mail 2.1.5 new InternetAddress(s).getAddress()
jakarta-validate parser    Jakarta Mail 2.1.5 new InternetAddress(s).validate()
ruby             validator Ruby 3.3 URI::MailTo::EMAIL_REGEXP.match?(s)
chromium         validator Chromium 158 <input type=email> value
```

A **parser** returns an address and is what a mailer uses to decide where mail goes; a
**validator** only says yes or no. `desync` prints, for each string, who reads which local
part and domain, and who rejects it:

## Ordinary addresses that hand-written checks reject

```console
$ proofkit emailguard desync "o'brien@corp.example" bob@studio.photography Alice.Smith@CORP.EXAMPLE
o'brien@corp.example: agree
  local "o'brien" domain "corp.example"  python python-legacy email-validator django go validator-js php php-unicode jakarta jakarta-validate ruby chromium
bob@studio.photography: agree
  local "bob" domain "studio.photography"  python python-legacy email-validator django go validator-js php php-unicode jakarta jakarta-validate ruby chromium
Alice.Smith@CORP.EXAMPLE: agree
  local "Alice.Smith" domain "corp.example"  python python-legacy email-validator django go validator-js php php-unicode jakarta jakarta-validate ruby chromium
```

Every library accepts an apostrophe, a long top-level domain and capitals. (desync compares
domains without case; `check` prints the domain as typed.)

## Where they disagree

```console
$ proofkit emailguard desync admin@example 'user@[192.0.2.1]' .user@example.com 'John Doe <jdoe@example.com>'
admin@example: agree
  local "admin" domain "example"  python python-legacy go jakarta jakarta-validate ruby chromium
  rejected  email-validator django validator-js php php-unicode
user@[192.0.2.1]: agree
  local "user" domain "[192.0.2.1]"  python-legacy django go php php-unicode jakarta jakarta-validate
  rejected  python email-validator validator-js ruby chromium
.user@example.com: agree
  local ".user" domain "example.com"  python python-legacy ruby chromium
  rejected  email-validator django go validator-js php php-unicode jakarta jakarta-validate
John Doe <jdoe@example.com>: agree
  local "jdoe" domain "example.com"  python python-legacy go jakarta jakarta-validate
  rejected  email-validator django validator-js php php-unicode ruby chromium
```

- A domain without a dot is valid in the RFCs and in HTML; email-validator, Django,
  validator.js and PHP reject it.
- Domain literals (`[192.0.2.1]`) are valid RFC 5321; the browser, validator.js and Python
  3.13 reject them. Nobody needs them in a sign-up form.
- `.user@` and `a..b@` are invalid in every RFC but valid under the HTML rule, so Chromium
  and Ruby's `EMAIL_REGEXP` accept them, and so does Python's parser.
- The parsers (Python, Go, Jakarta) accept a display name and return the address inside it.
  Never treat a parser's success as "the input was a bare address": compare its address with
  the input, or put the address through the plain-address gate.

## Non-ASCII

```console
$ proofkit emailguard desync é@example.com user@bücher.de
é@example.com: agree
  local "é" domain "example.com"  python python-legacy go validator-js php-unicode jakarta jakarta-validate
  rejected  django php ruby chromium
  not modeled  email-validator
user@bücher.de: agree
  local "user" domain "bücher.de"  python python-legacy django go validator-js jakarta jakarta-validate
  rejected  php php-unicode ruby chromium
  not modeled  email-validator
```

PHP rejects Unicode domains even with `FILTER_FLAG_EMAIL_UNICODE`, which only admits a
non-ASCII local part. email-validator accepts both of these with its defaults (Unicode input
goes through NFC and IDNA 2008, which emailguard does not model). Chromium's `type=email`
rejects both, so a form that must accept them needs `type=text` and a server-side check.

## Normalization

```console
$ proofkit emailguard desync INFO@corp.example
INFO@corp.example: local-split
  local "INFO" domain "corp.example"  python python-legacy django go validator-js php php-unicode jakarta jakarta-validate ruby chromium
  local "info" domain "corp.example"  email-validator
```

email-validator's `normalized` lower-cases the domain and RFC 2142 role names (`INFO@`,
`Postmaster@`), and keeps other local parts as typed. If one code path stores `normalized`
and another stores the raw string, the same person gets two keys.

## Which call to use for a form check

| Stack | Call | Notes |
|---|---|---|
| Browser | `<input type="email">` | The HTML rule. Chromium strips CR, LF and surrounding white space before validating, so the server must validate the submitted value again. |
| Python | `email_validator.validate_email(s, check_deliverability=False).normalized`; Django `EmailValidator` / `EmailField`; Pydantic `EmailStr` (uses email-validator) | `email.utils.parseaddr` is a parser, not a validator: it accepts display names and comments. |
| Node | validator.js `isEmail(s)` | Zod's `.email()` and Yup's `.email()` carry their own patterns, not modeled: test them with the fixture lists. |
| Go | `mail.ParseAddress(s)`, then require `addr.Address == s` and `addr.Name == ""` | Without the comparison it accepts `John Doe <jdoe@example.com>` and comments. |
| PHP | `filter_var($s, FILTER_VALIDATE_EMAIL)` | Rejects dotless and Unicode domains. Laravel's `email` rule uses another library: test it. |
| Java | `new InternetAddress(s).validate()` (Jakarta Mail) | Accepts display names unless you compare `getAddress()` with the input. Hibernate Validator `@Email` is not modeled. |
| Ruby | `URI::MailTo::EMAIL_REGEXP.match?(s)` | The HTML rule, anchored with `\A`/`\z`. |

For a decision about **access**, none of these is enough on its own: use the gate in
[plain-address.md](plain-address.md).
