# datefmt

Date format patterns as the libraries that run them read them: java.time
`DateTimeFormatter`, `java.text.SimpleDateFormat`, ICU / Unicode TR35 (ICU4C,
ICU4J, Swift `DateFormatter`, Android), date-fns, and the strftime family (C /
glibc, Python, Ruby, PHP). `datefmt` splits a pattern into tokens and says what
each one prints, renders it exactly as the library does, translates it to
another dialect (and says which tokens have no equivalent), and lints the traps.

The same letters do not mean the same thing everywhere, and the wrong one
usually works until the last week of December:

```
$ datefmt render -d java YYYY-MM-dd
  2025-12-29T13:05:09.123456789Z  2026-12-29        <- week-based year
  2027-01-01T00:00:00Z            2027-01-01
  2024-02-29T12:00:00Z            2024-02-29
  2025-07-04T09:08:07.5Z          2025-07-04

$ datefmt compare "yyyy-MM-dd'T'HH:mm:ss.SSSSSS" -t 2025-12-29T13:05:09.123456Z
yyyy-MM-dd'T'HH:mm:ss.SSSSSS
  2025-12-29T13:05:09.123456Z
    "2025-12-29T13:05:09.123456"  java
    "2025-12-29T13:05:09.000123"  java-sdf        <- milliseconds, zero-padded
    "2025-12-29T13:05:09.123000"  icu date-fns

$ datefmt compare %s -t 2025-07-04T12:00:00Z -z Europe/Paris
%s
  2025-07-04T12:00:00Z
    "1751630400"  c ruby
    "1751634000"  python php                      <- wall clock read in the process zone
```

- Every rendering rule is checked against the real libraries: 331,488
  recorded outputs of Java 21, ICU4J 78.3, date-fns 4.4.0, glibc 2.39,
  CPython 3.13, Ruby 3.3 and PHP 8.3 (1,186 patterns at 28 trap instants, and
  32 everyday patterns at 1,552 instants in 52 zones and three locales),
  byte-identical, 0 mismatches. Zone names (`z`, `zzzz`, `v`, `vvvv`, `VVVV`,
  `O`) match 3,003 recorded java.time and ICU names.
- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds for
  `wasm32-unknown-unknown`. 52 zones are built in (POSIX rules checked against
  tzdata 2026e every 15 minutes for 2024-2037); with `std`, any zone loads from
  `/usr/share/zoneinfo`.

## Use

```rust
use datefmt::{lint, render, tokens, translate, Dialect, Instant, Locale, Zone};

let t = Instant::parse_rfc3339("2025-12-29T13:05:09Z").unwrap();
let utc = Zone::utc();
render(Dialect::Java, "YYYY-MM-dd", t, &utc, Locale::En)?;      // "2026-12-29"
render(Dialect::Glibc, "%G-W%V-%u", t, &utc, Locale::En)?;      // "2026-W01-1"

for tok in tokens(Dialect::Java, "uuuu-MM-dd'T'HH:mm")? {
    println!("{} {:?}", tok.text, tok.kind);                     // Field(Spec::Num { .. }) etc.
}

let tr = translate(Dialect::Python, Dialect::Java, "%Y-%m-%dT%H:%M:%S%z", Locale::En)?;
assert_eq!(tr.pattern, "yyyy-MM-dd'T'HH:mm:ssxxxx");             // Python %z prints offset seconds, like xxxx
assert!(tr.verified);

for f in lint(Dialect::Java, "YYYY-MM-dd") {
    println!("{} {:?} {}", f.rule, f.severity, f.message);       // week-year High ...
}
```

- `tokens(dialect, pattern)` / `tokens_in(.., locale)`: tokens with byte ranges
  and their meaning (`Literal`, `Field(Spec)`, `Composite` for `%c`/`%F`/date-fns
  `PPpp`, `Quirk` for output that is not a field, such as ICU `OO` printing
  `null` or glibc copying an unknown `%q`). An error names the byte the library
  rejects (`date-fns` refuses `YYYY` and `DD`, java.time refuses `q{`).
- `render(dialect, pattern, instant, zone, locale)`: the library's output.
  Locales: `en` (the default; `Locale.ENGLISH`, ICU `en`, date-fns `enUS`),
  `en-US`, `en-GB` (ISO weeks, `Sept`).
