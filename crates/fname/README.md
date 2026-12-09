# fname

File name rules, checks and rename plans, with no dependencies (`no_std` + `alloc`,
`forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`; about 165 KB of WASM with every
JSON operation linked in).

A teacher collects homework as `보고서 최종(1).hwp`, `KakaoTalk_20260302_1234.jpg` and
`이민수보고서.hwp`; an office worker gets photos from a Mac whose Hangul names fall apart on
Windows. `fname` is the engine behind the 파일 이름 일괄 정리 app (`renamer`, R8-02). It
**never renames anything**: it makes a plan (old name → new name, and the steps to get
there) and proves things about it.

- **Every new name works on the target.** Windows, macOS, Linux, OneDrive/SharePoint, or
  all of them at once, from a rule table that cites its sources (below).
- **No two files end up with the same name**, on a file system that ignores case (Windows,
  macOS, OneDrive) or Unicode normalization (macOS). Repeats get `_2`, `_3`, ... in a fixed
  order, and names already in the folder are avoided.
- **The steps never land on a name in use.** Chains run from their free end; cycles
  (`a→b`, `b→a`) go through a temporary name; case-only renames (`a.JPG` → `a.jpg`) do too.
- **The undo is exact.** `plan.undo()` is the steps reversed and swapped; running both gives
  back every name byte for byte (decomposed Mac names included).

```rust
use fname::{plan, simulate, FileIn, Os, Rule, Rules};

let files: Vec<FileIn> = ["보고서 최종(1).hwp", "보고서 최종.hwp", "CON.txt"]
    .iter().map(|n| FileIn::new(n)).collect();
let p = plan(&files, &Rules::new(vec![Rule::StripCopy]), Os::Windows);
// 보고서 최종(1).hwp → 보고서 최종_2.hwp, 보고서 최종.hwp stays, CON.txt → CON_.txt
for step in &p.steps {
    println!("{} → {}  ({})", step.from, step.to, step.reason);
}
let old: Vec<String> = files.iter().map(|f| f.name.clone()).collect();
let after = simulate(&old, &[], &p.steps, p.order_key)?;          // a model folder
assert_eq!(simulate(&after, &[], &p.undo().steps, p.order_key)?, old);
```

## Rule lines

Applied in order to the stem (the name without its extension) unless noted.

