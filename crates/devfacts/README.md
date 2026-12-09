# devfacts

**An MCP server that tells an AI agent what git, GitHub and EditorConfig actually do**, instead of letting it guess. One binary, no third-party code.

Ask a model whether a file is ignored, who has to review a path, or what indentation a file uses, and it answers from a mental model of the tool. The model is wrong in exactly the cases that matter:

- a file that git already tracks is **not** affected by `.gitignore`;
- `!build/keep.txt` after `build/` re-includes nothing, because git never looks inside an excluded directory;
- in CODEOWNERS the **last** matching line wins, and on GitHub `/apps/*` owns only the direct children of `apps/`;
- an `.editorconfig` that sets `indent_style = tab` for `Makefile` still takes `indent_size` from `[*]`.

The same goes for date format strings: `YYYY-MM-dd` in Java prints **2026**-12-29 on 29 December 2025 (`YYYY` is the week-based year), `SSSSSS` in SimpleDateFormat pads milliseconds instead of printing microseconds, date-fns refuses `YYYY` outright, and `%Y-%m-%d` handed to an LDML library prints `%2026-%5-%29`.

Each devfacts tool answers from an engine of this workspace that is checked against the real program, and names the rule that decided.

> 한국어 요약: AI 에이전트가 git·GitHub·EditorConfig의 동작을 추측하지 않고 정답을 받도록 하는 MCP 서버입니다. 경로가 무시되는지와 그 이유(추적 중인 파일, 제외된 디렉터리 안의 `!`), `.gitignore` 수정의 영향 미리보기, CODEOWNERS 소유자(마지막 일치 규칙, GitHub와 gitignore 방언 차이), 파일의 실효 EditorConfig 속성, 날짜 형식 문자열이 각 라이브러리(Java·SimpleDateFormat·ICU·date-fns·C·Python·Ruby·PHP)에서 실제로 찍는 값과 함정(주 기준 연도 `YYYY`, 연중 일 `DD`, 분 `mm`, 다른 계열 문법)·번역을 알려 줍니다. 각 도구의 엔진은 실제 프로그램과 대조 검증됐고, 외부 의존성은 없습니다.

## Install and register

```sh
cargo install --git https://github.com/Perdume/proofworks devfacts
claude mcp add devfacts -- devfacts mcp          # Claude Code
```

Any other MCP client (stdio transport):

```json
{
  "mcpServers": {
    "devfacts": { "command": "devfacts", "args": ["mcp"] }
  }
}
```

Paths are relative to the project root: the tool's `root` argument, else `$CLAUDE_PROJECT_DIR` (Claude Code sets it), else the server's working directory. A path may not leave the root: `..`, absolute paths elsewhere and symbolic links that lead out are refused.

## Tools

| Tool | Answers | What a model usually gets wrong |
|---|---|---|
| `gitignore_check` | git's verdict for each path, the deciding `.gitignore` / `.git/info/exclude` / `core.excludesFile` line, whether git tracks it, rules that match but are never applied, a fix | "it's in .gitignore, so git ignores it" for a tracked file; "`!build/keep.txt` re-includes it" |
| `gitignore_whatif` | the files a proposed `.gitignore` edit would ignore or un-ignore, tracked files it cannot affect, added rules that match nothing; nothing is written | adding `*.log` to stop committing a log that is already tracked |
| `codeowners_lookup` | GitHub's owners of each path (search order `.github/`, root, `docs/`), the deciding line, earlier lines it overrides, lines GitHub skips, where gitignore-style readers disagree | "the first match wins"; "`/apps/*` covers `apps/web/index.ts`" |
| `editorconfig_resolve` | the effective properties of each file and the file and `[section]` that set each one, up to `root = true` | taking indentation from a neighbouring file, or assuming `[Makefile]` tabs are 8 wide |
| `date_format` | what a date pattern prints in a given library at trap instants (or yours, in any zone), each token's meaning, the traps, what the other libraries of the family print for the same pattern, and translations checked at 110 instants | `YYYY` for the year, `DD` for the day, `mm` for the month, SimpleDateFormat `SSSSSS`, a strftime pattern given to Java (or the reverse), Python's `%s` |

Every result carries a one-sentence `summary` and a structured result that matches the tool's `outputSchema`; clients that do not read structured content get the same JSON as a second text block.

## See it

The examples below run in an empty directory; the README test replays them, so the output is real. `devfacts call` runs one tool from the command line, the same code path as `tools/call`; `--summary` prints the sentence the model sees first.

