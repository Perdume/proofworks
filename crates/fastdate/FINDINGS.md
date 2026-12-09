# What fastdate found

Three kinds of results: proofs about published algorithms (Joffe's 64-bit date
algorithm, section 1, the rest of his date and time series, section 6, and the date
code of Go's `time` package, section 8, and `java.time.LocalDate`'s epoch-day
conversions, section 9), a measured comparison of how widely used
date libraries read RFC 3339 and HTTP-date, and an every-input check of the date
conversions inside four databases (section 7).

**Disclosure status: nothing here has been reported upstream.** This repository
is public; whether and how to report the parser behaviours below is the
repository owner's decision. Several of them are documented choices, not bugs,
and are marked as such.

## 1. Joffe's 64-bit date algorithm is correct on its whole stated range

Details and the argument are in [`PROOF.md`](PROOF.md); the certificate is
[`proofs/joffe64.cert`](proofs/joffe64.cert).

| | |
|---|---|
| Range proved | `-690,527,216,974,164 ..= 690,527,217,032,721` days (`-1890599303900-03-01 ..= +1890599308000-02-29`), 1,381,054,434,006,886 days |
| Maximal | yes: the day below gives the nonexistent `-1890599303900-02-29`; the day above wraps to `853526005011-10-22` |
| Cases | 2,002,962 pieces on which year, month and day are affine in the 400-year era index |
| Checkers | closed-form prover (`gen-cert`), black-box gallop + binary search over the production function (`check-cert`, 0.40 s on 4 threads, 118,891,718 evaluations), Python big-int checker (`research/fastdate/check_cert.py`, 7.5 s); all three give digest `cda81573...81a81e4c6` |
| Independent of the proof | every `i32` day count (3.6 s), 4.36e9 days around `-2^35`, and 4.29e9 days at each end of the range against a walked calendar: 0 mismatches |
| Mutants | 16 constant changes on both sides of every margin boundary below (6 keep the range, 10 break it): the prover and the checker agree on every verdict (13.8 s) |

The article estimates a month of CPU time for a brute-force check and gives
no proof. The range in the article is right, to the day.

**Margins of the constants** (`fastdate margins`): how far each published
constant can move with the range unchanged.

| constant | value | margin |
|---|---|---|
| C1 = floor(2^66 / 146097) | 505054698555331 | 0: -1 fails, +1 is outside the proof's lemma |
| C2 = ceil(2^66 / 1461) | 50504432782230121 | 0: +1 fails, -1 is outside the proof's lemma |
| C3 = floor(2^64 / 2140) | 8619973866219416 | at least ±2^40 |
| year-per-century multiplier | 782432 | -373 / +21 |
| bump limit | 126464 | -62 / +460 |
| shift low | 191360 | -959 / +167 |
| shift high | 977792 | -14 / +237 |

C1 and C2 are tight: C1-1 and C2+1 break the range, and C1+1 and C2-1 leave
the conditions the proof needs, so nothing is claimed for them. C3 has so much slack that
the day-of-month step can use a 32-bit multiply, `((n & 0xFFFF) * 2006994) >> 32`,
proved on the same full range (`fastdate variants`).

**Other implementations.** The Rust crate `fasttime` 0.3.0
(`Date::from_days_since_unix_epoch`) does the same arithmetic with the same
constants step for step, so the proof covers it; its extra "validate" step after
the conversion can never fire. `days_from_civil` (the Neri-Schneider inverse with
a shifted era) is checked as the exact inverse on the whole range (its division
is exact, so one era plus periodicity covers it).

## 2. RFC 3339: what each library accepts

Corpus: `tests/data/rfc3339_corpus.tsv`, 3,525 valid and 1,569 invalid strings,
labelled by an independent Python validator (`research/fastdate/make_corpus.py`,
written from the RFC's ABNF, the leap-second table and the section 5.6 NOTE on
lower-case `t`/`z`). Run on 2026-12-09 with `make oracle`.

| parser | accepts invalid | rejects valid | wrong instant |
|---|---|---|---|
| **fastdate** `rfc3339::parse` | **0 / 1569** | **0 / 3525** | **0** |
| chrono 0.4.45 `DateTime::parse_from_rfc3339` | 12 | 0 | 0 |
| time 0.3.55 `OffsetDateTime::parse(.., &Rfc3339)` | 25 | 0 | 0 |
| jiff 0.2.46 `Timestamp::from_str` | 36 | 512 | 0 |
| humantime 2.4.0 `parse_rfc3339` (UTC only) | 6 | 3249 | 0 |
| fasttime 0.3.0 | 190 | 2088 | 0 |
| Go 1.24.7 `time.Parse(time.RFC3339Nano)` | 20 | 2170 | 0 |
| Go 1.24.7 `Time.UnmarshalText` | 20 | 2170 | 0 |

