# Findings: where six `.env` loaders read the same file differently

Observed with python-dotenv 1.2.4, npm dotenv 18.0.10, Node.js 22.23.5 (`--env-file`),
godotenv 1.5.1, compose-go 2.17.0 (Docker Compose) and dotenvy 0.15.7, in a clean
environment. Every reproducer below is a case in [conformance/cases.jsonl](conformance/cases.jsonl)
or a rule example (`dotenv-canon explain CODE` prints how each loader reads it), and
`make verify-full` re-runs the real loaders on all of them. Bytes are written as escaped
strings. "Silent" means the loader reports no error.

The most consequential ones are those where a file that looks ordinary loses or corrupts a
variable without any error.

## Silent data loss or corruption

| # | loader | input | what happens | everyone else |
|---|---|---|---|---|
| 1 | Node 22 | `"A= \nB=2\n"` | `A` becomes `"B=2"` and `B` is never set: a trailing space after `=` makes Node take the next line as the value | `A=""`, `B="2"` |
| 2 | Node 22 | `"export A=\n"` | sets a variable literally named `export A` | `A=""` |
| 3 | Node 22 | `"A='x'\n  #B=1\n"` | an indented comment after a quoted value becomes a variable named `#B` | comment ignored |
| 4 | Node 22 | `"\ufeffA=1\n"` | the byte-order mark stays in the key: the variable is `\ufeffA`, so `A` is unset | `A="1"` (godotenv fails) |
| 5 | Node 22 | `"A=\"a\\\"b\"\n"` | an escaped quote ends the value: `a\` | `a"b` (python, godotenv, Compose, dotenvy), `a\"b` (npm) |
| 6 | npm dotenv | `"__proto__=x\n"` | the key is assigned to a plain object, which sets its prototype: the variable is lost | set |
| 7 | npm dotenv | `"A=1 #\u2028B=2\n"` | U+2028/U+2029 end the line (JavaScript's multiline `^`/`$`), so text inside a comment defines `B` | `A="1"` only |
| 8 | npm dotenv | `"É=1\n"` | keys outside `[\w.-]` are skipped | python, Node, Compose set it; godotenv and dotenvy fail |
| 9 | godotenv | `"A=x # a # b\n"` | the value ends at the *last* whitespace-`#` of the line: `x # a` | `x` |
| 10 | godotenv, Compose | `"A= # c\n"` | the comment is the value: `# c` | `""` |
| 11 | Compose | `"A=x\t# c\n"` | a tab before `#` does not start a comment: `x\t# c` | `x` |
| 12 | Compose | `"A=\"\\0t\"\n"` | `\0` is taken as an octal escape that fails, leaving `\t` (backslash, t) | `\0t` (python, npm, Node), `0t` (godotenv); dotenvy fails |
| 13 | Compose, dotenvy | `"A='x\r\ny'\r\n"` | a CR LF inside quotes keeps its CR: `x\r\ny` | `x\ny` |
| 14 | python-dotenv | `"A=1\nA\n"` | a bare `KEY` line means "unset": the earlier `A=1` is dropped | npm, Node, Compose keep `A="1"`; godotenv and dotenvy fail |
| 15 | python-dotenv | `"B=x\nA='${B}'\n"` | `${NAME}` is expanded inside single quotes: `A="x"` | `${B}` literally |
| 16 | python-dotenv | `"export =1\n"` | the line is skipped silently | npm, Node, dotenvy set `export`; godotenv sets a variable with an empty name; Compose fails |
| 17 | dotenvy | `"A=1\nA=2\n"` | the first definition wins (`1`) | the last (`2`) |
| 18 | dotenvy | `"A=a\\\\tb\n"` | a backslash escapes in an unquoted value: `a\tb` | `a\\tb` |
| 19 | godotenv | `"A=\"a\\tb\"\n"` | an unknown escape drops the backslash: `atb` | `a<TAB>b` (python, Compose), `a\tb` (npm, Node); dotenvy fails |

## Loader errors on ordinary-looking files

| # | loader | input | what happens |
|---|---|---|---|
| 20 | dotenvy | `"A='x'  # it's\nB=2\n"` | fails: a quote character in a comment that follows two spaces is parsed as an opening quote; the other five read `A="x"`, `B="2"` |
| 21 | dotenvy | `"A=1 "` | fails: trailing whitespace at the end of the file (with a final line break it is fine) |
| 22 | dotenvy | `"A=a b\n"` | fails on a space in an unquoted value; the other five read `a b` |
| 23 | godotenv | `"\ufeffA=1\n"` | fails on a byte-order mark |
| 24 | godotenv | non-ASCII keys | keys are checked byte by byte (`unicode.IsLetter(rune(byte))`), so whether a UTF-8 key is accepted depends on which bytes its characters happen to encode to |

## A name that `process.env` cannot hold

| # | loader | input | what happens |
|---|---|---|---|
| 25 | Node 22, npm dotenv | `"0=x\n"` | the variable is set, and the program or its children cannot see it, in two opposite ways |

A name that is an array index to JavaScript (`0`, `5`, any integer up to 4294967294 written
without a sign or a leading zero) is not a named property, and `process.env` answers named
properties only. Measured with Node 22.23.5:

- `node --env-file` and `process.loadEnvFile` put the variable into the process environment
  (the diagnostic report lists it), but `process.env["0"]` is `undefined`,
  `"0" in process.env` is false, and a child started through `child_process` does not get
  it, because Node copies a child's environment through `process.env`. The same holds for
  such a variable inherited from the shell: this is `process.env`, not the loader.
- npm dotenv's `config()` assigns `process.env["0"] = "x"`, which lands on the JavaScript
  object and not in the environment. The program reads it back and a child gets it, while
  the process's own environment (native code, the diagnostic report) does not have it.

Both models say that `0` is set, each by its loader's definition: the environment for Node,
the object that `config()` fills for npm dotenv. The Node oracle reads through `process.env`
and cannot see such names, so the recorded corpus holds none;
`research/dotenv-canon/generated.py` checks them against the diagnostic report of a fresh
Node process per file (285 generated files, the environment equals the model in each). The
portable grammar rejects the line in any case: a key does not start with a digit.

## Numbers

On the 91,364-file recorded corpus the six real loaders do not all give the same result (the
same variables, and all succeeding or all failing) on 64,384 files (70.5%): 89% of the
exhaustive short values, 81% of the line structures, 24% of the single-character files, 41%
of the interpolation forms. The rule examples alone produce up to five different readings of
one line (`A="q"trail`), and the conformance suite has files with six different readings
([COMPLIANCE.md](conformance/COMPLIANCE.md)). On its 127 rejected cases, each loader is the only
one with its reading in 73 (Compose) to 91 (dotenvy) cases.

## Status upstream

These are the behaviours of the pinned releases, reproduced against the real loaders by
`make verify-full`. Whether later releases changed them was not re-checked in this round, and
no upstream issues have been filed from this repository. Items 9–12 and 18–21 follow from code
paths quoted in the model files (`src/dialect/*.rs`).
