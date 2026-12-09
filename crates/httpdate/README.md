# httpdate

Zero-dependency HTTP-date parser and formatter
([RFC 9110 §5.6.7](https://www.rfc-editor.org/rfc/rfc9110#section-5.6.7)).
`#![no_std]`, `#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`,
**zero external dependencies**.

HTTP dates (`Date`, `Expires`, `Last-Modified`, `If-Modified-Since`, …) come in
three forms; `parse` reads all three, `format` writes the one a server should
send (IMF-fixdate):

```rust
use httpdate::{parse, format, canonical};
assert_eq!(parse("Sun, 06 Nov 1994 08:49:37 GMT"), Some(784111777)); // IMF-fixdate
assert_eq!(parse("Sunday, 06-Nov-94 08:49:37 GMT"), Some(784111777)); // RFC 850
assert_eq!(parse("Sun Nov  6 08:49:37 1994"), Some(784111777));       // asctime
assert_eq!(format(784111777), "Sun, 06 Nov 1994 08:49:37 GMT");
assert_eq!(canonical("Sun Nov  6 08:49:37 1994").unwrap(), "Sun, 06 Nov 1994 08:49:37 GMT");
```

Parsing is strict and matches Go `net/http.ParseTime`: only `GMT` is accepted
(RFC 9110 requires it), fields have fixed widths, the calendar date must be real
(Gregorian leap years — `29 Feb 2000` ok, `29 Feb 1900`/`30 Feb` rejected), a
leap second (`:60`) is rejected, and an RFC 850 two-digit year pivots at 69
(`00..68` → `2000..2068`, `69..99` → `1969..1999`). The weekday name must be
valid but need not match the date (as `net/http` does). Years span `0000..9999`.

## CLI (`std` feature, on by default)

```
printf 'Sunday, 06-Nov-94 08:49:37 GMT\n' | httpdate canon   # -> Sun, 06 Nov 1994 08:49:37 GMT
printf 'Sun, 06 Nov 1994 08:49:37 GMT\n'  | httpdate parse   # -> 784111777
printf '0\n'                              | httpdate format  # -> Thu, 01 Jan 1970 00:00:00 GMT
```

## Verification

`make verify.httpdate` (from the repo root) checks hygiene, the wasm build, and:

- **oracle**: a 56984-case differential against Go `net/http.ParseTime` (RFC
  9110 §5.6.7) and `http.TimeFormat` over all three formats plus structural
  invalids (7518 rejected), 0 mismatch;
- **robustness**: 3M random texts never panic; 2M random instants across years
  `0000..=9999` format and parse back exactly.

Oracle and generator: `research/round42/httpdate/`.
