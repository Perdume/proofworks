# OP-18 results: database date conversions, every input of the range

Run on 2026-12-09 (4 vCPU Xeon 2.3 GHz). The functions below were cut out of the
release sources by `extract.py` (byte for byte, SHA-256 of every release checked),
compiled with each project's release flags, and compared with fastdate's
`civil_from_days` / `days_from_civil`, which are proved on ±1.89e12 years
(`crates/fastdate/PROOF.md`). Every input is classified `ok` (the calendar's
answer), `rejected` (error or SQL NULL) or `wrong` (another value). The full
output is [`results/full.txt`](results/full.txt): 37.5 billion function inputs at
day level, every microsecond of the day twice (2 x 86.4 billion), and 8.6 billion
more days for `fastdate::db`, in 457 s on 4 threads.
The file's hash: results/full.txt sha256 4d4c1985ebba1d4e44443a53bcc7ae8c6e5edb8a055639055a28d83bac7db4f7.

| release | source | functions |
|---|---|---|
| PostgreSQL 19.0 | `postgresql-19.0.tar.bz2`, sha256 `a89fd70e...b4e692d` | `date2j`, `j2date`, `j2day`, `timestamp2tm`, `tm2timestamp`, `dt2time`, `time2t`, `dt2local`, the range macros (`IS_VALID_JULIAN`, `IS_VALID_DATE`, `IS_VALID_TIMESTAMP`, ...) |
| SQLite 3.55.0 | `sqlite-amalgamation-3550000.zip`, sha3-256 `d1ae05ff...24214` (as published) | `computeJD`, `computeYMD`, `computeHMS`, `validJulianDay` |
| DuckDB 2.0.1 (`8d78114e90`) | PyPI sdist `duckdb-2.0.1.tar.gz`, sha256 `5b3f4931...fd68e0` | `Date::Convert`, `ExtractYearOffset`, `TryFromDate`, `IsValid`, the cumulative day tables, `Time::Convert`, `Time::FromTime`, `Timestamp::GetDate`, `GetTime`, `TryCombineUnits`, `TryFromDatetime`, `Convert` |
| MariaDB 13.1.2 (stable; 13.2.1 RC has the same files) | `mariadb-13.1.2.tar.gz`, sha256 `097bf3b7...e78eaa7a` | `calc_daynr` (`TO_DAYS`), `get_date_from_daynr` (`FROM_DAYS`), `calc_days_in_year`, `isleap` |

## Verdicts

