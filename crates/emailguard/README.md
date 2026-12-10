# emailguard

Email address syntax as the RFCs define it, and what real parsers and validators make of
the same string.

An email address passes through several pieces of software that each have their own idea
of the syntax: a form validator, a framework's validator, the mail library that builds the
message, the SMTP client. They disagree about quoted local parts, comments, domain
literals, obsolete routes, dots, white space and non-ASCII characters, and a string that
one of them validates as `x@good.example` can be delivered by another to a different
mailbox. `emailguard` gives three things:

- **The RFC judgments, checked against the RFC text.** RFC 5321 `Mailbox` (what goes in
  `RCPT TO:<...>`), with the §4.5.3.1 size limits, IPv4/IPv6/general address literals and
  SMTPUTF8 (RFC 6531); RFC 5322 `addr-spec` and `mailbox` with comments, folding white
  space, quoted strings, the obsolete syntax (with verified erratum 1908) and RFC 6532
  UTF-8, returning each part's semantic value; and the HTML Standard's "valid email
  address". All twelve judgments agree with an independent reading of the ABNF, extracted
  verbatim from the RFC texts and matched with set semantics, on 110,618 strings.
- **desync**: models of twelve real parsers and validators (Python `email.utils`, before
  and after CVE-2023-27043; `email-validator`; Django; Go `net/mail`; validator.js; PHP
  `filter_var`, with and without the Unicode flag; Jakarta Mail `InternetAddress`, with and
  without `validate()`; Ruby `URI::MailTo`; Chromium `<input type=email>`), each equal to
  the real library at a pinned version on all 110,618 strings. `desync` runs them all and
  reports when two read different domains or local parts, and when a parser returns an
  address that it reads differently when it parses it again.
- **hazards**: 22 kinds of syntax that mail software routes, rewrites or displays in
  surprising ways (percent hack, bang paths, encoded words, quoted `@`, comments, routes,
  line breaks, Unicode folding and invisible characters, ...). On the corpus, every string
  that two models read as different mailboxes has at least one hazard.

The library is `no_std` + `alloc`, has zero dependencies, `#![forbid(unsafe_code)]`, and
builds for `wasm32-unknown-unknown`.

## Use

```
emailguard check 'user@example.com'                    # RFC 5321, RFC 5322, HTML, hazards
emailguard check --smtputf8 'é@bücher.de'
emailguard desync 'alice@example.org)<bob@example.org>'   # what each of 12 libraries reads
emailguard models                                       # the libraries and versions
emailguard check --json -x 'a\r\n@example.com'          # one JSON object per input
```

The command line follows the repository's [CLI.md](../../CLI.md). With no address arguments
each command reads one per line from standard input (blank lines skipped, CRLF allowed); `-x`
reads `\xHH`, `\t`, `\r`, `\n` and `\\` escapes. Exit status: 0 clean; 1 when an address is
not a valid RFC 5321 Mailbox or has a hazard (`check`), or when two models read different
mailboxes, a parser's address does not parse back, or the model of a parser does not cover
the address (`desync`); 2 usage error.

