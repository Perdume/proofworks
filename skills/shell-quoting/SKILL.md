---
name: shell-quoting
description: Builds shell command lines that a POSIX shell splits back into exactly the intended arguments, by dropping the shell where possible, passing values as positional parameters or on standard input, or else quoting every word with proofkit sh quote and checking each nesting level with proofkit sh split and a printf dry run, never escaping by hand. Use when code or a config runs a command through a shell (subprocess with shell=True, os.system, child_process.exec or spawn with shell true, sh -c, bash -c, ssh host "...", sudo sh -c, docker exec or kubectl exec with sh -c, find -exec, xargs, GitHub Actions run, Makefile recipes, Dockerfile RUN, crontab), when an argument holds spaces, quotes, $, ;, * or user input, or when the user asks about "quotes inside quotes", "escape a single quote", "ssh command with quotes", "breaks on file names with spaces", "command injection". Also for Korean requests about 셸 인용, 따옴표 이스케이프, 따옴표 안에 따옴표, 공백 있는 파일명, ssh 원격 명령 따옴표. POSIX shells only, not PowerShell or cmd.exe.
---

# Shell quoting

Shell strings break in ways that look right on the screen:

- `subprocess.run(["printf", "[%s]\n", "a b"], shell=True)` does not pass `a b` to printf.
  With `shell=True` only the first item is the script; the others become `$0`, `$1` of `sh`.
- `ssh host ls 'my file'` runs `ls my file` on the server: ssh joins its arguments with
  spaces and the remote login shell splits them again.
- Inside double quotes `$`, `` ` `` and `\` still act. Inside single quotes nothing does,
  not even `\'`: a single quote is written `'"'"'` (end, quoted quote, start again).
- make eats every `$` before the shell sees the recipe, and GitHub Actions pastes the text of
  `${{ ... }}` into the script, quotes and all.

**Never escape by hand and never paste a value into a command string.** Remove the shell, or
pass the value as an argument, or build the string with a quoting function and split it back
to prove that it gives the words you meant. Report the words, not your belief about them.

Scope: POSIX shells (`sh`/dash, bash, ksh, mksh, busybox sh, yash, zsh). PowerShell, cmd.exe,
fish and csh/tcsh quote differently and nothing below models them: there, pass an argument
array and say that the quoting is not tool-checked.

## Tools, in order of preference

1. **The MCP tools `quote_shell_words` and `split_shell_words`**, when the proofkit MCP server
   (`proofkit mcp`) is connected. They are `proofkit sh quote` and `proofkit sh split` below,
   with the words and the line passed as JSON, so no shell stands between you and the tool
   and no level of quoting is added on the way: `quote_shell_words` takes
   `{"words": ["cp", "--", "it's here"]}` and gives `{"line": "cp -- 'it'\"'\"'s here'"}`,
   and `split_shell_words` takes `{"line": ...}` and gives `{"words": [...]}`, with
   `commands`, the words of each, when line breaks make several commands of the line.
