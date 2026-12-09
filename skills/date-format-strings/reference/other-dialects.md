# Libraries datefmt does not render yet

moment, Day.js, Luxon, Go layouts, PHP `date()`, PostgreSQL `to_char`, .NET and MySQL use
their own letters. datefmt cannot render or translate them yet, so this page gives you two
things instead of a guess:

- [the same field in every library](#the-same-field-in-every-library), and
- [recorded outputs](#recorded-outputs): what each library actually printed for common
  patterns and their typos at the instants where patterns break. They were recorded on
  2026-12-09 by
  [research/date-format-strings/record.sh](https://github.com/Perdume/proofworks/blob/main/research/date-format-strings/record.sh)
  (pinned npm packages, Go, PHP and a throwaway PostgreSQL server; `record.sh --check`
  re-runs them and compares). .NET and MySQL could not be run there: their rows come from
  the vendors' documentation and say so.

When the library is installed where you work, **run it** at the same instants rather than
trusting any table, this one included: see [check it yourself](#check-it-yourself).

## The same field in every library

| you want | Java / ICU / date-fns | strftime | moment, Day.js | Luxon | Go layout | PHP `date()` | PostgreSQL | .NET (docs) | MySQL (docs) |
|---|---|---|---|---|---|---|---|---|---|
| calendar year | `yyyy` (`uuuu` in java.time) | `%Y` | `YYYY` | `yyyy` | `2006` | `Y` | `YYYY` | `yyyy` | `%Y` |
| ISO week-based year | `YYYY` in ISO locales; date-fns `RRRR` | `%G` | `GGGG` (Day.js: advancedFormat + isoWeek plugins) | `kkkk` | none (`t.ISOWeek()`) | `o` | `IYYY` | none | `%x` (with `%v`) |
| ISO week number | `ww` in ISO locales; date-fns `II` | `%V` | `WW` (Day.js: advancedFormat + isoWeek plugins) | `WW` | none | `W` | `IW` | none | `%v` |
| month 01-12 | `MM` | `%m` | `MM` | `MM` | `01` | `m` | `MM` | `MM` | `%m` |
| day of month 01-31 | `dd` | `%d` | `DD` | `dd` | `02` | `d` | `DD` | `dd` | `%d` |
| day of year | `D` / `DDD` | `%j` | `DDD` / `DDDD` (Day.js: none) | `o` / `ooo` | `002` | `z` (**from 0**) | `DDD` | none | `%j` |
| hour 00-23 | `HH` | `%H` | `HH` | `HH` | `15` | `H` | `HH24` | `HH` | `%H` |
| hour 01-12 + AM/PM | `hh a` | `%I %p` | `hh A` | `hh a` | `03 PM` | `h A` | `HH12 AM` (or `HH`) | `hh tt` | `%h %p` |
| minute | `mm` | `%M` | `mm` | `mm` | `04` | `i` | `MI` | `mm` | `%i` |
| second | `ss` | `%S` | `ss` | `ss` | `05` | `s` | `SS` | `ss` | `%s` or `%S` |
| milliseconds | `SSS` | none (Python `%f` is micro) | `SSS` | `SSS` | `.000` | `v` | `MS` | `fff` | none (`%f` is micro) |
| offset `+09:00` | `xxx` (`XXX`: `Z` at UTC) | `%:z` (Python 3.12+, Ruby; not glibc) | `Z` | `ZZ` | `-07:00` (`Z07:00`: `Z` at UTC) | `P` (`p`: `Z` at UTC) | `TZH:TZM` | `zzz` | none |
| Unix seconds | none | `%s` (Python, PHP: wrong outside UTC) | `X` (Day.js: advancedFormat plugin) | `X` | none (`t.Unix()`) | `U` | none (`extract(epoch from ...)`) | none | none |

The letters that trip people moving between them, all visible in the recorded tables below:

- **`DD` and `dd` swap meaning.** In moment and Day.js `DD` is the day of the month and `dd`
  the weekday name (`Mo`); in Java, ICU and date-fns `DD` is the day of the year and `dd` the
  day of the month.
- **`YYYY` is the calendar year in moment and Day.js** but the week-based year in Java and ICU,
  plain text in Luxon (`YYYY-MM-DD` prints `YYYY-12-Dec 29, 2025`: `D` is Luxon's localized
  date) and in .NET.
- **Day.js prints unknown tokens as text.** Without plugins `GGGG`, `gggg`, `kk`, `X` and `x`
  come out literally, `Do` is `D` + `o`, and `DDDD` is `DD` twice (`2929`); `E` and `e` stay
  text even with the plugins.
- **`mm` is the minute** in every library here except PostgreSQL, where case does not matter
  and `mm` is the month (minutes are `MI`); PHP's minute is `i`, and its `m` is the month.
- **PostgreSQL `HH` is the 12-hour clock**: `HH:MI:SS` prints `01:05:09` at 13:05:09 with no
  AM/PM. Write `HH24`.
- **Go layouts are a reference time, not letters.** `2006-02-01` swaps day and month,
  `03:04:05` is a 12-hour clock without `PM`, `.999` drops trailing zeros, and a `Z` that is not
  followed by `07` is literal text. Letters such as `yyyy-MM-dd` are printed as they are.
- **PHP `z` counts from 0** (361 on 28 December 2025, where everything else prints 362), and
  every letter of a pasted Java pattern is a PHP field: `yyyy-MM-dd` prints
  `25252525-DecDec-2929`.
- **A literal `Z` lies outside UTC** in every library: moment `[Z]`, Go `...05Z`, Java `'Z'`.
  Use the offset token, which prints `Z` at UTC where the library has such a token.

## Recorded outputs

Columns: three instants in UTC (Sunday 28 December 2025, the first day of week 1 of 2026 in
Sunday-first locales and the last day of ISO week 2025-W52; Monday 29 December 2025 at
13:05:09.123, ISO week 2026-W01; Friday 1 January 2027 at midnight, ISO week 2026-W53), and the
29 December instant in Asia/Seoul (22:05:09 +09:00). The tables are generated from
`recorded.tsv` by `gen_reference.py` in the same directory; the notes are from `cases.tsv`.

<!-- recorded:begin -->

### moment 2.31.0 `format()`

| pattern | 2025-12-28 12:00Z | 2025-12-29 13:05:09.123Z | 2027-01-01 00:00Z | 2025-12-29 13:05:09.123Z in Asia/Seoul | what it shows |
|---|---|---|---|---|---|
| `YYYY-MM-DD` | `2025-12-28` | `2025-12-29` | `2027-01-01` | `2025-12-29` | calendar date |
| `YYYY-MM-DDTHH:mm:ss.SSSZ` | `2025-12-28T12:00:00.000+00:00` | `2025-12-29T13:05:09.123+00:00` | `2027-01-01T00:00:00.000+00:00` | `2025-12-29T22:05:09.123+09:00` | ISO 8601 with offset (`T` is not a token) |
| `YYYYMMDD[T]HHmmss[Z]` | `20251228T120000Z` | `20251229T130509Z` | `20270101T000000Z` | `20251229T220509Z` | `[Z]` is literal text: claims UTC in Seoul too |
| `GGGG-[W]WW-E` | `2025-W52-7` | `2026-W01-1` | `2026-W53-5` | `2026-W01-1` | ISO week date |
| `GGGG-MM-DD` | `2025-12-28` | `2026-12-29` | `2026-01-01` | `2026-12-29` | ISO week-based year: 2026 on 2025-12-29, 2026 on 2027-01-01 |
| `gggg-MM-DD` | `2026-12-28` | `2026-12-29` | `2027-01-01` | `2026-12-29` | locale week-based year (en: weeks start on Sunday): 2026 from 2025-12-28 |
| `DDD DDDD Do` | `362 362 28th` | `363 363 29th` | `1 001 1st` | `363 363 29th` | day of year, padded day of year, ordinal day of month |
| `yyyy-MM-dd` | `2025-12-Su` | `2025-12-Mo` | `2027-01-Fr` | `2025-12-Mo` | pasted from Java: `dd` is the weekday name |
| `YYYY-mm-DD` | `2025-00-28` | `2025-05-29` | `2027-00-01` | `2025-05-29` | `mm` is the minute |
| `hh:mm` | `12:00` | `01:05` | `12:00` | `10:05` | 12-hour clock without `A`: 01:05 for 13:05 |
| `kk:mm` | `12:00` | `13:05` | `24:00` | `22:05` | hour 1-24: midnight prints 24 |
| `Z\|ZZ` | `+00:00\|+0000` | `+00:00\|+0000` | `+00:00\|+0000` | `+09:00\|+0900` | offset |
| `X\|x` | `1766923200\|1766923200000` | `1767013509\|1767013509123` | `1798761600\|1798761600000` | `1767013509\|1767013509123` | Unix seconds, milliseconds |

### Day.js 1.11.23 `format()`, no plugins

| pattern | 2025-12-28 12:00Z | 2025-12-29 13:05:09.123Z | 2027-01-01 00:00Z | 2025-12-29 13:05:09.123Z in Asia/Seoul | what it shows |
|---|---|---|---|---|---|
| `YYYY-MM-DD` | `2025-12-28` | `2025-12-29` | `2027-01-01` | `2025-12-29` | calendar date |
| `YYYY-MM-DDTHH:mm:ss.SSSZ` | `2025-12-28T12:00:00.000+00:00` | `2025-12-29T13:05:09.123+00:00` | `2027-01-01T00:00:00.000+00:00` | `2025-12-29T22:05:09.123+09:00` | ISO 8601 with offset |
| `GGGG-[W]WW-E` | `GGGG-WWW-E` | `GGGG-WWW-E` | `GGGG-WWW-E` | `GGGG-WWW-E` | without plugins: printed as text |
| `YYYY-MM-DDDD` | `2025-12-2828` | `2025-12-2929` | `2027-01-0101` | `2025-12-2929` | `DDDD` is `DD` twice (day of year needs the dayOfYear plugin's method) |
| `DDD DDDD Do` | `2828 2828 28o` | `2929 2929 29o` | `011 0101 1o` | `2929 2929 29o` | without advancedFormat `Do` is `D` + "o" |
| `yyyy-MM-dd` | `yyyy-12-Su` | `yyyy-12-Mo` | `yyyy-01-Fr` | `yyyy-12-Mo` | pasted from Java: `yyyy` is text, `dd` the weekday name |
| `YYYY-mm-DD` | `2025-00-28` | `2025-05-29` | `2027-00-01` | `2025-05-29` | `mm` is the minute |
| `kk:mm` | `kk:00` | `kk:05` | `kk:00` | `kk:05` | without advancedFormat: printed as text |
| `Z\|ZZ` | `+00:00\|+0000` | `+00:00\|+0000` | `+00:00\|+0000` | `+09:00\|+0900` | offset |
| `X\|x` | `X\|x` | `X\|x` | `X\|x` | `X\|x` | without advancedFormat: printed as text |

### Day.js 1.11.23 with the advancedFormat, isoWeek, weekOfYear and weekYear plugins

| pattern | 2025-12-28 12:00Z | 2025-12-29 13:05:09.123Z | 2027-01-01 00:00Z | 2025-12-29 13:05:09.123Z in Asia/Seoul | what it shows |
|---|---|---|---|---|---|
| `GGGG-[W]WW-E` | `2025-W52-E` | `2026-W01-E` | `2026-W53-E` | `2026-W01-E` | advancedFormat + isoWeek: no `E` token |
| `GGGG-MM-DD` | `2025-12-28` | `2026-12-29` | `2026-01-01` | `2026-12-29` | ISO week-based year |
| `gggg-[w]ww-e` | `2026-w01-e` | `2026-w01-e` | `2027-w01-e` | `2026-w01-e` | weekYear + weekOfYear (locale weeks); no `e` token |
| `DDD DDDD Do` | `2828 2828 28th` | `2929 2929 29th` | `011 0101 1st` | `2929 2929 29th` | still no day of year; `Do` is the ordinal |
| `kk:mm` | `12:00` | `13:05` | `24:00` | `22:05` | hour 1-24 |
| `X\|x` | `1766923200\|1766923200000` | `1767013509\|1767013509123` | `1798761600\|1798761600000` | `1767013509\|1767013509123` | Unix seconds, milliseconds |

### Luxon 3.7.2 `toFormat()`, locale en-US

| pattern | 2025-12-28 12:00Z | 2025-12-29 13:05:09.123Z | 2027-01-01 00:00Z | 2025-12-29 13:05:09.123Z in Asia/Seoul | what it shows |
|---|---|---|---|---|---|
| `yyyy-MM-dd` | `2025-12-28` | `2025-12-29` | `2027-01-01` | `2025-12-29` | calendar date |
| `yyyy-MM-dd'T'HH:mm:ss.SSSZZ` | `2025-12-28T12:00:00.000+00:00` | `2025-12-29T13:05:09.123+00:00` | `2027-01-01T00:00:00.000+00:00` | `2025-12-29T22:05:09.123+09:00` | ISO 8601 with offset |
| `YYYY-MM-DD` | `YYYY-12-Dec 28, 2025` | `YYYY-12-Dec 29, 2025` | `YYYY-01-Jan 1, 2027` | `YYYY-12-Dec 29, 2025` | pasted from moment: `YYYY` is text, `D` the localized date |
| `kkkk-'W'WW-E` | `2025-W52-7` | `2026-W01-1` | `2026-W53-5` | `2026-W01-1` | ISO week date |
| `kkkk-MM-dd` | `2025-12-28` | `2026-12-29` | `2026-01-01` | `2026-12-29` | ISO week-based year |
| `iiii-MM-dd` | `2026-12-28` | `2026-12-29` | `2027-01-01` | `2026-12-29` | locale week-based year (en-US: Sunday weeks) |
| `yyyy-mm-dd` | `2025-00-28` | `2025-05-29` | `2027-00-01` | `2025-05-29` | `mm` is the minute |
| `ooo` | `362` | `363` | `001` | `363` | day of year |
| `hh:mm a` | `12:00 PM` | `01:05 PM` | `12:00 AM` | `10:05 PM` | 12-hour clock with AM/PM |
| `X\|x` | `1766923200\|1766923200000` | `1767013509\|1767013509123` | `1798761600\|1798761600000` | `1767013509\|1767013509123` | Unix seconds, milliseconds |

### Go 1.24.7 `time.Format` layouts

| pattern | 2025-12-28 12:00Z | 2025-12-29 13:05:09.123Z | 2027-01-01 00:00Z | 2025-12-29 13:05:09.123Z in Asia/Seoul | what it shows |
|---|---|---|---|---|---|
| `2006-01-02` | `2025-12-28` | `2025-12-29` | `2027-01-01` | `2025-12-29` | calendar date |
| `2006-01-02T15:04:05Z07:00` | `2025-12-28T12:00:00Z` | `2025-12-29T13:05:09Z` | `2027-01-01T00:00:00Z` | `2025-12-29T22:05:09+09:00` | time.RFC3339: `Z` for UTC, else the offset |
| `2006-01-02T15:04:05.000Z07:00` | `2025-12-28T12:00:00.000Z` | `2025-12-29T13:05:09.123Z` | `2027-01-01T00:00:00.000Z` | `2025-12-29T22:05:09.123+09:00` | milliseconds, always 3 digits |
| `2006-01-02 15:04:05.999` | `2025-12-28 12:00:00` | `2025-12-29 13:05:09.123` | `2027-01-01 00:00:00` | `2025-12-29 22:05:09.123` | `.999` drops trailing zeros (and the dot) |
| `2006-01-02 15:04:05.000000` | `2025-12-28 12:00:00.000000` | `2025-12-29 13:05:09.123000` | `2027-01-01 00:00:00.000000` | `2025-12-29 22:05:09.123000` | microseconds |
| `2006-01-02T15:04:05Z` | `2025-12-28T12:00:00Z` | `2025-12-29T13:05:09Z` | `2027-01-01T00:00:00Z` | `2025-12-29T22:05:09Z` | `Z` not followed by `07` is literal text: claims UTC in Seoul too |
| `20060102T150405Z0700` | `20251228T120000Z` | `20251229T130509Z` | `20270101T000000Z` | `20251229T220509+0900` | basic format: `Z` for UTC, else +hhmm |
| `2006-02-01` | `2025-28-12` | `2025-29-12` | `2027-01-01` | `2025-29-12` | day and month swapped |
| `2006-01-02 03:04:05` | `2025-12-28 12:00:00` | `2025-12-29 01:05:09` | `2027-01-01 12:00:00` | `2025-12-29 10:05:09` | 12-hour clock without PM: 01:05 for 13:05 |
| `2006-01-02 03:04:05 PM` | `2025-12-28 12:00:00 PM` | `2025-12-29 01:05:09 PM` | `2027-01-01 12:00:00 AM` | `2025-12-29 10:05:09 PM` | 12-hour clock with PM |
| `Jan _2 2006` | `Dec 28 2025` | `Dec 29 2025` | `Jan  1 2027` | `Dec 29 2025` | space-padded day |
| `002 __2` | `362 362` | `363 363` | `001   1` | `363 363` | day of year (Go 1.20+) |
| `yyyy-MM-dd` | `yyyy-MM-dd` | `yyyy-MM-dd` | `yyyy-MM-dd` | `yyyy-MM-dd` | not a layout: printed as text |

### PHP 8.3.6 `date()` / `DateTimeInterface::format()`

| pattern | 2025-12-28 12:00Z | 2025-12-29 13:05:09.123Z | 2027-01-01 00:00Z | 2025-12-29 13:05:09.123Z in Asia/Seoul | what it shows |
|---|---|---|---|---|---|
| `Y-m-d H:i:s` | `2025-12-28 12:00:00` | `2025-12-29 13:05:09` | `2027-01-01 00:00:00` | `2025-12-29 22:05:09` | calendar date and time |
| `Y-m-d\TH:i:s.vP` | `2025-12-28T12:00:00.000+00:00` | `2025-12-29T13:05:09.123+00:00` | `2027-01-01T00:00:00.000+00:00` | `2025-12-29T22:05:09.123+09:00` | ISO 8601 with milliseconds and offset |
| `Y-m-d\TH:i:sp` | `2025-12-28T12:00:00Z` | `2025-12-29T13:05:09Z` | `2027-01-01T00:00:00Z` | `2025-12-29T22:05:09+09:00` | `p` prints Z for UTC (PHP 8.0+) |
| `c` | `2025-12-28T12:00:00+00:00` | `2025-12-29T13:05:09+00:00` | `2027-01-01T00:00:00+00:00` | `2025-12-29T22:05:09+09:00` | ISO 8601 |
| `Y-m-d H:m:s` | `2025-12-28 12:12:00` | `2025-12-29 13:12:09` | `2027-01-01 00:01:00` | `2025-12-29 22:12:09` | `m` is the month: 12:12 for 12:00 |
| `o-\WW-N` | `2025-W52-7` | `2026-W01-1` | `2026-W53-5` | `2026-W01-1` | ISO week date |
| `o-m-d` | `2025-12-28` | `2026-12-29` | `2026-01-01` | `2026-12-29` | ISO week-based year |
| `z` | `361` | `362` | `0` | `362` | day of year counted from 0 |
| `D, d M Y` | `Sun, 28 Dec 2025` | `Mon, 29 Dec 2025` | `Fri, 01 Jan 2027` | `Mon, 29 Dec 2025` | `D` is the weekday name |
| `Y-m-d h:i` | `2025-12-28 12:00` | `2025-12-29 01:05` | `2027-01-01 12:00` | `2025-12-29 10:05` | 12-hour clock without A |
| `U` | `1766923200` | `1767013509` | `1798761600` | `1767013509` | Unix seconds |
| `u v` | `000000 000` | `123000 123` | `000000 000` | `123000 123` | microseconds, milliseconds |
| `yyyy-MM-dd` | `25252525-DecDec-2828` | `25252525-DecDec-2929` | `27272727-JanJan-0101` | `25252525-DecDec-2929` | pasted from Java: every letter is a field |

### PostgreSQL 16.15 `to_char(timestamptz, text)`

| pattern | 2025-12-28 12:00Z | 2025-12-29 13:05:09.123Z | 2027-01-01 00:00Z | 2025-12-29 13:05:09.123Z in Asia/Seoul | what it shows |
|---|---|---|---|---|---|
| `YYYY-MM-DD HH24:MI:SS` | `2025-12-28 12:00:00` | `2025-12-29 13:05:09` | `2027-01-01 00:00:00` | `2025-12-29 22:05:09` | calendar date and 24-hour time |
| `YYYY-MM-DD HH:MI:SS` | `2025-12-28 12:00:00` | `2025-12-29 01:05:09` | `2027-01-01 12:00:00` | `2025-12-29 10:05:09` | `HH` is the 12-hour clock |
| `YYYY-MM-DD HH:MM:SS` | `2025-12-28 12:12:00` | `2025-12-29 01:12:09` | `2027-01-01 12:01:00` | `2025-12-29 10:12:09` | `MM` is the month |
| `YYYY-MM-DD"T"HH24:MI:SS.MSTZH:TZM` | `2025-12-28T12:00:00.000+00:00` | `2025-12-29T13:05:09.123+00:00` | `2027-01-01T00:00:00.000+00:00` | `2025-12-29T22:05:09.123+09:00` | ISO 8601 with milliseconds and offset |
| `YYYY-MM-DD"T"HH24:MI:SS.US` | `2025-12-28T12:00:00.000000` | `2025-12-29T13:05:09.123000` | `2027-01-01T00:00:00.000000` | `2025-12-29T22:05:09.123000` | microseconds |
| `IYYY-"W"IW-ID` | `2025-W52-7` | `2026-W01-1` | `2026-W53-5` | `2026-W01-1` | ISO week date |
| `IYYY-MM-DD` | `2025-12-28` | `2026-12-29` | `2026-01-01` | `2026-12-29` | ISO week-based year |
| `YYYY-"W"IW` | `2025-W52` | `2025-W01` | `2027-W53` | `2025-W01` | ISO week with the calendar year |
| `DDD` | `362` | `363` | `001` | `363` | day of year |
| `yyyy-mm-dd` | `2025-12-28` | `2025-12-29` | `2027-01-01` | `2025-12-29` | case does not matter here: `mm` is still the month |
| `FMDD.FMMM.YYYY` | `28.12.2025` | `29.12.2025` | `1.1.2027` | `29.12.2025` | `FM` drops padding |

<!-- recorded:end -->

### .NET custom format strings (documentation only)

From Microsoft's
[custom date and time format strings](https://learn.microsoft.com/en-us/dotnet/standard/base-types/custom-date-and-time-format-strings):
`yyyy` year, `MM` month, `dd` day, `HH` 24-hour, `hh` 12-hour with `tt` for AM/PM, `mm` minute,
`ss` second, `fff` milliseconds (`FFF` drops trailing zeros), `zzz` offset `-07:00`, `K` `Z` for
UTC `DateTime` values. There is no week or week-based-year specifier. Characters that are not
specifiers are copied unchanged (by that rule `YYYY-MM-DD` prints `YYYY-06-DD` in June). `/`
and `:` are not literal: they print the culture's date and time separators (the
documentation's examples include `-` for `/` in ar-DZ and `.` for `:` in it-IT), so quote them
(`'/'`) or format with `CultureInfo.InvariantCulture` when the output is machine-read.

### MySQL `DATE_FORMAT` (documentation only)

From the
[MySQL 8.4 manual](https://dev.mysql.com/doc/refman/8.4/en/date-and-time-functions.html#function_date-format):
`%Y` year, `%m` month, `%d` day, `%H` hour, **`%i` minute**, `%s` or `%S` second, `%f`
microseconds, `%j` day of year. The letters strftime users know mean something else here:
**`%M` is the month name** and `%h` the 12-hour hour, `%W` the weekday name. Week-based years
come in pairs: `%x` with `%v` (Monday weeks), `%X` with `%V` (Sunday weeks). There is no offset
specifier, and an unknown `%q` prints `q`.

## Check it yourself

Render the pattern in the real library at the same instants, in UTC and in the zone the code
runs in, and compare the output with what the user expects. One line each:

```sh
TZ=UTC node -e 'for (const t of ["2025-12-28T12:00:00Z","2025-12-29T13:05:09.123Z","2027-01-01T00:00:00Z"]) console.log(require("moment")(t).format(process.argv[1]))' 'YYYY-MM-DD HH:mm'
TZ=UTC node -e 'for (const t of ["2025-12-28T12:00:00Z","2025-12-29T13:05:09.123Z","2027-01-01T00:00:00Z"]) console.log(require("dayjs")(t).format(process.argv[1]))' 'YYYY-MM-DD HH:mm'
TZ=UTC node -e 'const {DateTime}=require("luxon"); for (const t of ["2025-12-28T12:00:00Z","2025-12-29T13:05:09.123Z","2027-01-01T00:00:00Z"]) console.log(DateTime.fromISO(t).toFormat(process.argv[1]))' 'yyyy-MM-dd HH:mm'
php -r 'foreach (["2025-12-28T12:00:00Z","2025-12-29T13:05:09.123Z","2027-01-01T00:00:00Z"] as $t) echo (new DateTimeImmutable($t))->format($argv[1]), "\n";' 'Y-m-d H:i'
psql -Atc "select to_char(t::timestamptz, 'YYYY-MM-DD HH24:MI') from unnest(array['2025-12-28T12:00:00Z','2025-12-29T13:05:09.123Z','2027-01-01T00:00:00Z']) t"
```

For Go, put the layout in a three-line program (`t, _ := time.Parse(time.RFC3339Nano, s);
fmt.Println(t.Format(layout))`) and `go run` it. Run node from the project directory so
`require` finds the project's own version of the library.
