# Bare words that a shell does not read as themselves

Evidence for `proofkit sh quote` ([crates/proofkit](../../../crates/proofkit)): which
words made only of characters that need no quoting are still read as something else by
a real shell, and where on the line.

Python's `shlex.quote`, and the `shlex` crate behind `proofkit sh quote`, leave a word
bare when it has only letters, digits and `@%+=:,./-_` in it. That is a statement about
characters. `record.py` asks the shells about words: each of 9,729 candidates is run four
times in each shell, bare and inside single quotes, as an argument and as the name of the
command,

```sh
printf '<%s>' x WORD        printf '<%s>' x 'WORD'
WORD x                      'WORD' x
```

in an empty directory, with a `PATH` that holds `printf` and nothing else (mksh has no
`printf` of its own), and in bash and zsh with a function that prints its arguments when
the shell finds no such command. Where the bare run and the quoted run of a pair differ
(output, error text or exit status), the shell did not read the bare word as the word.
Quoting never changes which builtin or function runs, so those come out equal.

The candidates: every word of one character and of two (the second from
`aB0=+:,./-%@_`), every word of three (the last two from `a0=+:,./-_`), every word of up
to four characters from `a0_.=+` (names with dots), and 244 chosen ones (assignments and
near misses, a leading `=`, names with dots, the reserved words, builtins and aliases in
the manuals of these shells and words that only look like them, ordinary words).

```sh
python3 research/proofkit/sh-bare-words/record.py > crates/proofkit/tests/data/sh-bare-words.tsv
```

Needs every shell below on the `PATH` (Debian and Ubuntu: `apt-get install dash bash zsh
ksh93u+m mksh busybox-static yash`); about three minutes on four cores. Each line of the
output is the word, the shells that read it differently as an argument, and the shells
that do as the command name. A shell is written `mksh(alias)` when the word is the name
of an alias that the shell defines by itself. `crates/proofkit/tests/oracle.rs` replays
the file: `sh quote` must quote exactly the words recorded here, in exactly that place.

## Results (2026-12-09, Linux x86-64)

Nine shells: dash 0.5.12, bash 5.2.21 (also as `bash --posix`), zsh 5.9 (also as
`zsh --emulate sh`), ksh 93u+m 1.0.8, mksh R59, busybox 1.36.1 `sh`, yash 2.55.

Of the 9,729 words, 7,882 are read as themselves by all nine in both places. The others:

| words | where | which shells | what the shell does |
|---|---|---|---|
| 336: every word that starts with `=`, except `=` alone | anywhere | zsh (not in sh emulation) | puts the path of the command there (`=ls` becomes `/usr/bin/ls`), or stops with `x not found` |
| 884: `NAME=...` | first word | all nine | an assignment; the next word is the command |
| 73: `NAME+=...` | first word | bash, zsh, ksh93, mksh | an assignment that appends; dash, busybox sh and yash run a command of that name |
| 178: `a.b=...`, `.sh.x=...`, `a.b+=...` (names with dots) | first word | ksh93 | an assignment to a variable of a compound (`a.b=c: is not an identifier`) |
| 180: `1=...`, `10+=...` (digits for a name), and 47 more: `+=...` | first word | zsh | an assignment to a positional parameter, or to nothing |
| 115: every word that starts with `%` | first word | zsh | a job to bring to the foreground |
| `if then else elif fi case esac for while until do done` | first word | all nine | a reserved word: a syntax error, or a statement (`until x` in zsh is a loop that never ends, `while x` runs `x`) |
| `in` | first word | all but zsh | a syntax error |
| `function` | first word | all but dash | a reserved word |
| `select` | first word | bash, zsh, ksh93, mksh | a reserved word |
| `time` | first word | bash, zsh, ksh93 | a reserved word (`time x` runs `x` and prints its times; mksh does the same for `'time' x`) |
| `coproc` | first word | bash, zsh | a reserved word |
| `namespace` | first word | ksh93 | a reserved word |
| `foreach end nocorrect` | first word | zsh | a reserved word |
| `repeat` | first word | zsh (not in sh emulation) | a reserved word |
| `autoload functions hash history integer local login nameref r type` | first word | mksh | an alias mksh defines by itself (`r` is `fc -e -`, `type` is `whence -v`) |
| `run-help which-command` | first word | zsh (not in sh emulation) | an alias zsh defines by itself (`man`, `whence`) |

`NAME` is a letter or `_` followed by letters, digits and `_`. A name with dots, for
ksh93, has letters, digits, `_` and dots and does not start with a digit; after a dot, or
after two dots in a row, comes a letter, `_` or the `=` itself (`a.b`, `.a`, `a..b`, `a.`,
`..`; not `a.1`, `...`, and not `a.` before `+=`).

Not on the list, and read as themselves by every shell here: `1a=b`, `a.1=b`, `1.5=x`,
`a-=b`, `a:=b`, `--opt=value`; `declare`, `export`, `float`, `readonly`, `typeset`,
`enum`, `compound`, `source`, `nohup`; `If`, `iff`, `done1`; and every builtin tried
(`exit`, `eval`, `exec`, `command`, `noglob`, `-`, `read`, `trap`, `kill` and the others
in `record.py`).

`proofkit sh quote` puts single quotes around exactly the words of every row but the last
two, in exactly these places, around `=` alone (one rule for every word with a leading `=`),
and around a first word that starts with `-` or `+`:

**A first word with a leading `-` or `+`** is read as itself on a line of a script, which is
what the file records. But a line is also handed over whole, and then its first character
decides. As the argument of `sh -c` a line that starts with such a word runs in none of the
nine shells, which take it for an option of their own (`sh -c '-x a'`: `Illegal option`), and
`eval` does the same with a leading `-` in bash, ksh93, mksh and yash. In single quotes the
word is run by all nine in both ways, but for `-` alone, which zsh takes for a modifier
however it is written.

**A first word with a leading `%`** is a job for bash however it is written: `%1`, `'%1'` and
`\%1` all end in `fg: no job control`. Bare and quoted come out equal, so the file names zsh
alone. Quotes help there and not in bash; `env %1 x` runs a program of that name in all nine.

```sh
python3 research/proofkit/sh-bare-words/first-word.py   # both paragraphs, 15 words in each shell
```

**Aliases are left alone.** An alias is a setting of the shell that reads the line, and
quoting the word switches the alias off. That is no gain where the alias is all there is:
mksh has no `type`, `hash` or `local` besides these aliases, so `'type' ls` ends in
`type: inaccessible or not found` there while `type ls` works in all nine. A line whose
first word is `r`, `integer` or `login` does run something else in mksh than elsewhere,
and so does any first word that the reader's own startup files made an alias (bash
replaces aliases only in an interactive shell, in POSIX mode or with `expand_aliases`
set).

Not measured: the shells of the BSDs and of macOS (its `/bin/sh` is bash 3.2 in POSIX
mode, its login shell zsh), ksh88, and other versions than the ones above.

The scripts of [`research/shell-quoting`](../../shell-quoting) run whole lines through
dash, bash and zsh: lists of words with every kind of character come back unchanged from
all of them, zsh included.
