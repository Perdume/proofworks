# datefmt oracles

The recorded library runs that [crates/datefmt](../../crates/datefmt) must
reproduce byte for byte.

```
python3 -I research/datefmt/gen_cases.py      # case lists (--check compares)
research/datefmt/record.sh                     # every oracle over every case (DATEFMT_ORACLES=d1 or d1b for one group)
python3 -I research/datefmt/gen_zonenames.py   # src/zonenames.rs from zonenames.tsv (--check)
make oracle-drift.datefmt                      # all of the above in a scratch tree, compared
```

## Cases

`gen_cases.py` writes `crates/datefmt/tests/data/`:

- `contexts.tsv`: 28 trap instants (id, epoch seconds, nanoseconds, zone,
  locale): 2025-12-29 (ISO and US week 1 of 2026), 2024-12-29 (a Sunday),
  2021-01-01 and 2027-01-01 (ISO week 53), a leap day at noon, midnight, the
  New York DST gap and fold, Kolkata and St. John's half-hour offsets, the
  southern winter in Sydney, 1600 and 9999, fractions with every digit set,
  in `en`, `en-US` and `en-GB`.
- `patterns-ldml.txt` (710) and `patterns-strftime.txt` (476): every letter
  at counts 1-6 (and the counts the libraries treat specially), every
  conversion with every glibc flag and width, `E`/`O` modifiers, quoting edge
  cases, the trap patterns from the brief, and patterns seen in real code.
- the sweep set: `sweep-contexts.tsv` (1,552 instants: two weeks around
  every New Year in 60 years from 1583 to 9999; every DST transition from 2024
  to 2030 at -1 s, 0 s and +30 min in ten zones including Dublin, Lord Howe and
  Chatham; 240 random instants 2024-2037 in the 52 zones of `zones.txt`) with
  `patterns-sweep-*.txt`, 22 LDML and 10 strftime everyday patterns.
- the D1b set: `contexts-ext.tsv` (the 28 contexts plus 16 whose zone is
  loaded from the system tz database, sixth column `tzif`: local mean time
  with seconds in New York 1600, Madras 1900, Tokyo 1880, Dublin 1900 and
  others, where the libraries keep, drop, round or shift the seconds) with
  `patterns-{moment,go,php-date,postgres,mysql,dotnet}.txt` (574, 535, 426,
  1,110, 267 and 739: every token and its neighbours, quoting and escape
  edges, the other families' patterns read in this one, real-code patterns),
  and 45 everyday patterns over the sweep instants. `record.sh` copies the
  TZif files of those zones into `tests/data/tzif`, which the corpus test
  loads.

## Oracles

All probes run with `TZ=UTC LC_ALL=C` (the process zone leaks into Python's
and PHP's `%s` and into flagged `%z`/`%Z`), read the same files and print one
line per pattern: the escaped outputs at each context joined by tabs, or
`!ERR <kind>` when the library rejects the pattern.

| Probe | Library | Notes |
|---|---|---|
| `oracles/java/JavaOracle.java dtf` | java.time `DateTimeFormatter.ofPattern(p, locale)` on `ZonedDateTime` (JDK 21) | `Locale.forLanguageTag("en" / "en-US" / "en-GB")` |
| `oracles/java/JavaOracle.java sdf` | `java.text.SimpleDateFormat` (JDK 21, CLDR provider) | `Date` keeps milliseconds |
| `oracles/icu/IcuOracle.java` | ICU4J 78.3 `com.ibm.icu.text.SimpleDateFormat` | the ICU release Node 22 embeds; jar from Maven Central, sha256 in `oracles/icu/build.sh` |
| `oracles/datefns/probe.js` | date-fns 4.4.0 `format` | zone through `process.env.TZ`, as a process running in that zone sees it; `enUS` / `enGB`; `package-lock.json`, `npm ci --ignore-scripts` |
| `oracles/strftime/probe.c` | glibc 2.39 `strftime` | `gcc -std=gnu17`, `TZ` set per context |
| `oracles/strftime/probe.py` | CPython 3.13 `datetime.strftime` with `zoneinfo` | |
| `oracles/strftime/probe.rb` | Ruby 3.3 `Time#strftime` | `TZ` per context |
| `oracles/strftime/probe.php` | PHP 8.3 `strftime` (deprecated since 8.1; deprecation notices off) | `date_default_timezone_set` per context |
| `oracles/moment/probe.js moment` | moment 2.31.0 `format()` | one Node process per zone with `TZ` set (moment keeps zone-dependent state between calls); `en` / `en-gb`; lockfile |
| `oracles/moment/probe.js dayjs` | Day.js 1.11.23 `format()`, no plugins | as moment |
| `oracles/go/probe.go` | Go 1.24 `time.Time.Format` | `time.LoadLocation` from the system tz database |
| `oracles/php-date/probe.php` | PHP 8.3 `DateTimeImmutable::format` | `DateTimeZone` per context; microseconds set |
| `oracles/sql/probe.py postgres` | PostgreSQL 17.7 `to_char(timestamptz, text)` | Docker image of `scripts/oracle-pins.env`, the host's tz database mounted over the image's, `SET timezone` per context |
| `oracles/sql/probe.py mysql` | MySQL 8.4.7 `DATE_FORMAT(DATETIME(6), p)` | same image setup; `DATE_FORMAT` has no zone, so the context's wall clock (Python `zoneinfo`) is passed in; `lc_time_names` `en_US` / `en_GB` |
| `oracles/dotnet/Program.cs` | .NET 8 `DateTimeOffset.ToString(format, culture)` | `TimeZoneInfo` from the system tz database, ICU cultures `en`, `en-US`, `en-GB` |

`JavaZoneNames.java` and `IcuZoneNames.java` print the zone names (`z`, `zzzz`,
`v`, `vvvv`, `VVVV`, `O`, `OOOO`) of every built-in zone in winter and summer
in each locale; `record.sh` adds the POSIX rule (the TZif footer of the system
tz database) of every ICU metazone reference zone, which decides when ICU
switches to a partial-location generic name. `gen_zonenames.py` turns
`zonenames.tsv` into `src/zonenames.rs`.

## Pins

JDK 21, Ruby 3.3, PHP 8.3, CPython 3.13, Node 22, Go 1.24 and .NET 8 lines
and the PostgreSQL and MySQL image tags in `scripts/oracle-pins.env`; ICU4J
by version and sha256; date-fns, moment and Day.js by lockfile;
glibc and tzdata are reported (glibc 2.39, tzdata 2026e when recorded), so a
change of either in a recorded output shows up as drift. tzdata 2026e made
America/Vancouver permanent MST from 2026-11-01; the zone was dropped from the
built-in table rather than encode a rule that differs before and after.

Three things that differ between Ubuntu 24.04, where the record was made, and
26.04 are kept out of it:

- Dublin's DST flag, which Python's and PHP's `%s` and PHP's `I` print, is set
  in winter in IANA's main form of the tz database (26.04) and in summer in the
  rearguard form (24.04). The probes use the summer.
- The long date of .NET's en-GB culture (`D`, `f`, `F`) has a comma after the
  weekday with ICU 78 (26.04) and none with ICU 74 (24.04). The probe sets the
  one without.
- The bytes of a TZif file follow the `zic` that wrote it, so
  `make oracle-drift.datefmt` does not compare the copies in `tests/data/tzif`.
