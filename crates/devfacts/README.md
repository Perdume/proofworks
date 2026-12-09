# devfacts

**An MCP server that tells an AI agent what git, GitHub, EditorConfig and robots.txt readers actually do**, instead of letting it guess. One binary, no third-party code.

Ask a model whether a file is ignored, who has to review a path, or what indentation a file uses, and it answers from a mental model of the tool. The model is wrong in exactly the cases that matter:

- a file that git already tracks is **not** affected by `.gitignore`;
- `!build/keep.txt` after `build/` re-includes nothing, because git never looks inside an excluded directory;
- in CODEOWNERS the **last** matching line wins, and on GitHub `/apps/*` owns only the direct children of `apps/`;
- an `.editorconfig` that sets `indent_style = tab` for `Makefile` still takes `indent_size` from `[*]`.
- in robots.txt `Disallow: /private` also blocks `/private-notes`, a `User-agent: GPTBot` group replaces the `*` group for GPTBot instead of adding to it, and Googlebot takes the longest matching rule while Python's `urllib.robotparser` before 3.13.14 takes the first.

Each devfacts tool answers from an engine of this workspace that is checked against the real program, and names the rule that decided.

> 한국어 요약: AI 에이전트가 git·GitHub·EditorConfig의 동작을 추측하지 않고 정답을 받도록 하는 MCP 서버입니다. 경로가 무시되는지와 그 이유(추적 중인 파일, 제외된 디렉터리 안의 `!`), `.gitignore` 수정의 영향 미리보기, CODEOWNERS 소유자(마지막 일치 규칙, GitHub와 gitignore 방언 차이), 파일의 실효 EditorConfig 속성, robots.txt가 크롤러(Googlebot, GPTBot 등)의 URL 접근을 막는지와 Google·Python 파서가 엇갈리는지를 알려 줍니다. 각 도구의 엔진은 실제 프로그램과 대조 검증됐고, 외부 의존성은 없습니다.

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
| `robots_check` | whether each crawler may fetch each URL under the project's robots.txt (or given text), as Googlebot and each CPython `urllib.robotparser` release decide it: the deciding line, whether the readers disagree, lines they read differently | "`Disallow: /private` only blocks the directory"; "a `GPTBot` group adds to the `*` rules"; "the first matching rule wins" (it does only in Python before 3.13.14) |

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

robots.txt: `Disallow: /private` is a prefix, so it also blocks `/private-notes`; for `/private/a.html` Google takes the longest rule while Python 3.13.14+ ranks `/*.html` by how much of the URL it matched, and older Pythons take the first rule. The tool finds `public/robots.txt` by itself:

```console
$ mkdir -p public && printf 'User-agent: *\nDisallow: /private\nAllow: /*.html\n\nUser-agent: GPTBot\nDisallow: /blog/\n' > public/robots.txt
$ devfacts call --summary robots_check '{"urls":["/private-notes"],"lint":false}'
public/robots.txt: Every reader disallows /private-notes for Googlebot: line 2 `Disallow: /private`.
$ devfacts call robots_check '{"urls":["/private/a.html"]}' | python3 -c 'import json,sys; [print(a["dialect"], a["allowed"], a["rule"]) for a in json.load(sys.stdin)["results"][0]["answers"]]'
google False Disallow: /private
python3.12 False Disallow: /private
python3.13.8 False Disallow: /private
python3.14.1 False Disallow: /private
python3.13.15 True Allow: /*.html
python3.14.5 True Allow: /*.html
```

A group that names a crawler replaces the `*` group for it, so GPTBot may fetch `/private/x`:

```console
$ devfacts call --summary robots_check '{"urls":["/private/x","/blog/a"],"user_agents":["GPTBot"],"lint":false}'
public/robots.txt: Every reader allows /private/x for GPTBot (google: a group names GPTBot (line 5), so `*` groups do not apply to it, and none of its rules matches; python3.12, python3.13.8, python3.14.1, python3.13.15, python3.14.5: no rule of the group at line 5 matches). Every reader disallows /blog/a for GPTBot: line 6 `Disallow: /blog/`.
```

## Command line