```console
$ git init -q
$ printf 'build/\n!build/keep.txt\n*.log\n' > .gitignore
$ mkdir build && touch build/keep.txt build/app.o debug.log && git add -f debug.log
$ devfacts call --summary gitignore_check '{"paths":["build/keep.txt"]}'
build/keep.txt is ignored because its directory build/ is excluded by .gitignore:1 `build/`, and git never looks inside an excluded directory; these matching rules are never applied: .gitignore:2 `!build/keep.txt`.
$ devfacts call --summary gitignore_check '{"paths":["debug.log"]}'
debug.log is tracked by git, so ignore rules do not apply to it; .gitignore:3 `*.log` would ignore it if it were not tracked.
```

The structured result of the first call also carries the fix: change `build/` to `build/*`. Before writing it, preview it:

```console
$ devfacts call --summary gitignore_whatif '{"edits":[{"file":".gitignore","replace":"build/*\n!build/keep.txt\n*.log\n"}]}'
With the edit, 0 files would become ignored and 1 file would stop being ignored.
$ devfacts call --summary gitignore_whatif '{"edits":[{"file":".gitignore","append":"!debug.log\n"}]}'
With the edit, 0 files would become ignored and 0 files would stop being ignored; the verdict of 1 tracked file changes too, which has no effect while git tracks it.
```

CODEOWNERS: the last matching line wins, and `/apps/*` does not reach into `apps/api/`:

