# Findings: how 25 base64 decoders disagree

Every reading below comes from the decoder models in `src/model.rs`, and each model reproduces
its real runtime on all 614,181 strings of the oracle corpus (`tests/models.rs`, re-run against
the runtimes by `make verify-full`). Every string quoted here is in that corpus, so the record
pins each quoted reading to the real call. `tests/findings.rs` checks every claim.

Runtimes: CPython 3.13.18, Go 1.24.7, Node.js 22.23.5, OpenJDK 21.0.13, Ruby 3.3.6, PHP 8.3.6,
Perl 5.38.2 with MIME::Base64 3.16_01. Browsers are covered through the WHATWG
forgiving-base64 algorithm, which Node's `atob` matches on the whole corpus.

Most of these behaviours are visible in each library's documentation or source when read one
at a time. What is new here is the side-by-side, machine-checked map: which call accepts what,
and where two of them accept the same string and return different bytes.

## Summary

| # | finding | example | who |
|---|---|---|---|
| F1 | "strict" options that still accept non-canonical unused bits | `aGVsbG9=` → `hello` | Python `validate=True`, PHP `strict`, Java, every browser's `atob`, Node, Go (default) |
| F2 | one six-byte string, three answers | `ab==cd` → `69 b7 1d` / `i` / error | Python & PHP / Node, Ruby, Perl / Go, Java, atob |
| F3 | URL-safe symbols silently dropped by standard decoders | `-_-_aGk=` → `hi` vs `fb ff bf 68 69` | Python default, Java MIME, Ruby, PHP, Perl vs Node, URL decoders |
| F4 | data after padding is invisible to some decoders | `YWRtaW4=.ZXZpbA==` → `admin` | Node, Ruby, Perl (PHP returns 9 bytes) |
| F5 | Node's `Buffer.from(s, 'base64')` never fails | `!!!!` → empty, `+/+/a` → 3 bytes | Node (also Ruby `decode64`, PHP, Perl) |
| F6 | Go's `.Strict()` still skips CR and LF anywhere | `\n` → empty, `aGVs\nbG8=` → `hello` | Go, all `.Strict()` encodings |
| F7 | exactly one of the 25 calls is canonical | | Ruby `Base64.strict_decode64` |
| F8 | PHP's strict mode skips whitespace and accepts missing padding | `aGVs bG8=` → `hello` | PHP `base64_decode($s, true)` |
| F9 | number of ≤4-character spellings of the single byte `f` ranges from 1 to 2,048 | `Zg==`, `Zh==`, `Zg`, `Z g`... | see table |
| F10 | a JWT signature has thousands of one-byte variants that decode to the same bytes | `…Jhwjyo` + `\n` | Node `base64url`, Perl; Go/Java/PyJWT-style: a few |

## F1. "Strict" is not canonical

RFC 4648 §3.5: when the last quantum has fewer than 24 bits, the unused bits of the last symbol
must be zero, and a decoder may reject input where they are not. Without that check, every
value whose length is not a multiple of 3 has 4 or 16 spellings: `aGVsbG8=` and `aGVsbG9=` are
both `hello`, `Zg==` and `Zh==` are both `f`.

17 of the 25 calls accept `aGVsbG9=` as `hello`, including the ones a reader would pick for
strictness: Python `base64.b64decode(s, validate=True)` (its docstring links to the "strict
base64 check"), PHP `base64_decode($s, true)`, Java `Base64.getDecoder()`, and `atob` (the WHATWG
algorithm discards the bits by definition). Only Go's `.Strict()` encodings and Ruby's
`strict_decode64` / `urlsafe_decode64` reject it.

Why it matters: anything that treats the string as the identity of the bytes (a token
revocation list, a replay cache, a dedupe key, a signature over the encoded form, a
content-addressed name) can be given a second string for the same value.

```
python3 -c 'import base64; print(base64.b64decode("aGVsbG9=", validate=True))'   # b'hello'
php -r 'var_dump(base64_decode("aGVsbG9=", true));'                              # "hello"
```

## F2. `ab==cd`: three answers from mainstream decoders

| reading | decoders |
|---|---|
| `69 b7 1d` (the `=` are skipped and decoding goes on) | Python `b64decode`, Python `urlsafe_b64decode`, PHP `base64_decode` |
| `69` (`i`; decoding stops at the first `=`) | Node `Buffer.from` (both encodings), Ruby `decode64`, Perl (both) |
| error | Python `validate=True`, Go, Java (all three), `atob`, Ruby `strict_decode64`, PHP strict |

Python's answer changed inside the 3.13 series. Before the fix for CVE-2026-3446
(CPython gh-145264, March 2026) the default decoder stopped at the first padded quad and
returned `i`, like Node (`Modules/binascii.c` of 3.13.1); the fix makes it skip the `=` and
continue (RFC 4648 §3.3 allows either), so the same program reads different bytes from
`ab==cd` on a 3.13 release from before March 2026 and on 3.13.18.
After the fix Python agrees with PHP and still disagrees with Node, Ruby and Perl. A front end
and a back end on different runtimes, or on different patch releases of the same one, can
validate one value and act on another.

## F3. Standard decoders drop URL-safe symbols instead of failing

`-_-_aGk=` is the canonical URL-safe encoding of `fb ff bf 68 69`.

| reading | decoders |
|---|---|
| `fb ff bf 68 69` | Node (both), Python `urlsafe_b64decode`, Go URL encodings, Java URL, Ruby `urlsafe_decode64`, Perl `decode_base64url` |
| `68 69` (`hi`): `-` and `_` skipped as junk | Python `b64decode` (default), Java MIME, Ruby `decode64`, PHP `base64_decode`, Perl `decode_base64` |
| error | Python `validate=True`, Go standard encodings, Java basic, `atob`, Ruby strict, PHP strict |

