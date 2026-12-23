# icskit

Calendar files (`.ics`, iCalendar, RFC 5545) for Korean users (달력 파일
작성·판독·검사). icskit writes the files that phone and PC calendars
(Google, Apple, Samsung, Outlook, Naver) import the same way, reads any
`.ics` into calendars and events, and says in Korean what would make an app
refuse a file, drop or duplicate events, shift a time or garble Korean text.
`#![no_std]` (needs only `alloc`), `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`, **zero external dependencies**. It is the calendar
engine of the planned `tophone` app (엑셀 → 휴대폰 달력·연락처).

```rust
use icskit::{Clock, Date, NewCalendar, NewEvent, Span, Time};

let d = |m, d| Date::new(2026, m, d).unwrap();
let mut cal = NewCalendar::new(Clock::seoul(), (d(3, 1), Time::new(0, 0, 0).unwrap()));
cal.name = Some(String::from("2026 학사일정"));
// "3월 2일~4일": both days included; the file gets the exclusive DTEND 20260305.
cal.events.push(NewEvent::new(Span::Days { first: d(3, 2), last: d(3, 4) }, "입학식, 신입생 적응 주간"));
let at = |h| (d(3, 9), Time::new(h, 0, 0).unwrap());
let mut meeting = NewEvent::new(Span::Timed { start: at(15), end: Some(at(16)) }, "학부모 총회");
meeting.alarms.push(30); // 30 minutes before
cal.events.push(meeting);
let ics = icskit::write(&cal).unwrap(); // Err: every event that cannot be written, in Korean

let report = icskit::read(ics.as_bytes()); // never fails, never panics
assert!(report.findings.is_empty());
let first = report.events().next().unwrap();
assert_eq!(first.summary.as_deref(), Some("입학식, 신입생 적응 주간"));
assert_eq!(first.last_day(), Some(d(3, 4)));
for f in &report.findings {
    eprintln!("{}: {} {}", f.line, f.rule(), f.message); // Korean
}
```

## Writing

`write(&NewCalendar) -> Result<String, Vec<WriteError>>` gives one
`VCALENDAR` (`VERSION:2.0`, `PRODID`, `CALSCALE:GREGORIAN`,
`METHOD:PUBLISH`, `X-WR-CALNAME` for the name Google and Apple show):

* **Lines.** CRLF, folded at 75 octets **between characters**: a Hangul
  syllable is 3 octets, and a writer that folds at exactly 75 octets cuts one
  in two, which a reader that decodes each physical line on its own shows as
  `�`. Checked for every Hangul syllable at every offset a fold can fall on.
  Every text given (names, the UID and the zone too) is escaped (`\,` `\;`
  `\\` `\n`), so none can start a line of its own; control characters other
  than line breaks and tabs are dropped.
* **Times.** `Clock::seoul()` (`Asia/Seoul`, +09:00, KST, what Korean phones
  expect) or `Clock::named("Asia/Tokyo")` writes `DTSTART;TZID=...` with the
  zone's own `VTIMEZONE` (so Outlook gets the offset too) and
  `X-WR-TIMEZONE`. Fixed-offset zones only: `Asia/Seoul`, `Asia/Tokyo`,
  `Asia/Shanghai`, `Asia/Hong_Kong`, `Asia/Taipei`, `Asia/Singapore`,
  `Asia/Manila`, `Asia/Bangkok`, `Asia/Ho_Chi_Minh`, `Asia/Jakarta`,
  `Asia/Kolkata`, `UTC`. `Clock::Utc` writes `Z` times; `Clock::Floating`
  writes times without a zone (each reader's own clock; avoid it for events
  people may look at abroad).
* **All-day events** take the last day included, as people write it
  (`Span::Days { first, last }`), and get the exclusive `DTEND` the standard
  wants (the day after) and `TRANSP:TRANSPARENT` (not busy). Timed events
  (`Span::Timed { start, end }`) are `TRANSP:OPAQUE`; without `end`, or with
  one equal to the start, an event is a point in time and has no `DTEND`.
