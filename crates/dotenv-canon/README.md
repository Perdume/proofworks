# dotenv-canon

A `.env` checker, linter and formatter built on a grammar that six popular loaders read the
same way: python-dotenv, npm `dotenv`, Node.js `--env-file`, godotenv, Docker Compose and
dotenvy.

`.env` has no specification, and the loaders disagree. On a generated corpus of 91,364 files,
the six real loaders do not all give the same result on 70.5% of them. Some of the splits are
silent data loss: Node 22 reads `A= ` followed by a line break as taking the *next line* as
the value; npm `dotenv` loses a key named `__proto__`; godotenv and Compose read
`KEY= # comment` as the value `# comment`; dotenvy keeps the first of two definitions while
the others keep the last ([FINDINGS.md](FINDINGS.md) has 24 of them). A service that is
configured by one runtime in development and another in production can run with different
settings from the same file.

`dotenv-canon` fixes the meaning of a file:

- **check**: accept a file only if it is in the portable grammar ([SPEC.md](SPEC.md)), and
  otherwise name the rule and position (22 rules, `dotenv-canon explain` lists them).
- **lint**: show, key by key, how each of the six loaders actually reads the file.
- **fmt**: rewrite a file into the grammar so that all six read what the source meant (or
  what one chosen loader reads, with `--from`), keeping comments and order, and checking its
  own output against all six before writing it.

The library is `no_std` + `alloc`, has zero dependencies, `#![forbid(unsafe_code)]`, and
builds for `wasm32-unknown-unknown`. It contains executable models of the six loaders that
reproduce the real ones exactly on the whole corpus.

## Use

```
dotenv-canon check .env                  # portable? exit 1 and file:line:col: RULE otherwise
dotenv-canon lint .env                   # which keys the loaders read differently, and how
dotenv-canon lint --only node,compose .env
dotenv-canon fmt .env                    # canonical form on stdout (--write, --check)
dotenv-canon fmt --from compose .env     # keep what Docker Compose reads
dotenv-canon read --dialect python .env  # what one loader sets
dotenv-canon explain C02                 # a rule, its example, and each loader's reading
```

Exit status: 0 clean, 1 findings, 2 usage or I/O error. `fmt --check` in CI keeps a
repository's `.env` files canonical.

```
$ printf 'A=x # c\nB="a\\tb"\nexport C = hello\n' > .env
$ dotenv-canon lint .env
.env: dotenvy fails: parse error
.env: B is read 4 ways:
    "a\tb"                   python, compose
    "a\\tb"                  npm, node
    "atb"                    godotenv
    (not set)                dotenvy
...
$ dotenv-canon fmt --from python .env
A=x # c
B='a	b'
C=hello
```

Library:

```rust
let doc = dotenv_canon::parse(text)?;           // Err(Violation { rule, line, column })
let vars = doc.to_map();                        // what all six loaders set
let all = dotenv_canon::check(text);            // every violation, one per line
let mut loader = dotenv_canon::Loader::new();
let node = loader.load(dotenv_canon::Dialect::Node, text);   // the Node model's reading
let f = dotenv_canon::format(&mut loader, text, None)?;      // canonical text + notes
```

## What is guaranteed, and how it is checked

If `check` accepts a UTF-8 file, each of the six loaders sets exactly the variables `parse`
returns, with those values, without an error. The argument has four parts
([SPEC.md](SPEC.md) section 5):

| part | how | size |
|---|---|---|
| the grammar is unambiguous | LL(1) over 20 character classes, no predict-set conflicts; the hand-written parser equals a table-driven LL(1) parser | 493,534 exhaustive + 80,000 random files (12.8 M + 400 k in `verify-full`) |
| the models are the loaders | each model reproduces the real loader's variables, values and errors (per-256-file digests) | 91,364 files, 0 mismatches |
| accepted ⇒ the six models agree | every accepted file of the exhaustive value, line-structure and comment sets, random sentences and the corpus | 1.42 M accepted files (11 M in `verify-full`) |
| accepted ⇒ the six real loaders agree | real loaders on random accepted files and formatter outputs | 68,685 files in `verify-full`, 0 mismatches |

The formatter's value quoting is checked to be sound (every spelling reads back) and complete
(every value that any file of up to 6 symbols can express, 78,565 of them, is one it can
write); formatting is idempotent and never changes what the loaders read.

Hostile input is safe to feed it: every model, `check`, `parse` and `format` run in time
linear in the input without deep recursion. `tests/hostile.rs` runs 23 adversarial shapes,
such as runs of comment or blank lines, values of unclosed `${` and words between lone
carriage returns, at 200,000 repetitions each on a 1 MiB stack.

The models have two limits of their own. A file beyond one is reported as not modelled,
never as a loader's reading or as a loader's failure:

- **Size.** A reference copies a value, and a value may refer to an earlier one, so each
  line can multiply the size of the last. Ten bytes followed by seven lines of ten
  references each, a file of 392 bytes, make python-dotenv, godotenv, compose-go and
  dotenvy each build a value of 100 MB (measured on the pinned versions); an eighth line
  asks for a gigabyte. A model follows the references of a file until they have fetched
  1 MiB of values (`dialect::MAX_EXPANSION`, more than Linux passes to a process in one
  variable) and stops there with "expansion too large to model". npm dotenv and Node
  expand nothing and have no such limit.
- **Depth.** The Docker Compose model follows compose-go's nested substitution level by
  level, and every level reads the rest of the value again, so its time and memory grow
  with the number of levels times the length of the text. It stops with "interpolation
  too deep to model" at a value with 256 or more `${NAME:-…}`, `${NAME-…}`, `${NAME:+…}`,
  `${NAME+…}`, `${NAME:?…}` or `${NAME?…}` references, and when the nested levels of a
  file have read 1 MiB again: the text read again and the values fetched come out of the
  same megabyte.

`lint` says of such a loader that it "is not modelled on this file" and compares the
others; for a caller of the library, `Loaded::beyond_model` tells the two kinds of error
apart. [`interpolation::Interpolator`](src/interpolation.rs), the Compose model with a
caller's environment, has the same limits for each call, and `with_allowance` puts all the
calls of a whole document under one.

The guarantee covers the pinned versions in [SPEC.md](SPEC.md). For another version, rebuild
the oracles and run `make verify-full`.

## Conformance suite

[conformance/cases.jsonl](conformance/cases.jsonl) is a language-neutral suite: 164 cases,
each with its input, the grammar's verdict (accepted with variables, or rejected with rule
and position) and the reading of each of the six loaders. An implementation in any language
can test itself against it. [conformance/COMPLIANCE.md](conformance/COMPLIANCE.md) tabulates
it: all six loaders read all 37 accepted cases exactly; on the 127 rejected ones, the table
shows who reads each case how.

## Gate

`make verify` (about 30 s): hygiene, wasm32 build, and the test suite above.
`make verify-full` (about 2 minutes once the oracles are built): rebuild the six real loaders,
re-run them on the corpus and require the recorded digests, re-run them on the conformance
cases, run them on fresh canonical files, and the exhaustive tests one symbol deeper.
Oracle sources and scripts are in [research/dotenv-canon/](../../research/dotenv-canon/).