| Rule | What it does |
|---|---|
| `Replace` | Find and replace, literal or with `*` (any run, as short as possible; a final `*` takes the rest) and `?` (one character). No regular expressions. On the stem, the extension or the whole name; case-insensitive and first-only options. |
| `Insert` | Text before the stem, after it (before the extension), or instead of it. |
| `Number` | Start, step, zero-padded width (or automatic), position, separator; ordered by name (numbers inside compared as numbers, `2` before `10`), date taken, date modified or input order, ascending or descending. |
| `Date` | Date taken or modified (the caller reads EXIF or the file system) with `YYYY` `YY` `MM` `DD` `hh` `mm` `ss`. |
| `ExtCase` | `.JPG` → `.jpg` or the reverse. |
| `Spaces`, `Underscores` | Runs of white space (including U+3000 and NBSP) or underscores become a given text. |
| `StripCopy` | Removes ` - 복사본`, ` - 복사본 (2)`, ` 복사본 2` (macOS), `의 사본` (Google Drive), ` (1)`, `(1)`, `[1]`, ` - Copy (3)`, ` copy`, `Copy of `, `복사본 - `, repeatedly. |
| `Trim` | White space at both ends; optionally runs inside become one space. |
| `Template` | `{학번}_{이름}_{과제}`: roster columns, user variables, `{원래이름}`, `{현재이름}`, `{번호}` (or `{순번}`: the file's place in name order), `{날짜}`, `{찍은날짜}`, `{수정날짜}`, `{확장자}`. A roster column or variable with a built-in's name fills it instead (a class list's `번호` column fills `{번호}`) and the plan says so with a `shadowed_placeholder` info issue. A file without a sure roster match keeps its name and gets an issue. |
| `Map` | Explicit old → new rows (an Excel mapping sheet). A new name without an extension keeps the old one. |

Before the rules, names are put in NFC (`Rules::nfc`, on by default) so a Mac's `ㅎㅏㄴ`
becomes `한`. After them, each name is made valid for the target (refused characters become
`_`, device names get `_` before the first period, trailing periods and spaces go, long
stems are cut on a character-sequence boundary keeping the extension), then collisions are
numbered. Every change is reported as an `Issue` with a code, a level and a plain Korean
message.

## Name rules and sources

| Target | Errors | Warnings |
|---|---|---|
| Windows | `< > : " / \ \| ? *`, U+0000–U+001F; `CON PRN AUX NUL COM1–9 COM¹²³ LPT1–9 LPT¹²³` alone or with any extension (`nul.tar.gz`, `CON .txt`), and `CONIN$ CONOUT$`; a trailing space or period; `.`/`..`; more than 255 UTF-16 units | path over 259 units (when the folder is given); not NFC |
| OneDrive / SharePoint | the Windows rows, plus `" * : < > ? / \ \|`, `COM0`, `LPT0`, `.lock`, `desktop.ini`, a leading `~$`, `_vti_` anywhere, leading or trailing spaces | `forms` (refused at a library root); path over 400 |
| macOS | `/`, `:` (Finder), NUL, more than 255 UTF-16 units | a leading `.` (hidden; Finder refuses it) |
| Linux | `/`, NUL, more than 255 UTF-8 bytes | a leading `.` (hidden) |
| all | every row above | |

Sources (`fname::os::SOURCES`, also in `fname table`): Microsoft Learn, *Naming Files,
Paths, and Namespaces*; Microsoft Support, *What are the file path length limits?* and
*Restrictions and limitations in OneDrive and SharePoint*; Python 3.13 `os.path.isreserved`
(`CONIN$`, `CONOUT$`); POSIX.1-2024 *Filename*; Linux `limits.h` `NAME_MAX`; Apple, *Rename
files, folders, and disks on Mac* and Developer Forums 726970; UAX #15.

Two names are the same file (`fname::key`) when Linux sees the same bytes, when Windows and
OneDrive see the same letters ignoring case (NTFS's one-to-one upcase, no `ß` → `SS`), and
when macOS sees the same letters ignoring case and normalization. The keys err on the side
of calling names equal.

## Roster matching

`match_roster(name, &roster)` finds student numbers, names and aliases in a file name:

- longest match first: `이민` inside `이민수` is dropped;
- word edges: a name must not run into more letters of the same script (`이민수보고서` is
  not sure; `이민수_보고서`, `3반 이민수` and `2반이민수` are), and a number must not run
  into more digits (`10203` inside `2026102031` is no hit at all);
- one person → `One`; namesakes without a number, two people, a number and a name that
  disagree, or only a glued name → `Check` with the reason ("동명이인이에요: 김서연(10203),
  김서연(10204) (파일 이름에 학번이 없어 구분할 수 없어요)"); nothing → `None`.

`roster::report` adds who has no file (과제 안 낸 사람) and who has more than one.
`Roster::from_csv` reads a 학번/이름/별칭 table with any other columns as template fields.

## JSON interface

`fname::api` is what the WASM product calls: `plan_json`, `undo_json`, `check_json`,
`match_json`, `table_json`, plus `request_from_value` and `plan_value` for bundles. The
request format is documented at the top of `src/api.rs`. Hit offsets come in bytes and in
UTF-16 units (`start16`, `end16`) for highlighting in JavaScript. `Plan::to_csv` writes the
undo list for Excel (UTF-8 with BOM, formula-looking cells quoted) and `Plan::from_csv`
reads it back, so a saved list can be undone later.

## Command line

```text
fname check --target windows "CON.txt" "보고서.hwp"
fname plan --target windows --rule '{"type":"strip_copy"}' "보고서 최종(1).hwp" "보고서 최종.hwp"
fname plan request.json            # JSON in, plan JSON out
fname undo plan.json
fname csv plan.json > 되돌리기.csv
fname match --roster 명단.csv "이민수_독후감.hwp"
fname table
```

## Gate

`make verify` (about 45 s on 4 vCPU including the build): a property test of 100,000 random
names (Hangul, NFD, emoji, combining marks, forbidden and control characters, device names,
copy marks, very long names) in random plans on every target, checking validity,
distinctness, the step order on a model file system that ignores case and normalization,
and the exact undo; 68 hand-written name checks, 19 synthetic roster files and whole-folder
plans; 30,000 mutated JSON requests; Windows verdicts for 76,920 names against Python 3.13's
`ntpath`; NFC and NFD against Node's ICU 78 for every scalar value and 50,000 random strings.
`make verify-full` adds the Unicode 17.0.0 tables regenerated byte for byte, every line of
NormalizationTest-17.0.0.txt and a million-name property run with a fresh seed.

There is no Windows in this environment, so the Windows rules rest on Microsoft's documents,
Python's `ntpath` and the hand-written cases. What a real file system does beyond the
documents (8.3 short names, Windows 11's relaxed device-name handling, network shares) is
not modelled.
