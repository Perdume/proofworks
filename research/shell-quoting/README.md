# shell-quoting research

Evidence for the [`shell-quoting`](../../skills/shell-quoting/SKILL.md) skill: what
`proofkit sh quote` / `sh split` guarantee in real shells, where they stop, and how common
process APIs pass arguments.

| script | what it checks | log |
|---|---|---|
| `roundtrip.py [N]` | 28 edge-case + N random argument lists: `proofkit sh quote` → the line is run as `env printf '%s\0' LINE` in dash, bash, `bash --posix`, zsh, `zsh --emulate sh` and, when present, busybox sh, ksh, mksh and yash, and compared word for word; `proofkit sh split --json` must return the same words | [roundtrip.LOG.txt](roundtrip.LOG.txt) |
| `divergence.py` | 22 hand-written lines: `proofkit sh split` vs dash and bash (expansions, operators, comments, backslashes in double quotes) | [divergence.LOG.txt](divergence.LOG.txt) |
| `apis.sh` | Python, Node.js, Java, Ruby, Perl, PHP, Go process APIs with and without a shell; ssh-style argument joining; `$$` in make | [apis.LOG.txt](apis.LOG.txt) |

Run from the repository root after `cargo build --release -p proofkit`:

```sh
PATH=$PWD/target/release:$PATH python3 research/shell-quoting/roundtrip.py 5000
PATH=$PWD/target/release:$PATH python3 research/shell-quoting/divergence.py
bash research/shell-quoting/apis.sh
```

## Results (2026-12-09; dash 0.5.12, bash 5.2.21, zsh 5.9)

- **Quote output round-trips.** 5,028/5,028 argument lists came back unchanged from
  `proofkit sh split` and from dash, bash, `bash --posix`, zsh, `zsh --emulate sh`,
  busybox 1.36.1 sh, ksh 93u+m 1.0.8, mksh R59 and yash 2.55. printf runs as a program
  (through `env`) because ksh93's own printf drops every second argument when the format
  has a `\0` in it, and the locale is UTF-8 because yash refuses a script that is not text
  in its locale.
- **zsh native mode was the exception, and `proofkit sh quote` now covers it.** Python's
  `shlex.quote` leaves a word that starts with `=` bare, and zsh's `=` expansion turns
  `=ls` into `/usr/bin/ls` (or fails with `x not found`). With the first binary, which
  quoted as `shlex.quote` does and no more, 19 of the lists failed under `zsh -c`, every one
  with such a word. `proofkit sh quote` writes `'=ls'` since; a line from `shlex.join` still
  has the problem when a zsh login shell (the macOS default) reads it. Which bare words
  shells misread, also as the first word of a line, is measured in
  [research/proofkit/sh-bare-words](../proofkit/sh-bare-words).
- **`split` is not a shell.** It disagrees with dash on 10 of the 22 hand-written lines:
  `$X`, `"$X"`, `$(...)`, `~`, globs, `;`, `|`, `&&`, `>` and `#` comments. Quotes,
  backslashes, blanks and line breaks it reads as the shells do, which
  [research/proofkit/sh-split](../proofkit/sh-split) measures; until 2026-12-22 it was
  Python's `shlex.split`, which also keeps the backslash of `\$` and `` \` `` in double quotes
  and the line break of a backslash-newline. It is exact for lines built from `quote` output,
  which only use quotes and characters that are never special.
- **`sh quote` takes every word from the first one on.** `proofkit sh quote cp -- a` keeps
  the `--`, `proofkit sh quote ls --json x` the `--json` and
  `proofkit sh quote git push --force` the `--force`; the first binary read options anywhere
  on its line and dropped or refused them. What stands before the first word is still an
  option of proofkit's own: `proofkit sh quote --force x` is a usage error, and
  `proofkit sh quote -- WORD...` keeps every word whatever the first one is.
- **APIs** (Python 3.13, Node 22.23, OpenJDK 21, Ruby 3.3, Perl 5.38, PHP 8.3, Go 1.24):
  argument arrays pass words intact; Python's list with `shell=True` turns the extra items
  into `$0`, `$1`; Node's `shell: true` joins `args` with spaces without quoting; Java's
  `Runtime.exec(String)` splits on whitespace and keeps quote characters.

An end-to-end ssh run was not possible here (starting an sshd in the container was not
allowed); the ssh rules rest on ssh(1) and sshd(8) and on the `sh -c "$*"` simulation in
`apis.sh`.