"Wrong instant" is zero everywhere: when fastdate and another parser both accept
a string, they agree on the instant (strings with second 60 are left out of this
column, since libraries map a leap second to different instants). The
differences are all in what is accepted.

What the "accepts invalid" cases are, with a minimal example each:

| parser | accepts | example | kind |
|---|---|---|---|
| chrono | second 60 on any day, at any minute | `2000-01-01T12:00:60Z` | documented (chrono allows leap seconds anywhere) |
| chrono | space separator | `2000-01-01 00:00:00Z` | documented (RFC 3339 permits it for applications) |
| time | **any byte as the date/time separator, including a digit** | `2000-01-01900:00:00Z`, `2000-01-01X00:00:00Z` | intentional per a source comment; surprising |
| time | 23:59:60 on days without a leap second | `2021-12-31T23:59:60Z` | |
| jiff | ISO 8601 / Temporal forms | `,5` fraction, `20000101T000000Z`, `+0000`, `+00`, `+24:00`, `2000-01-01T00:00Z`, `+002000-01-01T00:00:00Z` | documented superset |
| jiff | second 60 anywhere | `2000-01-01T12:00:60Z` | documented (jiff has no leap seconds) |
| humantime | **a second `Z` or trailing text after `Z`** | `2000-01-01T00:00:00ZZ`, `2000-01-01T00:00:00ZabcZ` | bug |
| humantime | **an empty fraction** | `2000-01-01T00:00:00.Z` | bug |
| humantime | second 60 anywhere | `2000-01-01T12:00:60Z` | |
| fasttime | one-digit fields | `2000-1-01T00:00:00Z`, `2000-01-01T0:00:00Z` | |
| fasttime | `+0000`, `+00`, space separator, leading/trailing whitespace, 5-digit and signed years | ` 2000-01-01T00:00:00Z`, `10000-01-01T00:00:00Z`, `-0001-01-01T00:00:00Z` | |
| Go | one-digit hour, comma fraction, `+24:00`, `+00:60` | `2000-01-01T0:00:00Z`, `2000-01-01T00:00:00+00:60` | `+24:00` and `+00:60` are out of range |

Rejections of valid strings:

- jiff rejects fractions with more than 9 digits (RFC 3339 allows any length)
  and `9999-12-31T23:59:59.999999999Z` (the instant is outside its range).
- humantime accepts only `Z`: every numeric offset, lower-case `t`/`z` and year
  `0000` are rejected.
- fasttime rejects lower-case `t`/`z`, every leap second and more than 9
  fraction digits.
- Go rejects lower-case `t`/`z` and leap seconds. `Time.UnmarshalText` is no
  stricter than `time.Parse`: Go 1.24.7 still has strict RFC 3339 parsing
  disabled there (`TODO go.dev/issue/54580` in `time/format_rfc3339.go`).

## 3. HTTP-date (RFC 9110 section 5.6.7)

Corpus: `tests/data/httpdate_corpus.tsv`, IMF-fixdate (the form servers must
send): 2,063 valid and 1,460 invalid strings, including wrong day names, case,
spacing, digit counts and leap seconds. The two obsolete-form strings in the
invalid set are left out for parsers that also accept rfc850-date and
asctime-date, so the denominators below are 1,458.

| parser | accepts invalid | rejects valid |
|---|---|---|
| **fastdate** `httpdate::parse_imf_fixdate` | **0 / 1458** | **0 / 2063** |
| httpdate 1.0.3 `parse_http_date` | 1 | 387 |
| Go 1.24.7 `net/http.ParseTime` | 66 | 1 |
| Go 1.24.7 `time.Parse(http.TimeFormat)` | 66 | 1 |

- httpdate accepts trailing whitespace (`... GMT `) and rejects years before
  1970 (by design: it returns `SystemTime`), year 0000 and the real leap second
  `Sat, 31 Dec 2016 23:59:60 GMT`.
- Go accepts lower-case day and month names (`sun, 06 Nov 1994 ...`,
  `... NOV ...`), one-digit hours (`2:13:26`), double spaces, and a day name
  that does not match the date (`Mon, 06 Nov 1994 08:49:37 GMT`), and rejects
  the leap second.