* **UIDs.** Without a given `uid`, `stable_uid` of the calendar's name, the
  span, the title and its ordinal among identical ones (FNV-1a in the form of
  an RFC 9562 version 8 UUID). The same table under the same name gives the
  same UIDs, so an app that goes by them does not add the events a second
  time, and a corrected place, memo or alarm reaches the event that is
  already there. A corrected date or title gives a new UID: the event comes in
  as another one and the old one stays until someone deletes it (give `uid` to
  keep it the same). Adding an event does not change the others' UIDs. Give
  each calendar its own name: the same day and title in two calendars without
  one, or with the same one, is one UID, and one of the two events is lost.
* **Alarms.** `alarms: Vec<u32>` minutes before the start, one
  `VALARM` (`ACTION:DISPLAY`) each: `-PT10M`, `-P1D`, `-P2DT1H30M`, `PT0S`.
  An all-day event starts at 00:00, so 540 is 15:00 the day before.
* **Also**: `location`, `description`, `categories`, `url`, and `rrule` (a
  value such as `FREQ=WEEKLY;COUNT=10`, checked with the reader's rules and
  written part by part: `FREQ` first, no spaces).

`Err` lists every event that cannot be written, by index, with a Korean
reason: an end before the start, a bad RRULE (`COUNT` with `UNTIL`, an
`UNTIL` with a time on an all-day event, ...), a link with spaces, a control
character in either.
`DTSTAMP` is the `stamp` passed in, so the output is reproducible.

## Reading

`read(&[u8]) -> Report` never fails: `Report { calendars, findings,
layout }`, `report.events()` over every calendar, `report.worst()`.
A `Calendar` has `name`, `prodid`, `version`, `method`, the `timezones`
it defines, `events`, and counts of `todos` and `journals`. An `Event` has
`uid`, `summary`, `location`, `description` (unescaped), `start`, `end`
(DTEND as written, exclusive), `duration`, `rrule` (as written) and
`rrule_canonical` (parts sorted, integers normalized), `recurrence_id`,
`categories`, `status`, `url`, `alarms` and the line of `BEGIN:VEVENT`;
`all_day()`, `effective_end()` and `last_day()` (the last day included of an
all-day event) answer what people ask. Times are `When { date, time, zone }`
with `Zone::{Floating, Utc, Tzid}`; a date or a UTC time that has a `TZID`
all the same is reported and read without it. Recurrences are not expanded.

Lines are unfolded (CRLF, bare LF or CR), parameters read with quotes and
RFC 6868 `^n` `^^` `^'`. Bytes that are not UTF-8 are read as U+FFFD and
reported; so are words that are UTF-8 only by chance, in a file where nothing
else is (`홍창호` in CP949 is `ȫâȣ` in UTF-8; a byte order mark says it is
UTF-8). Components nest at most 16 deep (deeper ones are read at the
16th level and reported); each check reports at most 50 places, then "같은
문제가 N건 더 있어요".

## Checks

`icskit checks` prints this list. Findings are sorted by severity, then line.

