# shell-quoting research

Evidence for the [`shell-quoting`](../../skills/shell-quoting/SKILL.md) skill: what
`proofkit sh quote` / `sh split` (Python `shlex` semantics) guarantee in real shells, where
they stop, and how common process APIs pass arguments.

| script | what it checks | log |
|---|---|---|
| `roundtrip.py [N]` | 28 edge-case + N random argument lists: `proofkit sh quote` → the line is run as `printf '%s\0' LINE` in dash, bash, `bash --posix`, zsh and `zsh --emulate sh` (busybox and ksh when present) and compared word for word; `proofkit sh split --json` must return the same words | [roundtrip.LOG.txt](roundtrip.LOG.txt) |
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
  `proofkit sh split` and from dash, bash, `bash --posix` and `zsh --emulate sh`.
- **zsh native mode is the exception.** 19 lists failed under `zsh -c`, and every one had a
  word starting with `=`: `shlex.quote` leaves `=` unquoted and zsh's `=` expansion turns
  `=ls` into `/usr/bin/ls` (or fails with `x not found`). A zsh login shell (macOS default)
  reading an ssh command hits this. Writing such a word as `'=ls'` fixes it.
- **`split` is not a shell.** It disagrees with dash on 14 of the 22 hand-written lines:
  `$X`, `"$X"`, `$(...)`, `~`, globs, `;`, `|`, `&&`, `>`, `#` comments, backslash-newline,
  and `\$` / `` \` `` inside double quotes (Python's `shlex` only lets `\` escape `"` and `\`
  there; POSIX also `$`, `` ` `` and newline). It is exact for lines built from `quote`
  output, which only use single quotes and characters that are never special.
- **proofkit's CLI reads options anywhere.** `proofkit sh quote cp -- a` drops the `--`,
  `proofkit sh quote ls --json x` switches to JSON and drops `--json`, and
  `proofkit sh quote git push --force` is a usage error. `proofkit sh quote -- WORD...` keeps
  every word.
- **APIs** (Python 3.13, Node 22.23, OpenJDK 21, Ruby 3.3, Perl 5.38, PHP 8.3, Go 1.24):
  argument arrays pass words intact; Python's list with `shell=True` turns the extra items
  into `$0`, `$1`; Node's `shell: true` joins `args` with spaces without quoting; Java's
  `Runtime.exec(String)` splits on whitespace and keeps quote characters.

An end-to-end ssh run was not possible here (starting an sshd in the container was not
allowed); the ssh rules rest on ssh(1) and sshd(8) and on the `sh -c "$*"` simulation in
`apis.sh`.