- fastdate's `httpdate::parse` also reads rfc850-date (two-digit years resolved
  to the 100-year window around "now", as RFC 9110 requires) and asctime-date;
  those forms are covered by unit tests.

## 4. Speed

Same container (4 vCPU Xeon 2.3 GHz, rustc 1.97), single thread, ns per value,
8,192-value working set, from `research/fastdate/oracle` (`make oracle`):

| operation | fastdate | others |
|---|---|---|
| days -> civil date | 1.2 | chrono 4.4, fasttime 4.0 |
| RFC 3339 format, UTC seconds | 3.8 (batch: 2.1 AVX-512, 2.9 AVX2) | time 13.2 (`format_into`), jiff 22.7, chrono 30.9 (`to_rfc3339`) / 239.1 (`format()`), humantime 48.8, fasttime 136.0 |
| RFC 3339 parse, 20 bytes | 10.7 | time 13.2, chrono 18.8, humantime 26.7, jiff 33.9 |
| HTTP-date format | 3.7 | httpdate 74.4 |
| HTTP-date parse | 16.7 | httpdate 67.5 |

The batch kernels are proved equal to the scalar formatter on every day of
0000..9999 at 00:00:00 and 23:59:59 and on every second of six days
(`fastdate simd-proof`); their day split is checked on all 2,465,386,875 inputs.

## 5. Differential streams

Seven streams of 1,000,000 values each (UTC seconds, nanoseconds with offsets,
AutoSi and trimmed fractions, HTTP-dates, civil days over ±262,000 years, and
parsing) produce the same SHA-256 digests from fastdate and from chrono 0.4.45 /
jiff 0.2.46 / httpdate 1.0.3. The digests are committed
(`tests/data/oracle_digests.txt`), so `cargo test` checks fastdate against them
without network access.

## 6. Joffe's date and time series: every stated range settled

Ben Joffe's articles after the 64-bit date algorithm (day of week, safe-date, leap
year, time of day, and the draft on ordinal dates) state ranges for over 300
functions; the day-of-week repository tests its 8- to 32-bit claims exhaustively and
samples the 64-bit ones. All of them are settled here ([`PROOF.md`](PROOF.md) part II, table
[`proofs/series.tsv`](proofs/series.tsv), 64-bit certificate
[`proofs/series64.cert`](proofs/series64.cert), code pinned in
[`research/fastdate/joffe-series/SOURCES.md`](../../research/fastdate/joffe-series/SOURCES.md)).

| | |
|---|---|
| Stated ranges | 307 exact (right on the range, and wrong just outside it unless the range is the whole input type), 0 right beyond the stated range, 2 wrong |
| 64-bit claims | the 56 64-bit day-of-week ranges are now proved, not sampled: residue-class certificate, re-derived by a black-box Rust checker (0.2 s) and a Python checker (1.2 s) |
| Without a stated range | 20 functions get their exact range (below) |
| Mutants | 236 single-unit changes of day-of-week constants: 127 break the range, 109 keep it; prover and checker agree on all |