| rule | severity | 뜻 |
|---|---|---|
| `icskit/not-utf8` | high | UTF-8이 아닌 글자(옛 한글 CP949 등): 휴대폰 달력에서 한글이 깨짐 |
| `icskit/split-utf8` | high | 줄 접기가 한글 글자를 바이트 중간에서 자름: 줄마다 읽는 앱에서 글자가 깨짐 |
| `icskit/no-calendar` | high | BEGIN:VCALENDAR 없음: 달력 파일이 아님 |
| `icskit/unbalanced` | high | BEGIN과 END의 짝이 맞지 않음 |
| `icskit/missing-version` | high | VERSION:2.0 없음: 아웃룩 등 일부 앱이 거부 |
| `icskit/missing-dtstart` | high | 시작(DTSTART) 없는 일정: 앱이 건너뜀 |
| `icskit/bad-value` | high | 날짜·시각·기간·반복 값의 형식이 틀림 (`VERSION:1.0`인 옛 vCalendar, 날짜나 UTC 시각에 붙은 `TZID` 포함) |
| `icskit/end-not-after-start` | high | 끝이 시작보다 앞이거나 같음 (DTEND = DTSTART, 길이가 0인 DURATION 포함) |
| `icskit/mixed-date-types` | high | 하루 종일(날짜)과 시각 있는 값이 섞임 |
| `icskit/dtend-and-duration` | high | 끝(DTEND)과 기간(DURATION)을 함께 씀 |
| `icskit/duplicate-uid` | high | 같은 UID를 쓰는 일정: 가져올 때 하나만 남음 |
| `icskit/unknown-tzid` | high | 알 수 없는 시간대 이름: 앱마다 시각을 다르게 읽음 |
| `icskit/bad-line` | medium | 형식이 틀렸거나 한 번만 쓰는 속성을 또 쓴 줄: 읽지 않고 건너뜀 (`SUMMARY`나 `DTSTART`가 두 번이면 첫 줄을 읽음) |
| `icskit/stray-line` | medium | 달력 밖의 줄: 읽지 않고 건너뜀 |
| `icskit/missing-uid` | medium | UID 없는 일정: 다시 가져오면 두 번 생김 |
| `icskit/missing-prodid` | medium | PRODID 없음: 규격상 필수 |
| `icskit/missing-vtimezone` | medium | 시간대 정의(VTIMEZONE) 없음: 아웃룩에서 시각이 틀릴 수 있음 |
| `icskit/no-events` | medium | 일정(VEVENT)이 하나도 없음 |
| `icskit/control-char` | medium | 값에 제어 문자: 일부 앱이 거부 |
| `icskit/bom` | low | 파일 맨 앞의 BOM |
| `icskit/bare-lf` | low | 줄바꿈이 CRLF가 아님 |
| `icskit/long-line` | low | 75바이트가 넘는 줄(접지 않음) |
| `icskit/missing-dtstamp` | low | DTSTAMP 없거나 틀림: 규격상 필수 (UTC 시각이 아닌 것 포함) |
| `icskit/floating-time` | low | 시간대 없는 시각: 휴대폰의 현재 시간대로 읽음 |
| `icskit/unescaped-text` | low | 글에 \ 없이 쓴 쉼표·세미콜론 |
| `icskit/bad-escape` | low | 규격에 없는 \ 이스케이프 |
| `icskit/empty-summary` | low | 제목(SUMMARY) 없는 일정 |
| `icskit/other-components` | low | 할 일(VTODO)·일지(VJOURNAL): 휴대폰 달력 대부분이 안 가져옴 |

A `TZID` is `missing-vtimezone` when it looks like an IANA name
(`Asia/Seoul`, `Europe/Paris`, `UTC`; the old names `ROK`, `Japan` and
`US/Pacific` too) and `unknown-tzid` when it is neither defined in the file
nor such a name (`Korea Standard Time`, `KST`).

## Command line

```
icskit check [--json] [--fail-on low|medium|high|never] FILE...
icskit show [--json] FILE
icskit make [--name NAME] [--tz ZONE] [--stamp YYYYMMDDTHHMMSSZ] [--alarm MINUTES] [-o OUT] [FILE | -]
icskit checks
```

```
$ icskit check tests/data/lint/split-utf8.ics tests/data/lint/vcalendar10.ics
tests/data/lint/split-utf8.ics:10: high: 줄을 접을 때 글자를 바이트 중간에서 자른 곳이 3군데예요. 줄마다 따로 읽는 앱에서는 그 글자가 �로 깨져요 [icskit/split-utf8]
tests/data/lint/split-utf8.ics:10: low: DESCRIPTION에 \ 없이 쓴 쉼표(,)나 세미콜론(;)이 있어요. 일부 앱은 거기서 글을 자르거나 나눠요 [icskit/unescaped-text]
tests/data/lint/vcalendar10.ics:2: high: VERSION이 2.0이 아니에요(값: 1.0). 1.0은 옛 vCalendar 형식이라 요즘 달력 앱은 읽지 못해요 [icskit/bad-value]
$ icskit check tests/data/export/google.ics
tests/data/export/google.ics: 문제 없음 (달력 1개, 일정 3개)
$ printf '시작\t끝\t제목\t장소\n2026-03-02\t2026-03-04\t입학식, 적응 주간\t강당\n2026-03-09 15:00\t16:00\t학부모 총회\t시청각실\n' \
    | icskit make --name '2026 학사일정' --alarm 30 -o 학사일정.ics
```

`check` lists findings as `FILE:LINE: severity: message [rule]`; `--fail-on`
(default `medium`) is the least severity that makes the exit status 1, and
`never` only reports. `show` prints one event per line: start, last day
(all-day events) or end, title, location, tab-separated.

