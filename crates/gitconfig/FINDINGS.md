# gitconfig findings

Places where two readers (or two parts of git) read the same config bytes
differently. Every reproducer below was run on 2026-12-09 in this
repository's container: git 2.43.0 (Ubuntu `1:2.43.0-1ubuntu7.4`, which
carries the 2.43.7 security fixes), go-git v5.19.4, npm `ini` 7.0.0. For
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

## 6. git's URL normalizer compares against a stale pointer

`url_normalize()` (urlmatch.c, unchanged up to 2.52) builds the normalized
URL in a strbuf and, before resolving the path, saves
`path_start = norm.buf + path_off`. The path loop then appends to the same
strbuf and compares segment pointers with `path_start` to decide whether a
`.` or `..` segment is the first one. When an append makes the strbuf
reallocate and the block moves, `path_start` points into freed memory, the
comparisons are false, a leading `..` is no longer rejected, and the scan
for the previous `/` runs back into the host and user parts:

```text
git config -f c --get-urlmatch http.k 'http://<N spaces>@h/..'
N = 0..3, 5..20:  fatal: invalid '..' path segment      (exit 128)
N = 4:            slash   (accepted, matched [http "http://h/"])
'http://%20%20%20%20@h/..' (the same URL, escaped):  fatal: invalid '..'
```

With four spaces the 16-byte URL gets git's initial 24-byte buffer; the
four escaped spaces (`%20` each) fill it exactly when the path's `..` is
appended, so the realloc happens inside the path loop. The normalized URL
that results has its path offset past the end of the string. Whether the
block moves is up to the allocator, so for such URLs git's answer is not a
function of the URL. `url_normalize` also decides `http.<url>.*` and
`credential.<url>.*` matching for every HTTP remote, `remote.*.url`
password detection (§7) and submodule URL checks. Reproducer:
`research/gitconfig/urlmatch.sh`.

gitconfig gives the answer git gives when the buffer does not move, and
`urlmatch::git_may_realloc_in_path` says when git's answer may differ; the
generated corpus avoids those URLs.

A smaller surprise in the same file: among matching keys git prefers the
longer *host pattern string*, so an exact host only outranks a wildcard
when it is longer. For `https://a.example.com/`, a later
`[http "https://*.example.com"]` wins over `[http "https://a.example.com"]`
(both 13 bytes, the tie goes to the later key); for `ab.example.com` the
exact key wins wherever it is.

## 7. `transfer.credentialsInUrl=die` misses passwords git cannot normalize

`transfer.credentialsInUrl` (git 2.37+) is meant to stop git from using a
configured URL that carries a plaintext password. The check in
`remote.c` asks `url_normalize()` for the password offset and skips the URL
when normalization fails:

```c
if (!url_normalize(remote->url.v[i], &url_info) || !url_info.passwd_off)
        goto loop_cleanup;
```

so any password URL the normalizer rejects goes through, and git carries on
to connect with it:

```text
git -c transfer.credentialsInUrl=die ls-remote URL
http://u:pass@127.0.0.1:1/x.git    -> fatal: URL 'http://u:<redacted>@...' uses plaintext credentials
http://u:pa%ss@127.0.0.1:1/x.git   -> fatal: unable to access ...: Couldn't connect   (went ahead)
http://u:pass@127.0.0.1:1/../x.git -> fatal: unable to access ...                    (went ahead)
http://u:pass@127.0.0.1:1/x.git#%  -> fatal: unable to access ...                    (went ahead)
```

A `%` in a password that is not followed by two hex digits is enough;
nothing about such a URL is exotic. The guard fails open; it should treat
an unparsable URL with `:` before `@` as carrying credentials. Present in
git 2.43 (tested) and in the 2.52 source. `gitconfig lint` reports
`PlaintextPassword` for every `url`/`pushurl` with a password, whether or
not git can normalize it, and `IgnoredUrlSection` for `http.<url>.*`
sections git silently ignores because their URL does not normalize
(`[http "example.com"]` without a scheme is the common case).