**One defect: the article's month-and-day pseudo-code.** "Fast Month & Day from
Year/Ordinal/Leap" in the draft
[fast-ordinal-date](https://www.benjoffe.com/fast-ordinal-date) (2026-01-03) chooses
the shift with `ordinal < 59 + leap`. That puts the last day of February in March's
branch:

| input | article's pseudo-code | right |
|---|---|---|
| ordinal 59, common year | February 30 | February 28 |
| ordinal 60, leap year | February 30 | February 29 |

Both `SCALE = 1` and `SCALE = 2`; every other input of the 731 is right. The code in
the article's repository (`benjoffe_ordinal_alternative.hpp`, revision `e35f46b8`)
has `ordinal <= 59 + leap` and is right on all 731 inputs, so the defect is in the
article's text only. `fastdate::month_day_from_ordinal` uses the repository version.
Not reported upstream (see the disclosure note above).

**Exact ranges where the series states none.**

| function | right on exactly | note |
|---|---|---|
| `isleap64_benjoffe` (64-bit fuzzy century, `leap_tests.cpp`) | every `i64` | now `fastdate::is_leap_year` |
| `isleap16_benjoffe` | every `i16` | |
| Hüffner `u64` | `0..=5,965,232,499` (stated), wrong on 5,965,232,500 | cannot be widened to more of `u64` or to `i64` with these constants |
| ordinal date 64-bit, `i64` input, published `ERAS = 5e9` | `-730,485,000,719,528..=650,569,433,287,357` (-2,000,000,000,000-01-01 to 1,781,198,611,899-12-31) | next day: a common century year reported as leap |
| the same, `ERAS = 4,726,498,260` | `-690,527,217,010,748..=690,527,216,996,137` | balanced around 1970; now `fastdate::ordinal_from_days` |
| ordinal date 64-bit, `int32_t` input as published | every `i32` | |
| time of day `ns1`, `ns4` | `0..=2,255,818,999,999,999` ns (26.1 days) | |
| `ns2` | every `u64` | |
| `ns3` | `0..=2,167,199,999,991,807` ns (25.1 days) | |
| `ns5` | `0..=94,559,031,295,487` ns (26.3 hours) | ends where `(t >> 9) * 99881871` wraps |
| `ns6` | `0..=233,500,999,999,487` ns (64.9 hours) | |
| V3b, V3c, V3 64-bit b | `0..=2,255,818`, `0..=2,257,198`, `0..=2,257,198` s | |
| `ds1`, `cs1`, `cs2`, `ms1` | `0..=1,187,998` ds, `0..=13,055,998` cs, `0..=225,581,899` cs, `0..=2,257,198,999` ms | |
| leap-second version 2 | `0..=86,400` | |
| Neri fixed point | `0..=97,612,918` s | |

**In fastdate.** Three proved functions replace the previous code, each faster in the
same-process benchmark (`fastdate series-bench`, median of per-round ratios, 4 vCPU
Xeon):

| function | before | now | ns per value |
|---|---|---|---|
| `Weekday::from_days` | `rem_euclid(7)` | Joffe `get_weekday_64e3`, every `i64` | 1.29 -> 0.86 (Hinnant 3.07) |
| `is_leap_year` | Neri-Schneider v1 | 64-bit fuzzy century, every `i64` | 0.98 -> 0.96 (textbook 2.02) |
| `ordinal_from_days` (new) | civil date + cumulative table | Joffe ordinal64, balanced | 3.71 -> 2.11 (Hinnant + table 9.59) |

## 7. Database date conversions on every input (OP-18)

PostgreSQL 19.0, SQLite 3.55.0, DuckDB 2.0.1 and MariaDB 13.1.2: their
day-count <-> date functions cut out of the release sources byte for byte,
compiled with each project's release flags, and run on every input of their
ranges against this crate's proved kernel (37.5 billion day-level inputs plus
every microsecond of the day). Details, commands and hashes:
[`research/fastdate/db/RESULTS.md`](../../research/fastdate/db/RESULTS.md).