- `translate(from, to, pattern, locale)`: each token is matched with the
  target's shortest token that prints the same text (same meaning first, else
  the same output at 110 sample instants: every month, weekday and hour, year
  ends, half-hour and 45-minute offsets, LMT seconds, DST in both hemispheres,
  Dublin's negative DST). Tokens without an equivalent are copied as quoted
  literals and listed in `untranslatable` with the reason; `verified` is true
  only when the whole result prints the same as the source at every sample.
  Zone names never match across libraries (their tables differ in some zones).
  `check_translation(from, src, to, dst, locale)` checks a hand-written pair.
- `lint(dialect, pattern)` / `lint_in(.., locale)`: findings with a rule, a
  severity and the token's byte range.

## Lint rules

| Rule | Severity | What |
|---|---|---|
| `week-year` | high (low next to `w`) | `YYYY`: the week-based year, 2026 on 2025-12-29 |
| `iso-week-year` | high | `%G`/`%g` without `%V` |
| `iso-week-with-calendar-year` | high | `%V` with `%Y`: 2025-12-29 prints `2025-W01` |
| `day-of-year` | high with a month, else low | `D`/`DD`: 363 on 2025-12-29 |
| `minute-as-month` | high | `mm` / `%M` in a pattern with only date fields |
| `month-as-minute` | high | `HH:MM`, `%H:%m` |
| `sdf-millis` | high (medium below 3 digits) | SimpleDateFormat `SSSSSS` is milliseconds padded to 6 digits |
| `sdf-u-weekday` | high | SimpleDateFormat `u` is the weekday number, not the year |
| `epoch-wall-clock` | high | Python / PHP `%s` ignores the value's zone |
| `literal-z` | high | `'Z'` after a time: claims UTC whatever the zone |
| `rejected`, `unknown-conversion`, `quirk` | high | the library rejects the pattern, copies `%q` through, prints `null` |
| `hour12-without-marker` | medium | `hh` / `%I` without AM/PM |
| `hour-1-24`, `hour-0-11` | medium | `k` prints 24 at midnight, `K` prints 0 PM at noon |
| `fraction-zeros` | medium | more `S` digits than the clock has (ICU, date-fns: milliseconds) |
| `week-systems-mixed` | medium | `%U`/`%W` mixed with `%G`/`%V` |
| `two-digit-year`, `zone-abbreviation`, `locale-dependent`, `day-period-rules`, `quote-escaping`, `hour24-with-marker`, `pad`, `gnu-extension` | low | portability and ambiguity |

The messages carry the library's own output where it proves the point (the
week-year example, SimpleDateFormat's `000123`, each library's day period at
00:00), computed by the renderers rather than written by hand.

## CLI

```
datefmt tokens -d DIALECT [-l LOCALE] [--json] [PATTERN...]
datefmt render -d DIALECT [-t INSTANT]... [-z ZONE] [-l LOCALE] [--json] [PATTERN...]
datefmt translate --from DIALECT --to DIALECT [-l LOCALE] [--json] [PATTERN...]
datefmt lint -d DIALECT [-l LOCALE] [--fail-on LEVEL] [--json] [PATTERN...]
datefmt compare [-f ldml|strftime] [-t INSTANT]... [-z ZONE] [-l LOCALE] [--json] [PATTERN...]
datefmt dialects
```

Dialects: `java`, `java-sdf`, `icu`, `date-fns`, `c` (glibc), `python`, `ruby`,
`php` (aliases: `kotlin`, `sdf`, `swift`, `android`, `glibc`, `py`, `rb`, ...).
Patterns come from the operands, or one per line from standard input.
Without `-t`, `render` and `compare` use four trap instants (week 1 of 2026 on
2025-12-29, ISO week 2026-W53 on 2027-01-01 at midnight, a leap day at noon,
single-digit fields with half a second); `-t` takes RFC 3339, `@SECONDS` or
`now`. Exit status: 0 when every pattern is accepted (tokens, render),
translates exactly (translate), has no finding at `--fail-on` (default
`medium`; `low`, `high`, `never`) or prints the same in every dialect
(compare); 1 otherwise; 2 usage error. `--json` writes one object per pattern
(JSON Lines, CLI.md) with `input`, `ok`, `findings` (`datefmt/<rule>`) and the
command's own fields (`tokens`, `renders`, `output` + `untranslatable`,
per-instant `groups` of dialects).