| database | documented range | inside it | the range is | outside it |
|---|---|---|---|---|
| PostgreSQL `date` | 4714-11-24 BC ..= 5874897-12-31 | **0 wrong** in both directions (2,147,483,494 days) | exactly what date input accepts; the arithmetic is right on a larger interval (JD -32,044 ..= 2^31-1) | rejected ("date out of range") |
| PostgreSQL `timestamp` | 4714-11-24 BC 00:00 ..= 294276-12-31 23:59:59.999999 | **0 wrong** (first and last microsecond of every day, every microsecond of the day) | exactly what `tm2timestamp` accepts; `timestamp2tm` is right up to the end of `int64` | rejected |
| SQLite `date()` | 0000-01-01 ..= 9999-12-31 | **0 wrong** | maximal at the top; the code accepts down to -4713-11-25 (JD 0.0 = -4713-11-24 12:00) | NULL |
| DuckDB `DATE` | 5877642-06-25 (BC) ..= 5881580-07-10 | **0 wrong** | **exactly maximal**: the next codes are ±infinity | rejected |
| DuckDB `TIMESTAMP` | 290309-12-22 (BC) ..= 294247-01-10 04:00:54.775806 | **0 wrong** (first and last finite microsecond of every day, every microsecond of the day) | the conversions are right on every finite `int64` value (strictly between the ±infinity codes) | rejected |
| MariaDB `TO_DAYS` / `FROM_DAYS` | 0000-01-01 ..= 9999-12-31 | 0 wrong from 0000-03-01 on; 0000-01-01 ..= 0000-02-29 count one more than the proleptic calendar (MariaDB's year 0 is a common year) | `FROM_DAYS` exactly 366 ..= 3,652,424 (0001-01-01 ..= 9999-12-31) | `FROM_DAYS` gives 0000-00-00 |

No function returns a wrong value anywhere inside its documented range.

## PostgreSQL 19.0

| check | inputs | result |
|---|---|---|
| `j2date` | every `int` Julian day, 4,294,967,296 | right on JD -32,044 ..= 2,147,483,647 (4801-03-01 BC ..= 5874898-06-03), which contains the documented JD 0 ..= 2,147,483,493. JD -32,045 gives 4560-08-16 BC instead of 4801-02-29 BC (the unsigned arithmetic wraps) |
| `date2j` | every date whose Julian day fits `int` | right on the same interval; 4801-02-29 BC gives -32,044, the next day's number (division of negative values truncates) |
| date input: `IS_VALID_JULIAN`, `date2j`, `IS_VALID_DATE` | the same dates | accepts exactly JD 0 ..= 2,147,483,493: 4714-11-23 BC and 5874898-01-01 are the first rejected days |
| `timestamp2tm` (UTC) | the first and last microsecond of every day in `int64`, 213,503,984 instants | right from 4714-11-24 BC 00:00 to the last `int64` microsecond (294277-01-09 04:00:54.775807), past `END_TIMESTAMP`; -1 below JD 0 |
| `tm2timestamp` | every date whose Julian day fits `int`, at 00:00:00 and 23:59:59.999999 | accepts exactly 4714-11-24 BC ..= 294276-12-31, every value right |
| `dt2time`, `time2t` | all 86,400,000,000 microseconds of a day | 0 wrong |

The documented range is a choice inside a larger correct range: the conversions
are right on 32,044 more days at the bottom (down to 4801-03-01 BC) and up to
5874898-06-03 at the top; `DATE_END_JULIAN` stops at a year boundary.

## SQLite 3.55.0

`iJD` is the Julian day times 86,400,000 (milliseconds); `validJulianDay` allows
0 ..= 464,269,060,799,999, that is -4713-11-24 12:00:00.000 ..= 9999-12-31 23:59:59.999.

| check | inputs | result |
|---|---|---|
| `computeYMD` | first and last millisecond of every Julian day number -727 ..= 5,373,850 | right on JD 1 ..= 5,373,484 (-4713-11-25 ..= 9999-12-31) and on the afternoon of JD 0; NULL outside |
| `computeJD` | every date of the same window | right for every date of years -4713 ..= 9999; error for other years |
| `date('Y-M-D')` (`computeJD` then `computeYMD`) | every date of the window | gives the same date back for -4713-11-25 ..= 9999-12-31. `date('-4713-11-24')` is NULL: its midnight is 12 hours before JD 0.0 |
| day 1 ..= 31 in every month | all 5,473,236 `(Y, M, D)` with Y -4713 ..= 9999 | every overflow day lands exactly that many days after the 1st: `2024-02-30` is 2024-03-01 (the parser accepts DD up to 31 in every month) |
| `computeHMS`, and the parser's `SS.FFF` through `computeJD` | all 86,400,000 milliseconds of a day | 0 wrong both ways, including the formatters' `(int)s` and `(int)(1000*s + 0.5)` |

`computeYMD` uses doubles (`(Z + 32044.75)/36524.25`, `30.6001`); it is exact on
every day of the range.

## DuckDB 2.0.1

| check | inputs | result |
|---|---|---|
| `Date::Convert` | every `int32` day, 4,294,967,296 | right on all of them, including the ±infinity codes and `INT32_MIN`, which SQL never converts |
| `Date::TryFromDate` | every date whose day count fits `int32` | accepts exactly -2,147,483,646 ..= 2,147,483,646 (5877642-06-25 (BC) ..= 5881580-07-10), every value right. That is the largest possible range: ±2,147,483,647 are ±infinity |
| `Time::Convert`, `Time::FromTime` | all 86,400,000,001 microseconds (24:00:00 included) | 0 wrong |
| `Timestamp::Convert`, `TryFromDatetime` | the first and last finite microsecond of every day in `int64` (finite: strictly between the ±infinity codes ±(2^63-1)) | right everywhere |

`Date::ExtractYearOffset` walks 400-year steps in a loop. With g++ -O3 the
excerpt runs it (1.2 µs per call at ±5.8 million years, 9 ns near 1970); clang
turns the loop into a closed form. The released DuckDB does not show the
difference (`year()` costs 7 to 16 ns per value at both ends of the range).

## MariaDB 13.1.2

| check | inputs | result |
|---|---|---|
| `calc_daynr` (`TO_DAYS`) | every date from 0000-01-01 to 5900000-01-01 | right from 0000-03-01 to 5883516-10-28 (after that `365*y` overflows `int`; dates stop at 9999 long before). 0000-01-01 ..= 0000-02-29: one more than the proleptic count, because `isleap(0)` is false in MariaDB: `TO_DAYS('0000-01-01')` is 1, and 0000-02-29 gets 60, the number of 0000-03-01 |
| `get_date_from_daynr` (`FROM_DAYS`) | every `int32` day number | right on exactly 366 ..= 3,652,424 (0001-01-01 ..= 9999-12-31); error outside, which `FROM_DAYS` shows as 0000-00-00 |

So `FROM_DAYS(TO_DAYS(d)) = d` for every date from 0001-01-01 to 9999-12-31, and
year 0 does not come back. No MariaDB server was available here; these results
are for the functions only.

## Same answers from the real databases

`product_check.py` asks the servers the same questions (`results/product.txt`):
3,000 random inputs per check plus every range end, in both directions
(value to text and text to value).

| engine | checks | disagreements |
|---|---|---|
| PostgreSQL 16.15 (its `date2j`, `j2date`, `timestamp2tm`, `dt2time` are textually identical to 19.0; `tm2timestamp` uses the older overflow test) | `'epoch'::date + n`, `text::date - 'epoch'`, date text, timestamp text, `text::timestamp` split into date and time of day | 0 |
| SQLite 3.55.0 (CLI built from the same amalgamation) | `date(n*86400, 'unixepoch')`, `julianday('Y-M-D')`, date text | 0 |
| DuckDB 2.0.1 (Python module) | `DATE '1970-01-01' + n`, `CAST(text AS DATE)`, date text, `make_timestamp(us)`, `CAST(text AS TIMESTAMP)` | 0 |

The text columns compare the servers' output byte for byte with
`fastdate::db::Db::text` (below).

## Text conventions that change dates between these databases

Not bugs, but what `fastdate db-check` is for:

| text read as a date | PostgreSQL 16.15 | SQLite 3.55.0 | DuckDB 2.0.1 |
|---|---|---|---|
| `0000-02-29` | error (no year 0) | 0000-02-29 | 0001-02-29 (BC) |
| `-0043-03-15` | error | -0043-03-15 | 0044-03-15 (BC) |
| `0044-03-15 BC` | 0044-03-15 BC | NULL | error |
| `0044-03-15 (BC)` | 0044-03-15 BC | NULL | 0044-03-15 (BC) |
| `2024-02-30` | error | 2024-03-01 | error |
| `-4713-11-24` | error | NULL (before JD 0.0) | 4714-11-24 (BC) |
| `12345-06-07` | 12345-06-07 | NULL | 12345-06-07 |
| `99-01-01` | error | NULL | 0099-01-01 |

The same day prints as `0044-03-15 BC`, `-0043-03-15` and `0044-03-15 (BC)`; a
dump from one restored into another fails, turns into NULL, or, for SQLite's day
overflow, lands on another day. In MariaDB (from `check_date` and
`calc_days_in_year`; no server was run) 0000-02-29 is an invalid date unless
`ALLOW_INVALID_DATES` is set, while the other three store that day.

## fastdate::db and `fastdate db-check`

`crates/fastdate/src/db.rs` answers, for any date: does this database store it,
what integer does it keep, and what text does it print. The harness compares its
`store`/`load` with the excerpts on every day of windows that contain each
range (`fastdate::db *` in `results/full.txt`: 4,296,967,296 days for PostgreSQL
and DuckDB, 8,304,484 for SQLite, 4,382,911 for MariaDB, 0 disagreements), and
`product_check.py` compares its text with the servers (0 disagreements).

```text
$ fastdate db-check 0000-02-29
date      0000-02-29 = 0001-02-29 BC, day -719469 from 1970-01-01
postgres  stored as -730426 (days since 2000-01-01), prints 0001-02-29 BC
sqlite    stored as 148704638400000 (iJD: Julian day x 86400000), prints 0000-02-29
duckdb    stored as -719469 (days since 1970-01-01), prints 0001-02-29 (BC)
mariadb   rejected: no 0000-02-29 (MariaDB's isleap(0) is false)
```

## Undefined behaviour

Every check above ran again with `-fsanitize=undefined` (recoverable): the C
files with gcc 13, PostgreSQL without `-fwrapv` so that overflow its `-fwrapv`
would make defined is still reported, and DuckDB with clang++ 18 (g++ under
UBSan runs `ExtractYearOffset`'s 400-year loops at about 12 µs a call, hours per
pass). About 5 minutes for PostgreSQL and SQLite, 76 minutes for DuckDB and
MariaDB (`README.md` has the commands).

| excerpts | reports inside the documented ranges and the larger intervals where the tables above say the conversions are right | elsewhere |
|---|---|---|
| PostgreSQL | none | only for dates around 5884324 BC (Julian days next to `INT_MIN`), outside every range above |
| SQLite | none | none |
| DuckDB | none | none |
| MariaDB | none | only for dates after 5883516-10-28, outside every range above |

The UBSan build's DuckDB and MariaDB output equals `results/full.txt` line for
line, so a second compiler gives the same answer on every one of those inputs.

## Gates

- `make -C crates/fastdate verify` (part of the crate's quick gate): checks
  `upstream/SHA256SUMS`, builds the harness offline, reruns the boundary windows
  and a stride sample of every check (0.2 s) and diffs with `results/quick.txt`
  (every boundary in it equals the full run's), and checks the sha256 of
  `results/full.txt` above.
- `make -C crates/fastdate verify-full`: the full run again, diffed with
  `results/full.txt` (about 8 minutes).
- `python3 extract.py --check` (network): the excerpts equal the releases.