| database | documented range | wrong inside it | is the range maximal? |
|---|---|---|---|
| PostgreSQL `date` | 4714-11-24 BC ..= 5874897-12-31 | 0 (both directions) | no: `j2date`/`date2j` are right from 4801-03-01 BC to 5874898-06-03; input accepts exactly the documented range |
| PostgreSQL `timestamp` | 4714-11-24 BC ..= 294276-12-31 23:59:59.999999 | 0 | input accepts exactly it; output is right up to the end of `int64` |
| SQLite `date()` | 0000-01-01 ..= 9999-12-31 | 0 | top yes; the code goes down to -4713-11-25 (JD 0.0 is noon of -4713-11-24, so that date is NULL) |
| DuckDB `DATE` | 5877642-06-25 (BC) ..= 5881580-07-10 | 0 | yes, exactly: the next codes are ±infinity |
| DuckDB `TIMESTAMP` | 290309-12-22 (BC) ..= 294247-01-10 04:00:54.775806 | 0 | the conversions are right on every finite `int64` value |
| MariaDB `TO_DAYS`/`FROM_DAYS` | 0000-01-01 ..= 9999-12-31 | 60: 0000-01-01 ..= 0000-02-29 count one more (MariaDB's year 0 is a common year, by design) | `FROM_DAYS` exactly 0001-01-01 ..= 9999-12-31 |

The excerpts agree with the running servers (PostgreSQL 16.15, SQLite 3.55.0,
DuckDB 2.0.1) on 3,000 random inputs per check plus every range end, both
directions. Run again with `-fsanitize=undefined` on every input (PostgreSQL
without `-fwrapv`), no excerpt reports undefined behaviour inside any of these
ranges.

`fastdate::db` turns the verified ranges into a library and the
`fastdate db-check` command: for a date, whether each database stores it, the
integer it keeps and the exact text it prints. Its answers equal the excerpts on
every day of each range and the servers' text on every sampled date.

## 8. Go's `time` package: correct on its whole range (OP-10)

The date code that every Go program runs since go1.24.0 (CL 586257, Neri-Schneider
arithmetic; unchanged through go1.27.5, the newest release on 2026-12-09) is proved
against the proleptic Gregorian calendar on its whole range. Go's own tests cover one
million consecutive days and January 1 of 9,999 years. Argument: [`PROOF.md`](PROOF.md)
part III; certificate: [`proofs/gotime.cert`](proofs/gotime.cert); commands and logs:
[`research/fastdate/gotime/README.md`](../../research/fastdate/gotime/README.md).

| | |
|---|---|
| `t.Date()`, `Year`, `Month`, `Day`, `YearDay`, `Weekday`, `ISOWeek`, `Clock` of `time.Unix(s, ns)` | right for every local second from `-292277022400-03-01T00:00:00` up; in UTC every `int64` Unix second from `-9223372028741760000` to `math.MaxInt64` (`292277026596-12-04T15:30:07Z`) |
| `time.Date(...).Unix()` | right from `-292277022400-03-01T00:00:00` (local) to `292277026596-12-04T15:30:07Z` |
| maximal | yes, to the second: all 8,113,015,808 `int64` seconds before the lower end, and every date before it, are wrong; Go's source says dates before its absolute epoch "will not compute correctly" |
| kernel `absDays.date` | right on `0 ..= 2^62 - 1` (wraps at `2^62`); a `Time` only reaches `0 ..= 213,503,982,334,601` |
| cases | one era (146,097 residues) per direction, because the 64-bit day count is only divided exactly by 146097; 1,899,288 evaluations, Rust 0.1 s, Python 5 s, same digest |
| real Go | go1.24.7 and go1.27.5 agree with the transcription on 462 boundary cases and 10,000,000 generated cases (identical SHA-256); inside the range all 5,963,503 calendar-checkable cases are right, outside all 3,333,873 are wrong |
| independent of the proof | the first and last 2^32 reachable days exhaustively, 0 mismatches |
| mutants | each of the 18 constants moved by one: 29 of 36 give a counterexample, 6 are equivalent on the whole range (slack in the Neri-Schneider constants), `absoluteYears - 400` moves the range |

The range is asymmetric (-2.92277022400e11 to +2.92277026596e11 years), not the
"±292,277,022,399 years" one might read off `absoluteYears`. `time.Unix(math.MaxInt64, 0)`,
which Go's documentation names as a value with no corresponding time, still has the
right date. How Go behaves outside the range is kept out of this repository; nothing
has been reported upstream.

## 9. `java.time.LocalDate` epoch days: correct on every input (OP-10, Java)

`LocalDate.ofEpochDay` and `LocalDate.toEpochDay`, identical in JDK 21.0.13, 25.0.5
and 27.0.1 (the newest 21 and 25 LTS updates and feature release on 2026-12-09), are
proved against the proleptic Gregorian calendar on every input Java accepts.
Argument: [`PROOF.md`](PROOF.md) part IV; certificate:
[`proofs/javatime.cert`](proofs/javatime.cert); commands and logs:
[`research/fastdate/javatime/README.md`](../../research/fastdate/javatime/README.md).

| | |
|---|---|
| `LocalDate.ofEpochDay(e)` | right for every `e` in `-365243219162 ..= 365241780471`, exactly `LocalDate.MIN ..= MAX`; every other `long` throws |
| `LocalDate.of(y, m, d).toEpochDay()` | right for every valid date in `LocalDate.MIN ..= MAX`; every invalid date throws |
| leap test | JDK 21's textbook test and the bit-mask test of JDK 25+ (`(y & 15) == 0 ? ...`) both equal the Gregorian rule on every `long` |
| wrong values | none: the range check runs before the arithmetic, which cannot overflow inside the range |
| cases | one era (146,097 residues of `zeroDay`, 146,097 dates on each side of year 0), because the negative branch moves `zeroDay` by whole 400-year cycles and the positive branch divides exactly; 2,485,261 evaluations, Rust 0.06 s, Python 5 s, same digest |
| real JDK | JDK 21.0.13 agrees with the transcription on 95 boundary cases and 10,000,000 generated cases (identical SHA-256); 25 and 27 are not installed here, their conversion code is byte-identical |
| independent of the proof | the first and last 2^32 epoch days and the 2^32 around year 0 exhaustively, both directions, 0 mismatches |
| mutants | each of the 17 constants moved by one: 28 of 34 give a counterexample, 2 are equivalent (`591 + 1`, `5 - 1`), moving an end of the range breaks the side condition that it is `LocalDate`'s |

Unlike Go's code (section 8), there is no range on which Java gives a wrong answer.
