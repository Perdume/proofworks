# fastdate

Zero-dependency, `no_std` date and time kernel built on a proved algorithm:
day counts to civil dates in about a nanosecond, strict RFC 3339 and HTTP-date
formatting and parsing, and a batch SIMD formatter. Plus a command line tool
that converts timestamps and finds invalid ones in files.

- **Proved core.** `civil_from_days` is Ben Joffe's 64-bit algorithm
  (2025). [`PROOF.md`](PROOF.md) proves it right on its whole range,
  `-1890599303900-03-01 ..= +1890599308000-02-29` (every `i64` Unix second fits
  many times over), and shows that range is exactly maximal. The certificate
  [`proofs/joffe64.cert`](proofs/joffe64.cert) is re-derived by a black-box
  checker in 0.4 s and by an independent Python checker in 7.5 s.
- **The rest of Joffe's series, settled.** Every range stated in his day-of-week,
  safe-date, leap-year, time-of-day and ordinal-date articles (309 of them) is
  proved exact or refuted with its smallest counterexample, the 64-bit ones by a
  certificate ([`proofs/series64.cert`](proofs/series64.cert), Rust and Python
  checkers) and the rest exhaustively ([`proofs/series.tsv`](proofs/series.tsv),
  PROOF.md part II). 307 are exact, and the ordinal article's month-and-day
  pseudo-code returns February 30 on two inputs (FINDINGS.md section 6). The
  weekday, leap-year and ordinal-date functions here are now his, proved for every
  `i64` (the ordinal date on ±1.89e12 years): weekday 0.86 ns (1.5x faster than
  before), ordinal date 2.1 ns (1.8x faster than civil date plus a table), leap
  year 0.96 ns (as before, now proved on all of `i64`).
- **Strict parsers.** RFC 3339 exactly: no space separator, no one-digit
  fields, no `+24:00`, second 60 only at the 27 real leap seconds (the table is
  final: UTC has no more leap seconds after CGPM 2026). HTTP-date per RFC 9110:
  case-sensitive IMF-fixdate with the day name checked, plus the obsolete
  rfc850 and asctime forms for parsing. Every rejection says why and at which
  byte. Each rule is a switch in `ParseOptions` / `HttpOptions`.
- **Measured against the libraries people use.** On a 5,094-string RFC 3339
  corpus fastdate gets every verdict right; chrono, time, jiff, humantime,
  fasttime and Go's `time` each accept between 6 and 190 invalid strings or
  reject valid ones. Details in [`FINDINGS.md`](FINDINGS.md).
- **Fast.** One thread, ns per value: civil date 1.2, RFC 3339 format 3.8
  (batch 2.1 with AVX-512, 2.9 with AVX2), RFC 3339 parse 10.7, HTTP-date format
  3.7 and parse 16.7. Same machine, format / parse: time 13.2 / 13.2, jiff
  22.7 / 33.9, chrono 30.9 / 18.8, httpdate 74.4 / 67.5.
- **Database dates.** `fastdate::db` and `fastdate db-check` say whether
  PostgreSQL, SQLite, DuckDB and MariaDB can store a date, the integer they keep
  and the text they print, from ranges measured on every day against each
  database's own conversion code (`FINDINGS.md` section 7).
- **Go's date code, proved.** `fastdate::gotime` transcribes the date
  conversions of Go's `time` package (go1.24 to go1.27.5) step for step, and
  PROOF.md part III proves them right on every instant from
  `-292277022400-03-01T00:00:00Z` to `292277026596-12-04T15:30:07Z` (all `int64`
  Unix seconds from `-9223372028741760000` up) and wrong on every instant before.
  Certificate [`proofs/gotime.cert`](proofs/gotime.cert), Rust and Python checkers;
  real Go agrees with the transcription on 10 million generated cases
  (`FINDINGS.md` section 8).
- **Java's epoch-day code, proved.** `fastdate::javatime` does the same for
  `LocalDate.ofEpochDay` and `toEpochDay` (JDK 21, 25 and 27): PROOF.md part IV
  proves them right on every epoch day and date `LocalDate` can hold, with no
  wrong value anywhere. Certificate [`proofs/javatime.cert`](proofs/javatime.cert);
  JDK 21 agrees with the transcription on 10 million generated cases
  (`FINDINGS.md` section 9).
- **Small and safe.** No dependencies, `no_std` (no `alloc`), builds for
  `wasm32-unknown-unknown`. `unsafe` is denied everywhere except the SIMD
  module, whose kernels are checked against the scalar code on every day of
  years 0000-9999.

## Command line