`make` reads a tab-separated table whose first row names the columns
`start`, `end`, `title`, `location`, `memo`, or `시작`, `끝`·`종료`, `제목`,
`장소`, `메모`·`비고` (`시작일`, `종료 일시` or `End Date` will do); only
start and title are required. A column that is not used is named on standard
error; two columns for the start or the end (`시작일` and `시작시간`) are an
error, as an event would lose its time. `2026-03-02` is an all-day event
whose end is the last day included (empty: one day), `2026-03-02 15:00` a
timed event whose end is a time or a date and time. A date has a four-digit
year; one that cannot be read is an error that names its row. A cell that
holds a quote, a tab or a line break is read as Excel saves it, in double
quotes with the quotes inside doubled; a quote never closed is an error. A
table in CP949 is refused (save it as UTF-8).

`--name` is the calendar's name (and part of the events' UIDs, see above);
`--tz` is `Asia/Seoul` (default), another fixed zone, `utc` or `floating`;
`--stamp` fixes `DTSTAMP` (default: now); `--alarm` adds an alarm that many
minutes before each event.

`--json` follows the repository's JSON Lines shape ([CLI.md](../../CLI.md)):
`check --json` writes one line per file (`input`, `ok`, `findings` with
`rule`, `severity`, `message`, `line`, `count`, then `calendars`, `events`,
`todos`, `journals`); `show --json` one line with the calendars and their
events as written (DTEND of an all-day event is the day after its last day,
`last_day` says which day that is).

Exit status (CLI.md): 0 nothing at the `--fail-on` level (check), read
(show), written (make); 1 findings at that level, not a calendar (show), rows
that cannot be written (make); 2 usage or I/O error.

## Gate

`make verify` (no network, about 25 s on 4 vCPU from a cold build):
hygiene (no_std, forbid(unsafe_code)), no_std and wasm32 builds, and
`cargo test --release`:

* fold: every Hangul syllable (11,172) at every one of the 75 offsets a fold
  can fall on (837,900 lines), 1- to 4-octet characters and every Unicode
  scalar value: no physical line over 75 octets, no character cut, unfold
  gives the line back, the reader sees no split;
* roundtrip: 3,000 random calendars (Hangul, NFD jamo, emoji, every escape,
  line breaks in text, Seoul/UTC/floating clocks, all-day spans, alarms,
  RRULEs) read back exactly with no finding; the same input gives the same
  bytes; UIDs stay when events are added and differ between calendars; no
  text given to the writer starts a line of its own; bad events are refused;
* checks: single values and lines that break a rule of RFC 5545 are reported
  on their line, and what only looks like it is not;
* fixtures: synthetic Google, Apple, Outlook and school-site exports and 8
  broken files give exactly the reviewed findings in
  `tests/data/*/*.expected` (every check shown by some file);
* oracle: icskit reads the committed corpus (the 4 exports, 24 calendars
  Python's icalendar wrote, 24 icskit wrote: 130 events) exactly as
  icalendar 7.3.3 read it (`tests/data/oracle/python.tsv`);
* robustness: 40,000 random and mutated inputs without a panic, findings
  ordered and capped, JSON on one line; linear time on 16 MB inputs (events,
  one long line, folds, nesting, unpaired END) and in the number of zones,
  rule parts, dates and events written;
* cli: check, show, make, checks, exit codes, JSON lines.

`make verify-full` adds `research/icskit/compare.sh` (icalendar re-reads the
committed corpus byte for byte, and both readers agree on 300 fresh
calendars from each writer; see
[research/icskit/README.md](../../research/icskit/README.md)) and a million
fuzz inputs and 30,000 round-trip calendars.

## Limits

* The writer knows only fixed-offset zones; zones with daylight saving time
  (`America/New_York`, `Europe/Paris`) are read but not written.
* Recurrences are checked, not expanded: `RRULE`, `EXDATE` and `RDATE`
  values are validated (format, date or date-time like the start), but no
  list of occurrences is made and `EXDATE`/`RDATE` are not kept in `Event`.
* Text in CP949 (old Korean Windows files) is reported, not decoded; decode
  it first (hanenc) to read it. A file whose only Korean is a word like `체크`
  (`üũ` in UTF-8, as `üç` is a Turkish word) is not reported.
* `VTODO` and `VJOURNAL` are counted and reported, not read. vCalendar 1.0
  files are reported as `bad-value`, not read as 1.0.
* Parameters and properties icskit does not use (`ATTENDEE`, `ORGANIZER`,
  `X-` properties other than `X-WR-CALNAME`) are skipped without a finding.
