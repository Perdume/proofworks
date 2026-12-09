# devfacts

**An MCP server that tells an AI agent what git, GitHub and EditorConfig actually do**, instead of letting it guess. One binary, no third-party code.

Ask a model whether a file is ignored, who has to review a path, or what indentation a file uses, and it answers from a mental model of the tool. The model is wrong in exactly the cases that matter:

- a file that git already tracks is **not** affected by `.gitignore`;
- `!build/keep.txt` after `build/` re-includes nothing, because git never looks inside an excluded directory;
- in CODEOWNERS the **last** matching line wins, and on GitHub `/apps/*` owns only the direct children of `apps/`;
- an `.editorconfig` that sets `indent_style = tab` for `Makefile` still takes `indent_size` from `[*]`;
- a diff that `git apply` accepts with exit status 0 can still land on another copy of the same lines.

Each devfacts tool answers from an engine of this workspace that is checked against the real program, and names the rule that decided.

> 한국어 요약: AI 에이전트가 git·GitHub·EditorConfig의 동작을 추측하지 않고 정답을 받도록 하는 MCP 서버입니다. 경로가 무시되는지와 그 이유(추적 중인 파일, 제외된 디렉터리 안의 `!`), `.gitignore` 수정의 영향 미리보기, CODEOWNERS 소유자(마지막 일치 규칙, GitHub와 gitignore 방언 차이), 파일의 실효 EditorConfig 속성을 알려 주고, 패치는 모든 hunk가 파일에서 딱 한 곳에만 맞을 때만 적용합니다(`patch_apply`, 아니면 후보 줄과 git이 골랐을 줄을 보고하고 아무것도 쓰지 않음). 한 곳에만 맞는 diff도 만들어 줍니다(`diff_unique`). 각 도구의 엔진은 실제 프로그램과 대조 검증됐고, 외부 의존성은 없습니다.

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
| `patch_apply` | applies a unified diff only if every hunk matches exactly one place (git apply's matching rules), all files or none; otherwise every candidate line and the one `git apply` would have used, or the closest partial match with the expected and found line | "git apply succeeded, so it changed the right code" when the hunk's context occurs more than once |
| `diff_unique` | a unified diff whose hunks each match exactly one place in the original (context widened only where needed), checked by applying it back | handing out `git diff` output whose 3 lines of context also match another copy |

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

Patches: `m.py` has the same block in `a()`, `b()` and `c()`, and a plain `diff -u` fixes `b()`:

```console
$ mkdir patch && printf 'def %s():\n    x = load()\n    if x is None:\n        return 0\n    y = x + 1\n    z = y * 2\n    w = z - 1\n    return w\n\n' a b c > patch/m.py
$ sed '14s/x + 1/x + 2/' patch/m.py > patch/m.new && diff -u --label a/m.py --label b/m.py patch/m.py patch/m.new > patch/fix-b.patch; cat patch/fix-b.patch
--- a/m.py
+++ b/m.py
@@ -11,7 +11,7 @@
     x = load()
     if x is None:
         return 0
-    y = x + 1
+    y = x + 2
     z = y * 2
     w = z - 1
     return w
```

Before it is applied, eight imports are added at the top of the file. `git apply` exits 0 and changes `a()`:

```console
$ cp patch/m.py patch/m.orig && { printf 'import mod%s\n' 1 2 3 4 5 6 7 8; echo; cat patch/m.orig; } > patch/m.py && cp patch/m.py patch/m.drifted
$ cd patch && git apply fix-b.patch && grep -n 'def \|x + 2' m.py
10:def a():
14:    y = x + 2
19:def b():
28:def c():
```

`patch_apply` on the same file writes nothing and lists the candidates:

```console
$ cp patch/m.drifted patch/m.py && python3 -c 'import json; print(json.dumps({"root": "patch", "patch": open("patch/fix-b.patch").read()}))' > patch/args.json
$ devfacts call --summary patch_apply - < patch/args.json
Refused, nothing was written: m.py hunk 1 matches 3 places (lines 11, 20, 29); git apply would silently use line 11.
$ devfacts call patch_apply - < patch/args.json | python3 -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["files"][0]["hunks"][0], indent=2))'
{
  "index": 1,
  "header": "@@ -11,7 +11,7 @@",
  "patch_line": 3,
  "status": "ambiguous",
  "candidates": [
    11,
    20,
    29
  ],
  "git_would_pick": 11,
  "hint": "The context of this hunk occurs 3 times in m.py (lines 11, 20, 29); git apply would have silently used line 11. Add unchanged lines from around the intended spot until the context occurs once, or call diff_unique with path and the intended new content."
}
$ cmp patch/m.py patch/m.drifted && echo unchanged
unchanged
```

`diff_unique` makes the patch from the original and the intended new text; it widens the context only as far as `def b():`, and that patch lands in `b()`:

```console
$ python3 -c 'import json; print(json.dumps({"old_content": open("patch/m.orig").read(), "new_content": open("patch/m.new").read(), "label": "m.py"}))' | devfacts call diff_unique - | python3 -c 'import json, sys; print(json.load(sys.stdin)["diff"], end="")' > patch/fix-b-unique.patch; cat patch/fix-b-unique.patch
--- a/m.py
+++ b/m.py
@@ -10,10 +10,10 @@
 def b():
     x = load()
     if x is None:
         return 0
-    y = x + 1
+    y = x + 2
     z = y * 2
     w = z - 1
     return w
 
 def c():
$ python3 -c 'import json; print(json.dumps({"root": "patch", "patch": open("patch/fix-b-unique.patch").read()}))' | devfacts call --summary patch_apply -
Applied 1 hunk to 1 file (m.py line 19); every hunk matched exactly one place.
$ grep -n 'def \|x + 2' patch/m.py
10:def a():
19:def b():
23:    y = x + 2
28:def c():
```

## Command line

```console
$ devfacts tools
gitignore_check       Is this path ignored by git, and why
gitignore_whatif      Preview what a .gitignore edit changes
codeowners_lookup     Who owns this path under CODEOWNERS
editorconfig_resolve  Effective EditorConfig settings for a file
patch_apply           Apply a patch only where it matches exactly one place
diff_unique           Make a diff whose hunks match exactly one place
```

- `devfacts mcp`: serve MCP over stdin/stdout, one JSON-RPC message per line (protocol layer: [mcpserve](../mcpserve), the 2026-07-28 stateless protocol and the `initialize` handshake of 2024-11-05 to 2025-11-25).
- `devfacts tools [--json]`: the tools, or their full definitions as `tools/list` returns them.
- `devfacts call [--summary] <tool> [JSON|-]`: call one tool; prints the structured result as one JSON line. Exit status 0, 1 when the tool reports an error (printed as `{"error": ...}`), 2 for a usage error.

## How it is verified

`make verify` (from the repository root: `make verify.devfacts`) runs, with the git installed on the machine as the oracle:

- **gitignore_check against git**: 60 random working trees (nested `.gitignore` files, `.git/info/exclude`, tracked files, names such as `#h`, `!b`, `d e`): for 1,342 files, directories and missing paths the deciding rule equals `git check-ignore -v -n --no-index`, and the tracked state equals `git ls-files`.
- **gitignore_whatif against git**: 200 random edits (append or replace; root, nested and new `.gitignore`, `.git/info/exclude`): the predicted changes equal the difference of `git ls-files -o -i --exclude-standard` before and after the edit is written to a copy, and the tracked files whose verdict changes equal `git check-ignore --no-index` before and after.
- **Recorded engine cases through the tools**: ignorespec's 2,629 conformance cases (answers recorded from git 2.56.1, and 2.43.0 for `legacy/`) laid out on disk, 48,125 paths; ecfg's 1,092 EditorConfig Python core cases (the 5 whose recorded answer depends on the names of the directories above the case are left out) written to disk and found by walking up from the target; codeowners' 5,352 recorded cases (hmarr/codeowners for GitHub, codeowners-utils for the gitignore reading) in 461 files.
- **Contract**: every structured result in every test matches the tool's `outputSchema`; every schema stays inside the subset `mcpserve::schema::validate` checks; arguments outside the schema are tool errors; `..`, outside absolute paths and escaping symbolic links are refused by every tool; `gitignore_whatif` writes nothing; the binary answers `initialize`, `tools/list` and `tools/call` over stdio; every console example in this README reproduces.
- **patch_apply against patchguard and git**: patchguard's drift benchmark (2,300 drifted files with repeated blocks x 3 patch kinds) through the tool, writing to disk: 6,900 verdicts, hunk lines and refusal details equal the engine's, every applied file equals the recorded `git apply` 2.43 output, and the tallies equal patchguard's `bench/BENCH.md`. Live: 2,850 runs give the same per-hunk verdict as `patchguard apply --check --json`, the 1,383 the tool applied give the same bytes as `git apply`, 950 `diff_unique` outputs equal `patchguard diff`, and a `git diff -M -C` patch (modify, create, delete, rename of an executable, copy, mode change) leaves the same tree, modes included, as `git apply`. All or nothing across files, `..`, absolute paths, `.git` and symbolic links refused, 3,000 mutated patches without an internal error, a write outside the root or a partial write.

## Limits

- `gitignore_whatif` stops after 200,000 directory entries (`complete: false`); directories excluded before and after the edit are not entered, since nothing inside them can change.
- At most 1,000 paths per call; files over 4 MiB are not read (CODEOWNERS: 3 MB, GitHub's own limit).
- git's `includeIf` config sections are not evaluated when looking for `core.excludesFile` and `core.ignoreCase`.
- `codeowners_lookup` checks owner syntax, not whether an owner exists or has write access (that needs the GitHub API).
- `patch_apply` takes patches up to 4 MiB and files up to 16 MiB, applies text hunks only (binary patches are refused), never follows a symbolic link, and does not touch anything under `.git`. A refused patch is a normal result (`ok: false`), so the model reads the candidates; a malformed one is a tool error that says what to send instead.
- The EditorConfig search continues above the root up to a `root = true` file, as editors do; files read there are marked `outside_root`.
