# kakaolog

KakaoTalk chat export reader (카카오톡 대화 내보내기 판독기). Reads the files
KakaoTalk writes with "대화 내보내기" into a message table: Windows PC `.txt`
(Korean and English), Android `.txt` (Korean and English), iPhone `.txt`
(Korean and English) and the PC/Mac `.csv`. `#![no_std]` (needs only
`alloc`), `#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`,
**zero external dependencies**. It is the engine of `chatlog` (카톡 대화 정리,
an Anollim offline tool for keeping a chat as evidence or searching it).

```rust
let chat = kakaolog::parse(&std::fs::read("KakaoTalk_Chats.txt")?);
for m in &chat.messages {
    // m.at = (2024, 1, 1, 15, 4), m.sender, m.kind (Text/Photo/File/...), m.text, m.line_no
    if let Some(why) = m.doubt {
        println!("line {}: may be pasted text ({:?})", m.line_no, why);
    }
}
let json = chat.to_json(); // for a WASM bundle or a web page
```

Every export shape is one row of a data table in `src/format.rs`; the reader,
the format detector and the writer (`render`, used for round trips) read the
same rows. [SPEC.md](SPEC.md) lists each shape with its public source and how
sure that source is. When KakaoTalk changes a shape, the fix is one line.

| id | export | message line |
|---|---|---|
| `pc-ko` | Windows PC, Korean | `[이름] [오후 3:04] 내용` under `--------------- 2024년 1월 1일 월요일 ---------------` |
| `pc-en` | Windows PC, English | `[Name] [3:04 PM] text` |
| `android-ko` | Android, Korean | `2024년 1월 1일 오후 3:04, 이름 : 내용` |
| `android-en` | Android, English | `January 1, 2024, 3:04 PM, Name : text` |
| `ios-ko` | iPhone, Korean | `2024. 1. 1. 오후 3:04, 이름 : 내용` (or `15:04`) |
| `ios-en` | iPhone, English | `Jan 1, 2024 at 3:04 PM, Name : text` (or `15:04`) |
| `mobile-ko-dash` | newer Korean mobile shape (one observed sample) | `2024-01-01 오후 3:04, 이름 : 내용` |
| `csv` | PC / Mac CSV | `2024-01-01 15:04:22,"이름","내용"` |

Nothing is dropped: a line that is not a message, a system line, a day
divider or the title continues the message above it (multi-line messages),
and lines before the first message that are none of these are listed in
`Chat::unparsed`. Messages keep their first and last physical line numbers,
so an evidence copy can point at the original file.

## The format is ambiguous: doubt marks

`.txt` exports have no escaping. A chat pasted inside a message is, byte for
byte, the same as real messages (round-5 probe P15: 1% of 20,000 synthetic
messages carrying a pasted line gave 225 fake messages in every format). The
reader does not guess. It reads every message-shaped line as a message and
sets `Msg::doubt` when the line may be pasted text:

| reason | when |
|---|---|
| `order` | the time does not fit: in formats whose lines carry a date, the line is earlier than a line above it; in PC formats (clock time only), some longest time-ordered run of messages leaves the line out |
| `date` | the date in the line differs from the day divider above it (mobile formats) |
| `day` | a day divider that does not move forward (a pasted one) is above, and the pasted part may reach this line (PC formats) |
| `trail` | the message above ends with export furniture: a title, saved-date or day-divider line, or a message line of another format |
| `name` | a sender not seen before, at a time not later than the last unmarked message |

The rules rest on one fact: pasted text existed before the message that
carries it, so a pasted line is never later than that message, while real
messages never go back in time. A divider that does not move forward is kept
as text of the message above, not used as a date. CSV exports quote their
fields, so a pasted chat stays inside its field and nothing is marked.

### Recall (measured, `tests/paste.rs`)

