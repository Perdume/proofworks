# The portable `.env` grammar

This is the grammar `dotenv-canon` enforces. A file in it is read the same way by six
widely used loaders:

| id | loader | entry point modelled |
|---|---|---|
| `python` | python-dotenv 1.2.4 | `load_dotenv()` / `dotenv_values()` |
| `npm` | npm `dotenv` 18.0.10 | `dotenv.config()` / `dotenv.parse()` |
| `node` | Node.js 22.23.5 | `node --env-file` / `process.loadEnvFile()` |
| `godotenv` | github.com/joho/godotenv 1.5.1 | `godotenv.Load()` / `godotenv.Read()` |
| `compose` | Docker Compose (compose-go 2.17.0) | project `.env` and `env_file:` |
| `dotenvy` | dotenvy 0.15.7 (Rust) | `dotenvy::dotenv()` / `from_path()` |

**Guarantee.** If the strict parser (`dotenv_canon::parse`, `dotenv-canon check`) accepts a
UTF-8 file, each of the six loaders, run in an environment that does not already define the
file's keys, sets exactly the variables the parser returns, with exactly those values, and
reports no error. Section 5 says how this is established and what it rests on.

Nothing in the grammar refers to another variable, so a file's reading does not depend on
the environment. Whether a loader lets the file replace a variable that is already set is
loader configuration, not syntax; by default all six keep the existing value.

## 1. Characters

The grammar reads Unicode scalar values (a file must be valid UTF-8). Two sets recur:

* **control**: general category Cc, U+0000–U+001F and U+007F–U+009F.
* **space**: every character some loader treats as whitespace (the union of Python's
  `str.isspace`, ECMAScript `\s`, Go's `unicode.IsSpace` and Rust's `char::is_whitespace`):
  U+0009–U+000D, U+001C–U+0020, U+0085, U+00A0, U+1680, U+2000–U+200A, U+2028, U+2029,
  U+202F, U+205F, U+3000, U+FEFF.

| set | characters |
|---|---|
| `key-start` | `A`–`Z`, `a`–`z`, `_` |
| `key-char` | `key-start`, `0`–`9`, `.` |
| `bare-char` | anything except control, space, `"` `#` `$` `'` `\` |
| `bare-first` | `bare-char` except `` ` `` |
| `sq-char` | anything except `'`, `\`, and control other than TAB and LF |
| `dq-char` | anything except `"`, `$`, `\`, and control other than TAB and LF |
| `ctext` | anything except control other than TAB, U+2028, U+2029 |

`SP` is U+0020, `TAB` U+0009, `LF` U+000A, `CR` U+000D.

## 2. Grammar

```abnf
file        = line *( eol line )
eol         = LF / CR LF
line        = "" / "#" *ctext / binding

binding     = word [ 1*SP word ] *SP "=" value-part     ; see S2-S4 for the second word
word        = key-start *key-char

value-part  = "" / *SP value tail                     ; spaces must be followed by a value
value       = bare / squoted / dquoted
bare        = bare-first *bare-char
squoted     = "'" *( sq-char / "\" sq-char ) "'"
dquoted     = DQUOTE *( dq-char / "\n" ) DQUOTE        ; "\n" is a backslash and the letter n
tail        = "" / SP "#" *ctext                       ; exactly one space before "#"
```

The value of a binding is:

* `bare`: its characters;
* `squoted`: the characters between the quotes, unchanged (a backslash stays a backslash);
* `dquoted`: the characters between the quotes, with each `\n` replaced by LF;
* empty if `value-part` is empty.

A quoted value may span lines (a literal LF is an `sq-char` and a `dq-char`). A file may end
with or without a final line break.

**Side conditions.** A file in the grammar is accepted only if also:

* **S1** no key is defined twice;
* **S2** when a binding has two words, the first is `export`, and the key is the second;
* **S3** a binding with `export` has a non-empty `value-part` (`export A=''` is fine,
  `export A=` is not);
* **S4** a binding whose only word is `export` has no space before `=` (`export=1` sets
  `export`; `export =1` is rejected);
* **S5** the key is not `__proto__`;
* **S6** a single-quoted value contains no match of `\$\{[^}:]*(:-[^}]*)?\}`;
* **S7** in the text of an inline comment (`tail`), no `#` follows SP, TAB or U+00A0.

## 3. Unambiguity

The context-free part is LL(1). `src/grammar.rs` holds it as data: 21 nonterminals over 20
character classes (LF, CR, SP, TAB, `#`, `=`, `'`, `"`, `\`, `$`, `` ` ``, `.`, `_`, `n`,
other ASCII letters, digits, U+2028/U+2029, other spaces, other controls, everything else).
`ll1_conflicts()` computes FIRST and FOLLOW sets and the predict sets of every pair of
alternatives; the test `grammar_is_ll1` requires that no two overlap. An LL(1) grammar is
unambiguous, so every accepted file has exactly one derivation and therefore one reading of
every key and value.

Two further tests tie the grammar to the code:

* `classes_partition_the_scalars_and_match_the_parser` checks all 1,112,064 scalar values:
  each falls in exactly one class, and the class sets above agree with the predicates the
  hand-written parser uses.
* The hand-written parser (`canon.rs`) and a parser driven only by the LL(1) predict table
  plus the side conditions (`grammar::LlParser`) give the same verdict and the same bindings
  on every file of up to 4 tokens over a 26-token alphabet (493,534 files; 5 tokens in
  `make verify-full`) and on 80,000 random sentences of the grammar and mutations of them.

## 4. What is rejected, and why