```console
$ devfacts tools
gitignore_check       Is this path ignored by git, and why
gitignore_whatif      Preview what a .gitignore edit changes
codeowners_lookup     Who owns this path under CODEOWNERS
editorconfig_resolve  Effective EditorConfig settings for a file
robots_check          May this crawler fetch this URL under robots.txt
```

- `devfacts mcp`: serve MCP over stdin/stdout, one JSON-RPC message per line (protocol layer: [mcpserve](../mcpserve), the 2026-07-28 stateless protocol and the `initialize` handshake of 2024-11-05 to 2025-11-25).
- `devfacts tools [--json]`: the tools, or their full definitions as `tools/list` returns them.
- `devfacts call [--summary] <tool> [JSON|-]`: call one tool; prints the structured result as one JSON line. Exit status 0, 1 when the tool reports an error (printed as `{"error": ...}`), 2 for a usage error.

## How it is verified

`make verify` (from the repository root: `make verify.devfacts`) runs, with the git installed on the machine as the oracle:

- **gitignore_check against git**: 60 random working trees (nested `.gitignore` files, `.git/info/exclude`, tracked files, names such as `#h`, `!b`, `d e`): for 1,342 files, directories and missing paths the deciding rule equals `git check-ignore -v -n --no-index`, and the tracked state equals `git ls-files`.
- **gitignore_whatif against git**: 200 random edits (append or replace; root, nested and new `.gitignore`, `.git/info/exclude`): the predicted changes equal the difference of `git ls-files -o -i --exclude-standard` before and after the edit is written to a copy, and the tracked files whose verdict changes equal `git check-ignore --no-index` before and after.
- **Recorded engine cases through the tools**: ignorespec's 2,629 conformance cases (answers recorded from git 2.56.1, and 2.43.0 for `legacy/`) laid out on disk, 48,125 paths; ecfg's 1,092 EditorConfig Python core cases (the 5 whose recorded answer depends on the names of the directories above the case are left out) written to disk and found by walking up from the target; codeowners' 5,352 recorded cases (hmarr/codeowners for GitHub, codeowners-utils for the gitignore reading) in 461 files.
- **robots_check against the real readers**: every file and query of robotsguard's oracle corpus (4,101 files, 27,576 queries, answers recorded from google/robotstxt at its pinned commit and from CPython 3.12.13, 3.13.13, 3.13.18, 3.14.4 and 3.14.6) goes through the tool, half of the files as text and the rest (every non-UTF-8 one among them) read from disk; each reader's verdict, Google's deciding line and named-group flag, and Python's errors, `crawl_delay()` and `request_rate()` equal the record. Then 400 fresh random files and 4,800 queries go through the tool and through the `urllib.robotparser` of the `python3` on PATH, on the dialect that stands for that release.
- **Contract**: every structured result in every test matches the tool's `outputSchema`; every schema stays inside the subset `mcpserve::schema::validate` checks; arguments outside the schema are tool errors; `..`, outside absolute paths and escaping symbolic links are refused by every tool; `gitignore_whatif` writes nothing; the binary answers `initialize`, `tools/list` and `tools/call` over stdio; every console example in this README reproduces.

## Limits

- `gitignore_whatif` stops after 200,000 directory entries (`complete: false`); directories excluded before and after the edit are not entered, since nothing inside them can change.
- At most 1,000 paths per call; files over 4 MiB are not read (CODEOWNERS: 3 MB, GitHub's own limit).
- git's `includeIf` config sections are not evaluated when looking for `core.excludesFile` and `core.ignoreCase`.
- `codeowners_lookup` checks owner syntax, not whether an owner exists or has write access (that needs the GitHub API).
- The EditorConfig search continues above the root up to a `root = true` file, as editors do; files read there are marked `outside_root`.
- `robots_check` reads robots.txt from the project or from the text given; it does not fetch a live site, and it does not model what Googlebot does around the file (HTTP status codes, redirects, caching). Googlebot's 500 KiB read limit is applied (`googlebot_size_limit: false` turns it off). URLs are compared as given: pass them percent-encoded, as crawlers request them (the tool notes URLs that are not). At most 1,000 URL × crawler pairs per call.