A base64url value given to the default Python or PHP decoder loses three bytes without an
error. The reverse also happens: Python `urlsafe_b64decode`, Ruby `urlsafe_decode64`, Perl
`decode_base64url` and Node accept standard `+` and `/` too, so both alphabets are one value.

## F4. Data after the padding

`aGVsbG8=aGVsbG8=` is `hello` to Node, Ruby `decode64` and Perl, which stop at the first `=`.
PHP keeps decoding through it and returns 10 bytes (`hello` followed by 5 bytes of misaligned
bits). Everyone else rejects it. `YWRtaW4=.ZXZpbA==` is `admin` to Node, Ruby and Perl: a
decoder used for checking and a decoder used for acting can see different data when one of
them is from this group.

## F5. Node's `Buffer.from(s, 'base64')` accepts every input

All 614,181 corpus strings are accepted (so is everything else: the legacy `nbytes` decoder
skips any byte outside both alphabets, stops at `=`, and keeps whatever it has). `!!!!` is an
empty buffer, `+/+/a` is `fb ff bf` (the dangling fifth symbol is dropped), `aGVsbG8!!` is
`hello`. `'base64url'` is the same decoder. Ruby `decode64`, PHP `base64_decode` (default) and
Perl `decode_base64` also never fail. Code that relies on these calls to reject malformed input
does not get a rejection.

## F6. Go's `.Strict()` still skips newlines

Go's `Strict()` checks the unused bits, but every Go decoder skips `\r` and `\n` anywhere, so
`aGVs\nbG8=` and `aGVs\r\nbG8=` are `hello` and `\n` alone is the empty value. This is
documented ("the input is still malleable, as new line characters (CR and LF) are still
ignored"); it is listed because it means no Go standard-library decoder is canonical.

## F7. Exactly one canonical decoder

`tests/canonical_models.rs` compares every model with each b64strict codec on all 28,792,867
strings of length 0..=4 over 73 representative bytes. Ruby's `Base64.strict_decode64` is the only
call that returns exactly what a canonical decoder returns on every one of them (and on 6.8
million further multi-quantum strings). Every other call has a short counterexample: `\n` for
Go (all), `atob` and PHP strict; `AA` for Java; `AAB=` for Python `validate=True` (unused bits
set); `A` (a lone symbol read as the empty value) for Node, Ruby `decode64`, PHP and Perl; `-` (skipped,
leaving the empty value) for Python's default and Java MIME; `=` for Python `urlsafe_b64decode`.

## F8. PHP's strict mode

`base64_decode($s, true)` rejects bytes outside the alphabet but skips TAB, LF, CR and space,
accepts a missing padding, and does not check unused bits: `aGVs bG8=`, `aGVsbG8` and
`aGVsbG9=` are all `hello`.

## F9. How many spellings does one byte have?

Every string of at most four characters over `A–Z a–z 0–9 + / - _ =` (20,456,441 strings,
`examples/spellings.rs`, re-counted by `make verify-full`) is decoded, and those read as `f`,
`fo` and `foo` are counted. Whitespace and other skipped bytes are left out; they would make
most counts unbounded.

| decoder | `f` | `fo` | `foo` |
|---|---|---|---|
| b64strict (each codec), Go `.Strict()` (each), Ruby `strict_decode64` | 1 | 1 | 1 |
| Ruby `urlsafe_decode64` | 2 | 2 | 1 |
| Python `b64decode` (both modes), Go non-strict | 16 | 4 | 1 |
| Python `urlsafe_b64decode` | 16 | 6 | 1 |
| Java (basic, URL), `atob`, PHP strict | 32 | 8 | 1 |
| Java MIME | 512 | 40 | 1 |
| PHP default | 1,024 | 52 | 1 |
| Node `Buffer.from` (both), Perl `decode_base64url` | 1,104 | 12 | 1 |
| Perl `decode_base64` | 1,680 | 40 | 1 |
| Ruby `decode64` | 2,048 | 48 | 1 |

## F10. One JWT, many signatures

The HS256 token

```
eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IngiLCJpYXQiOjE1MTYyMzkwMjJ9.prtY2duuRbcACD0KECjz3Q68XdtFbEQsFMtlJKhwjyo
```

has a canonical 43-symbol signature (RFC 7515 §2: base64url, no padding). Of the 22,272 strings
one byte away from it (substitutions, insertions, deletions), the number each decoder still
reads as the same 32 signature bytes (`b64strict jws TOKEN`):

| decoder | one-byte variants |
|---|---|
| Node `Buffer.from(s, 'base64url')`, Perl `decode_base64url` | 8,320 |
| Go `RawURLEncoding` | 91 (3 unused-bit symbols, 88 inserted CR/LF) |
| Go `RawURLEncoding.Strict()` | 88 (inserted CR/LF) |
| PyJWT-style: pad with `=`, then Python `urlsafe_b64decode` | 4 |
| Java `getUrlDecoder()` | 4 |
| Ruby `urlsafe_decode64` | 1 (a trailing `=`) |
| b64strict `URL_SAFE_NO_PAD` | 0 |

Whether a JWT library is affected depends on how it compares signatures (some compare the
encoded strings, which closes this for HMAC), and on whether anything downstream keys on the
token string. The table is about the decoders those libraries call; library-level checks are
future work.