```console
$ mkdir -p .github && printf '*  @acme/everyone\n/apps/*  @acme/apps\n/apps/web/  @acme/web\n' > .github/CODEOWNERS
$ devfacts call --summary codeowners_lookup '{"paths":["apps/web/index.ts"]}'
apps/web/index.ts is owned by @acme/web (line 3 `/apps/web/`, the last matching line). It overrides 1 earlier matching line.
$ devfacts call codeowners_lookup '{"paths":["apps/api/main.go"]}' | python3 -m json.tool
{
    "file": ".github/CODEOWNERS",
    "ignored_files": [],
    "rules": 3,
    "errors": [],
    "warnings": [],
    "results": [
        {
            "path": "apps/api/main.go",
            "owners": [
                "@acme/everyone"
            ],
            "rule": {
                "line": 1,
                "pattern": "*",
                "owners": [
                    "@acme/everyone"
                ]
            },
            "overridden": [],
            "divergence": {
                "kind": "different_owner",
                "gitignore_owners": [
                    "@acme/apps"
                ],
                "gitignore_rule": {
                    "line": 2,
                    "pattern": "/apps/*",
                    "owners": [
                        "@acme/apps"
                    ]
                },
                "note": "GitHub and gitignore-style readers pick different lines, so they name different owners. On GitHub `/apps/*` covers only the direct children of /apps/; use `/apps/` to own everything below it."
            },
            "explanation": "apps/api/main.go is owned by @acme/everyone (line 1 `*`, the last matching line)."
        }
    ]
}
```

EditorConfig: `[Makefile]` switches to tabs, and the indent size still comes from `[*]`:

```console
$ printf 'root = true\n\n[*]\nindent_style = space\nindent_size = 2\n\n[Makefile]\nindent_style = tab\n' > .editorconfig
$ devfacts call --summary editorconfig_resolve '{"paths":["Makefile","src/app.py"]}'
Makefile: indent_style=tab indent_size=2 tab_width=2; src/app.py: indent_style=space indent_size=2 tab_width=2
```

Date format strings: without `instants`, `date_format` renders four trap instants as wall-clock times in `timezone` (default UTC): the last Monday of 2025 (already in week 1 of 2026), New Year 2027 at midnight (ISO week 53 of 2026), a leap day at noon, and single-digit fields with half a second.

```console
$ devfacts call --summary date_format '{"pattern":"YYYY-MM-dd","dialect":"java"}'
java prints "YYYY-MM-dd" as "2026-12-29" at 2025-12-29T13:05:09.123456789Z, "2027-01-01" at 2027-01-01T00:00:00Z, "2024-02-29" at 2024-02-29T12:00:00Z and "2025-07-04" at 2025-07-04T09:08:07.5Z. High: YYYY is the week-based year, not the calendar year: it prints 2026 on 2025-12-29 (en); use yyyy. 1 low-severity note in findings. Other LDML libraries: date-fns rejects it (use `yyyy` instead of `YYYY` (week-numbering year); date-fns throws unless useAdditionalWeekYearTokens is set); java-sdf and icu print the same.
$ devfacts call --summary date_format '{"pattern":"yyyy-MM-dd HH:mm:ss.SSSSSS","dialect":"sdf","instants":["2025-12-29T13:05:09.123456Z"]}'
java-sdf prints "yyyy-MM-dd HH:mm:ss.SSSSSS" as "2025-12-29 13:05:09.000123" at 2025-12-29T13:05:09.123456Z. High: SimpleDateFormat SSSSSS is the millisecond count zero-padded to 6 digits, not a fraction: .123 prints 000123 (java.time prints 123456). Other LDML libraries: java prints "2025-12-29 13:05:09.123456" at 2025-12-29T13:05:09.123456Z (not "2025-12-29 13:05:09.000123"); icu and date-fns print "2025-12-29 13:05:09.123000" at 2025-12-29T13:05:09.123456Z (not "2025-12-29 13:05:09.000123").
```

A pattern written for the other family is caught, with the pattern to write instead, and `translate_to` rewrites a pattern for other libraries; a translation is `verified` only when both libraries print the same text at 110 sample instants:

```console
$ devfacts call --summary date_format '{"pattern":"%Y-%m-%d %H:%M","dialect":"kotlin","instants":["2025-07-04T09:08:07Z"],"compare":false}'
java prints "%Y-%m-%d %H:%M" as "%2025-%8-%4 %9:%7" at 2025-07-04T09:08:07Z. High: % is literal text in java, not a conversion: %Y reads as '%' then the field Y, so the pattern prints "%2026-%5-%29 %13:%12" on 2025-12-29; it is a strftime pattern: in java write yyyy-MM-dd HH:mm. High: Y is the week-based year, not the calendar year: it prints 2026 on 2025-12-29 (en); use y. 1 low-severity note in findings.
$ devfacts call --summary date_format '{"pattern":"%Y-%m-%dT%H:%M:%S.%f%z","dialect":"python","instants":["2025-12-29T13:05:09.123456Z"],"translate_to":["java","ruby","date-fns"],"compare":false}'
python prints "%Y-%m-%dT%H:%M:%S.%f%z" as "2025-12-29T13:05:09.123456+0000" at 2025-12-29T13:05:09.123456Z. No traps found. Translation: for java write yyyy-MM-dd'T'HH:mm:ss.SSSSSSxxxx (verified at 110 sample instants). Translation: for ruby write %Y-%m-%dT%H:%M:%S.%6N%z (verified at 110 sample instants). Translation: date-fns has no exact translation: no date-fns token prints the fraction of second, 6 digits.
```

Instants without an offset are wall-clock times in `timezone`; one in a daylight-saving gap is moved later by the gap, as java.time and Python do, and the note says so. The structured result carries each token's meaning, each render with its local time and calendar facts, and the findings:

```console
$ devfacts call date_format '{"pattern":"hh:mm","dialect":"java","instants":["2025-03-09T02:30:00"],"timezone":"America/New_York","compare":false}' | python3 -m json.tool
{
    "dialect": "java",
    "library": "java.time.format.DateTimeFormatter (Java 21)",
    "family": "ldml",
    "pattern": "hh:mm",
    "timezone": "America/New_York",
    "locale": "en",
    "accepted": true,
    "error": null,
    "tokens": [
        {
            "start": 0,
            "end": 2,
            "text": "hh",
            "kind": "field",
            "meaning": "hour 1-12, at least 2 digits"
        },
        {
            "start": 2,
            "end": 3,
            "text": ":",
            "kind": "literal",
            "meaning": "literal \":\""
        },
        {
            "start": 3,
            "end": 5,
            "text": "mm",
            "kind": "field",
            "meaning": "minute, at least 2 digits"
        }
    ],
    "renders": [
        {
            "at": "2025-03-09T07:30:00Z",
            "local": "2025-03-09T03:30:00-04:00",
            "note": "2025-03-09T02:30:00 does not exist in America/New_York (a DST gap); java.time and Python move it later by the gap, to 2025-03-09T03:30:00-04:00; Sunday, day 68 of 2025, ISO week 2025-W10, en week 11 of 2025 (weeks start on Sunday), EDT -04:00",
            "output": "03:30",
            "error": null
        }
    ],
    "findings": [
        {
            "rule": "hour12-without-marker",
            "severity": "medium",
            "message": "hh is a 12-hour clock and the pattern has no AM/PM marker (a): 01:00 and 13:00 print the same",
            "start": 0,
            "end": 2,
            "text": "hh"
        }
    ],
    "other_dialects": [],
    "translations": []
}
```

Dialects: `java` (java.time `DateTimeFormatter`, also Kotlin), `java-sdf` (`SimpleDateFormat`), `icu` (ICU4C/ICU4J, Swift and Objective-C `DateFormatter`, Android), `date-fns`, `c` (glibc `strftime`), `python`, `ruby`, `php` (`strftime`); locales `en`, `en-US`, `en-GB`. moment, Day.js, Luxon, Go layouts, PHP `date()`, .NET and SQL templates are not covered yet: the tool refuses them and says how they differ instead of letting a model pass `date-fns` or `java` for them.

## Command line

```console
$ devfacts tools
gitignore_check       Is this path ignored by git, and why
gitignore_whatif      Preview what a .gitignore edit changes
codeowners_lookup     Who owns this path under CODEOWNERS
editorconfig_resolve  Effective EditorConfig settings for a file
date_format           What a date format pattern prints, and its traps
```

- `devfacts mcp`: serve MCP over stdin/stdout, one JSON-RPC message per line (protocol layer: [mcpserve](../mcpserve), the 2026-07-28 stateless protocol and the `initialize` handshake of 2024-11-05 to 2025-11-25).
- `devfacts tools [--json]`: the tools, or their full definitions as `tools/list` returns them.
- `devfacts call [--summary] <tool> [JSON|-]`: call one tool; prints the structured result as one JSON line. Exit status 0, 1 when the tool reports an error (printed as `{"error": ...}`), 2 for a usage error.

## How it is verified

`make verify` (from the repository root: `make verify.devfacts`) runs, with the git installed on the machine as the oracle:

- **gitignore_check against git**: 60 random working trees (nested `.gitignore` files, `.git/info/exclude`, tracked files, names such as `#h`, `!b`, `d e`): for 1,342 files, directories and missing paths the deciding rule equals `git check-ignore -v -n --no-index`, and the tracked state equals `git ls-files`.
- **gitignore_whatif against git**: 200 random edits (append or replace; root, nested and new `.gitignore`, `.git/info/exclude`): the predicted changes equal the difference of `git ls-files -o -i --exclude-standard` before and after the edit is written to a copy, and the tracked files whose verdict changes equal `git check-ignore --no-index` before and after.
- **Recorded engine cases through the tools**: ignorespec's 2,629 conformance cases (answers recorded from git 2.56.1, and 2.43.0 for `legacy/`) laid out on disk, 48,125 paths; ecfg's 1,092 EditorConfig Python core cases (the 5 whose recorded answer depends on the names of the directories above the case are left out) written to disk and found by walking up from the target; codeowners' 5,352 recorded cases (hmarr/codeowners for GitHub, codeowners-utils for the gitignore reading) in 461 files.
- **date_format against the libraries**: datefmt's recorded runs of java.time (Java 21), SimpleDateFormat, ICU4J 78.3, date-fns 4.4.0, glibc 2.39, CPython 3.13, Ruby 3.3 and PHP 8.3 (1,186 patterns at 28 trap instants, 32 everyday patterns at 1,552 instants in 52 zones) replayed through the tool as a client calls it, the instants as RFC 3339 text and the zones loaded by name: all 267,932 outputs equal the libraries, 66,943 as the library asked for and 200,989 as `other_dialects` of the same call, and every rejection agrees. `make verify-full` records the eight libraries again on 500 fresh patterns (corpus patterns joined two or three at a time) at 60 fresh instants (New Year weeks from 1584 to 9998, DST transitions, random times, random zones and locales) plus the everyday patterns at 150 fresh instants, and replays that too: on 23 seeds (about 92,000 outputs each), every output equals the library except zone names that the tool flags itself (`zone-history`, `zone-name-fold`, see Limits).
- **Contract**: every structured result in every test matches the tool's `outputSchema`; every schema stays inside the subset `mcpserve::schema::validate` checks; arguments outside the schema are tool errors; `..`, outside absolute paths and escaping symbolic links are refused by every tool; `gitignore_whatif` writes nothing; the binary answers `initialize`, `tools/list` and `tools/call` over stdio; every console example in this README reproduces.

## Limits


- `gitignore_whatif` stops after 200,000 directory entries (`complete: false`); directories excluded before and after the edit are not entered, since nothing inside them can change.
- At most 1,000 paths per call; files over 4 MiB are not read (CODEOWNERS: 3 MB, GitHub's own limit).
- git's `includeIf` config sections are not evaluated when looking for `core.excludesFile` and `core.ignoreCase`.
- `codeowners_lookup` checks owner syntax, not whether an owner exists or has write access (that needs the GitHub API).
- The EditorConfig search continues above the root up to a `root = true` file, as editors do; files read there are marked `outside_root`.
- `date_format`: zone names (`z`, `zzzz`, `v`, `vvvv`, `VVVV`) and Python/PHP `%s` were checked in named zones for 2024 to 2037. Before or after, in a zone whose rules changed (Mexico City kept daylight saving until 2022, Perth tried it in 1991-92 and 2006-09), the real library can print another name (`Central Daylight Time` where the tool says `Central Standard Time`), and the tool adds a low `zone-history` finding. Offsets and every other field are exact in any year from 1583 to 9999. ICU also prints generic names (`v`, `vvvv`) in a partial-location form (`AKT (Anchorage)`) during the first pass of an hour that repeats when the clocks go back; the tool shows the plain name there and adds a low `zone-name-fold` finding. At most 100 instants per call.
