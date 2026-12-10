# Where commands meet a shell

Per-context rules behind the [shell-quoting](../SKILL.md) procedure. Each claim has a run in
this file (executed by the skills gate), a recorded run in
[research/shell-quoting](https://github.com/Perdume/proofworks/tree/main/research/shell-quoting),
or a link to the documentation that defines it.

## Process APIs with and without a shell

Runs recorded in
[apis.LOG.txt](https://github.com/Perdume/proofworks/blob/main/research/shell-quoting/apis.LOG.txt)
(Python 3.13, Node 22.23, OpenJDK 21, Ruby 3.3, Perl 5.38, PHP 8.3, Go 1.24, dash as `/bin/sh`).
Every program was `printf '[%s]\n'` with the argument `a b` (and `it's` where shown).

| API | Shell? | What arrived |
|---|---|---|
| Python `subprocess.run(["printf", "[%s]\n", "a b", "it's"])` | no | `[a b]` `[it's]` |
| Python `subprocess.run([script, "a b"], shell=True)` | `/bin/sh -c script` | `a b` became `$0`; only the script ran |
| Python `subprocess.run(shlex.join(words), shell=True)` | yes, one level, quoted | `[a b]` `[it's]` |
| Node `spawnSync("printf", ["[%s]\\n", "a b", "it's"], {shell: true})` | yes, args joined with spaces, unquoted | `Syntax error: Unterminated quoted string` |
| Node `spawnSync("printf", [...])` (no `shell`) | no | `[a b]` `[it's]` |
| Java `Runtime.exec(new String[]{...})` | no | `[a b]` |
| Java `Runtime.exec("printf [%s]\\n 'a b'")` | no shell, splits on whitespace, quotes are ordinary characters | `['a]` `[b']` |
| Ruby `system("printf", "[%s]\n", "a b")` | no | `[a b]` |
| Ruby `system("printf \"[%s]\\n\" a b")` | yes | `[a]` `[b]` |
| Perl `system("printf", "[%s]\n", "a b")` vs `system(q{printf "[%s]\n" a b})` | no / yes | `[a b]` / `[a]` `[b]` |
| PHP `escapeshellarg("it's")` | quoting function | `'it'\''s'` (another valid spelling of the same word) |
| Go `exec.Command("printf", "[%s]\n", "a b", "it's")` | no | `[a b]` `[it's]` |

Documentation:

- Python: with `shell=True` on POSIX the shell is `/bin/sh`; "If args is a sequence, the
  first item specifies the command string, and any additional items will be treated as
  additional arguments to the shell itself"
  ([subprocess](https://docs.python.org/3/library/subprocess.html#popen-constructor)).
  `shlex.quote` "is not guaranteed to be correct on non-POSIX compliant shells or shells
  from other operating systems such as Windows"
  ([shlex](https://docs.python.org/3/library/shlex.html#shlex.quote)).
- Node.js: `exec` and `shell: true` use `/bin/sh` on Unix; passing `args` together with
  `shell: true` is deprecated since v22.15.0 / v23.11.0 (DEP0190), and the docs say never to
  pass unsanitized input to a shell
  ([child_process](https://nodejs.org/api/child_process.html)).

Python, run here:

```console
$ python3 -c 'import shlex, subprocess, sys; c = shlex.join(sys.argv[1:]); print(c, flush=True); subprocess.run(c, shell=True)' printf '[%s]\n' 'a b' "it's"
printf '[%s]\n' 'a b' 'it'"'"'s'
[a b]
[it's]
```

## ssh

- ssh appends its arguments to the command "separated by spaces, before it is sent to the
  server" ([ssh(1)](https://man.openbsd.org/ssh)), and "all commands are run under the
  user's login shell" ([sshd(8)](https://man.openbsd.org/sshd)). Quoting that the local shell
  removed is gone; the remote shell splits the joined text again.
- So pass ssh **one** argument, the finished line: `ssh host "$(proofkit sh quote -- CMD
  ARG...)"`, or in code `["ssh", host, shlex.join(words)]`.
- The remote login shell is the user's entry in the server's password database
  (`getent passwd USER`, last field). zsh expands a word like `=ls`: `proofkit sh quote`
  quotes it, `shlex.join` does not (the bare-words trap in SKILL.md). fish, csh, tcsh and a
  Windows server's shell are not POSIX shells: send the data on standard input instead, or run
  a script file that is already on the server.

What the server's shell receives from `ssh host printf '[%s]\n' 'my file'`, simulated with
`sh -c "$*"` (the joined arguments, read by a shell):

```console
$ set -- printf '[%s]\n' 'my file'; sh -c "$*"
[my]n[file]n
```

Both the space in `my file` and the backslash of `\n` were lost.

## docker exec, kubectl exec, sudo, env

They run the words after the command as argv, with no shell:

- docker: "The command must be an executable. A chained or a quoted command doesn't work":
  `docker exec -it my_container sh -c "echo a && echo b"` works,
  `docker exec -it my_container "echo a && echo b"` does not
  ([docker container exec](https://docs.docker.com/reference/cli/docker/container/exec/)).
- kubectl: `kubectl exec POD -- COMMAND [args...]`
  ([kubectl exec](https://kubernetes.io/docs/reference/kubectl/generated/kubectl_exec/)).

Add `sh -c` only for pipes, redirections or variables of the container, and pass values as
positional parameters so the script needs no quoting of data:

```sh
docker exec db sh -c 'pg_dump -U "$1" "$2" | gzip -c' sh app "$database" > dump.sql.gz
kubectl exec web-0 -- sh -c 'ls -l -- "$1"' sh "/data/it's here"
```

A redirection after `sudo cmd` is opened by your own shell, before sudo starts; for a
root-owned file use `sudo tee -a FILE` (data on standard input) or `sudo sh -c '... >> FILE'`
built as in SKILL.md step 4.

## find and xargs

`find -exec CMD {} +` passes the names as argv (no quoting involved). Plain `xargs` has its
own quote rules and splits on blanks:

```console
$ printf '%s\n' "it's here.txt" | xargs printf '[%s]\n'
xargs: unmatched single quote; by default quotes are special to xargs unless you use the -0 option
$ printf '%s\0' "it's here.txt" 'b c.txt' | xargs -0 printf '[%s]\n'
[it's here.txt]
[b c.txt]
```

(GNU findutils; BSD xargs words the error differently.) Use `find -print0 | xargs -0`, or
`find -exec`.

## GitHub Actions

- `run:` without `shell:` runs `bash -e {0}` on Linux and macOS runners (`sh -e {0}` when
  bash is missing); `shell: bash` runs `bash --noprofile --norc -eo pipefail {0}`
  ([workflow syntax](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax)).
- "The expressions inside `${{ }}` are evaluated and then substituted with the resulting
  values" before the script runs
  ([script injections](https://docs.github.com/en/enterprise-server@3.20/actions/concepts/security/script-injections)).
  A PR title, branch name or issue body inside `run:` is shell text, written by whoever
  opened the PR.
- Fix: an intermediate environment variable, then `"$NAME"` in the script
  ([secure use](https://docs.github.com/en/enterprise-server@3.20/actions/reference/security/secure-use#good-practices-for-mitigating-script-injection-attacks)).
- Write the script as a block scalar (`run: |`), so YAML adds no escaping of its own.

## Makefile

- GNU make runs each recipe line with `$(SHELL)`, `/bin/sh` unless the makefile sets it
  ([choosing the shell](https://www.gnu.org/software/make/manual/html_node/Choosing-the-Shell.html)),
  after expanding make variables; write `$$` for a `$` the shell should see
  ([variables in recipes](https://www.gnu.org/software/make/manual/html_node/Variables-in-Recipes.html)).
- Quote for the shell first, then double the dollars (SKILL.md step 5 runs both).

## Dockerfile

- Shell form (`RUN cmd args`) goes through a command shell; exec form (`RUN ["cmd", "arg"]`)
  "doesn't automatically invoke a command shell", and needs double quotes because it is JSON
  ([Dockerfile reference](https://docs.docker.com/reference/dockerfile/#shell-and-exec-form)).
- Write exec form from words with a JSON encoder instead of by hand:

```console
$ python3 -c 'import json, sys; print(json.dumps(sys.argv[1:]))' printf '[%s]\n' "it's" 'C:\temp'
["printf", "[%s]\\n", "it's", "C:\\temp"]
```

## crontab

"A `%` character in the command, unless escaped with a backslash (`\`), will be changed
into newline characters, and all data after the first `%` will be sent to the command as
standard input" ([crontab(5)](https://manpages.debian.org/trixie/cronie/crontab.5.en.html)).
`date +%F` in a crontab line must be `date +\%F`; a script file avoids the question.

## Shells outside the scope

- **zsh** (native mode) is in scope for lines from `proofkit sh quote`, which quotes a word
  that starts with `=`. A line from `shlex.join` is not safe there: `=word` expands to a
  command path; see SKILL.md
  ([roundtrip.LOG.txt](https://github.com/Perdume/proofworks/blob/main/research/shell-quoting/roundtrip.LOG.txt)).
- **fish, csh, tcsh**: different quote and history rules; not modelled.
- **PowerShell, cmd.exe** (and Python's `subprocess` with a list on Windows, which builds a
  command line by Microsoft C runtime rules): not modelled. Pass argument arrays and say the
  quoting is not tool-checked.
- POSIX shell quoting itself: [Shell Command Language, 2.2
  Quoting](https://pubs.opengroup.org/onlinepubs/9799919799/utilities/V3_chap02.html).
