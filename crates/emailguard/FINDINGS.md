# Findings

Observed with Python 3.13.18 (`email.utils`), email-validator 2.4.0 (idna 3.21), Django
6.1.4, Go 1.24.7 (`net/mail`), validator.js 13.15.35 on Node 22.23.5, PHP 8.3.6 (PCRE2
10.42), jakarta.mail-api 2.1.5 on Java 21, Ruby 3.3.6 (uri 0.13.1) and Chromium 158; the
RFC texts as published at rfc-editor.org. Every row below was run through the real
libraries; `emailguard check` and `emailguard desync` print the same from the models.

## The RFC grammar

**RFC 5322's own example of obsolete white space is valid in the strict grammar.**
Appendix A.6.3 shows a display name followed by a line of only white space before the
angle address (`Mary Smith\r\n  \r\n          <mary@example.net>`) as an example of the
obsolete syntax. The strict grammar already accepts it: `display-name` ends with a word
whose trailing `[CFWS]` holds the first fold, and `angle-addr` starts with a `[CFWS]` that
holds the second. Two CFWS productions meet in the same way between any two words of a
display name. One CFWS cannot hold two folds in a row in the strict grammar, so a parser
that consumes "the CFWS" once at each gap rejects these strings; emailguard's first
version did, and the ABNF reference caught it on the grammar-edge part of the corpus.

**Erratum 1908 matters for addresses.** The obsolete `obs-FWS` as published,
`1*WSP *(CRLF 1*WSP)`, must start with a space or tab; the verified correction,
`1*([CRLF] WSP)`, may start with a fold. `a@b\r\n \r\n ` is an obsolete `addr-spec` only
under the corrected rule. emailguard and its reference use the correction.

**The HTML Standard's ABNF and its regular expression agree** on all 110,618 corpus
strings, including the 63-character label limit that the ABNF states in a comment.

**`[IPv6:...]` cannot fall back to the general literal.** `General-address-literal =
Standardized-tag ":" 1*dcontent`, and `IPv6` is an `Ldh-str`, so `[IPv6:zzz]` matches
the ABNF as a general literal with the tag `IPv6`. The tag is registered with IANA, but
for the `IPv6-address-literal` production. emailguard reads it as an IPv6 literal that
must hold an `IPv6-addr` and rejects `[IPv6:zzz]`; no other tag is registered, so every
general literal is rejected unless `unregistered_tags` is set.

## Who accepts what

✓ accepted, · rejected. 5321: RFC 5321 `Mailbox` (utf8: only with SMTPUTF8); 5322: RFC
5322 `mailbox` (obs: only in the obsolete syntax); HTML: "valid email address".

| string | 5321 | 5322 | HTML | python | python-legacy | email-validator | django | go | validator-js | php | php-unicode | jakarta | jakarta-validate | ruby | chromium |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `user@example.com` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| `"Abc@def"@example.com` | ✓ | ✓ | · | ✓ | ✓ | · | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | · | · |
| `"Fred Bloggs"@example.com` | ✓ | ✓ | · | ✓ | ✓ | · | · | ✓ | ✓ | · | · | ✓ | ✓ | · | · |
| `Fred\ Bloggs@example.com` | · | · | · | ✓ | ✓ | · | · | · | · | · | · | ✓ | ✓ | · | · |
| `!def!xyz%abc@example.com` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| `user@[192.0.2.1]` | ✓ | ✓ | · | · | ✓ | · | ✓ | ✓ | · | ✓ | ✓ | ✓ | ✓ | · | · |
| `user@[IPv6:2001:db8::1]` | ✓ | ✓ | · | · | ✓ | · | · | · | · | ✓ | ✓ | ✓ | ✓ | · | · |
| `admin@example` | ✓ | ✓ | ✓ | ✓ | ✓ | · | · | ✓ | · | · | · | ✓ | ✓ | ✓ | ✓ |
| `user@example.com.` | · | · | · | ✓ | ✓ | · | · | · | · | · | · | · | · | · | · |
| `.user@example.com` | · | · | ✓ | ✓ | ✓ | · | · | · | · | · | · | · | · | ✓ | ✓ |
| `us..er@example.com` | · | · | ✓ | ✓ | ✓ | · | · | · | · | · | · | · | · | ✓ | ✓ |
| `"john..doe"@example.org` | ✓ | ✓ | · | ✓ | ✓ | · | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | · | · |
| `é@example.com` | utf8 | ✓ | · | ✓ | ✓ | ✓ | · | ✓ | ✓ | · | ✓ | ✓ | ✓ | · | · |
| `user@bücher.de` | utf8 | ✓ | · | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | · | · | ✓ | ✓ | · | · |
| `John Doe <jdoe@example.com>` | · | ✓ | · | ✓ | ✓ | · | · | ✓ | · | · | · | ✓ | ✓ | · | · |

(email-validator's answers on the two non-ASCII rows come from the real library; the model
covers ASCII input only.) The HTML rule, and Ruby and Chromium with it, accept local parts
that start with a dot or contain two dots, which no RFC allows and no other library here
accepts. Only Python (in both modes) accepts a trailing dot in the domain. Python 3.13 rejects every
domain literal; before the CVE-2023-27043 fix it accepted them.

## Normalization

- email-validator returns RFC 2142 role names in lowercase (`INFO@localhost.COM` becomes
  `info@localhost.com`; other local parts keep their case) and the domain in lowercase. On
  the corpus these are the only strings whose readings differ without any hazard.
- Chromium removes every CR and LF from the value and trims ASCII white space before it
  validates, so the submitted address can differ from the string that was set.

## Published cases, reproduced

| string | reading |
|---|---|
| `alice@example.org)<bob@example.org>` | Python before the CVE-2023-27043 fix: `alice@example.org`; Python 3.13 rejects; every other library rejects |
| `collab%psres.net(@example.com` | Python before the fix: `collab%psres.net` (no domain), the PortSwigger "Splitting the email atom" case; everyone else rejects |

## Desync on the corpus

On the 110,618 corpus strings, all twelve libraries reject 29,964; 75,875 are read as the
same mailbox by every library that accepts them; 760 are read with different local parts
and 4,019 with different domains; for 7,148 a parser returns an address that it reads
differently when it parses it again. Every one of these strings carries at least one
hazard, except four role-name strings that email-validator lowercases.

Splits that look security-relevant are not listed in this file. They are recorded
privately until it is decided how to disclose them.
