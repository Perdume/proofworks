---
name: date-format-strings
description: Writes, converts and reviews date format strings by rendering them with datefmt at the instants where patterns break (the last days of December, ISO week 53, midnight, 13:05) instead of guessing what a letter means. Covers Java DateTimeFormatter and SimpleDateFormat, Kotlin, ICU, Swift and Android, date-fns, strftime in C, Python, Ruby and PHP, and gives recorded outputs for moment, Day.js, Luxon, Go layouts, PHP date(), PostgreSQL to_char, .NET and MySQL. Use when writing or reviewing a date pattern, converting one between languages or libraries ("yyyy-MM-dd in moment", "strftime to DateTimeFormatter"), choosing a timestamp format for logs, file names or APIs, or debugging "the year is wrong in late December", "YYYY vs yyyy", "minutes show up as the month", "milliseconds look wrong", "the timestamp says Z but it is local time". Also for Korean requests about 날짜 형식, 날짜 포맷, 포맷 문자열, 타임스탬프 형식, 로그 시간 형식, 12월 말에 연도가 다음 해로 찍힘.
---

# Date format strings

The same letters do not mean the same thing to every library. `YYYY` is the calendar year in
moment and the *week-based* year in Java, so `YYYY-MM-dd` prints `2026-12-29` on
29 December 2025. `DD` is the day of the month in moment and the day of the *year* in Java.
`%f` is microseconds in Python's `datetime.strftime` and literal text in `time.strftime`,
which Python's `logging` uses. The first two pass every test written in June.

**Never decide what a pattern prints by reading it. Render it at the instants where patterns
break, then report what the tool printed.**

## Tools, in order of preference

1. **MCP tool `date_format`** of the proofkit server (`proofkit mcp`; the plugin registers it), if it is connected: arguments `pattern`, `dialect`,
   `instant` (RFC 3339; default: a set of trap instants), `timezone`, `translate_to` (list of
   dialects). It returns the renderings, the token reading, the lint findings and the
   translations described below.
