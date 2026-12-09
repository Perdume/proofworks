# emailguard: what each judgment and model covers

## RFC judgments

### RFC 5321 `Mailbox` (`rfc5321::parse_mailbox`)

The ABNF of RFC 5321 §4.1.2 and §4.1.3 (`atext` from RFC 5322 §3.2.3), plus:

| rule | source | emailguard |
|---|---|---|
| `Snum` | §4.1.3 comment: "a decimal integer value in the range 0 through 255" | enforced; leading zeros allowed (`[010.0.0.1]`) |
| `IPv6-comp`, `IPv6v4-comp` | §4.1.3 comments: at most 6 (4) groups besides `::` | enforced |
| `"IPv6:"` | ABNF strings are case-insensitive (RFC 5234 §2.3) | `[ipv6:::1]` is IPv6 |
| `Standardized-tag` | "MUST be specified in a Standards-Track RFC and registered with IANA" | the registry holds only `IPv6`, which has its own production, so a general literal is rejected (`ErrorKind::UnregisteredTag`); `Options::unregistered_tags` accepts every `Ldh-str` tag except `IPv6`, whose content must be an `IPv6-addr` |
| sizes | §4.5.3.1.1-3, RFC 1035 §2.3.4 | local part <= 64 octets, domain <= 255, mailbox <= 254 (the path with `<>` <= 256), ASCII label <= 63; `Options::no_limits` turns them off |
| SMTPUTF8 | RFC 6531 §3.3: `atext` and `qtextSMTP` take UTF-8, `sub-domain =/ U-label` | `Options::smtputf8`; a U-label is checked structurally: ASCII letters, digits and hyphens plus non-ASCII characters that are not white space or controls, no hyphen first or last, no `--` as 3rd and 4th character, A-label (`xn--` + Punycode, RFC 3492) <= 63 octets. IDNA2008 code point validity (RFC 5892), NFC, bidi and CONTEXTJ rules are **not** checked |