Every construct outside the grammar is one on which the six loaders split. Each rejection has
a rule; `dotenv-canon explain RULE` prints the rule, a minimal example and how each loader reads
the example, and the test `every_rule_example_is_rejected_by_that_rule_and_splits_the_loaders`
runs every example through the six models.

| code | name | the split |
|---|---|---|
| F01 | bom | Node keeps the byte-order mark in the first key; godotenv fails |
| F02 | control-character | controls are whitespace, text or line breaks depending on the loader; Compose and dotenvy keep the CR of a CR LF inside quotes |
| F03 | line-separator | npm dotenv breaks lines at U+2028/U+2029 |
| L01 | indented | Node reads an indented comment after a quoted value as a variable `#B` |
| L02 | trailing-whitespace | Node takes the next line as the value of `KEY= `; dotenvy fails on trailing space at end of file |
| L03 | no-equals | a bare `KEY` unsets the key in python-dotenv, is skipped by npm and Node, looked up in the environment by Compose, fails godotenv and dotenvy |
| L04 | bad-key | `-`, leading digits and non-ASCII keys are accepted by some loaders and rejected by others |
| L05 | export-empty | Node sets a variable named `export A` |
| L06 | export-ambiguous | `export =1`: four different results |
| L07 | duplicate-key | dotenvy keeps the first definition, the others the last |
| L08 | reserved-key | npm dotenv loses `__proto__` |
| V01 | unquoted-whitespace | dotenvy fails on spaces in bare values; trimming sets differ |
| V02 | unquoted-hash | npm and Node start a comment at any `#` |
| V03 | dollar | four different expansion syntaxes, two loaders that never expand |
| V04 | backslash | six different escape sets |
| V05 | unquoted-quote | dotenvy reads quotes shell-style; npm and Node strip backticks |
| V06 | after-quote | text after a closing quote: five different results |
| V07 | unterminated-quote | fails, rest of line, or rest of file |
| V08 | single-quote-interpolation | python-dotenv expands `${NAME}` inside single quotes |
| V09 | comment-after-empty | godotenv and Compose read `# comment` as the value of `KEY= # comment` |
| C01 | comment-spacing | Compose keeps a tab-separated comment in the value; dotenvy fails on a quote in a comment after two spaces |
| C02 | comment-hash | godotenv ends the value at the last whitespace-`#`, the others at the first |

The grammar is deliberately conservative: it rejects some files on which the six happen to
agree (an indented line, a trailing space before a line break, two spaces before an inline
comment), because the same construct splits them in a neighbouring context. The formatter
rewrites those files into the grammar.

## 5. How the guarantee is established

1. **Models.** `src/dialect/` holds an executable model of each loader, ported from its source
   at the pinned version, including its regular expressions (npm dotenv's and Compose's
   patterns run on a small backtracking engine with their JavaScript and Go semantics).
2. **Models = loaders.** 91,364 generated files (exhaustive short values, line structures,
   whitespace, pairs of constructs, every interesting character, interpolation forms, random
   files) were run through the six real loaders. `tests/data/oracle-record.tsv` stores a
   64-bit digest of each loader's results per 256 files; `tests/corpus.rs` requires every
   model to reproduce every digest, i.e. the same variables, values and success or failure as
   the real loader on every file. `make verify-full` re-runs the real loaders and requires
   the same digests.
3. **Grammar ⇒ agreement, on the models.** `tests/soundness.rs` runs every accepted file of
   these sets through the six models and requires exactly the parser's variables and no
   error: every value of up to 5 symbols after `A=` (813,616 files), every line structure of
   up to 6 symbols (1,111,111 files), every inline comment of up to 6 symbols after three
   kinds of value and as a full-line comment (2,391,484 files), 60,000 random sentences of the
   grammar and mutations of them, and the whole recorded corpus. About 1.42 million accepted
   files in all. `make verify-full` goes one symbol deeper and runs five times the random
   files: about 11 million accepted files.
4. **Grammar ⇒ agreement, on the real loaders.** `make verify-full` writes 68,685
   accepted files (random sentences and the formatter's output for corpus files) and runs the
   six real loaders on them: every loader must read exactly the parser's variables. It also
   re-runs the real loaders on every case of the conformance suite.

The guarantee is therefore an exhaustive result up to the stated bounds plus random testing
beyond them, for the pinned versions. It is not a proof about unbounded files; it is as
strong as the models' fidelity, which the recorded corpus pins down. A new loader version
can change it: re-run `make verify-full` against the new version.

## 6. Canonical form

`dotenv-canon fmt` writes the variables a file sets (the six loaders' common reading, or one
loader's reading with `--from`) in a single normal form:

* one `KEY=value` per variable, no `export`, no spaces around `=`;
* keys in order of first definition; full-line comments and single blank lines kept;
  an inline comment kept on its line when S7 allows it there, otherwise moved above it;
* a value is written unquoted if every character is a `bare-char` (and the first is not a
  backtick); otherwise in double quotes with `\n` if it contains a line break and double
  quotes can hold it; otherwise in single quotes; otherwise in double quotes. An empty value
  with an inline comment is written `''`.

A value has no portable spelling exactly when it contains a control character other than TAB
and LF, or when single quotes cannot hold it (a `'`, a backslash before `\` or `'` or at the
end, or `${...}`) and double quotes cannot either (a `"`, `$` or `\`). The formatter then
reports which key and why. `tests/format.rs` checks that `quote()` spells every value of up to
5 symbols correctly when it spells it at all, and that every value that some file of up to 6
symbols spells is one `quote()` can spell (8,108,731 files, 78,565 distinct values).