2. **`proofkit datefmt`** (same engine, on the command line). If `proofkit` is not on `PATH`
   and `cargo` is, install it (one binary with every tool of this workspace, no dependencies):

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   `proofkit datefmt render|lint|tokens -d DIALECT [-t INSTANT]... [-z ZONE] [-l LOCALE]
   PATTERN...`, `proofkit datefmt translate --from D1 --to D2 PATTERN...`,
   `proofkit datefmt compare PATTERN...` (every dialect of the pattern's family side by side),
   `proofkit datefmt dialects`. Its renderings were
   checked byte for byte against Java 21, ICU4J 78.3, date-fns 4.4.0, glibc 2.39, CPython
   3.13, Ruby 3.3 and PHP 8.3
   ([README](https://github.com/Perdume/proofworks/blob/main/crates/datefmt/README.md)).
3. **moment, Day.js, Luxon, Go, PHP `date()`, PostgreSQL, .NET, MySQL**: datefmt does not
   render these yet. Use [reference/other-dialects.md](reference/other-dialects.md): the same
   field in every library, and what each library printed for common patterns at the same
   instants. When the library is installed, run it at those instants yourself (one-liners
   there).
4. **Nothing can run**: say plainly that the output is unverified, give the install command
   and the traps below that apply, and do not present a hand-computed rendering as fact.

## Procedure

### 1. Find each pattern and the library that reads it

Patterns almost always contain a year, so search for the year tokens of every family:

```console
$ grep -rnE 'yyyy|YYYY|uuuu|%Y|%G|2006|Y-m-d' . | sort -t: -k1,1 -k2,2n
./app/logs.py:4:logging.basicConfig(format="%(asctime)s %(levelname)s %(message)s", datefmt="%Y-%m-%d %H:%M:%S.%f")
./app/logs.py:8:    return now.strftime("backup-%Y-%m-%d_%H-%m-%S.tar.gz")
./cmd/export/main.go:9:	fmt.Println("export-" + time.Now().Format("2006-01-02T15:04:05Z") + ".csv")
./src/main/java/com/example/InvoiceService.java:7:    static final DateTimeFormatter INVOICE_DATE = DateTimeFormatter.ofPattern("YYYY-MM-dd");
./src/main/java/com/example/InvoiceService.java:8:    static final String AUDIT_STAMP = "yyyy-MM-dd'T'HH:mm:ss.SSSSSS'Z'";
./web/src/format.ts:3:export const stamp = (d: Date) => format(d, "yyyy-MM-dd'T'HH:mm:ss.SSSXXX");
./web/src/format.ts:4:export const day = (d: Date) => format(d, "yyyy-MM-dd");
./web/src/legacy.js:3:export const shortDate = (d) => moment(d).format("YYYY-MM-DD hh:mm");
```

| The pattern is passed to | `-d` | Locale and zone come from |
|---|---|---|
| `DateTimeFormatter.ofPattern` (Java, Kotlin, Scala) | `java` | `ofPattern(p)`: the JVM default locale (`ofPattern(p, Locale.X)` otherwise); the zone of the value, or `.withZone(...)` |
| `java.text.SimpleDateFormat` | `java-sdf` | the default locale and the JVM default zone (`setTimeZone`) |
| ICU `SimpleDateFormat`, Swift / Objective-C `DateFormatter.dateFormat`, `android.icu.text` | `icu` | the formatter's locale and time zone |
| date-fns `format(date, pattern)` | `date-fns` | the `locale` option (default en-US); the JavaScript runtime's local zone |
| C `strftime`, GNU `date +...`, Python `time.strftime` and **`logging` `datefmt=`** | `c` | `LC_TIME`, `TZ` |
| Python `datetime.strftime`, f-strings `{dt:%Y-%m-%d}` | `python` | the value's `tzinfo` (naive: none) |
| Ruby `Time#strftime`, Rails `strftime` | `ruby` | the value's zone |
| PHP `strftime()` (deprecated since PHP 8.1) | `php` | `date.timezone` |
| moment, Day.js, Luxon, Go `Format`, PHP `date()` / `DateTime::format`, PostgreSQL `to_char`, .NET, MySQL | none yet | [reference/other-dialects.md](reference/other-dialects.md) |

When the code does not settle the dialect (a pattern in a config file), render it in every
candidate with `proofkit datefmt compare` and show the user where they differ. Week rules and names
depend on the locale: [reference/dialects.md](reference/dialects.md#locales-and-week-rules)
says which `-l` matches which default locale (Korea and Japan behave like `-l en`).

### 2. Render it where patterns break

Without `-t`, `render` uses four trap instants: 29 December 2025 (week 1 of 2026), 1 January
2027 at midnight (ISO week 2026-W53), a leap day at noon, and a morning with single-digit
fields and half a second. Render the pattern you were given *and* the one you propose:

```console
$ proofkit datefmt render -d java YYYY-MM-dd yyyy-MM-dd
YYYY-MM-dd
  2025-12-29T13:05:09.123456789Z  2026-12-29
  2027-01-01T00:00:00Z            2027-01-01
  2024-02-29T12:00:00Z            2024-02-29
  2025-07-04T09:08:07.5Z          2025-07-04
yyyy-MM-dd
  2025-12-29T13:05:09.123456789Z  2025-12-29
  2027-01-01T00:00:00Z            2027-01-01
  2024-02-29T12:00:00Z            2024-02-29
  2025-07-04T09:08:07.5Z          2025-07-04
```

Add `-z` with the zone the code runs in when the pattern has an hour or an offset, and `-t`
with the dates the user is asking about. **Read every output line against what the user
expects.** Lint (step 3) knows the common traps, not every typo:

```console
$ proofkit datefmt render -d python -t 2025-12-29T13:05:09Z 'backup-%Y-%m-%d_%H-%m-%S.tar.gz'
backup-2025-12-29_13-12-09.tar.gz
$ proofkit datefmt lint -d python 'backup-%Y-%m-%d_%H-%m-%S.tar.gz'; echo "exit=$?"
backup-%Y-%m-%d_%H-%m-%S.tar.gz: no findings
exit=0
```

`13-12-09` at 13:05:09: the second `%m` is the month, so the "minutes" are always the month.
The fix is `%H-%M-%S`.

### 3. Lint, also every pattern you propose

```console
$ proofkit datefmt lint -d java-sdf "yyyy-MM-dd'T'HH:mm:ss.SSSSSS'Z'"; echo "exit=$?"
yyyy-MM-dd'T'HH:mm:ss.SSSSSS'Z':23: high: SimpleDateFormat SSSSSS is the millisecond count zero-padded to 6 digits, not a fraction: .123 prints 000123 (java.time prints 123456) [datefmt/sdf-millis]
yyyy-MM-dd'T'HH:mm:ss.SSSSSS'Z':29: high: 'Z' is literal text: the output claims UTC whatever the zone is; print the offset instead (XXX prints Z for UTC and +09:00 elsewhere) [datefmt/literal-z]
exit=1
```

Exit status: 0 no finding at `--fail-on` (default `medium`), 1 a finding or a rejected
pattern, 2 a usage error. Low findings (locale-dependent names, two-digit years, zone
abbreviations) are worth a sentence to the user when the output is machine-read or stored.

### 4. Translate with the tool, after fixing the source

`translate` keeps the meaning of every token and checks the result prints the same as the
source at 110 sample instants. Fix the source's traps first, or it faithfully carries the bug
across (or cannot, and says so):

```console
$ proofkit datefmt translate --from python --to java '%Y-%m-%dT%H:%M:%S.%f%z'; echo "exit=$?"
yyyy-MM-dd'T'HH:mm:ss.SSSSSSxxxx
exit=0
$ proofkit datefmt translate --from java --to python "yyyy-MM-dd'T'HH:mm:ss.SSSXXX"; echo "exit=$?"
%Y-%m-%dT%H:%M:%S.SSSXXX
datefmt: "yyyy-MM-dd'T'HH:mm:ss.SSSXXX": cannot translate SSS (byte 22): no python token prints the fraction of second, 3 digits
datefmt: "yyyy-MM-dd'T'HH:mm:ss.SSSXXX": cannot translate XXX (byte 25): no python token prints the UTC offset +HH:MM, 'Z' for zero
exit=1
```

Untranslatable tokens are copied as text and listed with the reason; never hand the user a
result with exit status 1 as if it were a translation. Here Python has no 3-digit fraction
and no `Z`-at-UTC offset: use `dt.isoformat(timespec="milliseconds")`
([Python docs](https://docs.python.org/3/library/datetime.html#datetime.datetime.isoformat)),
or `%f` and `%:z` (Python 3.12+) if six digits and `+00:00` are acceptable, and say which.

For moment, Day.js, Luxon, Go, PHP `date()` and PostgreSQL, datefmt cannot translate yet:
take the token from [the table](reference/other-dialects.md#the-same-field-in-every-library),
check it against the recorded outputs there or by running the library, and say how you
checked.

### 5. Report

State the library (dialect) and where its locale and zone come from, the renderings at the
trap instants (and at the user's dates) for the old and the new pattern, every finding in
plain words, and the fix. Quote the tool output when the user may want to check it.

## Traps, each shown by running it

### The year is wrong in the last days of December (`YYYY`, `%G`)

`YYYY` is the year of the *week*, and the last days of December belong to week 1 of the next
year whenever that week holds 1 January. Which days that hits depends on the locale's week
rules: Sunday-first weeks (`-l en`: US, Korea, Japan) move 28-31 December 2025 into 2026;
ISO weeks (`-l en-GB`: most of Europe) move 29-31 December 2025 into 2026 and 1-3 January 2027
back into 2026:

```console
$ proofkit datefmt render -d java -t 2025-12-28T12:00:00Z -t 2025-12-29T12:00:00Z -t 2027-01-01T12:00:00Z YYYY-MM-dd
  2025-12-28T12:00:00Z  2026-12-28
  2025-12-29T12:00:00Z  2026-12-29
  2027-01-01T12:00:00Z  2027-01-01
$ proofkit datefmt render -d java -l en-GB -t 2025-12-28T12:00:00Z -t 2025-12-29T12:00:00Z -t 2027-01-01T12:00:00Z YYYY-MM-dd
  2025-12-28T12:00:00Z  2025-12-28
  2025-12-29T12:00:00Z  2026-12-29
  2027-01-01T12:00:00Z  2026-01-01
```

Fix: `yyyy` (java.time also has `uuuu`, the proleptic year, which differs only before year 1).
`YYYY` is right only next to a week number (`YYYY-'W'ww`), and then the locale must be
explicit. date-fns refuses `YYYY` and `DD` unless the caller opts in:

```console
$ proofkit datefmt tokens -d date-fns YYYY-MM-DD; echo "exit=$?"
YYYY-MM-DD: date-fns rejects the pattern at byte 0: use `yyyy` instead of `YYYY` (week-numbering year); date-fns throws unless useAdditionalWeekYearTokens is set
exit=1
```

strftime's ISO week fields come as a pair: `%G` with `%V`, never `%Y` with `%V`:

```console
$ proofkit datefmt render -d c '%Y-W%V' '%G-W%V'
%Y-W%V
  2025-12-29T13:05:09.123456789Z  2025-W01
  2027-01-01T00:00:00Z            2027-W53
  2024-02-29T12:00:00Z            2024-W09
  2025-07-04T09:08:07.5Z          2025-W27
%G-W%V
  2025-12-29T13:05:09.123456789Z  2026-W01
  2027-01-01T00:00:00Z            2026-W53
  2024-02-29T12:00:00Z            2024-W09
  2025-07-04T09:08:07.5Z          2025-W27
```

### Day of year (`DD`) and minutes in the month (`mm`, `%M`)

```console
$ proofkit datefmt lint -d java YYYY-MM-DD yyyy-mm-dd; echo "exit=$?"
YYYY-MM-DD:1: high: YYYY is the week-based year, not the calendar year: it prints 2026 on 2025-12-29 (en); use yyyy [datefmt/week-year]
YYYY-MM-DD:1: low: output depends on the locale: YYYY use week rules (en and en-US: weeks start on Sunday, week 1 holds 1 January; en-GB: ISO weeks) [datefmt/locale-dependent]
YYYY-MM-DD:9: high: DD is the day of the year (363 on 2025-12-29), not the day of the month; use dd [datefmt/day-of-year]
yyyy-mm-dd:6: high: mm is the minute, in a pattern with only date fields; the month is MM [datefmt/minute-as-month]
exit=1
$ proofkit datefmt lint -d c '%Y-%m-%d %H:%m'; echo "exit=$?"
%Y-%m-%d %H:%m:13: high: %m is the month, in a time of day; minutes are %M [datefmt/month-as-minute]
exit=1
```

In moment and Day.js it is the other way round (`DD` is the day of the month, `DDDD` or nothing
the day of the year), so a pattern copied between Java and JavaScript is wrong in both
directions: [reference/other-dialects.md](reference/other-dialects.md#the-same-field-in-every-library).

### A 12-hour clock without AM/PM (`hh`, `%I`)

```console
$ proofkit datefmt render -d java -t 2025-12-29T01:05:00Z -t 2025-12-29T13:05:00Z 'yyyy-MM-dd hh:mm' 'yyyy-MM-dd HH:mm'
yyyy-MM-dd hh:mm
  2025-12-29T01:05:00Z  2025-12-29 01:05
  2025-12-29T13:05:00Z  2025-12-29 01:05
yyyy-MM-dd HH:mm
  2025-12-29T01:05:00Z  2025-12-29 01:05
  2025-12-29T13:05:00Z  2025-12-29 13:05
```

`k` (1-24) prints `24` at midnight and `K` (0-11) prints `0` at noon:

```console
$ proofkit datefmt render -d java -t 2025-12-29T00:00:00Z -t 2025-12-29T12:00:00Z 'kk:mm|KK:mm a'
  2025-12-29T00:00:00Z  24:00|00:00 AM
  2025-12-29T12:00:00Z  12:00|00:00 PM
```

### Fractions of a second

SimpleDateFormat has no fraction field: `S` is the millisecond count, so `SSSSSS` pads it to six
digits. java.time prints the real fraction:

```console
$ proofkit datefmt compare "yyyy-MM-dd'T'HH:mm:ss.SSSSSS" -t 2025-12-29T13:05:09.123456Z
yyyy-MM-dd'T'HH:mm:ss.SSSSSS
  2025-12-29T13:05:09.123456Z
    "2025-12-29T13:05:09.123456"  java
    "2025-12-29T13:05:09.000123"  java-sdf
    "2025-12-29T13:05:09.123000"  icu date-fns
```

Python `logging` formats `datefmt` with `time.strftime`, the C library's, which has no `%f`
([logging docs](https://docs.python.org/3/library/logging.html#logging.Formatter.formatTime)),
so lint it as `-d c`:

```console
$ proofkit datefmt lint -d c '%Y-%m-%d %H:%M:%S.%f'; echo "exit=$?"
%Y-%m-%d %H:%M:%S.%f:19: high: %f: unknown conversion: copied through as text (it is a conversion in python) [datefmt/unknown-conversion]
exit=1
```

Fix: `format="%(asctime)s.%(msecs)03d ..."` with `datefmt="%Y-%m-%d %H:%M:%S"`.
Per dialect: java.time `S` to `SSSSSSSSS` print 1 to 9 digits of the real fraction; ICU and
date-fns stop at milliseconds and pad with zeros; Python `%f` is always six digits; Ruby `%L`
three, `%N` nine; glibc has none.

### A `'Z'` that is not UTC

A quoted `'Z'` is text. Formatted in any other zone, the timestamp claims to be UTC and is off
by the offset:

```console
$ proofkit datefmt render -d java -z Asia/Seoul -t 2025-12-29T13:05:09Z "yyyy-MM-dd'T'HH:mm:ss'Z'" "yyyy-MM-dd'T'HH:mm:ssXXX"
2025-12-29T22:05:09Z
2025-12-29T22:05:09+09:00
```

`XXX` prints `Z` at UTC and `+09:00` in Seoul. The same lie exists as moment `[Z]` and a Go
layout ending in `05Z`.

### Python and PHP `%s`

```console
$ proofkit datefmt compare %s -t 2025-12-29T13:05:09Z -z Asia/Seoul; echo "exit=$?"
%s
  2025-12-29T13:05:09Z
    "1767013509"  c ruby
    "1767045909"  python php
exit=1
```

Python and PHP hand the wall-clock fields to `mktime()`, which reads them in the process zone,
so the "epoch" is off by the difference between the value's zone and the process zone (9 hours
here, with the process in UTC). Use `int(dt.timestamp())`, `$dt->getTimestamp()`.

### Timestamps for logs, file names and APIs

Prefer the language's ISO 8601 formatter when there is one (`DateTimeFormatter.ISO_OFFSET_DATE_TIME`,
`Instant.toString()`, Python `isoformat()`, JavaScript `toISOString()`, Go `time.RFC3339Nano`).
When a pattern is needed: logs and APIs get the full date, a 24-hour time, milliseconds and the
offset; file names drop `:` (not allowed on Windows) and keep the order year to second so they
sort by name:

```console
$ proofkit datefmt lint -d java "uuuu-MM-dd'T'HH:mm:ss.SSSXXX" "uuuuMMdd'T'HHmmssXX"; echo "exit=$?"
uuuu-MM-dd'T'HH:mm:ss.SSSXXX: no findings
uuuuMMdd'T'HHmmssXX: no findings
exit=0
$ proofkit datefmt render -d java -z Asia/Seoul -t 2025-12-29T13:05:09.123Z "uuuu-MM-dd'T'HH:mm:ss.SSSXXX" "uuuuMMdd'T'HHmmssXX"
2025-12-29T22:05:09.123+09:00
20251229T220509+0900
$ proofkit datefmt render -d python -z Asia/Seoul -t 2025-12-29T13:05:09.123Z '%Y-%m-%dT%H:%M:%S.%f%:z' '%Y%m%dT%H%M%S%z'
2025-12-29T22:05:09.123000+09:00
20251229T220509+0900
```

`XX` prints `Z` at UTC, so the same pattern gives `20251229T130509Z` on a UTC server; strftime's
`%z` prints `+0000` there. `%:z` is Python 3.12+ and Ruby only (glibc copies it as text), and
`%f` is Python only: check the target with `lint -d`. Use `yyyy`/`uuuu` with `MM`, `dd`, `HH`,
`mm`, `ss`; never `YYYY`, `DD`, `hh` or a quoted `'Z'`.

### More in the reference

- [reference/dialects.md](reference/dialects.md): which `-l` matches which default locale,
  every token of each covered dialect, and where the covered libraries disagree with each other
  (day periods at midnight, quotes, zone names).
- [reference/other-dialects.md](reference/other-dialects.md): moment, Day.js, Luxon, Go, PHP
  `date()`, PostgreSQL, .NET and MySQL.
