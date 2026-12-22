# Lines as real shells split them

Evidence for `proofkit sh split` ([crates/proofkit](../../../crates/proofkit)): into which
commands, and which words, real shells split a line made of quotes, backslashes, blanks,
line breaks and characters that mean nothing to them.

Python's `shlex.split` is close to a shell and not the same (see below), so the shells are
asked. `record.py` runs 2,849 lines in each, as the argument of `sh -c`, behind a function `w`
that prints the words it is given; `w` stands first on every line and after every line break
that can end a command. The lines: every ASCII character but NUL escaped outside
quotes and in both kinds of quotes, and bare where it stands for itself; blank lines and
line breaks around and between commands; and random strings of quotes, escapes, blanks,
line breaks, letters (also outside ASCII), CR, VT, FF and the no-break space. No line has
an expansion, an operator or a comment in it, which `sh split` does not read, or ends in a
single backslash, whose meaning POSIX leaves open (`sh split` refuses such a line).

```sh
python3 research/proofkit/sh-split/record.py > crates/proofkit/tests/data/sh-split.tsv
```

Needs every shell below on the `PATH` (Debian and Ubuntu: `apt-get install dash bash zsh
ksh93u+m mksh busybox-static yash`); about two minutes on four cores. Each line of the
output is the line as a JSON string and its commands as a JSON array of arrays of words, or
`null` where the shells refuse it. `crates/proofkit/tests/oracle.rs` replays the file:
`sh split` must find the same commands and words, and refuse the same lines.

## Results (2026-12-22, Linux x86-64)

Nine shells: dash 0.5.12, bash 5.2.21 (also as `bash --posix`), zsh 5.9 (also as
`zsh --emulate sh`), ksh 93u+m 1.0.8, mksh R59, busybox 1.36.1 `sh`, yash 2.55.

All nine agree on 2,848 of the 2,849 lines: 1,954 are split (415 of them into more than one
command) and 894 are refused, each for a quote that is never closed. The other line has a
bare `}` as a word, which closes a block in zsh and is a word to the rest.

What the shells do and `shlex.split` does not:

| written | the shells | `shlex.split` |
|---|---|---|
| `"a\$b"`, ``"a\`b"`` | `a$b`, `` a`b `` | keeps the backslash: `a\$b`, ``a\`b`` |
| a backslash and a line break, in double quotes or outside quotes | both are gone: the line goes on | the line break stays (in double quotes the backslash too) |
| a line break outside quotes | the command ends | one more blank |
| CR outside quotes | a character of the word (`ls a` + CR has the argument `a` + CR) | one more blank |

In double quotes a backslash stands for itself in front of any other character than `$`,
`` ` ``, `"`, `\` and a line break (`"a\nb"`, `"a\!b"`). Only a space, a tab and a line break
end a word: VT, FF and the no-break space do not.

**NUL.** No argument of a program can hold it, and `sh split` and `sh quote` refuse it. In a
script on standard input, `'a` NUL `b'` is `ab` to dash, bash, mksh and busybox sh and `a` to
zsh; ksh93 and yash end in a syntax error.

Not modelled, and different from shell to shell: `$'a\nb'` is a quoted string for bash, zsh,
ksh93, mksh and busybox sh, and `$` in front of `'a\nb'` for dash and yash.