```
$ datefmt translate --from java --to c "YYYY-'W'ww-e" -l en-GB
%G-W%V-%u
$ datefmt translate --from python --to java %G-W%V
'%G'-'W%V'
datefmt: "%G-W%V": cannot translate %G (byte 0): no java token prints the ISO week-based year, at least 4 digits; in en-GB YYYY does
datefmt: "%G-W%V": cannot translate %V (byte 4): no java token prints the ISO week number, at least 2 digits; in en-GB ww does
$ datefmt lint -d java-sdf "yyyy-MM-dd'T'HH:mm:ss.SSSSSS'Z'"
yyyy-MM-dd'T'HH:mm:ss.SSSSSS'Z':23: high: SimpleDateFormat SSSSSS is the millisecond count zero-padded to 6 digits, not a fraction: .123 prints 000123 (java.time prints 123456) [datefmt/sdf-millis]
yyyy-MM-dd'T'HH:mm:ss.SSSSSS'Z':29: high: 'Z' is literal text: the output claims UTC whatever the zone is; print the offset instead (XXX prints Z for UTC and +09:00 elsewhere) [datefmt/literal-z]
```

## What the recorded runs showed

Behaviour the corpus pins down, each reproduced by `datefmt compare`:

- `B` at midnight: java.time "midnight", ICU 78 "in the morning", date-fns
  "at night"; SimpleDateFormat rejects `B`. `b` at midnight: ICU "AM",
  date-fns "midnight"; java.time has no `b`.
- `''''` prints `'` in java.time (a quoted section holding `''`) and `''` in
  SimpleDateFormat, ICU and date-fns.
- Python `%z` prints offset seconds (`-045602` for New York's 1800 local mean
  time); glibc, Ruby and PHP drop them (`-0456`).
- Python and PHP `%s` hand the wall-clock fields to glibc `mktime()` in the
  process zone, so they are off by the UTC offset (an hour less in DST); C
  and Ruby print the true epoch.
- ICU prints the text `null` for `OO`, `OOO` and other letter counts it has no
  format for; java.time and SimpleDateFormat reject them, date-fns prints
  `GMT+0`.
- ICU generic names switch to a partial-location form ("Eastern European Time
  (Egypt)") while a zone's offset differs from its metazone's reference zone.
- date-fns throws on `YYYY`, `YY`, `D` and `DD` unless the caller opts in, the
  one library that refuses the classic traps outright.

## Layout

- `src/ldml.rs`: the four LDML tokenizers and letter tables; `src/strftime.rs`:
  ports of glibc 2.39 `strftime_l.c` (padding, flags, `E`/`O`, unknown
  conversions), CPython's `wrap_strftime`, Ruby 3.3 `strftime.c`.
- `src/spec.rs`: what a token prints (`Spec`), shared by all dialects;
  `src/names.rs`, `src/zonenames.rs` (generated): CLDR / POSIX names and the
  recorded zone names.
- `src/civil.rs`, `src/tz.rs`: proleptic Gregorian calendar, week rules, TZif
  and POSIX TZ rules, 52 built-in zones.
- `src/translate.rs`, `src/lint.rs`, `src/bin/datefmt.rs`.
- `tests/corpus.rs` (oracle replay), `tests/api.rs` (translate, lint,
  translation recheck), `tests/tzdata.rs` (built-in rules vs system tzdata,
  `make verify-full`), `tests/data/` (cases and recorded outputs).
- Oracles and case generators: [research/datefmt](../../research/datefmt).

## Gate

`make verify` (about 20 s): hygiene, wasm build, the corpus and API tests,
CLI conformance. `make verify-full` adds the oracle re-run
(`make oracle-drift.datefmt`: all eight libraries over every case, 18 files
byte-identical), built-in zones vs system tzdata, and the case lists
regenerated. See the Makefile for what each step needs.

License: MIT OR Apache-2.0.
