# gitconfig

Read, check and edit git config files (`~/.gitconfig`, `.git/config`,
`.gitmodules`, `git config --file` targets) without running git, and get
exactly what git gets.

git's config format looks like INI and is not. Line continuation, quotes in
the middle of values, escapes, inline `;`/`#` comments, case rules (section
and name ignore case, subsections do not) and whitespace each have their own
rule, and other readers get them wrong in ways that change values: go-git
returns a continued alias with a line feed in it and treats `bare = yes` as
not bare; the npm `ini` package keeps comments and quotes and accepts files
git refuses ([FINDINGS.md](FINDINGS.md)). This crate is a line-by-line port
of git's own tokenizer and editor, checked against the git binary.

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.
- Same accept/reject decision as git, same `key -> values` list in the same
  order, same `bad config line N`.
- `git config --type=bool|int|bool-or-int` value rules.
- Edits (`set`, `add`, `unset`, `unset-all`, `replace-all`,
  `--fixed-value`, `rename-section`, `remove-section`) produce the same
  bytes as `git config`, so comments and layout survive.
- A canonical writer whose output git reads back unchanged.
- A linter for the constructs on which readers (and git's own section
  editor) disagree.

## Use

```rust
let text = b"[user]\n\tname = Ada\n[remote \"origin\"]\n\turl = git@example.com:r.git\n";
let cfg = gitconfig::parse(text)?;
assert_eq!(cfg.get_str("user.name"), Some("Ada"));
for e in cfg.get_all("remote.origin.fetch") { /* in file order */ }
let bare: Option<Result<bool, _>> = cfg.get_bool("core.bare");

// Same bytes `git config remote.origin.url https://...` would write.
let edited = gitconfig::edit::set(Some(text), "remote.origin.url", b"https://example.com/r.git")?;
let added = gitconfig::edit::add(Some(&edited), "remote.origin.fetch", b"+refs/heads/*:refs/remotes/origin/*")?;
```

`parse` follows git 2.45 and later. Up to 2.44, unquoted tabs inside a
value became spaces; `parse_with(text, Dialect::Git244)` gives that reading.
Nothing else in the grammar changed between the two.

`Entry` gives the key (`section[.subsection].name`, canonical case), the
value (`None` for a variable written without `=`, which booleans read as
true), git's line number and the byte span the entry occupies.
`gitconfig::list` returns exactly what `git config --list [-z]` prints,
including the entries git printed before dying on a bad line.

CLI:

```
gitconfig list [-z] FILE                       # git config -f FILE --list
gitconfig get [--type bool|int|bool-or-int] [--all] FILE KEY
gitconfig set|add FILE KEY VALUE
gitconfig unset|unset-all FILE KEY [--fixed-value V]
gitconfig replace-all FILE KEY VALUE [--fixed-value V]
gitconfig rename-section [--git-scanner] FILE OLD NEW
gitconfig remove-section [--git-scanner] FILE NAME
gitconfig canonical FILE
gitconfig lint FILE...                         # exit 1 if anything found
```

## What "same as git" means and how it is checked

The oracle is git 2.43 (Ubuntu's build with the 2.43.7 security fixes).
`make verify` replays a recorded differential run of 129,909 cases, without
needing git:

| family | cases | what |
|---|---:|---|
| curated | 98 | the round-5 probe corpus and the corners of every rule |
| values<=5 | 66,430 | **every** value of up to 5 bytes over `a`, SP, TAB, `"`, `\`, `;`, `n`, LF, CR (one byte per class the value grammar distinguishes), followed by another line |
| headers<=4 | 7,381 | **every** section header body of up to 4 bytes over `a A . SP " \ ] TAB -` |
| grammar | 15,000 | random files from the line grammar (headers, entries, comments, CRLF, BOM, junk lines) |
| mutants | 10,000 | byte insertions, deletions and replacements of those |
| canonical | 5,000 | `write_canonical` output of accepted files |
| get | 6,000 | `--get`/`--get-all` with `--type=bool|int|bool-or-int` |
| edit | 20,000 | set, `--add`, `--replace-all`, `--unset`, `--unset-all`, `--fixed-value`, `--rename-section`, `--remove-section`, on existing and missing files, with valid and invalid keys and names |

For each case git's exit status, standard output, the file afterwards and
the line number in `bad config line N` are folded into one digest per 500
cases; gitconfig has to reproduce every digest. `make verify-full` runs git
on all 129,909 cases again (0 mismatches, and the record reproduces byte for
byte) and on 20,000 cases from a seed that was never recorded (0
mismatches).

Things git 2.43 does that gitconfig deliberately does not do:

- crash: `--fixed-value` against a variable without a value dereferences
  NULL in 2.43 (exit 139). gitconfig treats it as a match, as current git
  does; the test still predicts each of the 28 crashes in the corpus.
- rewrite the file when `rename_section`/`remove_section` matched nothing
  (git creates a missing file and cuts lines at NUL bytes, then exits 128).
  gitconfig returns `EditError::NoSuchSection` and no output.

Everything else, including git's section editor treating continuation
lines that start with `[` as headers, is reproduced as git does it: the
point of `edit` is to write what git writes. `gitconfig lint` tells you
when a file is one where that matters ([FINDINGS.md](FINDINGS.md) §1).

For section rename/remove there is also a correct version:
`edit::remove_section_parsed` / `edit::rename_section_parsed` find sections
with the parser. On files without scanner hazards they write exactly what
git writes; on the others they change exactly the named section where git
deletes the wrong variables, misses the section or leaves a file it then
refuses to read (removing an `[alias]` section that holds a multi-line
shell alias is enough). The CLI uses these unless given `--git-scanner`.

## Performance

The tokenizer is a single pass with no backtracking. On 4 MiB inputs: one
continued value 290 MiB/s, 180k entries 75 MiB/s, 250k sections 45 MiB/s
(`make verify` checks for linear time). Real config files are a few KiB.