`Mailbox::canonical()` writes the local part as a `Dot-string` when its value is one
(§4.1.2 "SHOULD use the Dot-string form") and otherwise as a `Quoted-string` escaping only
`"` and `\`.

### RFC 5322 `addr-spec` and `mailbox` (`rfc5322::parse_addr_spec`, `parse_mailbox`)

RFC 5322 §3.2-3.4 and, with `Options::obsolete`, §4.1 and §4.4: `obs-local-part`,
`obs-domain`, `obs-FWS`, `obs-qp`, `obs-NO-WS-CTL` in quoted strings, comments and domain
literals, `obs-phrase`, `obs-angle-addr` routes. `obs-FWS` is the corrected rule of verified
erratum 1908, `1*([CRLF] WSP)`; the other verified technical errata of RFC 5322 (1905,
3979, 6639) concern rules outside addresses. With `Options::utf8`, RFC 6532 §3.2 adds UTF-8
to `VCHAR`, `ctext`, `atext`, `qtext` and `dtext`.

The result carries the semantic value of each part (§3.2.4, §3.4.1): quotes, quoted-pair
backslashes, comments and folds removed; `obsolete` says the strict grammar alone rejects
the string; `cfws` that comments or folding white space appeared.

The grammar is ambiguous only in where CFWS ends. Nothing that may follow CFWS can start
one, so CFWS is consumed greedily, except where two CFWS productions meet: between the
words of a display name (one word's trailing `[CFWS]`, the next one's leading) and between
the last word and `<`. There the strict grammar allows two folds in a row, which one CFWS
does not, and the parser consumes two.

### HTML "valid email address" (`html::is_valid_email`)

The HTML Standard's ABNF (4.10.5.1.5), which equals its regular expression on every corpus
string (checked by the reference), and `html::input_value`, the value sanitization of
`<input type=email>` followed by that check.

### The reference

[research/emailguard/spec](../../research/emailguard/spec): `extract.py` copies the rules
reachable from `addr-spec`, `mailbox` and `Mailbox` out of the RFC texts (RFC 5234 B.1,
5321, 5322, 6531, 6532, 3629) into `grammar.abnf`, applying only erratum 1908; `check.py`
parses that ABNF (RFC 5234 with RFC 7405 `%s`/`%i`) and matches octet strings with set
semantics (each rule returns every end position), so no grammar ambiguity needs handling.
The prose rules above are filters on rules (`Snum`, `IPv6-comp`, `IPv6v4-comp`,
`Standardized-tag`, `sub-domain`, the HTML `label`), the U-label check uses Python's own
`punycode` codec, and the size limits are applied to the split found by the matcher.
Twelve judgments (strict/obsolete x ASCII/UTF-8 x `addr-spec`/`mailbox`; `Mailbox` ASCII,
SMTPUTF8, any tag without limits; HTML) are compared on every corpus string.

## Models

Each model reproduces what the library returns for a Rust `&str` (valid UTF-8): the
address it hands to the caller, or a rejection. Strings are processed in the library's own
unit: Python code points, Go bytes and runes, JavaScript and Java UTF-16 code units, PHP
bytes (or code points with the `u` flag).

| id | call | kind | notes |
|---|---|---|---|
| `python` | `email.utils.parseaddr(s)`, CPython 3.13.18 | parser | the CVE-2023-27043 fix: rejects unbalanced parentheses, more than one address, `[` in the result |
| `python-legacy` | `email.utils.parseaddr(s, strict=False)` | parser | the parser of Python <= 3.12.5 |
| `email-validator` | `validate_email(s, check_deliverability=False).normalized`, 2.4.0 | validator | only ASCII inputs without `xn--` are modeled (`Reading::Unmodeled` otherwise): Unicode input goes through NFC and IDNA 2008 (`idna` 3.21) |
| `django` | `EmailValidator()(s)`, Django 6.1.4 | validator | Python `re` semantics, including its case folding |
| `go` | `net/mail.ParseAddress(s).Address`, Go 1.24.7 | parser | RFC 2047 words in display names, including the charset errors that reject |
| `validator-js` | `isEmail(s)`, validator 13.15.35 (Node 22) | validator | default options |
| `php` | `filter_var(s, FILTER_VALIDATE_EMAIL)`, PHP 8.3.6 (PCRE2 10.42) | validator | the regular expression, with its length lookaheads |
| `php-unicode` | the same with `FILTER_FLAG_EMAIL_UNICODE` | validator | PCRE2 `\pL`/`\pN` tables in `src/tables.rs`, caseless folding of `K` and `ſ` |
| `jakarta` | `new InternetAddress(s).getAddress()`, jakarta.mail-api 2.1.5 (Java 21) | parser | |
| `jakarta-validate` | the same followed by `validate()` | parser | |
| `ruby` | `URI::MailTo::EMAIL_REGEXP.match?(s)`, Ruby 3.3.6 | validator | the HTML Standard's expression |
| `chromium` | `<input type=email>`: `value` and `validity.typeMismatch`, Chromium 158 | validator | accepted value = the sanitized string |

`tests/models.rs` requires every model to give the real library's result on every corpus
string; `make verify-full` re-runs the real libraries.

## desync

`desync::analyze` runs every model and splits each accepted address into a local part and a
domain where that library splits it: validators accept the string itself and split at the
last `@`; Go returns the local part unquoted, so its domain is also after the last `@`;
Python and Jakarta return the quoted form, split at the last `@` outside quotes and
brackets. Domains are compared ASCII case-insensitively, local parts by value (complete
quoted strings unquoted). The verdict is `DomainSplit` when two accepting libraries read
different domains (or one a domain and the other none), `LocalSplit` when only local parts
differ, `Agree` otherwise. For parsers, `View::stable` says whether parsing the returned
address again gives the same mailbox.

## Limits

- The models cover one function each at one version; frameworks often wrap them
  (Django forms strip white space first, for example).
- A model is equal to its library on the corpus, not proven equal on all strings.
- U-labels are checked structurally, not against IDNA2008's code point tables.
