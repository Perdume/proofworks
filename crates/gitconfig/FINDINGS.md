# gitconfig findings

Places where two readers (or two parts of git) read the same config bytes
differently. Every reproducer below was run on 2026-12-09 in this
repository's container: git 2.43.0 (Ubuntu `1:2.43.0-1ubuntu7.4`, which
carries the 2.43.7 security fixes), go-git v5.19.4, npm `ini` 7.0.0,
libgit2 1.9.7, gix-config 0.63.0, dulwich 1.2.22, GitPython 3.2.1. For
git, the relevant source is also compared with v2.52.0 (the current
release) where noted. `gitconfig lint` reports every construct listed here.

Shell setup for the git reproducers:

```sh
export GIT_CONFIG_NOSYSTEM=1 HOME=/nonexistent
```

## 1. git's section rename/remove does not use git's parser

`git config --rename-section`, `--remove-section`, and the callers of the
same function (`git branch -m/-c/-d`, `git remote rename/remove`) rewrite the
file with a line scanner (`git_config_copy_or_rename_section_in_file`) that
treats any line whose first non-blank byte is `[` as a section header and
compares names byte for byte. git's parser disagrees with that scanner in
the cases below. The function is unchanged in v2.52.0 apart from repository
plumbing, so these are expected to reproduce there too (not run: building
v2.52.0 here was not allowed).

### 1a. `--remove-section` leaves a config that no git command can read

A multi-line shell alias whose continuation line starts with a `[ ... ]`
test is ordinary. Removing the section stops at that line, keeps the rest
of the alias as junk, and git then refuses the file:

```sh
cat > a1 <<'EOF'
[core]
	bare = false
[alias]
	sw = "!f() { \
		[ -z \"$1\" ] && echo usage && return 1; \
		git switch \"$1\"; \
	}; f"
	st = status
[user]
	name = Ada
EOF
git config -f a1 --remove-section alias   # exit 0
git config -f a1 --list                    # fatal: bad config line 3 in file a1
```

On a repository's `.git/config` every command then dies with
`fatal: bad config line 3`. gitconfig's parser-based reading puts the line
inside `alias.sw`, and `gitconfig lint` flags line 5 as `SectionScanner`.

### 1b. A continued value that starts a line with `[` is renamed or deleted

```sh
printf '[a]\n\tx = foo\\\n[b]\n\ty = 1\n' > f2
git config -f f2 --list              # a.x=foo[b]  a.y=1   (no section b)
git config -f f2 --rename-section b c   # exit 0
git config -f f2 --list              # a.x=foo[c]  a.y=1   (a value changed)
printf '[a]\n\tx = foo\\\n[b]\n\ty = 1\n' > f2
git config -f f2 --remove-section b     # exit 0
git config -f f2 --list              # a.x=foo             (a.y deleted)
```

Both commands report success for a section git's parser says does not
exist, and change or delete variables of section `a`.

### 1c. Headers the scanner does not see

```sh
printf '[Core]\n\tbare = 1\n' > n4
git config -f n4 core.bare               # 1   (sections are case-insensitive)
git config -f n4 --remove-section core   # fatal: no such section: core

printf '\xef\xbb\xbf[core]\n\tbare = true\n' > b1   # UTF-8 BOM, which git skips
git config -f b1 --remove-section core   # fatal: no such section: core

printf '[a] [b]\n\tx = 1\n' > b2
git config -f b2 --list                  # b.x=1
git config -f b2 --remove-section b      # fatal: no such section: b
```

### 1d. Subsections containing `]`: IPv6 URLs, branch names

The scanner stops comparing at the first `]`, even inside the quoted
subsection, so it never finds such a section. Per-URL settings for IPv6
hosts and branch names with `]` (legal: `check-ref-format` forbids `[` but
not `]`) are affected:

```sh
printf '[http "https://[::1]:8443/"]\n\tsslVerify = false\n' > v6
git config -f v6 --remove-section 'http.https://[::1]:8443/'   # fatal: no such section

git init -q r && cd r && git commit -q --allow-empty -m x
git branch 'fix]1' && git config 'branch.fix]1.description' 'my notes'
git branch -m 'fix]1' fix-2          # exit 0, no warning
git config --list --local | grep branch   # branch.fix]1.description=my notes
```

The renamed branch silently loses its description and upstream settings,
and `git branch -D` leaves them behind.

### 1e. A failed rename/remove still rewrites the file

The scanner copies the file into the lock file and commits it before it
reports "no such section" (exit 128):

- a config file that did not exist is created, empty;
- every line holding a NUL byte is cut at the NUL, line feed included, so
  the next line joins it. Here a section header ends up inside a comment:

```sh
printf '[a]\n\tb = 1 ;x\0yz\n[c]\n\td = 2\n' > n6
git config -f n6 --list                  # a.b=1  c.d=2
git config -f n6 --remove-section zzz    # fatal: no such section: zzz
git config -f n6 --list                  # a.b=1  a.d=2   ([c] is now in a comment)
```

gitconfig reproduces all of 1a-1e byte for byte in `edit::rename_section` /
`edit::remove_section` (that is what the recorded corpus checks), except
that its functions return an error without producing output when nothing
matched (1e). The differential test models 1e with
`edit::git_rewrite_unmatched`.

### The fix: do it with the parser

