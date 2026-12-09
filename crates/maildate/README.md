# maildate

Zero-dependency parser for the email **`Date:`** header
([RFC 5322 §3.3](https://www.rfc-editor.org/rfc/rfc5322#section-3.3), with the
obsolete forms of §4.3), matching **CPython `email.utils`** byte for byte.
`#![no_std]`, no `unsafe`, no external crates, builds for `wasm32-unknown-unknown`.

The `Date:` field is on every mail, MIME part and notification, and it is messy
in the wild: an optional day-of-week, 2- or 4-digit years, numeric offsets *and*
named zones (`GMT`, `EST`, `PDT`, …), the obsolete `DD-Mon-YY` form, times with
or without seconds, and trailing comments. `maildate::parse` turns all of it
into a Unix timestamp.

The reference is `email.utils.parsedate_to_datetime` — what the whole Python
mail ecosystem uses and, unlike Go `net/mail.ParseDate`, faithful to the RFC
5322 §4.3 obsolete-zone table (`EST = -0500`, `MST = -0700`, …). This crate is a
faithful port of its algorithm, so it accepts exactly what Python accepts and
yields the same instant.

## Usage

```rust
use maildate::{parse, parse_tz, format};

assert_eq!(parse("Mon, 02 Jan 2006 15:04:05 -0700"), Some(1136239445));
assert_eq!(parse("Mon, 02 Jan 2006 15:04:05 MST"),   Some(1136239445)); // MST = -0700
assert_eq!(parse("2 Jan 2006 15:04:05 +0000"),       Some(1136214245)); // day-of-week optional
assert_eq!(parse("Mon, 2 Jan 06 15:04:05 +0000"),    Some(1136214245)); // 2-digit year

// -0000 and unrecognized zones mean "UTC, source zone unknown":
assert_eq!(parse_tz("1 Jan 2020 00:00:00 -0000"), Some((1577836800, None)));
assert_eq!(parse_tz("1 Jan 2020 00:00:00 +0000"), Some((1577836800, Some(0))));

assert_eq!(format(1136214245), "Mon, 02 Jan 2006 15:04:05 +0000");
```

## Quirks, faithfully reproduced

- **2-digit year pivot is 68/69** (POSIX, *not* RFC 5322 §4.3's 49/50):
  `00..=68` → `2000..=2068`, `69..=99` → `1969..=1999`. The pivot is on the
  integer value, so even `"0001"` parses as 2001.
- **Numeric zones are `±HHMM`**, parsed as an integer and scaled: `+05` is five
  *minutes*, and `+0575` is accepted as 6 h 15 min.
- **`-0000` / unrecognized zone** → the instant is UTC, but `parse_tz` reports
  the offset as `None`.
- The day-of-week, if present, is removed but **not validated**.
- Year must be `1..=9999` and the offset within `±24 h`, else rejected.

`parse(&format(t)) == Some(t)` for every year in `100..=9999`.

## CLI

With the default `std` feature:

```
$ printf 'Mon, 02 Jan 2006 15:04:05 MST\n' | maildate parse
1136239445
$ printf 'Mon, 02 Jan 2006 15:04:05 MST\n' | maildate canon
Mon, 02 Jan 2006 22:04:05 +0000
$ printf '0\n' | maildate format
Thu, 01 Jan 1970 00:00:00 +0000
```

## Guarantees checked by `make verify.maildate`

- **Oracle** — a differential against CPython `email.utils.parsedate_to_datetime`
  over structured inputs (all months, all zones, 2/3/4-digit years, RFC 850 dash
  form, comments, merged time+tz, calendar edges) and 6000 randomized dates.
- **Robustness** — 500k random token sequences never panic; 1M instants
  (years 0100–9999) format and parse back exactly.
- **Go cross-check** (`verify-full`) — where Go `net/mail.ParseDate` *also*
  parses a date, it agrees with this crate on the instant (Go is stricter and
  rejects the rest; it is not the gate oracle because it zeroes named zones).

Oracle generator + cross-check: [`research/round44/maildate`](../../research/round44/maildate).

## License

MIT OR Apache-2.0.