Synthetic chats of 20,000 messages; 1% of messages carry a paste in the same
export format (P15's setting). `quote`: one line from the same room within the
past week. `block`: two to six lines from the past month, half of them from
another room, 60% with a pasted day divider and 20% also with the pasted
title and saved-date lines. `same-minute`: the message just above quoted
again. Recall = pasted message lines that carry a doubt mark; false marks =
real messages that carry one. The numbers are held as floors and ceilings in
`tests/data/paste-limits.tsv`.

| formats | quote | block | same-minute | false marks |
|---|---|---|---|---|
| mobile (`android-*`, `ios-*`, `mobile-ko-dash`) | **100%** (206/206) | **100%** (803/803) | 56.0% (84/150) | ≤ 0.011% in every scenario |
| PC (`pc-ko`, `pc-en`) | 97.1% (200/206) | 94.9% (762/803) | 55.3% (83/150) | 0.01% clean, 0.07% quote, 0.42% same-minute, **4.3% after pasted day dividers** |
| all seven `.txt` formats | 99.17% (1,430/1,442) | 98.54% (5,539/5,621) | 55.81% (586/1,050) | |

What is left unmarked, and why:

* **Same-minute quotes.** A line quoted again in the same minute as the
  message carrying it, by a known name, matches the real messages around it
  in every respect. About 40% of messages in the generator share their
  minute with the message before, which is the recall ceiling here.
* **PC lines have no date.** A PC line pasted from another day is read on
  the current day; when its clock time happens to fit between its
  neighbours, nothing can tell it apart.
* **PC day dividers.** After a pasted divider, the pasted lines and the real
  messages that follow look alike until the clock order breaks, so every line
  up to that point is marked (`day`). That is where the PC false marks come
  from (4.3% of real messages when 0.6% of messages carry a pasted divider).

On clean chats (no paste) the only mark is `name` on a person's first message
when it shares its minute with the message before: 0.01% of messages in
20,000-message chats, 0.27% in the small round-trip chats.

## API

* `parse(bytes) -> Chat`, `parse_str(&str)`, `parse_as(&str, Format)`,
  `parse_bytes_as(bytes, Format)`, `detect(&str) -> Format`.
* `Chat { format, encoding, room, saved, messages, unparsed, lines }`,
  `Chat::to_json()`, `Chat::to_tsv()`, `Chat::doubtful()`.
* `Msg { at: (y, m, d, h, min), sec, timed, sender, kind, text, line_no, last_line, doubt }`.
  `timed` is false when the line has no time of its own (PC system lines,
  CSV rows without a date) and `at` was copied from the message before.
* `Kind`: `Text`, `Photo`, `Video`, `Voice`, `File`, `Emoticon`, `Deleted`,
  `System` (read from placeholder text such as `사진`, `파일: a.pdf`).
* `Reason`: a set of `ORDER`, `DATE`, `DAY`, `TRAIL`, `NAME` with `id()` and
  `label_ko()` (plain Korean for a user interface).
* `render(format, room, saved, &[Msg])`, `render_line`, `render_day`: write
  messages back in an export shape.
* `synth`: a synthetic chat generator (awkward names, midnight and noon,
  multi-line text, placeholders, system lines, optional pastes) for tests and
  demos. No real conversation is used anywhere.

Encodings: UTF-8 with or without BOM, UTF-16 LE/BE with BOM. Old CP949 files
must be decoded by the caller first (for example with `hanenc`) and passed to
`parse_str`; invalid UTF-8 is replaced and reported as `utf-8-lossy`.

Known limits (SPEC.md §6): a mobile sender name containing ` : ` (colon with
spaces on both sides) cannot be told from the text; a typed message that is
exactly `사진` reads as a photo; trailing blank lines of a message are treated
as block separators.

## CLI

```
kakaolog [--tsv | --json | --summary] [--format ID] [FILE | -]
kakaolog synth --format ID [--messages N] [--seed S] [--paste quote|block|same-minute] [--rate PERMILLE]
kakaolog formats
```

```console
$ kakaolog tests/data/android-ko-pasted.txt
# format: android-ko
...
line	last	date	time	sender	kind	doubt	text
6	6	2024-01-04	15:10	이 서연	text		어제 대화 붙여요
7	7	2024-01-03	17:00	박[팀장]	text	order,date,name	금요일까지 제출
8	8	2024-01-04	15:11	이 서연	text		확인
```

`--json` writes one line in the repository's JSON Lines shape ([CLI.md](../../CLI.md)):
`input`, `ok` (the format was recognized), `findings`, then the fields of
`Chat::to_json()`. Each possibly pasted message is a `kakaolog/possibly-pasted`
finding (severity `low`, with `line` and `reasons`), a line before the first
message that reads as nothing is `kakaolog/unparsed-line` (`low`), and a file
this reader does not recognize is `kakaolog/unknown-format` (`high`).

Exit status (CLI.md): 0 read, 1 not a KakaoTalk export this reader knows (every
line is then listed as unparsed), 2 usage or I/O error.

## 새 형식 샘플 보내는 법 (for users)

카카오톡 버전이나 기기 설정에 따라 내보내기 모양이 바뀔 수 있다. 이 판독기가 파일을 못 알아보거나(`알 수 없음`) 줄이
메시지로 읽히지 않으면, 대화 내용을 보내지 말고 **모양만** 보내 주면 된다.

1. 내보낸 파일을 메모장으로 열어 **처음 5줄**과 **메시지 줄 3~4개**(사진·나가기 같은 알림 줄이 있으면 하나 포함)를 복사한다.
2. 이름과 내용을 가린다. 글자 수는 상관없고, **날짜·시각·쉼표·쌍점·대괄호·공백은 그대로 둔다.**
   예: `2024년 1월 1일 오후 3:04, 홍길동 : 내일 봐요` → `2024년 1월 1일 오후 3:04, 가나다 : 가나다 라마`
3. 기기(PC·맥·안드로이드·아이폰), 카카오톡 버전, 언어 설정을 함께 적는다.

그 몇 줄로 `src/format.rs`에 패턴 한 줄을 더하고, SPEC.md 표와 합성 픽스처를 고친다(SPEC.md §8).

## Gate

`make verify` (no network, about 15–25 s on 4 vCPU): hygiene (no_std,
forbid(unsafe_code)), wasm32 build, and `cargo test --release`:

* fixtures: 11 synthetic exports (all 8 formats, a pasted-chat PC and Android
  file, a UTF-16LE copy) give exactly the reviewed tables in
  `tests/data/*.expected.tsv` (names with colons and brackets, midnight and
  noon, day and year changes, leap day, emoji, U+202F, 24-hour iPhone lines);
* roundtrip: about 300,000 generated messages written in every format and
  read back identically (time, seconds, sender, kind, text, line numbers);
  CRLF + BOM and UTF-16 copies read the same;
* paste: the recall table above, held to `tests/data/paste-limits.tsv`;
* robustness: 60,000 random and mutated inputs without a panic, with output
  invariants and strict JSON validity;
* linear time: adversarial lines (bracket runs, near-miss times, colon runs,
  backward dividers, a new name on every line) read at the same per-MB speed
  at 20 MB as at 2 MB;
* throughput: a 100 MB PC export (about 1.8 million messages, ~95 MB/s) and a
  100 MB Android export (~140 MB/s);
* cli: table, JSON, summary, forced format, synth, exit codes.

`make verify-full` adds an independent Python reader
(`research/kakaolog/oracle.py`, `re` + `csv`, written from SPEC.md) that must
give the same table on the fixtures and on 96 synthetic exports with pasted
chats, plus a million fuzz inputs and 300 round-trip seeds per format.