`edit::remove_section_parsed` and `edit::rename_section_parsed` (and the
CLI's `remove-section`/`rename-section` without `--git-scanner`) locate
sections through git's parser. `make verify` checks two things about them
on 20,000 generated files:

- on the 6,565 files where `gitconfig lint` reports no `SectionScanner`,
  `NulByte`, `HeaderCase` or `ByteOrderMark`, their output is byte for byte
  what git's scanner writes (99,584 calls), so they are drop-in where git is
  right;
- on all 9,690 files git accepts, they remove exactly the variables of the
  named section, or move exactly those to the new name, and leave a file git
  still reads (162,304 calls). On the same files git's scanner removed the
  wrong variables, broke the file or missed the section in 2,718 of 20,288
  remove calls (2,374 files). The generator is built to hit these corners
  (continuation lines, headers sharing a line, upper-case headers), so that
  rate says nothing about real configs; it shows the property is tested,
  not how often it bites.

## 2. git 2.43 segfaults on `--fixed-value` with a valueless variable

```sh
printf '[a]\n\tb\n' > f3
git config -f f3 --fixed-value a.b x y   # Segmentation fault (exit 139)
```

`matches()` calls `strcmp(fixed_value, value)` with `value == NULL`. Current
git checks `value` first and treats a valueless variable as a match;
gitconfig follows current git. The recorded corpus contains 28 such cases,
and gitconfig predicts each crash of git 2.43 exactly
(`edit::set_multivar_git243`).

## 3. The same file reads differently in git 2.44 and 2.45

git 2.45 stopped turning unquoted whitespace inside a value into spaces:

```text
[core]
	pager = less<TAB>-R
git <= 2.44: core.pager="less -R"       git >= 2.45: core.pager="less\t-R"
```

Both are git; a tool has to pick. gitconfig has `Dialect::Git244` and
`Dialect::Git245` (default), and `lint` reports `WhitespaceDialect` where
they differ. Only the 2.44 side is checked against a git binary here.

## 4. Other readers

Same files, `key="value"` as each reader returns it.

| file | git 2.43 | go-git v5.19.4 | npm `ini` 7.0.0 |
|---|---|---|---|
| `lg = log --graph \`<br>`\t\t--oneline` | `"log --graph   --oneline"` | `"log --graph \n\t\t--oneline"` (newline kept) | `"log --graph \\"` plus a key `alias.--oneline="true"` |
| `foo = a\` at end of file | `"a"` | `"a\n"` | `"a\\"` |
| `[core]`<br>`\tbare` (no `=`) | `core.bare` with no value: **true** | `""` | `"true"` |
| `pager = less<TAB>-R` | `"less -R"` (2.44) / `"less\t-R"` (2.45) | `"less\t-R"` | `"less\t-R"` |
| `editor = "code --wait" ; VS Code` | `"code --wait"` | `"code --wait"` | `"\"code --wait\""` |
| `url = "unterminated` | rejected, line 2 | rejected | accepted, quote kept |
| `[core` | rejected, line 1 | rejected | accepted as section `[core` |
| `[Branch "Main"]`<br>`\tRemote = origin` | `branch.Main.remote` | `branch.Main.remote` | `Branch "Main".Remote` |

go-git also ignores `include.path` and `includeIf` altogether, although
its package documentation (`plumbing/format/config/doc.go`) copies git's
description of them. A `~/.gitconfig` that keeps the identity in another
file, the usual dotfiles layout
(`[include] path = ~/.gitconfig-identity`, or
`[includeIf "gitdir:~/work/"]` for a work identity), gives git
`Included Name <inc@example.com>` and gives go-git's
`config.LoadConfig(config.GlobalScope)` an empty `User.Name` and
`User.Email` (`research/gitconfig/thirdparty/gogit-include.go.txt`).

The go-git rows matter for anything built on it (it reads
`.git/config` and `.gitmodules` for many Go tools): a continued alias comes
back with a line feed in it. Booleans go further apart than the table
shows: go-git sets `Core.IsBare` only when the value is the exact string
`true` (`config/config.go:318`, `s.Options.Get(bareKey) == "true"`), so a
repository whose config says `bare`, `bare = yes`, `bare = on` or
`bare = 1` is bare to git and not bare to go-git. The `ini`
package is not a git-config reader, but it is what a lot of JavaScript
tooling uses to read `.gitconfig`.

## 5. git 2.36 to 2.52 segfault on a valueless `remote.*.url` with `hasconfig:`

```sh
printf '[remote "o"]\n\turl\n[includeIf "hasconfig:remote.*.url:x"]\n\tpath = a\n' > c1
git config -f c1 --includes --list      # Segmentation fault (exit 139)
```

To evaluate the first `hasconfig:remote.*.url:` condition, git reads the
whole configuration again and collects every `remote.<name>.url`.
`add_remote_url()` hands the value to `string_list_append()` on a list that
copies its strings, and a variable written without `=` has a NULL value:
`strdup(NULL)`. The condition only has to exist somewhere in the
configuration (any key under it triggers the collection, not just `path`),
and the URL can be in any file and come after the condition. A valueless
variable is legal config, so one stray `url` line in a repository's
`.git/config` is enough to make every git command there crash once the
user's `~/.gitconfig` uses the documented "identity by remote URL" setup:

```sh
printf '[includeIf "hasconfig:remote.*.url:https://github.com/work/**"]\n\tpath = ~/.gitconfig-work\n' > ~/.gitconfig
git init -q r && cd r && printf '[remote "o"]\n\turl\n' >> .git/config
git status    # Segmentation fault (exit 139); so do git log, git commit, ...
```

Found by the include oracle (39 crashing trees in the corpus). The source of git 2.52.0 still has the bug;
git's current master checks `value` first (`!strcmp(key, "url") && value`).
gitconfig skips the URL like master does; `ValuelessUrl::Fail` reports the
crash instead, which is how the test predicts git 2.43.

## 6. URL ranking goes by host pattern length

git's `urlmatch.c` decides which `http.<url>.*` key applies to a URL.
Among matching keys git prefers the longer *host pattern string*, so an
exact host only outranks a wildcard when it is longer. For `https://a.example.com/`, a later
`[http "https://*.example.com"]` wins over `[http "https://a.example.com"]`
(both 13 bytes, the tie goes to the later key); for `ab.example.com` the
exact key wins wherever it is. Reproducer: `research/gitconfig/urlmatch.sh`.

## 7. Held back

Two further findings in git's URL handling are kept out of this public
repository until a disclosure decision is made. `gitconfig` itself is
unaffected: it reports every `url`/`pushurl` that carries a password
(`PlaintextPassword`), and the differential corpus leaves out the URLs
whose result in git is not reproducible from run to run.

## 8. Five more libraries over the whole corpus

Every distinct file of the differential corpus (135,844 files, 80,710 of
which git reads) was read by five libraries that programs use instead of
running git, and compared with git: each key's values in order, the way a
lookup returns them, with section and variable names folded as git folds
them. A library matching either git's 2.44 or 2.45+ reading of unquoted tabs
counts as agreeing.

| library | agrees with git | where it differs |
|---|---|---|
| libgit2 1.9.7 (git2 0.21, vendored) | 111,824 | continuations (8a), comments after `\\"`, `\v`/`\f`, files git rejects |
| gix-config 0.63.0 | 126,595 | only variables before the first section, a CR without LF, `\v`/`\f` |
| dulwich 1.2.22 | 112,564 | backslash ending a comment, continuation at end of file, header spacing, `[a.B]` case |
| GitPython 3.2.1 | 71,535 | quotes and escapes inside values, header lines, many files git rejects |
| go-git v5.19.4 | 97,382 | line feeds kept in continued values, BOM, `[a.b]`, valueless variables |

The corpus is built to be hostile (every value up to 5 bytes over the
grammar's byte classes, mutated files), so these counts measure coverage,
not how often a real file is affected. The everyday shapes, with git 2.43
as the reference (`=` means the same as git):

| file | git | libgit2 | gix | dulwich | GitPython | go-git |
|---|---|---|---|---|---|---|
| `[alias]`<br>`lg = log --oneline \`<br>*(empty line)*<br>`[user]`<br>`name = Ada` | `alias.lg="log --oneline "`, `user.name=Ada` | `alias.lg="log --oneline [user]"`, **`alias.name=Ada`, no `user.name`** | = | `lg` loses its trailing blank | `lg` loses its trailing blank | `lg` ends in a line feed |
| `st = status \`<br>`# short form`<br>`co = checkout` | `st="status "`, `co` | **`st="status \tco = checkout"`, no `co`** | = | `st` loses its trailing blank | `st` loses its trailing blank | `st` ends in a line feed |
| `sshCommand = \`<br>`ssh -i key` | `ssh -i key` | `\t\tssh -i key` | = | = | = | `\n\t\tssh -i key` |
| `lg = log \` at the end of the file | `log ` | = | = | **variable missing** | = | `log \n` |
| `directory = "C:\\work\\" # trusted` | `C:\work\` | **`C:\work\ # trusted`** | = | = | = | = |
| UTF-8 BOM, then `[user]` | read | = | = | = | = | **file rejected** |
| `[remote.origin]` | `remote.origin.url` | = | = | = | = | **file rejected** |
| `[core]`<br>`bare` | true | = | = | = | = | `""` (false) |
| `[remote<TAB>"origin"]` | read | = | = | **file rejected** | = | = |
| `[user] name = Ada` | `user.name=Ada` | = | = | = | **missing** | **file rejected** |
| `editor = vim ; was C:\tools\`<br>`pager = less` | `editor=vim`, `pager=less` | = | = | **no `pager`** | = | = |
| `todo = grep -n "TODO"` | `grep -n TODO` | = | = | = | `grep -n "TODO"` | = |
| `cols = log --format=%h\t%s` | tab | = | = | = | `\t` kept | = |

Escaped quotes in quoted aliases, `;`/`#` comments, quoted `;`, repeated
keys, CRLF files with blank lines, empty and quoted values: all five agree
with git. Scenario files, the harness (Rust for libgit2 and gix-config,
Python for dulwich and GitPython, Go for go-git) and the full log:
`research/gitconfig/thirdparty/readers/` (`run.sh` → `LOG.txt`,
`REPORT.txt` with the shortest examples of every class).

### 8a. libgit2 joins a continuation across empty and comment lines

`parse_multiline_variable` (`src/libgit2/config_parse.c`) reads the line
after a trailing backslash, strips comments, and when nothing is left
("If it was just a comment, pretend it didn't exist") goes on to the next
line. git ends the value at an empty line. So a stray backslash before a
blank line moves every variable of the next section into the previous one:
in the first row above, a program reading `user.name` through libgit2 gets
nothing, and gets `alias.name` instead (2,926 of the corpus files libgit2
reads differently are of this kind). The same function keeps the next
line's indentation when the value starts on it (376 files).

`strip_comments` decides whether `#`/`;` is inside quotes by counting `"`
not preceded by a backslash, without checking whether that backslash is
itself escaped: after `"C:\\work\\"` the quote still looks open, so the
comment becomes part of the value (85 files; with a quoted `;` after
`\\"`, the value is cut short instead). libgit2 also treats `\v` and `\f`
as blanks and reads more than 12,000 of the files git rejects (variable
names starting with a digit, unterminated quotes, `name ;comment`). Both functions are
unchanged on libgit2's main branch as of 2026-12-09.

### 8b. gix-config agrees except in three corners

Over the whole corpus gix-config 0.63.0 differs from git only on variables
before the first section header (git lists them; gix keeps them as front
matter that no lookup reaches), on a carriage return not followed by a line
feed (git treats it as a blank; gix rejects the file), and on `\v`/`\f`.

### 8c. dulwich, GitPython, go-git

- dulwich takes a backslash at the end of an inline comment for a
  continuation, so the next line disappears into the comment
  (`editor = vim ; was C:\tools\` followed by `pager = less`: no
  `core.pager`). It also drops a variable continued onto the end of the
  file, rejects the whole file when a tab or several blanks separate the
  section name from its subsection, or when two headers share a line,
  keeps the case of `[a.B]` subsections (git lower-cases them), and
  collapses blanks inside continued values.
- GitPython keeps double quotes that do not enclose the whole value and
  backslash escapes outside quotes, drops a variable on its header's line,
  takes a comment after a header for part of the section name, keeps
  backslashes in subsections, and raises on bytes that are not UTF-8. It
  reads more than 27,000 of the files git rejects.
- go-git keeps the line feed in continued values (§4), rejects a file that
  starts with a byte order mark (which Windows editors write), rejects
  `[section.subsection]` headers, reads a valueless variable as `""`
  (false), and rejects a variable on its header's line.

### 8d. What `gitconfig lint` does with this

`write::write_portable` (CLI `gitconfig portable`) goes the other way:
it writes entries in the one form all five read as git does, and refuses,
with the reason, what has no such form (README, "Writing a config every
library reads the same"). On the corpus, all five libraries read every one
of its 30,462 distinct outputs as git does.

Each of these has a `lint` finding (`ContinuationGap`, `BackslashQuote`,
`HeaderLineVariable`, `HeaderComment`, `UnusualHeader`, `SubsectionEscape`,
`Valueless`, `ControlWhitespace`, `NotUtf8`, next to the existing
`LineContinuation`, `QuotedOrEscaped`, `ByteOrderMark`,
`DottedSubsection`, `NoSection`, `LoneCarriageReturn`). On the corpus,
every file that one of the five libraries reads differently from git gets
at least one finding: 48,972 files that git reads, and 43,910 that git
rejects (which `lint` rejects too). `tests/readers.rs` checks this against
the recorded set (`tests/data/readers-divergent.txt`, which `run.sh`
reproduces byte for byte), so a lint that stops flagging one of them fails
`make verify`. None of this has been reported upstream.

## 9. Colors: one `#rgb` stops `git status` on git 2.45 and older

git 2.46 added the short `#rgb` form to color values (`#f80` for
`#ff8800`). Older git rejects it, and a color git rejects is not skipped:
the config callback fails, so every command that reads that key dies.
With git 2.43:

```sh
git init -q r && cd r && git commit -q --allow-empty -m x
git config color.diff.meta '#f80'
git status     # error: invalid color value: #f80
               # fatal: bad config variable 'color.diff.meta' in file '.git/config' at line 7
               # exit 128; so do log, diff, show, commit, stash list
git branch     # exit 0: it does not read color.diff.*
```

Put in a shared `~/.gitconfig` (dotfiles, a team bootstrap script), it
works on a laptop with git 2.46+ and breaks `git status` on a server or CI
image with an older git (Ubuntu 24.04 and Debian 12 ship 2.43 and 2.39).
The same happens to any other value git does not read as a color, such as
a misspelt attribute (`bold underline`; git's attribute is `ul`) or
attributes in capitals (`Bold`: names are case-insensitive, attributes
are not).

One section is stricter still. Unknown slots are ignored everywhere
(`color.diff.typo` does nothing) except under `color.grep`, where
`grep_config` returns -1 for a slot it does not know, before looking at
the value. `grep_config` is also the config callback of `git log`, `show`,
`whatchanged` and `format-patch`, so a misspelt slot stops them:

```sh
git -c color.grep.lineNumbers=red log -1   # the slot is lineNumber
# fatal: unable to parse 'color.grep.lineNumbers' from command-line config
# exit 128 (git 2.43; grep.c has the same `if (i < 0) return -1;` in 2.52)
```

And a hex color written by hand is usually not a color at all: `#` starts
a comment outside quotes, so `meta = bold #ff8800` reads as `bold`, and
`meta = #ff8800` as an empty value (no color), without a word from git.
`git config color.diff.meta '#ff8800'` quotes it; an editor does not.

`gitconfig lint` reports all four: `BadColor` (a value git does not read
as a color, or no value, at a key git parses as one), `ShortHexColor`
(`#rgb`, fatal before 2.46), `UnknownGrepColor`, and `CommentedHexColor`
(an unquoted hex color that became a comment). Which keys git parses, and
dies on, comes from git 2.52's sources; `research/gitconfig/color/slots.sh`
runs the command that reads each of the 88 keys with a bad value on git
2.43, and `tests/colors.rs` holds `lint` to that log (every key git died on
is flagged, every key it ignored is not). Keys git reads but does not die
on (`color.transport.*`, `color.remote.*`, `color.blame.repeatedLines`)
are left alone.

`color::parse` (2.46+) and `color::parse_before_2_46` are ports of
`color_parse_mem`; `make verify` replays 38,530 `git config --type=color`
cases against git 2.43 (README), and `research/gitconfig/color` checks the
CLI's `get`/`get-urlmatch --type color` against git byte for byte (6,000
cases, stderr included; `--get-urlmatch` does not die on a bad color, it
prints the key without a value and goes on).

gix-config-value 0.21.2 (gix-config 0.63.0) reads the same 58,058 of
64,091 generated values as git 2.46, including `#rgb`; it differs only in
corners (`research/gitconfig/color/LOG.txt`): it splits words on any
Unicode white space (vertical tab, form feed, no-break space), which git
does not, it rejects `-0` and `-01`, which git's `strtol` reads as 0 and
-1, and it rejects a value with a NUL where git stops reading at the NUL.

## 10. Typed values: one typo stops every command, and documented values abort `git merge`

git reads most settings through `git_config_bool`, `git_config_int` and
`git_config_ulong`, which die on a value they cannot parse. For the keys in
`core.*` and a few others, that is every command:

```sh
printf '[core]\n\tfileMode = flase\n' >> .git/config
git status        # fatal: bad boolean config value 'flase' for 'core.filemode'
git log; git add  # the same; only `git --version` and `git help` still run
```

`research/gitconfig/typed` measures this. From git 2.52's sources it takes
the 215 keys read with one of those parsers (with the words some of them
accept first: `core.autocrlf = input`, `format.thread = deep`, ...), runs
50 everyday commands on git 2.43 with each key set to `nonsense`, and
finds 149 keys that at least one command reads; 33 of them stop
`git rev-parse` and nearly everything else. It then probes each of the 149
with 43 values (the boolean words in several cases, numbers with `k`/`m`/`g`
units, octal and hex, out of range for `int` and for 64 bits, a trailing
blank, no value, and words other keys accept), and the 48 keys read as
numbers with 31 more numbers from -1000 to 2^31-1, to find the range
checks git makes after parsing (`core.compression` -1 to 9, `core.abbrev`
4 to 40, `pack.indexVersion` up to 2, no negative `diff.context`,
`fetch.parallel`, `grep.threads`, `pack.threads`, `merge.summary`).
`lint` predicts every one of the 7,771 verdicts (`tests/typed.rs`): 3,676
values the parser rejects (`BadValue`), 181 numbers refused after parsing
(`OutOfRange`), 47 aborts (`MergeAbort`, below), and no finding on any
value git takes.

The same run on a git 2.52.0 built from source reaches 156 keys (7 that no
battery command reads on 2.43, such as `fetch.all`, `pull.autoStash` and
`stash.index`; `help.autocorrect` is left out, see `run.sh`) and 8,072
verdicts, and `lint` predicts them too, with two differences that it
resolves toward the older git. 2.52 has no upper bound for `core.abbrev`,
while 2.43 refuses anything above 40, so `core.abbrev = 64` (the SHA-256
length) in a shared `~/.gitconfig` stops every command on the older git.
And a negative `core.maxTreeDepth` no longer aborts `cherry-pick` in 2.52;
every tree walk still fails.

The probes also found git aborting on its own assertions. The
documentation of `merge.verbosity` says "Level 5 and above outputs
debugging information", but merge-ort.c reads the value without a range
check and asserts `opt->verbosity >= 0 && opt->verbosity <= 5` when a
merge starts; it asserts `opt->rename_limit >= -1` on `diff.renameLimit`
and `merge.renameLimit` the same way:

```sh
git -c merge.verbosity=6 merge main
# git: merge-ort.c:4987: merge_start: Assertion `opt->verbosity >= 0 && opt->verbosity <= 5' failed.
git -c merge.renameLimit=-2 merge main
# git: merge-ort.c:4969: merge_start: Assertion `opt->rename_limit >= -1' failed.
# exit 134 both times, and .git/index.lock stays behind: the next
# `git add`, `commit` or `merge` fails until it is removed by hand
```

`git merge`, `pull`, `rebase` (which also leaves `.git/rebase-merge`),
`cherry-pick` and `revert` abort this way on 2.43, from the config or, for
the verbosity, from `GIT_MERGE_VERBOSITY`; a v2.52.0 built from source
aborts at the lines quoted above. On 2.43 a negative `core.maxTreeDepth`
also aborts `cherry-pick` (the failed tree walk reaches
`assert(opt->priv == NULL)` in `merge_switch_to_result`); 2.52.0 fails
cleanly there. `lint` reports all of these as `MergeAbort`. Not reported
upstream.

## 11. Settings git ignores without a word

Section 10 is about values git dies on. The opposite failure is quieter: a
setting git never applies, with no warning, so the user believes it is in
effect.

**Misspelt keys.** git reads the keys it knows and skips every other one.
`user.mail`, `core.excludesFiles` (for `core.excludesFile`),
`remote.origin.ulr` or `[color "Diff"]` (git compares the subsection
case-sensitively: `[color "diff"]` and `[color.Diff]`, whose subsection the
parser lower-cases, both work) are accepted and do nothing.
`research/gitconfig/keys` collects the keys git knows: `git help --config`
on 2.43 and on a 2.52.0 build (971 keys in 2.52.0, with placeholders such as
`remote.<name>.url`) plus the keys the 2.52.0 C, shell and Perl sources
read (string literals, `section.%s.name` formats, the names compared after
`parse_config_key`). `lint` reports a key that is none of these but one or
two edits from a documented one as `UnknownKey`, and `lint::suggest` names
the key it misses. To check that these are ignored rather than merely
undocumented, `ignored.py` takes every key from section 10 that kills a
command when set to `nonsense`, and every color slot that does, misspells
each in up to six ways, and runs the same command with the misspelling set
to `nonsense`: git 2.43 ignores all 820 misspellings of 200 keys that lint
reports, git 2.52.0 all 847 of 207 keys, while dying on every original
(`tests/keys.rs`). Over every documented key, dropping or swapping its last
letters gives 1,743 misspellings lint reports, 1,739 of them with the key
itself as the suggestion. One exception, measured the same way: an unknown
`color.grep.<slot>` is not ignored, `git log` dies on it (section 9), so
lint reports `UnknownGrepColor` there instead.

**`includeIf` conditions.** git knows exactly four prefixes, `gitdir:`,
`gitdir/i:`, `onbranch:` and `hasconfig:remote.*.url:`, compared
case-sensitively. Anything else is false, silently: `GitDir:`, `gitdir :`,
`onBranch:`, `hasconfig:remote.origin.url:`. And a `gitdir:` pattern is
matched against the repository's git directory, which for a repository
with a work tree ends in `/.git`, with only two rewrites (`**/` before a
relative pattern, `**` after a trailing `/`). So:

```ini
[includeIf "gitdir:~/work"]          # matches only a git dir named work: nothing
[includeIf "gitdir:~/work/proj"]     # the same: proj/.git is not proj
[includeIf "gitdir:~/work/proj/.git/"]  # becomes .git/**: inside .git only
[includeIf "gitdir:~/work//proj/"]   # not normalized: never matches
[includeIf "gitdir: ~/work/"]        # the blank is part of the pattern
[includeIf "gitdir:$HOME/work/"]     # no variables
[includeIf "gitdir:~/work/"]         # what was meant: every repository below
```

`research/gitconfig/includeif/probe.sh` puts each of 545 conditions (63
path shapes under 8 spellings of `gitdir:`, and `onbranch:`/`hasconfig:`
variants) into `~/.gitconfig` and asks five repositories (three with a work
tree, two bare) whether they see the included file; git 2.43 and 2.52.0
answer identically. `lint` reports 337 conditions as `UnknownCondition` and
106 patterns as `GitdirPattern`; none of the former included anything and
none of the latter included anything in a repository with a work tree
(`tests/includeif.rs`). Bare repositories named `*.git` are left alone, since
`gitdir:/srv/git/project.git` is how one names them.

**Missing include files.** git skips an `include.path` whose file does not
exist, by design (an optional `~/.gitconfig.local`). `gitconfig doctor
--all` lists those it met, from `include::Loaded::missing`.

## 12. Words: `push.default = currnet` stops every command

Section 10 covered the keys git reads as booleans and numbers. Many other
keys take one of a few words, and git checks those too, often for every
command: `push.default` is read by git's default configuration callback, so

```sh
git config push.default currnet
git status   # fatal: malformed value for push.default: currnet
git log      # the same, and so is nearly every other command
```

`research/gitconfig/enums` measures which keys behave like this and what
they accept. `battery.py` sets each of 528 documented keys that are neither
booleans nor numbers (section 10) nor colors to `nonsense` in 50 everyday
commands: on git 2.43, 186 make some command die, 212 on a 2.52.0 build.
Besides word-valued keys, that finds booleans section 10's extraction did
not see because git reads them through tables: every `advice.*` key (39
of them on 2.43, 47 on 2.52.0)
(`advice.detachedHead = flase` stops every command), `core.commitGraph`,
`index.sparse`, `remote.<name>.prune`. `probe.py` then tries, at each such
key, the words of its documentation, git's boolean words, numbers, the
shapes open-ended values take (`format:%h`, `-refname`, `2.weeks.ago`, a
single character), made-up words, upper-case and capitalized forms, lists
joined by `,` and by a blank, and the string literals within 40 lines of
every accepted word in the 2.52.0 sources, until no new word is accepted.
That last step finds values the documentation lists elsewhere:
`diff.colorMoved = zebra` and `dimmed_zebra`, every `log.diffMerges` mode.

`gen.py` keeps the 183 keys whose values form a list of words, skipping 31
that take paths, commands, URLs, refs, dates, sort keys or numbers (the
skip list and the reason for each are printed). `lint` reports any other value
at those keys as `BadValue` and agrees with git on every probe of every
kept key on both releases (`tests/choices.rs`); `lint::suggest_value`
offers the closest word (`currnet` → `current`, `zdiff` → `zdiff3`,
`flase` → `false`), and the CLI prints it. Case matters for some keys and
not others, as measured: `push.default = Simple` stops git,
`diff.algorithm = Histogram` does not.

The two releases disagree on a few keys, and lint reports what either one
dies on (the policy of section 10). Two of them are worth knowing before an
upgrade or a downgrade:

```sh
git config status.showUntrackedFiles true
git status   # git 2.43: error: Invalid untracked files mode 'true'
             # git 2.52.0 reads it as "normal"
git config pack.allowPackReuse 1
git push     # git 2.52.0: fatal: invalid pack.allowPackReuse value: '1'
git gc       # the same, from git repack; git 2.43 reads 1 as true
```

`pack.allowPackReuse` was a boolean, and git reads `1` and `0` as booleans
everywhere else; since it also takes `single` and `multi`, git parses it
with the function that knows only the words (`git_parse_maybe_bool_text`),
so a config that worked on 2.43 stops `push`, `gc` and `repack` on 2.52.0.
It is the only key of the 183 that takes git's boolean words but not `1`.

## 13. Aliases git never runs, `onbranch:refs/heads/main`, `[http "github.com"]`

Three more kinds of settings git ignores without a word (section 11).

**An alias named after a git command.** git looks for a built-in command
first, then for a `git-NAME` program in its exec path and on `PATH`, and
only then for `alias.NAME`:

```sh
git config alias.status 'status -sb'
git status        # the long format: git never reads alias.status
```

`research/gitconfig/aliases/probe.py` sets `alias.NAME = !echo ALIAS` for
every built-in command, every program `git --list-cmds=main,others`
lists, git's deprecated commands and ten everyday alias names (`st`, `co`,
`lg`, ...), and runs `git NAME`. On git 2.43 and a 2.52.0 build, every
built-in command wins over its alias (140 and 144 commands), and so does
every program in the exec path or on `PATH` (`git lfs` runs git-lfs);
every everyday name runs its alias. There are two exceptions on 2.52.0:
`whatchanged` and `pack-redundant` are deprecated there, and git runs an
alias of that name so that people can keep using the name (2.43 does not).
Six built-in commands are newer than 2.43: `backfill`, `diff-pairs`,
`last-modified`, `refs`, `replay` and `repo`. An alias named `repo` or
`refs` works on 2.43 and stops working silently on upgrade.

`lint` reports an alias named after a built-in command (`gen.py` writes
the list, with the release that has each) as `ShadowedAlias`, and the CLI
says which release has the command. `doctor` also looks for a `git-NAME`
program: in `$GIT_EXEC_PATH`, else in `libexec/git-core` or `lib/git-core`
next to the `git` on `PATH` and the usual install locations, then on
`PATH`.

**An `onbranch:` pattern written as a ref.** git matches the pattern
against the short name of the checked-out branch, with `**` added after a
trailing `/`:

```ini
[includeIf "onbranch:refs/heads/main"]   # matches a branch named refs/heads/main
	path = main.inc
[includeIf "onbranch:main"]              # what was meant
	path = main.inc
```

`research/gitconfig/includeif/onbranch.py` checks out 14 branch names
(`main`, `Main`, `feature/login`, `heads/main`, `refs/heads/main`, ...)
under 65 patterns. The records of git 2.43 and 2.52.0 are identical. lint
reports 21 patterns as `OnbranchPattern`:
- patterns that start with `refs/`, which match only a branch whose own name starts with `refs/`, as `git branch refs/heads/x` makes;
- patterns that match nothing: empty, a leading `/`, `//`, a `.` or `..` component, a blank (`onbranch: main`), `~`, `^` or `:`.

None of them included its file on an ordinary branch.
The records also show what lint cannot report, because some branch might
match: `onbranch:feature` does not match `feature/login` (`feature/`
does), and `feat*` does not cross the `/`.

**An `http.<url>.*` section without a scheme.** git applies
`http.<url>.*` only when `<url>` normalizes as a URL. Otherwise the
section matches nothing, and unlike `credential.<url>.*` there is no
fallback that accepts a bare host:

```ini
[http "github.com"]          # applies to nothing
	sslVerify = false
[http "https://github.com"]  # what was meant
	sslVerify = false
```

`git config --get-urlmatch http https://github.com/x` prints nothing for
the first section on both releases. `lint` already reported such sections
as `IgnoredUrlSection`; the CLI now gives git's reason and the `https://`
spelling when that one parses.

## 14. Paths that name nothing, and `:(optional)` crashing git 2.52.0

git reads some keys as paths (`git_config_pathname`: `~/`, `~user/` and
`%(prefix)/` expanded). When the path does not exist, it either ignores
the setting without a word or the command that reads it dies, and which
one depends on the key:

```sh
git config --global blame.ignoreRevsFile .git-blame-ignore-revs
git blame README    # in a repository without that file:
                    # fatal: could not open object name list: .git-blame-ignore-revs
git config --global core.hooksPath ~/.githooks   # a directory that is gone
git commit          # runs no hooks at all, not even .git/hooks, and says nothing
```

`research/gitconfig/paths/probe.py` runs the command that reads each key
four ways: with the key unset, set to a path that exists and changes the
output (a control that proves the command reads the key), set to a path
that does not exist, and set to such a path behind `:(optional)` and under
`~no-such-user/`. The records of git 2.43 and 2.52.0 agree on everything
except `:(optional)`:

- Ignored without a word: `core.excludesFile`, `core.attributesFile`,
  `mailmap.file`, and `core.hooksPath`, which then also skips the
  repository's `.git/hooks`.
- The command dies: `blame.ignoreRevsFile` (`git blame`),
  `commit.template` (`git commit` without `-m`; with `-m` git does not
  read it), `diff.orderFile` (`git diff`), `format.signatureFile`
  (`git format-patch`), `fsck.skipList` (`git fsck`).
- A warning: `init.templateDir` and a `core.fsmonitor` hook path. These are
  not reported.
- A relative path is taken from the top of the work tree, from any
  subdirectory.
- `~no-such-user/file` stops every command that reads the key: git cannot
  expand it.

git 2.52.0 added `:(optional)`: a path that does not exist is then as if
the key were unset. The release notes name `blame.ignoreRevsFile` as the
use case, but git 2.52.0 crashes there and at `fsck.skipList` when the
file is missing:

```sh
git -c 'blame.ignoreRevsFile=:(optional).git-blame-ignore-revs' blame README
munmap_chunk(): invalid pointer          # Aborted (exit 134)
git -c 'fsck.skipList=:(optional)/no/such/file' fsck   # Segmentation fault
```

When the path is missing, `git_config_pathname` returns success without
setting the result, and both callers then use and free an uninitialized
pointer. `commit.template`, `diff.orderFile` and
`format.signatureFile` work, because their results start out NULL.
This is public: it was reported and analysed on the git mailing list in
November 2025 (`git config get --type=path` crashes the same way). git
2.51 and older take the prefix for part of the path, so they never find
the file.

`lint` reports a `:(optional)` value at any of these keys as
`OptionalPath`, with what goes wrong where. `doctor` resolves every such
key the way git does, from the top of the current repository. It counts
only the value git uses: the last one, or for `blame.ignoreRevsFile`,
which collects a list, every one after the last empty value. It reports
a path that names nothing as `MissingPath` when the command dies and as
`IgnoredPath` when git ignores it. Where `:(optional)` works on 2.52, it
suggests the prefix. `tests/paths.rs` holds `lint::path_key` to the
records.

## 15. Refspecs: a missing `/*` stops `git status`

git parses every `remote.<name>.fetch` and `remote.<name>.push` refspec of
every remote when it reads the remote configuration, and dies on the first
one it cannot parse. That happens in `git status`, which reads the
upstream branch's remote, not only in `fetch` and `push`:

```sh
git config remote.origin.fetch '+refs/heads/*:refs/remotes/origin'
git status   # fatal: invalid refspec '+refs/heads/*:refs/remotes/origin'
git branch -vv; git fetch; git push      # the same
git log      # works: it does not read remotes
```

`research/gitconfig/refspecs/probe.py` runs `git -c
remote.origin.KIND=SPEC status` in a repository whose branch tracks
`origin`, for each of 6,446 refspecs as a fetch and as a push refspec:
- every string up to 4 characters over `a * : + ^ / . @`;
- 25 refspecs people write: the defaults, tags, pull requests, negative ones, object names, `HEAD`, `@`, `:`;
- up to 3,000 mutations of those (120 each): a blank, `~`, `^`, `:`, `?`, `*`, `[`, `\`, `..`, `@{`, `//`, `.lock` or a control character inserted, or a character dropped or doubled.

git 2.43 and 2.52.0 refuse the same 9,612 of the 12,892.
lint's port of `parse_refspec` (refspec.c) and `check_refname_format`
(refs.c), in `src/lint/refspec.rs`, agrees with both on every one. The
rules are:
- a pattern needs a `*` on both sides, except a fetch's negative `^` refspec and a push without a destination;
- each side has at most one `*`;
- a fetch's source may be empty (`HEAD`) or a 40-digit object name;
- a fetch's empty destination means "do not store", while a push's empty destination is an error;
- `:` alone pushes matching refs;
- every side that is a ref name follows `git check-ref-format`.

`lint` reports such a value as `BadValue`. `lint::suggest_refspec` offers
a refspec close to it that git parses: blanks removed, or `/*` added to
the side of a pattern that lacks it. It finds one for 522 of the refused
refspecs.

## 16. Commands that are not installed: `core.pager = delta` stops `git log` on 2.52.0

Dotfiles move between machines, and with them settings that name
programs: an editor, a pager, a signing program, a diff text converter,
the git-lfs filters. `research/gitconfig/commands/probe.py` runs the git
command that uses each such key three times: with a control script that
proves git runs it, with a command that does not exist, and with that
command plus an argument (which git hands to `sh -c`). Pagers run on a
pseudo-terminal, because git starts a pager only for one. Results on git
2.43 and 2.52.0:

- **The command dies:** `core.editor` (`git commit` without `-m`),
  `sequence.editor` (`git rebase -i`), `gpg.program` (signing),
  `diff.external` and `diff.<driver>.textconv` (`git diff`), and a
  filter's `clean`, `smudge` or `process` when `filter.<driver>.required`
  is set (`git add`, `checkout`). §25 adds twelve more keys. That last case is what `git lfs install`
  writes: without git-lfs, `git add` and `git checkout` of every LFS file
  die with "fatal: the remote end hung up unexpectedly".
- **`core.pager` and `pager.<command>` changed:**
  - git 2.43 prints "cannot run" and shows the output unpaged;
  - git 2.52.0 dies ("fatal: unable to execute pager"), so `core.pager = delta` without delta stops `git log`, `diff` and `show` on a terminal after an upgrade;
  - in the shell form (`delta --dark`) both releases show nothing but the shell's "not found".
- **A warning only:** `credential.helper` (git says the helper "is not a
  git command" and asks for the password), and a filter that is not
  required. These are not reported here; §24 reports missing helpers
  with git's own message.

`doctor` reports a key whose command is not on `PATH` (or in git's exec
path) as `MissingCommand`, with what goes wrong. It counts only the value
git uses, and skips a key when an environment variable takes precedence
(`GIT_EDITOR`, `GIT_SEQUENCE_EDITOR`, `GIT_PAGER`, `GIT_EXTERNAL_DIFF`),
filters that are not required, and boolean `pager.<command>` values.
`lint::command_program` finds the program the way git does: the whole
value when it has none of git's shell characters, else the first word.
It gives up on quotes, variables, assignments and shell builtins.

## 17. A key with no `=`: 21 keys crash git 2.52.0, 106 crash git 2.43

A line with a name and no `=` is a valueless variable. To a boolean it
is `true`; to everything else git hands the callback a NULL value, which
the callback must check. Some do not, and git dies of SIGSEGV.
`research/gitconfig/valueless/probe.py` writes each of the 1,173 keys
git documents or its sources name (`research/gitconfig/keys`) with no
value to the global config of a fresh fixture (a clone with an origin,
a side branch, an alternate, a remote group, a modified file), fills
placeholders with names the fixture uses (`remote.<name>` is
`remote.origin`), and runs 52 commands. A crash is git, or a child it
starts, dying of a signal.

```sh
git init -q r && cd r && git commit -q --allow-empty -m one
git remote add origin /nonexistent
printf '[remote "origin"]\n\tfollowRemoteHEAD\n' >> .git/config
git status; echo $?   # git 2.52.0: Segmentation fault, 139
```

**git 2.52.0: 21 keys.**

- `remote.<name>.tagOpt` and `remote.<name>.followRemoteHEAD` (new in
  2.48): `git status`, `branch`, `remote`, `fetch`, `pull`, `push`,
  `switch`, `clone`, `ls-remote`, 14 of the 52 commands.
- `grep.patternType`: `git log`, `show`, `grep`, `format-patch`.
- `core.alternateRefsCommand`, `core.alternateRefsPrefixes`: `git fetch`,
  `pull` and `push` in a repository with an alternate.
- `safe.bareRepository`: every command in a bare repository git finds
  (the check runs during discovery).
- `branch.<name>.mergeOptions` (`git merge`, `pull`),
  `rebase.missingCommitsCheck` (`git rebase -i`), `remotes.<group>`
  (`git fetch --multiple <group>`), `bitmapPseudoMerge.<name>.pattern`
  (`git repack -adb`), `color.blame.repeatedLines` and
  `highlightRecent` (`git blame`).
- `color.diff.{context,frag,new,old,plain}` and
  `color.interactive.{error,header,help,prompt}`: `git add -p` and
  `add -i` with color. Other commands that read these die with "missing
  value" (§9's `BadColor`).

**git 2.43 (Ubuntu 24.04's git): 106 keys**, the 19 above that it has,
and 87 that git 2.44 or later fixed: every `trace2.*` key in the system or global config crashes every
command (`git version` included; `-c` does not, trace2 reads only those
files); `core.notesRef`, `core.checkStat`, `core.createObject` and
`core.checkRoundtripEncoding` crash 49 of the 52 commands;
`diff.dirstat`, `diff.wsErrorHighlight`, `diff.ignoreSubmodules`,
`diff.colorMovedWS` and `diff.submodule` crash `status`, `log`, `diff`,
`commit` and `merge`; `log.diffMerges` crashes `log`, `show` and
`format-patch`; 58 `fsck.<msg-id>` keys
crash `git fsck`; four `trailer` keys, `clone.defaultRemoteName`,
`blame.coloring`, `uploadpack.blobPackfileUri` and `notes.rewriteRef`
(`git pull --rebase`) crash the command that reads them.
`research/gitconfig/valueless/fixed.py` ran the same commands on git
2.52.0 for these: it dies with "missing value for" 86 of them and
ignores `notes.rewriteRef`.

A gitgitgadget pull request (gitgitgadget/git#2297, November 2026,
closed) lists most of the 2.52.0 keys, and git's master branch (read on
2026-12-09) now checks for a missing value at `safe.bareRepository`,
`grep.patternType`, `remote.<name>.tagOpt`, `color.blame.*`,
`branch.<name>.mergeOptions`, `remotes.<group>`,
`rebase.missingCommitsCheck` and `bitmapPseudoMerge.<name>.pattern`.
`remote.<name>.followRemoteHEAD` is not in that list, and master's
`remote.c` still compares its value with `strcmp` unchecked. Not
reported upstream from here.

`lint` reports these keys with no value as `ValuelessCrash`
(`lint::valueless_crash`), with the commands each release crashes in and,
for keys only git 2.43 crashes on, what 2.52.0 does instead;
`tests/valueless.rs` holds it to the records and checks that no key is
reported once it has a value.

## 18. Keys in the wrong file: `safe.directory` in a repository's config, `core.worktree` in `~/.gitconfig`

Most keys mean the same in any of git's config files. A few do not: git
reads them only from some files and ignores them elsewhere, without a
word. `research/gitconfig/scopes/probe.py` sets each such key in one
place at a time (the system, global, repository and worktree config, a
file each of them includes, `git -c`, `GIT_CONFIG_COUNT`) and runs a
command whose result shows whether git used it, with an ordinary key
(`core.abbrev`, used everywhere) for comparison. Results, the same on git
2.43 and 2.52.0 but for one key:

| key | git reads it from | ignored in |
|---|---|---|
| `safe.directory`, `safe.bareRepository` | system and global config and their includes, `git -c`, `GIT_CONFIG_COUNT` | the repository's config, `config.worktree`, their includes |
| `init.templateDir` | the same | the same on 2.52.0; git 2.43 read the repository's config when `git init` ran again in it |
| `uploadpack.packObjectsHook` | system and global config and their includes | the repository's config; `git -c` on `git clone` too (it does not reach the upload-pack the clone starts) |
| `trace2.*` | system and global config and their includes | everything else, `git -c` included: git reads them before it finds the repository |
| `core.bare`, `core.worktree` | the repository's own `config` and `config.worktree` | system and global config, every included file, `git -c` |
| `core.repositoryFormatVersion`, `extensions.*` | the repository's own `config` | everything else, `config.worktree` and included files too |

The first group is git's "protected" configuration: a repository cannot
vouch for itself, so `git config safe.directory /path` run inside it (no
`--global`) does nothing. The last two read the repository's format from
its own file only: `core.worktree` in a file the repository's config
includes is never used, and `extensions.objectFormat = sha256` in
`~/.gitconfig` does not make new repositories SHA-256 (measured;
`init.defaultObjectFormat = sha256` does on git 2.52.0, and git 2.43
does not know it).

`doctor`, which knows which file is which (`StdEnv::config_scopes`, and
`include::Located::root` and `included` for each entry), reports such a
key as `WrongScope` (silently ignored), with where git reads it
(`lint::scoped_key`); `tests/scopes.rs` holds the table to the records.

## 19. `insteadOf`: an empty prefix rewrites every URL, and a repository cannot take back a global rule

`url.<base>.insteadOf = <prefix>` makes git fetch from `<base><rest>`
whatever URL starts with `<prefix>`; `pushInsteadOf` does the same for
pushes. `research/gitconfig/insteadof/probe.py` wrote 20,000 random cases
(up to four rules over 7 bases and 17 prefixes, the empty one included,
and a remote with up to two `url` and two `pushurl` lines) and recorded
`git remote get-url --all`, `git remote get-url --push --all` and
`git ls-remote --get-url`, on git 2.43 and 2.52.0. `gitconfig::remote`
reproduces all 120,000 answers. git's rules:

- The longest matching prefix wins, compared byte for byte (`HTTPS://`
  does not match `https://`). A URL is rewritten once.
- Equal prefixes go to the base git met first, whatever the order of the
  lines: in
  `[url "A:"] insteadOf = x`, `[url "B:"] insteadOf = https://`,
  `[url "A:"] insteadOf = https://`, `A:` wins. So a repository's config
  cannot take back `[url "git@github.com:"] insteadOf =
  https://github.com/` from `~/.gitconfig` with
  `[url "https://github.com/"] insteadOf = https://github.com/`: the
  global base comes first, and git keeps using SSH.
- An empty prefix matches every URL: `[url "git@github.com:"] insteadOf
  =` makes `git clone https://gitlab.com/o/r` fetch from
  `git@github.com:https://gitlab.com/o/r`. In the records, git rewrote
  the URL in 1,449 of the 1,469 cases with such a rule (in the rest a
  longer prefix mapped it back to itself).
- Push URLs: the `pushurl` lines rewritten with `insteadOf`; without
  them, each `url` rewritten with `pushInsteadOf` if a prefix matches,
  else with `insteadOf`. A remote with no `url` takes its name for one.
- An empty `url` or `pushurl` value clears the list before it on git
  2.52.0; git 2.43 keeps it as a URL (git's "remote: allow resetting url
  list", 2024).
- `insteadOf`, `pushInsteadOf`, `url` or `pushurl` with no `=` stops
  `git fetch`, `push` and `remote` ("missing value").

`lint` reports an empty prefix under a non-empty base as
`RewritesEveryUrl` (breaks) and a rule another base's equal prefix
shadows as `ShadowedInsteadOf` (silently ignored); `doctor` also compares
the rules across files. `gitconfig remote-url [--push] FILE NAME` prints
the URLs git uses. `tests/insteadof.rs` holds `gitconfig::remote` to the
records, and checks that removing a rule lint reports as shadowed changes
nothing git does.

## 20. A key with no `=` that git needs a value for: 345 keys stop git 2.52.0

Most keys that do not crash on a missing value (§17) still need one:
git stops with "error: missing value for 'user.name'" (or "bad numeric
config value ''" for numbers) in every command that reads the key.
`research/gitconfig/valueless/dies.py` runs §17's 52 commands for each of
the 1,173 keys written with no value and keeps the commands whose exit
status changed and whose first error names the key (a changed status for
another reason is what the key does as `true`: `pull.rebase` with no
value rebases). The fixture now fetches from and pushes to its own
upstream (the first run of §17 shared one; rerun, the crashes are the same
keys, and `core.alternateRefs*` also crash `git push`).

- git 2.52.0 stops on 345 keys, git 2.43 on 232 (228 on both). 117 keys
  that crash git 2.43 or that it ignores stop git 2.52.0 instead (every
  `trace2.*` key, `core.checkStat`, `diff.dirstat`, the `fsck.<msg-id>`
  keys, ...); git 2.43 alone stops on `init.defaultBranch`,
  `init.templateDir`, `maintenance.<task>.schedule` and
  `status.showUntrackedFiles`.
- 54 keys stop 40 or more of the 52 commands on git 2.52.0:
  `include.path` and the `trace2.*` keys 50, `user.name`, `user.email`,
  `core.editor`, `core.abbrev`, `core.excludesFile`, `core.attributesFile`,
  `core.whitespace`, `i18n.commitEncoding` and the other keys git's
  default configuration reads 47.
- `diff.renames` with no value is `true` to `git log` and `git diff`
  but stops `git merge` and `git cherry-pick` ("missing value for
  'diff.renames'"), on both releases: merge reads it with a callback of
  its own.
- `url.<base>.insteadOf` and `remote.<name>.url` stop `git status`,
  `branch`, `fetch`, `push` and `remote` (14 commands).
- `push.recurseSubmodules` with no value prints
  "fatal: bad push.recursesubmodules argument: (null)": git passes the
  NULL value to `printf("%s")`, which glibc prints as `(null)` (the C
  standard leaves it undefined).

`lint` reports these as `BadValue` (unless `ValuelessCrash` already
applies), and the CLI says which commands stop, with git's message
(`lint::valueless_dies`). `tests/valueless.rs` checks every key in the
records.

## 21. Credential helpers: every matching section applies, and `[credential "*.example.com"]` matches nothing

git picks the helpers for a URL from `credential.*` and
`credential.<url>.*` (`credential_apply_config` in credential.c).
`research/gitconfig/credential/probe.py` wrote 4,176 configs as the
global config (each of 48 `<url>` patterns alone against 24 URLs, then
3,000 random lists of up to six `helper`, `username`, `useHttpPath` and
other entries, valueless and empty ones included) and ran
`printf 'url=URL\n\n' | git credential fill` with helpers that log what
git sends them, on git 2.43 and 2.52.0. Both answer alike, and
`gitconfig::credential` predicts every helper run, its input lines and
git's final prompt or error, in all 8,352 cases. git's rules:

- Unlike `http.<url>.*`, where the best match wins, every entry whose URL
  matches applies, in config order. Helpers add up:
  `credential.helper = cache` in `~/.gitconfig` and
  `[credential "https://github.com"] helper = manager` run both, cache
  first, for github.com. Only an empty `helper =` clears the list (176
  random cases ran more than one helper). The last `username` wins,
  unless the URL names a user.
- A `<url>` git can normalize matches as for `http.<url>` (scheme, host,
  port, a user name if given, the path as a prefix on a `/` boundary).
  So `[credential "https://example.com/org/repo"]` does not cover
  `https://example.com/org/repo.git`, the form `git clone` URLs usually
  have.
- Any other `<url>` is read as a partial URL and compared field by field,
  byte for byte (the fallback git 2.26 added for `example.com`-style
  keys): `example.com` matches every protocol but neither
  `https://EXAMPLE.COM/x` nor `https://example.com:443/x`;
  `/repo` matches the path `repo` on every host; `repo` is a host name;
  `https://` matches every https URL; and `*.example.com` matches no host
  at all (git compares the `*` as text). `https://exa%6Dple.com` is a
  partial URL too: git's normalizer refuses `%` in host names.
- The user name a partial URL is compared with is the one the request has
  at that point of the config, which an earlier `credential.username`
  sets; a normalized URL pattern only sees the URL's own user name. With
  `credential.username = alice`, `[credential "alice@example.com"]`
  applies to `https://example.com/x` and `[credential
  "https://alice@example.com"]` does not, although git then asks
  "Password for 'https://alice@example.com'" (5 random cases matched a
  partial URL only through `credential.username`).
- The request's path takes part in the matching even though, for http
  and https, git drops it before calling the helpers unless
  `credential.useHttpPath` is true.
- A URL with a user name and a password (`https://u:pw@host/x`) asks no
  helper and reads no `credential` config, not even to die on a bad one.
- A matching entry with no `=` stops git ("missing value for
  'credential.helper'"); an entry for another URL does not.
  `useHttpPath = maybe` stops it ("bad boolean config value").

`gitconfig credential URL [FILE...]` lists the helpers git runs, in
order, with the command each one is (`git credential-cache get`, a `!`
shell snippet), the helpers an empty value cleared, the user name and
whether the path is sent, the prompt git falls back to, and the
`credential.<url>` entries for the same host that do not apply, with the
reason (path, port, scheme, user name, case). Without FILE it reads every
file git reads, as `doctor` does. `lint` reports a `*` without
`scheme://` as `CredentialGlob` (none of the 135 such helpers in the
records ever ran) and now also reports a password in a `credential.<url>`,
`http.<url>` or `url.<base>` header as `PlaintextPassword`.

## 22. cargo picks credential helpers its own way: 153 of 1,196 cases alike

cargo fetches a git dependency over http(s) with libgit2, and asks for a
password with `git2::Cred::credential_helper`, unless
`net.git-fetch-with-cli = true` makes it run git. git2-rs (0.21.0) has
its own `CredentialHelper`, which reads three keys with `get_string` (one
value each, the last): `credential.<URL as written>.helper`,
`credential.<scheme>://<host>.helper`, then `credential.helper`, and runs
them in that order. `research/gitconfig/credential/git2.py` replayed §21's
4,176 cases (and 22 more for IP hosts, repeated keys, paths and ports)
through it with the harness `git2-harness.rs.txt`;
`gitconfig::credential::git2_settings` predicts all 4,198. Leaving out
URLs with a password, git or git2 ran a helper in 1,196 cases, and git2
ran the same helpers with the same input in 153. In 924 it ran none
where git ran some. The differences:

- No URL matching: `[credential "https://example.com/"]` (trailing
  slash), path prefixes such as `[credential "https://example.com/org"]`,
  `https://*.example.com`, partial URLs (`example.com`) and a section
  naming a user (`https://me@example.com`) never apply; a section for the
  exact remote URL string, `.git` and all, does.
- Order: git runs the helpers in config order (a `credential.helper` in
  `~/.gitconfig` before a host's section in the repository); git2 always
  runs the URL's, then the host's, then `credential.helper`. A helper
  that answers stops the rest, so cargo and git can end up with
  different accounts.
- One value per key: `helper = a` and `helper = b` in one section run
  both under git, only `b` under git2.
- When the remote URL has no path (`https://example.com`), the exact key
  and the host key are the same key, and git2 runs that helper twice.
- `credential.username` never reaches the helpers (git2 reads it, then
  `Cred::credential_helper` replaces it with the URL's user name, or
  none). With `useHttpPath`, git2 sends the path as the URL standard
  writes it (`path=` for none, a final `/` kept). It sends `host=` in
  lower case and drops IP addresses altogether (`https://192.168.0.1`
  gets `protocol=https` and no host).
- git2 also differs from git in how sections apply across ports and
  after an empty value; details are held back pending a disclosure
  decision.

`gitconfig credential URL` now ends with the helpers cargo runs when they
are not git's, and says that `net.git-fetch-with-cli = true` makes cargo
use git's.

## 23. Aliases git cannot run: `lg = --no-pager log`, `x = ""`, `y = -c k=v`

Before it runs an alias, git splits its value like a shell would
(`split_cmdline`) and applies the global options at its start
(`handle_options`). `research/gitconfig/aliasdefs/probe.py` ran 147
alias definitions with git 2.43 and 2.52.0 (quoting, each global option
git takes, empty values, recursion, loops, chains, case). git stops
before running any command on 116 of them, alike on both releases except
where noted:

- 18 options change git's environment, and git refuses them at the start
  of an alias: `-P`/`--no-pager`, `--git-dir`, `--work-tree`, `--bare`,
  `-C <dir>`, `--namespace`, `--no-replace-objects`, the `*-pathspecs`
  options, `--no-optional-locks`, `--shallow-file`, `--attr-source`, and
  on 2.52.0 `--no-lazy-fetch` and `--no-advice` (2.43 does not know these
  two: "unknown option", exit 129). `lg = --no-pager log --oneline` stops
  with "alias 'lg' changes environment variables"; `!git --no-pager log
  --oneline` works. `-p`, `-c k=v`, `--config-env` and `--exec-path=<dir>`
  are allowed. `-C ''` is allowed too: it changes nothing.
- An option that takes an argument takes the next word: `y = -c version`
  reads `version` as the `-c` setting and stops with "empty alias for y",
  like `y = -p` does.
- `--exec-path`, `--html-path`, `--man-path`, `--info-path` and
  `--list-cmds=...` print what they print and exit 0: `x = --exec-path
  log` never runs `git log`.
- An empty value, or one that starts with a quoted space (`x = " log"`),
  makes the first word the empty string: "expansion of alias 'x' failed;
  '' is not a git command", exit 1 (not "empty alias"). `--help`, `-h`,
  `--version` and `-v` at the start end the options and are then not a
  command either.
- An unclosed quote or a final backslash: "bad alias.x string: unclosed
  quote". `x = x --flag` and `x = X`: "recursive alias". `x = y`,
  `y = x`: "alias loop detected" (git follows aliases until it reaches a
  built-in command, `x = log`, `log = x` runs `git log`). `x = !`:
  nothing to run.
- Not detected by git, and not probed beyond one run: a `!` alias that
  runs `git <itself>` (`x = !git x`) starts a new git and shell for each
  level until it is killed; in one try about 185 git processes were
  running when the probe's 30-second timeout killed the first.

`lint` reports each alias git stops on as `BadAlias` (breaks), on the
alias's last definition, through any chain of aliases in the file
(`lint::alias_run`, `lint::split_cmdline`); the CLI gives git's message
and, for an environment option, the `!git ...` form.
`tests/aliasdefs.rs` holds `alias_run` to every record, including the
exit status.

## 24. A credential helper that is not installed: an error on every fetch, then the next helper

Dotfiles carry helpers from one machine to another: `helper =
osxkeychain` on Linux, `manager-core` after Git Credential Manager
renamed it, a `!` command whose tool is gone.
`research/gitconfig/credential/missing.sh` (log in `missing.LOG.txt`)
configured each form before a helper that logs itself, on git 2.43 and
2.52.0. git does not stop: it prints `git: 'credential-osxkeychain' is
not a git command. See 'git --help'.` (or the shell's `nosuch-cmd: not
found`, for `!` commands and absolute paths) and asks the next helper.
It does so each time it asks for a password, and again when it stores
or erases one.

`doctor` now reports such helpers as `MissingHelper`, with the message git
prints, looking where git does: built-in helpers (`cache`, `store`), then
`git-credential-<name>` in git's exec path and on `PATH`, and for `!`
commands and absolute paths the program the shell would run.
`gitconfig credential URL` marks them in its list.

## 25. More commands: ssh, proxies, signing, merge drivers, and values git runs without a shell

`research/gitconfig/commands/probe.py` now covers twelve more keys,
with the same control script, missing command and missing command with
an argument, on git 2.43 and 2.52.0. Each run starts from a fresh
repository, because a control that works (a commit, a merge) changes
what the next run sees. Both releases agree:

- **The command dies:**
  - `core.sshCommand`: `ls-remote` over ssh, and so every ssh fetch, pull, push and clone;
  - `core.gitProxy`: git:// URLs;
  - `gpg.openpgp.program`, `gpg.ssh.program`, `gpg.x509.program`: signing in that format;
  - `gpg.ssh.defaultKeyCommand`: ssh signing without `user.signingKey`;
  - `diff.<driver>.command`: `git diff` of the driver's files;
  - `difftool.<tool>.cmd` and `mergetool.<tool>.cmd`: `git difftool`, `git mergetool`;
  - `core.askPass`: `credential fill` with no terminal to fall back to. On a terminal git asks there instead.
- **A conflict instead of a merge:** a missing `merge.<driver>.driver`
  makes `git merge` stop with "CONFLICT (content)" and leave this
  side's version in the file. The shell's "not found" is the only sign
  that the driver never ran.
- **A warning only:** `core.fsmonitor`. git prints "cannot run" and
  exits as the control does.

`doctor` reports the dying keys as `MissingCommand`. Several of them
take an environment variable first: `GIT_SSH_COMMAND`,
`GIT_PROXY_COMMAND`, `GIT_ASKPASS`. `core.gitProxy` is checked for
every value, since each may serve another domain (`proxy for
example.com`; `none` means no proxy). `gpg.ssh.defaultKeyCommand` is
checked only when no `user.signingKey` is set.

The probe also runs each control two more ways: with an argument after
it (`ctl --x`), and as `~/bin/ctl`. This shows how git starts each value.

- **No shell:** git runs the whole value of `gpg.program`,
  `gpg.openpgp.program`, `gpg.ssh.program`, `gpg.x509.program`,
  `core.askPass` and `core.gitProxy` as one program.
  - `gpg.program = gpg2 --batch` looks for a program named `gpg2 --batch`, and signing dies ("cannot exec 'gpg2 --batch'").
  - A path with spaces (`/Applications/GPG Keychain.app/...`) works.
- **Words, no shell:** git splits `gpg.ssh.defaultKeyCommand` into words
  itself, so arguments work but `~` does not.
- **`~` in the gpg programs:** `gpg.program = ~/bin/gpg` runs on git
  2.52.0. On git 2.43 it dies: "cannot exec '~/bin/gpg'", then "gpg
  failed to sign the data".
  - The git 2.51.0 release notes announce it: `gpg.program` became a pathname.
  - The probe shows all three `gpg.*.program` keys changed.
  - Neither release expands `~` in `core.askPass` or `core.gitProxy`.

`lint` reports these as `LiteralProgram` (Breaks).
`lint::literal_program` says which case applies: arguments, with the
program the value starts with, or a `~` that git expands only from a
given release, or never. `lint::CommandKey::launch` records how git
starts each key, and `tests/commands.rs` holds it to the probe's
columns for both releases.

## 26. Signing: `gpg.format = SSH` is fine until the first signed commit

`commit.gpgSign = true` travels in dotfiles to machines that cannot sign:
no gpg, no ssh key configured, a format in the wrong case.
`research/gitconfig/signing/probe.py` runs `git commit` under 26 signing
setups on git 2.43 and 2.52.0, with PATH limited to the programs each
case installs. gpg is real GnuPG with a fresh key in a temporary
`GNUPGHOME`. ssh-keygen is a stand-in that logs its arguments, because
this machine has no OpenSSH. So the ssh cases show what git does, not
what ssh-keygen would do. Both releases agree on every case.

- **`gpg.format` is checked only when git signs.**
  - `gpg.format = shh` leaves `git status`, `log`, `log --show-signature` and an unsigned commit alone.
  - With `commit.gpgSign = true`, every commit dies with "invalid value for 'gpg.format': 'shh'". The comparison is case-sensitive: `SSH` dies the same way.
  - The enum battery (§12) never signs, so it missed this.
- **The default programs:** with no `gpg.program`, signing runs `gpg`
  (openpgp), `gpgsm` (x509) or `ssh-keygen` (ssh). Without the program,
  every commit dies: "cannot run gpg".
- **ssh needs a key:** with `gpg.format = ssh` and neither
  `user.signingKey` nor `gpg.ssh.defaultKeyCommand`, every commit dies:
  "either user.signingkey or gpg.ssh.defaultKeyCommand needs to be
  configured".
  - A literal key (`ssh-ed25519 ...` or `key::...`) goes to ssh-keygen as a temporary file with `-U`.
  - A path is expanded (`~/.ssh/id.pub` becomes `$HOME/.ssh/id.pub`).
  - `defaultKeyCommand`'s output works like a literal key.
- **One openpgp program:** `gpg.program` and `gpg.openpgp.program` set
  the same thing, and the later one wins. A missing `gpg.program`
  before a working `gpg.openpgp.program` is harmless; in the other order,
  signing dies.
- **`tag.gpgSign = true` turns `git tag NAME` into an annotated, signed
  tag.** It opens the editor for a message and dies without gpg, where a
  lightweight tag needs neither.
- **No key for the committer:** openpgp with no `user.signingKey` asks
  gpg for the committer's email. With no key for it, or an unknown
  `user.signingKey`, git says "gpg failed to sign the data". doctor does
  not look into the keyring, so it does not report this.

`lint` reports a `gpg.format` other than `openpgp`, `x509` or `ssh` as
`BadValue`, with the word it most likely means (`SSH` gives `ssh`).
`doctor` reports, on the `commit.gpgSign` or `tag.gpgSign` line that
turns signing on:
- `MissingCommand` when the format's default program is not installed;
- `NoSigningKey` for ssh signing without a key.

doctor also treats `gpg.program` and `gpg.openpgp.program` as one key.
So it no longer reports a missing program that a later key overrides.
`tests/signing.rs` holds lint and doctor's quoted messages to the
records.

## 27. `merge.tool = vimdif`: git says so, then picks a tool of its own

`merge.tool` and `diff.tool` travel in dotfiles to machines without the
tool. `research/gitconfig/tools/probe.py` lists the tools `git mergetool
--tool-help` and `git difftool --tool-help` know, then runs each listed
name, and names git does not know, on a conflict and on a change, with
PATH holding only git and the utilities its scripts use. Then it installs
each program git looked for alone, as a stub. It ran on git 2.43 and
2.52.0.

- **35 tools, each with its own programs.** git 2.52.0 knows 34 names
  for merges and 25 for diffs; 2.43 knows one fewer of each, because
  `vscode` (which runs `code`) came in 2.47. `kompare` works only for
  diffs, `tortoisemerge` and the numbered vimdiff variants
  (`vimdiff1`..`3`, also `gvimdiff`, `nvimdiff`) only for merges. Some
  tools take one of several programs: `bc`, `bc3` and `bc4` run `bcomp` or
  `bcompare`, `kdiff3` runs `kdiff3` or `kdiff3.exe`, `tortoisemerge` runs
  `tortoisegitmerge` or `tortoisemerge`. `codecompare` runs `CodeMerge`
  for merges and `CodeCompare` for diffs. Names compare exactly: `Meld`
  and `VIMDIFF` are unknown.
- **An unknown configured tool:** `git mergetool` says "git config
  option merge.tool set to unknown tool: vimdif", then "Resetting to
  default...", and uses the first tool it finds on PATH (vimdiff, emerge,
  ...) or stops with exit 1 when there is none. `git difftool` does the
  same with `merge.tool` when `diff.tool` is unset, and names
  `diff.tool` in its message even then. `git mergetool` never reads
  `diff.tool`.
- **A known tool whose program is missing:** git dies: "The merge tool
  meld is not available as 'meld'" (exit 1), "The diff tool meld is not
  available as 'meld'" (exit 128). Where a tool takes several programs,
  git names the last one it tried (`bcompare`, `kdiff3.exe`).
- **A tool of one's own:** `mergetool.<tool>.cmd` serves both commands,
  `difftool.<tool>.cmd` only `git difftool`. `mergetool.<tool>.path`
  replaces the program in both, `difftool.<tool>.path` only in `git
  difftool`. With `-t NAME`, git 2.52.0 says "mergetool.NAME.cmd not set
  for tool 'NAME'" for a name it does not know; 2.43's `git mergetool -t
  vimdif` exits 1 without a word.

`doctor` reports, on the `merge.tool` or `diff.tool` line that names the
tool, with the commands it breaks and git's own message:
- `UnknownTool` for a name git does not know and no `cmd` defines, with
  the tool it most likely means (`vimdif` gives `vimdiff`), for a tool
  the other command can use only (`merge.tool = kompare`), and for
  `vscode`, which git before 2.47 does not know;
- `MissingCommand` when none of the tool's programs (or its `path`) is
  installed.

`tests/tools.rs` holds `lint::TOOLS` to both releases' `--tool-help`
lists, the program each names when missing, and every stub that ran.

## 28. `http.sslBackend = openssl` stops every fetch on Ubuntu, though the documentation says it is ignored

Corporate setups put TLS settings in `~/.gitconfig`: a CA bundle
(`http.sslCAInfo`), a client certificate and key (`http.sslCert`,
`http.sslKey`), and on Windows `http.sslBackend = schannel` to use the
system's certificate store. These files travel in dotfiles to machines
without the bundle, and to other platforms.
`research/gitconfig/ssl/probe.py` makes a CA, a server and a client
certificate with the `openssl` command, serves 404 over TLS and over plain
HTTP on 127.0.0.1, and runs `git ls-remote` under 44 configurations from
a global config file. It ran on git 2.43 (Ubuntu's, linked to
`libcurl-gnutls`) and on git 2.52.0 built against libcurl with OpenSSL.

- **`http.sslBackend`: git dies where libcurl lacks the library.** git's
  documentation says the option "is ignored if cURL lacks support for
  choosing the SSL backend at runtime". Measured, git passes it to
  `curl_global_sslset`, which a libcurl built with one TLS library answers
  with "unknown backend" for every other name, and git dies: "fatal:
  Unsupported SSL backend 'openssl'. Supported SSL backends: gnutls". This
  happens before any connection, for plain `http://` too, in every fetch,
  pull, push, clone and `ls-remote`. Ubuntu's git 2.43 takes only `gnutls`
  (and `GnuTLS`: names compare in any case); the OpenSSL build takes only
  `openssl`. `schannel` and `secure-transport` die on both, and so does an
  empty value. With no `=`, git sets no backend. `http.<url>.sslBackend`
  applies to that URL.
- **A CA file that names nothing kills HTTPS.** A missing
  `http.sslCAInfo`, a directory or an empty value: "Problem with the SSL
  CA cert (path? access rights?)" (GnuTLS) or "error setting certificate
  file: PATH" (OpenSSL). `http.sslVerify = false`, `GIT_SSL_NO_VERIFY`
  and `GIT_SSL_CAINFO` (when it names a file that exists) each rescue it.
  `http.<url>.sslCAInfo` and `http.<url>.sslVerify` apply to that URL
  only, over `http.*`. A missing `http.sslCAPath` changes nothing: with no
  CA file, git fails as with neither set; with one, it succeeds.
- **A client certificate or key that names nothing kills HTTPS.**
  GnuTLS: "error reading X.509 key or certificate file". OpenSSL: git
  takes the failure for an encrypted certificate, asks for its password
  and, with no terminal, stops: "refusing to work with credential missing
  host field". `http.sslVerify = false` does not help; `GIT_SSL_CERT` and
  `GIT_SSL_KEY` replace the files. A key without a certificate is never
  read, so a missing one is harmless.
- **`:(optional)`** behaves as for the other path keys (§14): git 2.52.0
  skips a missing file; 2.43 takes the prefix for part of the path and
  dies.

`lint` reports every `http.sslBackend` as a portability note
(`SslBackend`). It reports as `BadValue` an empty one, a name no libcurl
has ever known (`opensll`; `lint::SSL_BACKENDS` lists the 14 names curl
has taken), and an empty `http.sslCAInfo` or `http.sslCert`.
`lint::path_key` now holds `http.sslCAInfo`, `http.sslCert` and
`http.sslKey`, also as `http.<url>.*`. `doctor` reports such a file that
names nothing (`MissingPath`). It skips what git skips: the CA file when
`http.sslVerify` is off for that URL or a `GIT_SSL_*` variable is set,
the key when no certificate applies. It also reports `UnsupportedBackend`
when this machine's `git-remote-https` links `libcurl-gnutls` and the
backend is not `gnutls`, and `schannel` off Windows.

`tests/ssl.rs` holds both releases' records to this: each file git died
on, in the TLS library's words quoted by `path_key`, each rescue, the
backends each release took, and lint's finding for every backend row.

## 29. `http.proxySSLCAInfo = ~/proxy-ca.pem` never works: the proxy's files are not pathnames

git's documentation calls `http.proxySSLCAInfo`, `http.proxySSLCert` and
`http.proxySSLKey` pathnames, and says a pathname value gets `~/`,
`~user/` and `%(prefix)/` expanded and honors `:(optional)`. git's
`http.c` reads these three with `git_config_string`, not
`git_config_pathname`, and libcurl gets the value as written. The server's
files (`http.sslCAInfo`, `sslCert`, `sslKey`), `http.pinnedPubkey` and
`http.cookieFile` are real pathnames.

`research/gitconfig/ssl/probe.py` puts two HTTPS proxies (CONNECT only)
in front of the server; the second asks for a client certificate. It ran
on git 2.43 (GnuTLS) and 2.52.0 (OpenSSL), 72 configurations in all.

- **`~/` is not expanded at the proxy's files.** With `ca.pem` in `$HOME`,
  `proxySSLCAInfo = ~/ca.pem` dies like a missing file: "Problem with the
  SSL CA cert (path? access rights?)" (GnuTLS) or "error setting
  certificate file: ~/ca.pem" (OpenSSL, naming the literal `~`). The
  same value at `http.sslCAInfo` works. `proxySSLCert = ~/client.pem` and
  `proxySSLKey = ~/client.key` fail the same way. `:(optional)` is taken
  for part of the path on 2.52.0 too. Absolute paths work, and so do
  `GIT_PROXY_SSL_CAINFO`, `GIT_PROXY_SSL_CERT` and `GIT_PROXY_SSL_KEY`.
- **The proxy's files are read whether or not the proxy asks.** A missing
  `proxySSLCert` dies even when the proxy requests no certificate. A key
  without a certificate is never read. `http.sslVerify = false` does not
  save a missing proxy CA file.
- **`http.pinnedPubkey`:** a file (`~/` expanded) or `sha256//` hashes.
  A file that does not exist fails exactly like the wrong key: "unable to
  access '...' with http.pinnedPubkey configuration: SSL: public key does
  not match pinned public key". This happens on every HTTPS operation,
  with `http.sslVerify = false` too. git 2.52.0 skips a missing
  `:(optional)` file.
- **`http.cookieFile`** (Gerrit's `~/.gitcookies`): a file that does not
  exist, or a directory, is ignored without a word, with or without
  `http.saveCookies`. The requests go out with no cookie, and the server
  then refuses the push or fetch as unauthenticated.

`lint` reports `~`, `%(prefix)/` and `:(optional)` at the proxy's three
keys as `LiteralPath` (Breaks). `lint::PathKey` has a `literal` flag for
them, and `OptionalPath` is not reported there. `lint::path_key` now also
holds `http.pinnedPubkey` (dies) and `http.cookieFile` (ignored), also as
`http.<url>.*`.

`doctor` reports such files that name nothing (`MissingPath`,
`IgnoredPath`). It reports the proxy's files only when an HTTPS proxy is
configured (`http.proxy`, `remote.<name>.proxy` or the environment), and
skips them where a `GIT_PROXY_SSL_*` variable takes precedence. It skips
`sha256//` pins and `cookieFile = -`.

`tests/ssl.rs` holds both releases' records to this.

## 30. `init.defaultBranch = foo bar` stops `git init`, and every `git clone` on git 2.43

`init.defaultBranch` names the branch a new repository starts on. git
checks it with `check_refname_format("refs/heads/<name>")` whenever it
needs a default branch, and dies on a name that fails: "fatal: invalid
branch name: init.defaultBranch = foo bar".
`research/gitconfig/defaultbranch/probe.py` set 29 values in a global
config and ran eight commands on git 2.43 and 2.52.0.

- **19 values are refused:** an empty value, a blank (`foo bar`, or
  `"x "` with a trailing blank in quotes), `..`, a trailing `/` or `.`,
  `.lock`, a leading `/` or `.`, `//`, a component starting with `.`,
  `@{`, and `~ ^ : ? * [ \`.
- **What dies:** `git init` and `git var GIT_DEFAULT_BRANCH` on both
  releases. On git 2.43, `git clone` dies too, of a repository with
  commits as much as of an empty one: a broken `~/.gitconfig` stops every
  clone. git 2.52.0 clones without reading the name. `git init -b main`
  works on both, and `git status` and `git fetch` in an existing
  repository never read the key.
- **Names git takes that `git branch` refuses:** `HEAD` and `-x` pass
  `check_refname_format`, so `git init` starts on a branch called `HEAD`
  or `-x`, which `git branch` and `git switch -c` would not create. After
  the first commit on `HEAD`, git warns "refname 'HEAD' is ambiguous" in
  every command that reads it. A value with `;` in quotes is a branch
  name too. Unquoted, `;` starts a comment.

`lint` reports a refused name as `BadValue`. The CLI quotes git's message
and names `git init -b NAME` as the way around it.
`tests/defaultbranch.rs` holds both records to it.

## 31. `git config --global core.fileMode false` never works; `core.symlinks = false` from Windows breaks links on Linux

Some `core.*` settings describe a file system, and `git init` and `git
clone` probe it and write what they find into each new repository's
config. Advice such as `git config --global core.fileMode false` and
config files copied between Windows, macOS and Linux run into this.
`research/gitconfig/initkeys/probe.py` put one setting at a time in a
global config, made a repository with `git init` and with `git clone`,
and checked what git then did. git 2.43 and 2.52.0 on Linux behave alike.

- **Written into every repository, so a global value never applies:**
  `core.fileMode` (`filemode = true` where the file system keeps the
  executable bit). With `fileMode = false` in `~/.gitconfig`, `git
  status` still reports a `chmod +x`. `core.bare` and
  `core.repositoryFormatVersion` are written too; git reads those only
  from the repository's own config anyway (`WrongScope`, §18).
- **Not written, so a global value applies:**
  - `core.symlinks = false` (what git writes on Windows where symbolic
    links are not enabled) makes git check out every symbolic link as a plain file
    that holds the link's target, on a system with links.
  - `core.ignoreCase = true` (what git writes on macOS and Windows) makes
    git take names that differ only in case for one file on a
    case-sensitive file system: an untracked `readme` beside a tracked
    `README` is never shown.
  - `core.autocrlf = true` (Windows' setting) writes CRLF into every text
    file git checks out on Linux.
  - `core.logAllRefUpdates = false` turns reflogs off in new
    repositories; git writes `true` only when the key is unset.
  - `core.precomposeUnicode` is written only on macOS.

`doctor` reports `core.fileMode` in the system or global config
(`WrongScope`). It also reports `PlatformMismatch` (silent) where the value that
applies, in any file, belongs to another kind of machine: `core.symlinks
= false` on a system with symbolic links, `core.ignoreCase = true` where
the file system tells case apart, and `core.autocrlf = true` off Windows.
It tests the file system by looking for the working directory's name in
the other case. `lint::INIT_KEYS` holds the table. `tests/initkeys.rs`
holds both records to it.

## 32. A global `author.email` beats the repository's `user.email`; `author.email` alone leaves the committer's email empty

A common setup keeps a personal `user.email` in `~/.gitconfig` and a work
one in each work repository's config. git has six identity keys, though,
and `author.name`, `author.email`, `committer.name` and `committer.email`
win over `user.name` and `user.email` whatever file each comes from.
`research/gitconfig/identity/probe.py` wrote a global and a repository
config (and a few environment variables) for 59 cases and made a commit;
git 2.43 and 2.52.0 wrote the same thing in every case.

- **A global `author.email` beats the repository's `user.email`.** With
  `author.email = old@home.example` in `~/.gitconfig` and `user.email =
  ann@work.example` in the repository, every commit there has the author
  `old@home.example` and the committer `ann@work.example`. `git config
  user.email` in that repository still answers `ann@work.example`. An
  empty `author.email =` in the repository gives control back to
  `user.email`.
- **`author.email` without `user.email` leaves the committer's email
  empty.** Once any of the three email keys is set, git stops guessing
  from `EMAIL` or the account, and the committer's email comes from
  `committer.email` or `user.email` only: commits get `Ann <>` as
  committer, with no warning, even with `EMAIL` set or
  `user.useConfigOnly` on. `author.name` without `user.name` is worse:
  `git commit` dies (`empty ident name (for <ann@home.example>) not
  allowed`). The same holds the other way round for `committer.*`.
- **Empty values.** An empty `user.email` (or one of only `<>`) puts `<>`
  on every commit; it does not fall back to anything. An empty
  `user.name`, and a name of only whitespace, quotes and `<>,:;\`, stop
  every commit (`name consists only of disallowed characters: <>`).
- **Values git changes.** git drops `<`, `>` and newlines inside a name
  or email and the punctuation around it: `user.email = Ann Lee
  <ann@example.com>` puts `Ann Lee ann@example.com` on every commit, which
  no forge links to an account. Quotes around a name (`name = 'Ann
  Lee'`) are dropped harmlessly; a dot, a dash and a comma inside a name
  are kept.
- `user.useConfigOnly` makes `git commit` die when no file sets an email
  (`no email was given and auto-detection is disabled`), also when
  `EMAIL` is set; an empty `user.email` counts as set.

`lint` reports a name `git commit` dies on as `BadValue` and a name or
email git writes otherwise (or as `<>`) as `IdentValue` (silent).
`doctor` works out the identity from every file git reads and the
environment (`GIT_AUTHOR_*`, `GIT_COMMITTER_*`, `EMAIL`), and reports an
`author.*` or `committer.*` that beats a `user.*` set in a file git reads
later (`ShadowedIdent`), an email the gap leaves empty (`EmptyEmail`), and
a commit that dies for want of a name, or of an email under
`user.useConfigOnly` inside a repository (`IdentDies`).
`gitconfig::ident::Identity` is the model: `tests/identity.rs` holds it to
both records, the author and committer of every commit or git's fatal
message, apart from the 3 cases where git guessed from the account.