```text
$ fastdate conv 1700000000123ms "Sun, 06 Nov 1994 08:49:37 GMT" 2016-12-31T23:59:60Z
unix      1700000000.123000000
millis    1700000000123
rfc3339   2023-11-14T22:13:20.123Z
http-date Tue, 14 Nov 2023 22:13:20 GMT
weekday   Tuesday, day 318 of the year
...
$ fastdate scan api/openapi.yaml tests/fixtures/*.json     # find invalid RFC 3339 in any text
api/openapi.yaml:88:20: Day at byte 8: 2024-02-30T10:00:00Z
tests/fixtures/a.json:2:14: OffsetHour at byte 20: 2024-01-01T00:00:00+24:00
tests/fixtures/a.json:3:80: LeapSecond at byte 17: 2015-06-29T23:59:60Z
scan: 41 date-times found, 3 invalid
$ fastdate lint --http dates.txt                           # one value per line
$ fastdate db-check 0000-02-29                              # before moving dates between databases
date      0000-02-29 = 0001-02-29 BC, day -719469 from 1970-01-01
postgres  stored as -730426 (days since 2000-01-01), prints 0001-02-29 BC
sqlite    stored as 148704638400000 (iJD: Julian day x 86400000), prints 0000-02-29
duckdb    stored as -719469 (days since 1970-01-01), prints 0001-02-29 (BC)
mariadb   rejected: no 0000-02-29 (MariaDB's isleap(0) is false)
```

- `conv` takes Unix seconds (optional fraction, or an `ms`/`us`/`ns` suffix),
  RFC 3339, a bare date, or any HTTP-date form, and prints all forms. With no
  argument it reads lines from stdin, or shows now.
- `scan` finds everything that looks like a date-time (`YYYY-MM-DD` then `T`,
  `t` or space, then `hh:mm`) in source, JSON, YAML or logs and reports the
  ones a strict parser rejects, as `file:line:column`. `--allow-local` accepts
  date-times without an offset (TOML local date-times), `--strict-space` also
  flags the space separator. Exit status 1 if anything is invalid, so it can run
  in CI.
- `lint` checks files where every non-empty line is one value. Flags:
  `--http`, `--abnf`, `--no-lowercase`, `--allow-space`, `--any-leap-second`,
  `--no-leap-second`, `--exact-fraction`.
- `db-check [--db postgres,sqlite,duckdb,mariadb] DATE...` takes `YYYY-MM-DD`
  (astronomical year, `-0043-03-15`) or `YYYY-MM-DD BC` and prints, per
  database, the stored integer and the text, or why the date is out of range.
  Exit status 1 if any listed database cannot store a date.

Proof and benchmark commands: `gen-cert`, `check-cert FILE`,
`exhaustive [--lo D --hi D]`, `simd-proof`, `mutants`, `margins`, `variants`,
`bench [--quick]`; for Joffe's series (PROOF.md part II): `series [--quick]
[ARTICLE]` (prints the table), `series-verify [--quick] FILE`, `series-cert`,
`check-series FILE`, `series-mutants`, `ord64-range`, `series-bench [--quick]`,
`series-digest`.

## Library

```rust
use fastdate::{rfc3339, httpdate, Offset, Timestamp};
use fastdate::rfc3339::Precision;

// day count <-> civil date (whole proved range, const fn)
assert_eq!(fastdate::civil_from_days(19_723), (2024, 1, 1));
assert_eq!(fastdate::days_from_civil(2024, 1, 1), 19_723);

// weekday and leap year for every i64; ordinal date on ORD_MIN_DAYS..=ORD_MAX_DAYS
assert_eq!(fastdate::Weekday::from_days(19_723), fastdate::Weekday::Monday);
assert!(fastdate::is_leap_year(2024) && !fastdate::is_leap_year(2100));
assert_eq!(fastdate::ordinal_from_days(19_723 + 59), (2024, 60, true)); // (year, day of year, leap)
assert_eq!(fastdate::month_day_from_ordinal(60, true), (2, 29));

// RFC 3339
let mut buf = [0u8; 20];
rfc3339::format_utc_secs(1_700_000_000, &mut buf)?;                   // "2023-11-14T22:13:20Z"
let ts = Timestamp::new(1_700_000_000, 123_000_000).unwrap();
let s = rfc3339::format(ts, Offset::Fixed(-480), Precision::AutoSi)?; // "2023-11-14T14:13:20.123-08:00"
let dt = rfc3339::parse(b"2016-12-31T23:59:60Z")?;                     // DateTime, second == 60
let ts = rfc3339::parse_timestamp(b"2023-11-14T22:13:20.5+09:00")?;   // POSIX seconds + nanos
let e = rfc3339::parse(b"2024-02-30T00:00:00Z").unwrap_err();          // ParseError { kind: Day, pos: 8 }

// HTTP-date
let mut h = [0u8; 29];
httpdate::format(784_111_777, &mut h)?;                               // "Sun, 06 Nov 1994 08:49:37 GMT"
let dt = httpdate::parse(b"Sunday, 06-Nov-94 08:49:37 GMT", Timestamp::now())?;