2. **The `proofkit` CLI.** One binary, no dependencies. If it is missing and `cargo` is
   available:

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   `proofkit sh quote -- WORD...` prints one line that a POSIX shell splits back into exactly
   those words, the first as the name of the command. `proofkit sh split [--json] [-- LINE]`
   prints the words of a line, one per line (`--json` for words that contain a newline);
   without `LINE` it reads standard input. `split` reads quotes, backslashes, blanks and line
   breaks as dash, bash, zsh, ksh93, mksh, busybox sh and yash do, compared on
   [2,848 lines](https://github.com/Perdume/proofworks/tree/main/research/proofkit/sh-split).
   `quote` is Python's `shlex.quote` (byte for byte on 767 cases) plus single quotes around
   the few [bare words that a shell reads as something else](#bare-words-that-a-shell-reads-as-something-else).
   `proofkit shlex` runs the workspace's smaller
   [shlex](https://github.com/Perdume/proofworks/tree/main/crates/shlex) command line, which
   is Python's `shlex` and no more: `proofkit shlex join -- WORD...`,
   `proofkit shlex quote -- WORD`, `proofkit shlex split [LINE]`.
   **Write `--` after `quote` whenever the words come from a variable.** From the first word
   on everything is a word, `--` and `--json` too, but what stands before the first word is
   read as an option of proofkit's own:

   ```console
   $ proofkit sh quote cp -- 'a b' --json
   cp -- 'a b' --json
   $ set -- --json x; proofkit sh quote "$@"; proofkit sh quote -- "$@"
   {"ok":true,"line":"x"}
   '--json' x
   ```

3. **The quoting function of the language you are writing**, for one level: in Python
   `shlex.quote(word)` and `shlex.join(words)` give the same text as proofkit, except for the
   [bare words](#bare-words-that-a-shell-reads-as-something-else) that only proofkit quotes.
   Other languages are in
   [reference/contexts.md](reference/contexts.md#process-apis-with-and-without-a-shell).

   ```console
   $ python3 -c 'import shlex, sys; print(shlex.join(sys.argv[1:]))' cp -- "it's here" '$(reboot)'
   cp -- 'it'"'"'s here' '$(reboot)'
   ```

4. **The real shell, with `printf '[%s]\n'` in place of the program.** It is the last word
   whenever the line contains something `split` does not model (variables, `$(...)`, `~`,
   globs, `;`, `|`, `&&`, redirections, see [below](#what-proofkit-sh-split-does-not-model)).
   Use `printf`, not `echo`: POSIX leaves `echo`'s handling of backslashes and `-n`
   [implementation-defined](https://pubs.opengroup.org/onlinepubs/9799919799/utilities/echo.html).

## Procedure

### 1. Remove the shell if you can

Most commands need no shell at all. Pass an argument array and every word arrives as it is:

| Where | No shell (use this) | Through a shell |
|---|---|---|
| Python | `subprocess.run([prog, arg, ...])` | `shell=True`, `os.system`, `os.popen` |
| Node.js | `execFile`, `spawn` without `shell` | `exec`, any call with `shell: true` (args are joined with spaces, unquoted) |
| Go, Rust | `exec.Command(prog, args...)`, `Command::new(prog).args(...)` | only if you start `sh -c` yourself |
| Java | `ProcessBuilder(list)`, `Runtime.exec(String[])` | `Runtime.exec(String)` is worse: it splits on whitespace and ignores quotes |
| Ruby, Perl | `system(prog, arg, ...)` with several arguments | `system("one string")` |
| `docker exec`, `kubectl exec ... --`, `sudo`, `env`, `xargs -0`, `find -exec` | the words after the command are its argv | only if you add `sh -c` |

Each row was run in this container; the outputs are in
[research/shell-quoting/apis.LOG.txt](https://github.com/Perdume/proofworks/blob/main/research/shell-quoting/apis.LOG.txt),
and the language details are in [reference/contexts.md](reference/contexts.md).

The commonest silent loss, a list with `shell=True` in Python
([documented](https://docs.python.org/3/library/subprocess.html#popen-constructor): "the
first item specifies the command string, and any additional items will be treated as
additional arguments to the shell itself"):

```console
$ python3 -c 'import subprocess; subprocess.run(["printf \"[%s]\\n\" first", "a b"], shell=True)'
[first]
```

`a b` became `$0` of `sh` and was never printed.

### 2. If you need a shell, keep the script constant and pass values beside it

Pipes, redirections, `&&`, globs and loops need a shell, but the values do not have to be in
the script. Pass them as positional parameters after `sh -c 'SCRIPT' NAME` (the first word
after the script is `$0`), and quote them as `"$1"`, `"$@"` inside:

```console
$ sh -c 'printf "[%s]\n" "$1" "$2"' sh "it's here" '$(reboot); rm -rf ~'
[it's here]
[$(reboot); rm -rf ~]
$ mkdir -p 'in box'; touch "in box/it's 1.txt" 'in box/b c.txt'
$ find 'in box' -name '*.txt' -exec sh -c 'for f; do printf "[%s]\n" "$f"; done' sh {} + | sort
[in box/b c.txt]
[in box/it's 1.txt]
```

The same in code: `subprocess.run(["sh", "-c", 'grep -c -- "$1" "$2" | tail -n 1', "sh",
pattern, path])`. Two other carriers need no quoting either: an environment variable
(`env:` in GitHub Actions, [step 5](#5-text-that-another-tool-rewrites-first)) and standard
input (`printf '%s\n' "$line" | ssh host 'sudo tee -a /etc/hosts >/dev/null'` sends the
line as data, never as shell text).

### 3. If it has to be one string, quote every word and split it back

When the command must travel as one string (ssh, a config field, a log line someone will
paste), quote each word, then check the result two ways: `split` for the words, and the real
shell with `printf` in front of them.

```console
$ proofkit sh quote -- cp -- 'Q3 report (final).pdf' "it's here/" '$(reboot)' > line.txt; cat line.txt
cp -- 'Q3 report (final).pdf' 'it'"'"'s here/' '$(reboot)'
$ proofkit sh split < line.txt
cp
--
Q3 report (final).pdf
it's here/
$(reboot)
$ sh -c "printf '[%s]\n' $(cat line.txt)"
[cp]
[--]
[Q3 report (final).pdf]
[it's here/]
[$(reboot)]
```

Operators and expansions you *mean* go outside the quoted words, after the quoting:
`"$(proofkit sh quote -- grep -c -- "$pattern" "$file") | tail -n 1"`. In code, the same
with `shlex.join(words) + " | tail -n 1"`.

For lines built entirely from `quote` output, `split` is exact: 5,028 random and edge-case
argument lists came back word for word from `split` and from dash, bash, zsh, ksh93, mksh,
busybox sh and yash
([log](https://github.com/Perdume/proofworks/blob/main/research/shell-quoting/roundtrip.LOG.txt)).

### 4. One quote per shell, innermost first

Every shell that reads the string removes one layer of quoting. `ssh host CMD` is one shell
([ssh(1)](https://man.openbsd.org/ssh): the arguments "will be appended to the command,
separated by spaces, before it is sent to the server", and the server runs it with the
user's login shell, [sshd(8)](https://man.openbsd.org/sshd)); `sudo sh -c` and
`docker exec C sh -c` add one more each. Build from the inside out: quote the innermost command,
then pass that whole string as **one word** of the next level and quote again. Give ssh a
single argument, the finished string.

Example: append a line with an apostrophe and a `#` to a root-owned file on a server. In
this runnable version `sh -c` plays the remote login shell that ssh starts, `env` plays
`sudo` (both run their arguments as a command) and `hosts` stands for `/etc/hosts`:

```console
$ proofkit sh quote -- printf '%s\n' "10.0.0.5 db  # it's the primary" > inner.txt
$ proofkit sh quote -- env sh -c "$(cat inner.txt) >> hosts" > remote.txt; cat remote.txt
env sh -c 'printf '"'"'%s\n'"'"' '"'"'10.0.0.5 db  # it'"'"'"'"'"'"'"'"'s the primary'"'"' >> hosts'
$ sh -c "$(cat remote.txt)"; cat hosts
10.0.0.5 db  # it's the primary
$ proofkit sh split < remote.txt
env
sh
-c
printf '%s\n' '10.0.0.5 db  # it'"'"'s the primary' >> hosts
```

The real command is `ssh host "$(cat remote.txt)"` with `sudo` in place of `env`, or in
Python `subprocess.run(["ssh", host, shlex.join(["sudo", "sh", "-c", shlex.join(inner) +
" >> /etc/hosts"])])`. Nobody can check `'"'"'"'"'"'"'"'"'` by eye, which is the point:
check it by splitting each level outward (`split` the outer string, then `split` the
`-c` word) until you reach the words you started with. `>>` and `hosts` show up as words in
`split`; the shell reads them as the redirection you wrote outside the quotes. Here the
stdin form from step 2 avoids the nesting altogether.

### 5. Text that another tool rewrites first

Some files pass through a program that changes the text before any shell sees it. Quote for
the shell first, then apply that program's rule on top:

| Where | What happens first | Do this |
|---|---|---|
| Makefile recipe | make expands `$X` / `$(X)`; `$$` becomes `$` ([manual](https://www.gnu.org/software/make/manual/html_node/Variables-in-Recipes.html)) | double every `$` of the quoted line: `proofkit sh quote -- ... \| sed 's/\$/$$/g'` |
| GitHub Actions `run:` | `${{ ... }}` is replaced by its value in the script text ([script injections](https://docs.github.com/en/enterprise-server@3.20/actions/concepts/security/script-injections)) | put the expression in `env:` and use `"$NAME"` in the script |
| crontab | an unescaped `%` becomes a newline and the rest is standard input ([crontab(5)](https://manpages.debian.org/trixie/cronie/crontab.5.en.html)) | write `\%`, or move the command into a script file |
| Dockerfile `RUN`/`CMD`/`ENTRYPOINT` | shell form goes to a shell; the JSON exec form does not ([reference](https://docs.docker.com/reference/dockerfile/#shell-and-exec-form)) | prefer exec form; it is JSON, so double quotes and JSON escapes |
| YAML (any CI) | quoted YAML scalars have their own escapes | use a block scalar `run: \|` so the shell text is literal |

The make rule, run:

```console
$ cat Makefile
greet:
	@printf '[%s]\n' "$GREETING" "$$GREETING" 'costs $$5, it'"'"'s fine'
$ GREETING='hi there' make -s greet
[REETING]
[hi there]
[costs $5, it's fine]
$ proofkit sh quote -- printf '[%s]\n' "costs \$5, it's fine" | sed 's/\$/$$/g'
printf '[%s]\n' 'costs $$5, it'"'"'s fine'
```

`$GREETING` reached the shell as `REETING`: make read `$G` as its own (empty) variable.

The GitHub Actions rule, as GitHub's
[secure-use reference](https://docs.github.com/en/enterprise-server@3.20/actions/reference/security/secure-use#good-practices-for-mitigating-script-injection-attacks)
gives it:

```yaml
- name: Check PR title
  env:
    TITLE: ${{ github.event.pull_request.title }}
  run: |
    printf 'Title: %s\n' "$TITLE" >> notes.md
```

More contexts (xargs, `docker exec`, `kubectl exec`, process APIs per language) are in
[reference/contexts.md](reference/contexts.md).

### 6. Report

Give the final command or code, then the evidence: the words each level produces (`split`
output or the `printf` dry run), which shells read it (local, remote login shell, `sh -c`),
and any layer from step 5. Say so when the target is outside the scope above (PowerShell,
cmd.exe, fish, csh) and the result is not tool-checked.

## What `proofkit sh split` does not model

`split` reads quotes, backslashes, blanks and line breaks, nothing else. It does not expand
anything and does not know operators, so on a line written by hand it can disagree with the
shell:

```console
$ cat expansions.sh
printf '[%s]\n' "$HOME" "a\$b" ~/notes reports/*.csv 'reports/*.csv' "$(echo hi)"
$ proofkit sh split < expansions.sh
printf
[%s]\n
$HOME
a$b
~/notes
reports/*.csv
reports/*.csv
$(echo hi)
$ HOME=/home/u sh < expansions.sh
[/home/u]
[a$b]
[/home/u/notes]
[reports/q1.csv]
[reports/q2.csv]
[reports/*.csv]
[hi]
```

Also different: `;`, `|`, `&&`, `>` stay inside words in `split`, and `#` starts a comment in
the shell and not in `split`. The 22-line comparison with dash and bash is in
[research/shell-quoting/divergence.LOG.txt](https://github.com/Perdume/proofworks/blob/main/research/shell-quoting/divergence.LOG.txt).
Python's `shlex.split` is further from the shell: it keeps the backslash of `"a\$b"`, and to
it a line break or a carriage return outside quotes is a blank like any other.

So: trust `split` for strings built from `quote` output (step 3). For anything written by
hand, or with expansions you intend, run the `printf` dry run in the shell that will read it.

## Traps

### Bare words that a shell reads as something else

No character in `=ls`, `PATH=/tmp`, `if`, `%1` or `-x` needs quoting, so `shlex.quote` leaves
them bare, and a shell still does not read them as those words:

| Word | Where | What the shell does |
|---|---|---|
| starts with `=` (`=ls`) | anywhere, in zsh | puts the path of that command there ([zsh manual, "= expansion"](https://zsh.sourceforge.io/Doc/Release/Expansion.html)): `/usr/bin/ls`, or `zsh:1: x not found` |
| `NAME=value`, `NAME+=value` (ksh93 also `a.b=c`, zsh also `1=x`) | first word | assigns a variable; the next word becomes the command |
| `if`, `for`, `while`, `in`, `time`, `function`, `select` and other reserved words | first word | starts a statement: a syntax error, and in zsh `until x` is a loop that never ends |
| starts with `%` (`%1`) | first word, in zsh and bash | brings a job to the foreground; in bash even in quotes, so a program of that name needs `env %1` |
| starts with `-` or `+` (`-x`) | first word of the line given to `sh -c` | taken for an option of the shell: the line does not run |

`proofkit sh quote` puts single quotes around exactly these words in these places. Which
they are was measured on 9,729 bare words in dash, bash, zsh, ksh93, mksh, busybox sh and
yash ([record](https://github.com/Perdume/proofworks/tree/main/research/proofkit/sh-bare-words)).
Python's `shlex.join` and the `shlex` binary leave them as they are:

```console
$ proofkit sh quote -- PATH=/tmp printf '[%s]\n' =ls PATH=/tmp
'PATH=/tmp' printf '[%s]\n' '=ls' PATH=/tmp
$ python3 -c 'import shlex, sys; print(shlex.join(sys.argv[1:]))' PATH=/tmp printf '[%s]\n' =ls
PATH=/tmp printf '[%s]\n' =ls
```

A zsh login shell is the macOS default, so the first row hits `ssh` to a Mac. When a line
comes from `shlex.join` or another language's quoting function, compare its words with the
table, put single quotes around a match yourself (`'=ls'`) and `split` the result.

Nothing quotes the name of an alias. A shell replaces a first word that is one of its
aliases (mksh brings `r`, `type`, `local` and eight more along, an interactive shell has
whatever its startup files define), and quotes would switch the alias off. Where an alias
must not apply, quote the first word yourself: `'r' script.R`.

### Option-looking words are the program's problem, not the shell's

Quoting keeps `-rf` or `--help` one word; the program still reads it as an option. End the
options with `--` (`rm -- "$f"`), or make the path start with `./`.

### Words with newlines

`split` prints one word per line, so a word containing a newline looks like two. Use
`proofkit sh split --json`, which prints the words as a JSON array.

### A line break outside quotes ends the command

A value with a newline in it, pasted into a line without quotes, starts a second command.
`split` says so: `commands` lists the words of each (without `--json`, a warning does).

```console
$ printf 'rm -rf build\ndist\n' | proofkit sh split --json
{"input":"rm -rf build\ndist","ok":true,"words":["rm","-rf","build","dist"],"commands":[["rm","-rf","build"],["dist"]]}
$ proofkit sh quote -- rm -rf "$(printf 'build\ndist')" | proofkit sh split --json
{"input":"rm -rf 'build\ndist'","ok":true,"words":["rm","-rf","build\ndist"]}
```

### An unbalanced quote is an error, not a guess

```console
$ proofkit sh split "echo 'open"; echo "exit=$?"
proofkit: sh split: a quoted string is never closed
exit=1
```

A shell reading the same text waits for more input or fails. Fix the string; do not trim
it until `split` stops complaining.