`--json` writes JSON Lines with the shared fields `input`, `ok` and `findings`, then the
tool's own fields. `check` findings are `emailguard/invalid-mailbox` (high) and one per
hazard, `emailguard/<hazard>` with the severity of `HazardKind::severity` and its byte
offset `at`; the line also carries `rfc5321`, `rfc5322`, `html` and `hazards`. `desync`
findings are `emailguard/local-split` or `emailguard/domain-split` (high),
`emailguard/unstable-reparse` (medium) and `emailguard/parser-not-modeled` (medium: comments
or groups nested deeper than the models of Python's parser go, see [SPEC.md](SPEC.md)); the
line also carries `verdict` and `models`, one entry per model with its `reading`, `address`,
`local`, `domain` and `stable`.

```
$ emailguard check --json 'a%b@example.com'
{"input":"a%b@example.com","ok":false,"findings":[{"rule":"emailguard/percent-hack","severity":"high","message":"'%' in the local part: relays may route user%host@relay to user@host","at":1}],"rfc5321":{"valid":true,"local":"a%b","domain":"example.com","canonical":"a%b@example.com"},"rfc5322":{"valid":true,"form":"addr-spec"},"html":true,"hazards":[{"kind":"percent-hack","at":1}]}
```

```
$ emailguard check '"Fred Bloggs"@example.com'
"Fred Bloggs"@example.com
  rfc5321: valid, "Fred Bloggs"@example.com
  rfc5322: addr-spec
  html: invalid
  hazards: quoted-local (byte 0)

$ emailguard desync 'alice@example.org)<bob@example.org>'
alice@example.org)<bob@example.org>: agree
  local "alice" domain "example.org"  python-legacy
  rejected  python email-validator django go validator-js php php-unicode jakarta jakarta-validate ruby chromium
```

(The second is CVE-2023-27043: Python before the fix read the first address out of a
string that is not an address at all; Python 3.13 rejects it.)

As a library:

```rust
use emailguard::{desync, hazards, rfc5321, rfc5322};

let m = rfc5321::parse_mailbox("\"abc\"@example.com", rfc5321::Options::default()).unwrap();
assert_eq!(m.canonical(), "abc@example.com");

let a = rfc5322::parse_addr_spec("pete(his account)@silly.test", rfc5322::Options::default()).unwrap();
assert_eq!((a.local.as_str(), a.cfws), ("pete", true));

assert!(hazards::scan("user%evil.example@relay.example").iter().any(|h| h.kind == hazards::HazardKind::PercentHack));
assert_eq!(desync::analyze("user@example.com").verdict(), desync::Verdict::Agree);
```

## How it is checked

`make verify` (under a minute, no network):

- **models**: every model's result on every corpus string (110,618: exhaustive short
  strings over the special characters, generated addresses and header forms, length
  boundaries, grammar edge cases, published research strings and their mutations) is
  digested in blocks and compared with digests of the real libraries' results
  (`tests/data/oracle-record.tsv`).
- **spec**: the twelve RFC/HTML judgments on the same corpus against digests of the ABNF
  reference (`tests/data/spec-record.tsv`); RFC 5322 Appendix A and RFC 5321 examples.
- **desync**: every split on the corpus has a hazard (except email-validator lowercasing an
  RFC 2142 role name like `INFO@`); 40,000 plain addresses are read identically by every
  library that accepts them; the published CVE-2023-27043 and PortSwigger reproducers.
- **nesting**: the two Python models give CPython's answers on 205 addresses with comments
  and groups nested up to 100 deep (`tests/data/nesting-record.tsv`) and say "not modeled"
  beyond, where CPython raises `RecursionError` at a depth that depends on its recursion
  limit (CVE-2023-36632); the RFC 5322 judgments read comments nested 300,000 deep; and
  every judgment, model and scan answers for 200,000 repetitions of each character that
  opens something on a 256 KiB stack.

`make verify-full` rebuilds the real libraries at their pins
([research/emailguard/oracles](../../research/emailguard/oracles): `requirements.txt`,
`package-lock.json`, `go.mod`, the Jakarta Mail API jar, the system PHP, Ruby and
Playwright's Chromium), re-runs them on the corpus and requires the recorded digests;
re-extracts the grammar from the RFC texts and requires it to be unchanged; runs the ABNF
reference ([research/emailguard/spec](../../research/emailguard/spec)) and requires
line-by-line equality with emailguard; regenerates the PCRE2 and JDK character tables
the PHP and Jakarta models use; and re-runs CPython on the nested addresses, measuring again
where it raises `RecursionError`.

[SPEC.md](SPEC.md) lists what each judgment and model covers, and
[FINDINGS.md](FINDINGS.md) what the comparison showed.