// many values at once (AVX-512 / AVX2 when the CPU has them)
let secs: Vec<i64> = (0..1000).map(|i| 1_700_000_000 + i * 37).collect();
let mut out = vec![0u8; 20 * secs.len()];
fastdate::batch::format_rfc3339_utc(&secs, &mut out)?;
```

What a database does with a date (`fastdate::db`, ranges checked on every day
against the databases' own code):

```rust
use fastdate::db::{Db, days_of};
let d = days_of(-43, 3, 15).unwrap();                                // 44 BC (astronomical year -43)
assert_eq!(Db::Postgres.text(d).unwrap().to_string(), "0044-03-15 BC");
assert_eq!(Db::Sqlite.text(d).unwrap().to_string(), "-0043-03-15");
assert_eq!(Db::DuckDb.store(d), Some(d));                             // int32 days since 1970-01-01
assert_eq!(Db::MariaDb.store(d), None);                               // MariaDB dates start at 0000-01-01
```

Parsing with other rules:

```rust
use fastdate::rfc3339::{parse_with, ParseOptions, LeapSeconds};
let lenient = ParseOptions { space_separator: true, leap_seconds: LeapSeconds::Syntax, ..ParseOptions::default() };
parse_with(b"2024-01-01 12:00:60Z", &lenient)?;
```

Types: `Timestamp { secs: i64, nanos: u32 }` (POSIX time),
`Date` (validated civil date with `weekday()` and `ordinal()`),
`DateTime` (fields as written, including the offset and a possible second 60),
`Offset::{Z, Fixed(minutes), Unknown}` (`-00:00`, RFC 3339 section 4.3).
`std` (on by default) adds `Timestamp::now`, `From<SystemTime>`, the
`std::error::Error` impls, the proof module and the command line tool.

## Gates

`make verify` (from this directory, or `make verify.fastdate` at the root, about
50 s on 4 vCPUs):

- unsafe audit (only `src/simd.rs`), `no_std` and `wasm32` builds;
- tests: unit tests, the RFC 3339 and HTTP-date corpora (verdict and instant for
  every string), the CLI, and seven 1,000,000-value differential streams
  against committed chrono/jiff/httpdate digests;
- the certificate: the black-box checker re-derives every field, the prover
  regenerates it byte for byte, and three tampered copies are rejected;
- 16 constant mutants (prover and checker agree), the SIMD kernel proof under
  AVX-512 and AVX2, every `i32` day count against a walked calendar;
- OP-18 (`make db`): the PostgreSQL, SQLite, DuckDB and MariaDB date excerpts
  in `research/fastdate/db` are rebuilt offline and rerun on every range
  boundary (0.2 s), and the full results file is checked against its hash;
- OP-10 (`make gotime`, about 11 s): the Go excerpts and their constants match
  `research/fastdate/gotime/upstream/SHA256SUMS`, the Go date certificate is
  re-derived by the Rust and Python checkers and regenerated byte for byte,
  tampered copies are rejected, and the 36 constant mutants are reproduced;
- OP-10, Java (`make javatime`, about 9 s): the same for `java.time`'s epoch-day
  conversions (`research/fastdate/javatime`, 34 constant mutants);
- speed floors, as ratios to the Hinnant `civil_from_days` baseline timed in
  the same run so they hold on any machine: RFC 3339 format <= 1.35x, parse
  <= 2.4x (8 ns and 14 ns on the reference Xeon), batch >= 1.8x (AVX-512) or
  1.3x (AVX2) the scalar batch loop;
- Joffe's series (about 6 s): the 64-bit certificate re-derived by the Rust and
  Python checkers and regenerated byte for byte, two tampered copies rejected, the
  table re-derived where cheap and spot-checked elsewhere (every recorded
  counterexample is wrong, range ends and samples are right), 236 constant mutants,
  and speed gates in the same process: weekday <= 1.10x the old `rem_euclid`,
  ordinal date <= 1.10x civil date plus a table, leap year <= 1.25x
  Neri-Schneider (equal speed here; the slack is for other CPUs).

`make verify-full` adds the full database run (about 8 minutes), real Go
against the Go transcription on 10,000,462 cases (`research/fastdate/gotime/run_go.sh`,
UNVERIFIED without Go), the installed JDK against the Java transcription on
10,000,095 cases (`research/fastdate/javatime/run_java.sh`, UNVERIFIED without a
JDK), the Python checkers, 2^32 days at each end of the range
and 2^36 days around zero exhaustively, the constant margins, the 32-bit
variant, the full benchmark, and every scan of Joffe's series again (about 11
minutes; the table must come out byte for byte). `make oracle` (network) rebuilds the pinned
chrono, jiff, time, humantime, fasttime, httpdate and Go checkers and reprints
the conformance tables.

## Range

| API | range |
|---|---|
| `civil_from_days`, `days_from_civil`, `Date` | `MIN_DAYS ..= MAX_DAYS`, years -1,890,599,303,900 to 1,890,599,308,000 |
| `Weekday::from_days`, `is_leap_year` | every `i64` |
| `ordinal_from_days` | `ORD_MIN_DAYS ..= ORD_MAX_DAYS` = `-690,527,217,010,748 ..= 690,527,216,996,137` (unspecified result outside, no panic); `Date::ordinal_from_days` returns `None` outside `MIN_DAYS ..= MAX_DAYS` |
| `month_day_from_ordinal` | ordinal 1..=365, or 1..=366 in a leap year |
| `Timestamp`, `DateTime` | every `i64` second |
| RFC 3339, HTTP-date text | years 0000 to 9999 (the grammars have four-digit years) |
| `db::Db::range` | each database's stored range, e.g. PostgreSQL 4714-11-24 BC ..= 5874897-12-31 |
