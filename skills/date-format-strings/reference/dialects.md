# The dialects datefmt renders

Java `java.time`, `SimpleDateFormat`, ICU and date-fns share the LDML letters (Unicode TR35)
but not their meanings; C, Python, Ruby and PHP share strftime's `%` conversions but not their
extensions. This page shows, with the tool's own output, what each token is and where the
libraries part ways. For moment, Day.js, Luxon, Go, PHP `date()`, PostgreSQL, .NET and MySQL see
[other-dialects.md](other-dialects.md).

## Locales and week rules

`YYYY`, `ww`, `W`, `e` and `c` follow the locale's week rules: the first day of the week and
how many days of the new year week 1 needs. `ofPattern(p)` takes the JVM default locale, so
the same code numbers weeks differently on a developer's laptop and on a server. datefmt has
three locales: `en` and `en-US` (Sunday, 1 day: week 1 is the week holding 1 January) and
`en-GB` (ISO 8601: Monday, 4 days). What java.time 21 uses for common default locales
(recorded by
[WeekRules.java](https://github.com/Perdume/proofworks/blob/main/research/date-format-strings/WeekRules.java),
output in
[weekrules.txt](https://github.com/Perdume/proofworks/blob/main/research/date-format-strings/weekrules.txt)):

| default locale | first day, minimal days | `YYYY-MM-dd` on 2025-12-28, 2025-12-29, 2027-01-01 | datefmt `-l` |
|---|---|---|---|
| en, en-US, ko-KR, ja-JP, zh-TW, pt-BR, en-IN, and the root locale | Sunday, 1 | 2026-12-28, 2026-12-29, 2027-01-01 | `en` |
| en-GB, de-DE, fr-FR, es-ES, ru-RU | Monday, 4 (ISO) | 2025-12-28, 2026-12-29, 2026-01-01 | `en-GB` |
| zh-CN, en-AU | Monday, 1 | 2025-12-28, 2026-12-29, 2027-01-01 | none: render with both and say so |

Names (months, weekdays, AM/PM, zones) need the real locale; datefmt only has English names. A
pattern whose output is parsed by a program should have no names at all.

## java.time `DateTimeFormatter` (`-d java`)

```console
$ proofkit datefmt tokens -d java 'G uuuu yyyy yy YYYY ww MM MMM MMMM dd D DDD EEE e a B hh HH kk KK mm ss SSS n VV z zzzz O XXX xx Z' | grep -v literal
    0  G     abbreviated era
    2  uuuu  year (proleptic, signed), at least 4 digits, '+' when longer
    7  yyyy  year of era, at least 4 digits, '+' when longer
   12  yy    year of era, last two digits
   15  YYYY  week-based year (locale weeks), at least 4 digits, '+' when longer
   20  ww    week of week-based year (locale weeks), at least 2 digits
   23  MM    month, at least 2 digits
   26  MMM   abbreviated month name
   30  MMMM  full month name
   35  dd    day of month, at least 2 digits
   38  D     day of year
   40  DDD   day of year, at least 3 digits
   44  EEE   abbreviated weekday name
   48  e     weekday number, 1 = locale's first day
   50  a     abbreviated AM/PM marker
   52  B     abbreviated day period (in the morning, at night)
   54  hh    hour 1-12, at least 2 digits
   57  HH    hour 0-23, at least 2 digits
   60  kk    hour 1-24, at least 2 digits
   63  KK    hour 0-11, at least 2 digits
   66  mm    minute, at least 2 digits
   69  ss    second, at least 2 digits
   72  SSS   fraction of second, 3 digits
   76  n     nanoseconds as a number
   78  VV    time zone ID (America/New_York)
   81  z     short specific zone name (EST, or GMT-5 when the locale has none)
   83  zzzz  long specific zone name (Eastern Standard Time)
   88  O     localized GMT offset GMT+H[:MM], plain 'GMT' for zero
   90  XXX   UTC offset +HH:MM, 'Z' for zero
   94  xx    UTC offset +HHMM
   97  Z     UTC offset +HHMM
```

`yyyy` and `uuuu` differ only for years before 1. `S` repeated up to nine times prints that many
digits of the fraction. Unknown letters (`b`) and the reserved characters `{`, `}` and `#` make `ofPattern` throw.

## `SimpleDateFormat` (`-d java-sdf`) and where it differs

`SimpleDateFormat` is older and differs from java.time on the same letters: `u` is the weekday
number, `S` is the millisecond *count* (so `SSSSSS` is zero-padded milliseconds), `B` is
rejected, and `''` inside a quoted section is a quote in java.time only:

```console
$ proofkit datefmt compare "u|SSSSSS|''''" -t 2025-12-29T13:05:09.123456Z; echo "exit=$?"
u|SSSSSS|''''
  2025-12-29T13:05:09.123456Z
    "2025|123456|'"   java
    "1|000123|''"     java-sdf
    "2025|123000|''"  icu date-fns
exit=1
$ proofkit datefmt lint -d java-sdf 'yyyy-MM-dd u'; echo "exit=$?"
yyyy-MM-dd u:12: high: SimpleDateFormat u is the day-of-week number (1 = Monday): 1 on 2025-12-29; java.time and ICU read u as the year [datefmt/sdf-u-weekday]
exit=1
```

`SimpleDateFormat` is also not thread-safe; when the code can move to java.time, do.

## ICU, Swift, Android (`-d icu`) and date-fns (`-d date-fns`)

Both follow TR35 more closely than Java. date-fns adds `RRRR` (ISO week-based year), `II` (ISO
week) and `i` (ISO weekday), and throws on `YYYY`, `YY`, `D` and `DD` unless the caller passes
`useAdditionalWeekYearTokens` / `useAdditionalDayOfYearTokens`. Day periods and zone names
differ between all four:

```console
$ proofkit datefmt compare 'h:mm a|h:mm B|h:mm b' -t 2025-12-29T00:00:00Z; echo "exit=$?"
h:mm a|h:mm B|h:mm b
  java: java rejects the pattern at byte 19: unknown pattern letter: b
  java-sdf: java-sdf rejects the pattern at byte 12: illegal pattern character 'B'
  2025-12-29T00:00:00Z
    "12:00 AM|12:00 in the morning|12:00 AM"  icu
    "12:00 AM|12:00 at night|12:00 midnight"  date-fns
exit=1
$ proofkit datefmt compare 'yyyy-MM-dd zzzz' -t 2025-07-04T09:08:07Z -z Asia/Seoul; echo "exit=$?"
yyyy-MM-dd zzzz
  2025-07-04T09:08:07Z
    "2025-07-04 Korean Standard Time"  java java-sdf icu
    "2025-07-04 GMT+09:00"             date-fns
exit=1
```

## The strftime family (`-d c`, `python`, `ruby`, `php`)

```console
$ proofkit datefmt tokens -d python '%Y %G %V %U %W %j %m %d %e %H %I %M %S %f %p %z %:z %Z %s %F %T' | grep -v literal
    0  %Y    year (proleptic, signed), at least 4 digits
    3  %G    ISO week-based year, at least 4 digits
    6  %V    ISO week number, at least 2 digits
    9  %U    week of year, Sunday first, 00 before the first Sunday, at least 2 digits
   12  %W    week of year, Monday first, 00 before the first Monday, at least 2 digits
   15  %j    day of year, at least 3 digits
   18  %m    month, at least 2 digits
   21  %d    day of month, at least 2 digits
   24  %e    day of month, at least 2 digits (space padded)
   27  %H    hour 0-23, at least 2 digits
   30  %I    hour 1-12, at least 2 digits
   33  %M    minute, at least 2 digits
   36  %S    second, at least 2 digits
   39  %f    fraction of second, 6 digits
   42  %p    abbreviated AM/PM marker
   45  %z    UTC offset +HHMM[SS]
   48  %:z   UTC offset +HH:MM[:SS]
   52  %Z    time zone abbreviation from the tz database (EST, KST)
   55  %s    seconds since 1970 of the local wall clock read as UTC (off by the UTC offset)
   58  %F    year (proleptic, signed), at least 4 digits + "-" + month, at least 2 digits + "-" + day of month, at least 2 digits
   61  %T    hour 0-23, at least 2 digits + ":" + minute, at least 2 digits + ":" + second, at least 2 digits
```

The extensions are not portable. Outside the C99 set each library adds its own, and all four
print a conversion they do not know as text instead of failing:

```console
$ proofkit datefmt compare '%-d|%e|%:z|%f|%L|%N|%P|%k|%l|%s' -t 2025-07-04T09:08:07.5Z -z Asia/Seoul; echo "exit=$?"
%-d|%e|%:z|%f|%L|%N|%P|%k|%l|%s
  2025-07-04T09:08:07.5Z
    "4| 4|%:z|%f|%L|%N|pm|18| 6|1751620087"             c
    "4| 4|+09:00|500000|%L|%N|pm|18| 6|1751652487"      python
    "4| 4|+09:00|%f|500|500000000|pm|18| 6|1751620087"  ruby
    "4| 4|%:z|%f|%L|%N|pm|18| 6|1751652487"             php
exit=1
```

- `%f` (microseconds) and `%:z` exist in Python's `datetime.strftime` only; Python's
  `time.strftime` and therefore `logging` use the C library (`-d c`).
- Ruby has `%L` (milliseconds) and `%N` (nanoseconds; `%3N`, `%6N` for fewer digits).
- `%s` is the true epoch in C and Ruby and off by the zone offset in Python and PHP.
- `%-d` (no padding) is a glibc extension that Python and PHP inherit from it. On Windows they
  use Microsoft's C runtime, which spells it `%#d`
  ([Microsoft docs](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/strftime-wcsftime-strftime-l-wcsftime-l)).
- PHP's `strftime()` is deprecated since PHP 8.1; new PHP code uses `date()` letters
  ([other-dialects.md](other-dialects.md#the-same-field-in-every-library)).
