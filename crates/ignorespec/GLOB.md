# Glob layer: bash's pathname expansion

`ignorespec::glob` answers one question: what does bash print for
`for f in WORD; do printf '%s\n' "$f"; done`? The reference is bash 5.3 (all
20 official patches) in the C locale with `shopt -s globstar nullglob`, and
optionally `dotglob`, `nocaseglob` or `globstar` turned off. The answer
includes brace expansion, the dotfile rules, `**`, a trailing `/`, the order
of the results and bash's corner cases.

Many libraries say they glob "like bash" or "like the shell". On the same
trees, 17 configurations of 13 of them differ from bash on 0.1% to 41% of
3,996 portable patterns. FINDINGS.md has the table, under "Glob layer", with
15 reproducers. One of them is a bug in bash 5.3 itself.

## Using it

```rust
use ignorespec::glob::{expand, Glob, MemTree, Options};

let tree = MemTree::new([(&b"src/a.c"[..], false), (b"src/.hidden.c", false), (b"docs", true)]);
let opts = Options::default(); // globstar on, no dotglob, case-sensitive
assert_eq!(expand(b"**/*.{c,h}", opts, &tree), [b"src/a.c".to_vec()]);
assert_eq!(expand(b"*/", opts, &tree), [b"docs/".to_vec(), b"src/".to_vec()]);

// One path at a time, without listing a tree (for filters and walkers):
let g = Glob::new(b"src/**/*.c", opts);
assert!(g.matches(b"src/a.c", false));
assert!(!g.matches(b"src/.hidden.c", false));
```

- `expand(word, opts, &tree)` is the whole of bash's word expansion as far
  as patterns go. `word` is shell source without quotes or `$`: backslashes
  quote, and braces expand.
- `shell_words(word)` gives the words after brace expansion and quote
  handling, each either a literal or a glob pattern.
- `glob_pattern(pattern, opts, &tree)` is one pattern through `glob.c`.
- `Glob::new(pattern, opts).matches(path, is_dir)` decides one path. The
  conformance test checks it against `glob_pattern` on every recorded
  pattern without `..`.
- `strmatch(pattern, string, flags)` is bash's matcher (`sm_loop.c`), with
  `PATHNAME`, `PERIOD`, `DOTDOT` and `CASEFOLD`.
- `brace_expand(text)` is bash's brace expansion (`braces.c`).
- `Tree` is the file system as bash sees it: `opendir`/`readdir` and
  `stat`/`lstat`. `MemTree` is an in-memory tree; `FsTree` (feature `std`)
  is a real directory.

From the command line:

```
ignorespec glob [--dotglob] [--nocaseglob] [--no-globstar] [-z] [--exclude-standard | --ignored] WORD...
```

`ignorespec glob '**/*.{rs,toml}'` prints what bash prints, one word per line
(`-z`: NUL-terminated). `--exclude-standard` drops the paths git ignores and
`--ignored` keeps only those. Both use the repository's own rules: every
`.gitignore`, `info/exclude` and `core.excludesFile`, with tracked files
never counted as ignored, exactly as `ignorespec check`. Pass the word in
single quotes so that your own shell does not expand it first.

## The rules

These are the rules bash 5.3 follows. Every one of them is exercised by the
recorded cases in `spec/glob/`.

1. **Brace expansion comes first.** It handles comma lists (`{a,b}`,
   `{a,}`), nesting (`{a,{b,c}}`) and sequences: `{1..3}`, `{3..1}`,
   `{01..10}` (zero-padded), `{1..10..3}`, `{a..e..2}`. A step of 0 counts
   as 1. A brace with no comma and no valid sequence stays literal (`{a}`,
   `{}`, `{a..C1}`), and so does a backslash-escaped brace or comma.
2. **Then quoting.** `\x` stands for a literal x. A word whose unquoted
   characters contain no `*` and no `?`, and no `[` with a `]` after it
   before the next `/`, is not a pattern. bash prints it as it is, quotes
   removed, whether or not such a file exists. An empty word disappears,
   except one that was a lone trailing backslash from a sequence: `{Z..b}`
   includes `\`, which becomes an empty word.
3. **The pattern is split at `/`.** A segment without pattern characters is
   looked up directly with `lstat`, byte for byte, even with `nocaseglob`.
   Every other segment is matched against the entries of each directory
   found so far.
4. **Matching inside a segment** works as `strmatch` in the C locale:
   - `*` matches any run of bytes and `?` matches one byte.
   - Bracket expressions take `!` or `^` for negation and ranges by byte
     value (`globasciiranges`).
   - Classes are `[:alpha:]` and the rest of the C-locale set, plus
     `[:word:]` and `[:ascii:]`. `[=c=]` is the byte c, and `[.name.]` is a
     POSIX collating symbol (`[.hyphen.]`, `[.period.]`...).
   - A `]` right after `[`, `[!` or `[^` is literal, and an unterminated `[`
     matches itself.
   - A reversed range (`[z-a]`) matches nothing, and so does an unknown
     class.
   - bash 5.3 matches an unknown collating symbol (`[[.bogus.]]`) with the
     byte 0xFF. See finding G14.
5. **Dotfiles.** A name starting with `.` is matched only by a segment that
   itself starts with `.` (or `\.`). `*`, `?`, `[.]` and `[!a]` never
   match it. `.` and `..` are never matched by a pattern (`globskipdots`).
   `dotglob` lifts the first rule but not the second.
6. **`**` (globstar).** A segment that is exactly `**` matches zero or more
   directories.
   - It never enters a hidden directory unless `dotglob` is on.
   - As the last segment it lists files and directories at every depth.
   - `dir/**` also lists `dir/` itself, written with the slash. When the
     part before `/**` was itself a pattern (`*/**`, `a/**/**`), it is
     written without the slash.
   - Consecutive `**` collapse.
   - `**` inside a segment (`a**`, `***`) is just `*`.
   - A leading `**//` skips the starting directory, so `**//x` finds `d/x`
     but not `x`.
   - With `globstar` off, `**` is `*`.
7. **A trailing `/`** keeps only directories and prints them with the `/`.
8. **Results.** Each word's matches are sorted by byte value, which is
   strcoll in the C locale. Words keep their brace order, and duplicates are
   kept: `**/*/**` can list a path twice. A pattern with no match gives
   nothing (`nullglob`).

## Verification

- `spec/glob/` holds 9,007 cases in the case format below, with bash 5.3's
  answers:
  - `basics.txt` has 146 hand-written cases.
  - `random.txt` has 4,865 random cases with the full alphabet: escapes,
    braces, odd bytes, `//`, `.` segments, and the four option sets.
  - `portable.txt` has 3,996 tree-guided cases restricted to what other
    libraries can be asked: ASCII names, no escapes, default options.
- `cargo test` (`make verify`) runs three checks:
  - all 9,007 cases through `expand` on a `MemTree`;
  - `Glob::matches` against the expansion on 12,075 patterns;
  - 946 of the cases laid out on disk through `ignorespec glob -z`.
- `make verify-full` adds four more:
  - bash 5.3 re-answers every recorded case;
  - 6,000 fresh random cases from an unrecorded seed (0 mismatches);
  - 1,000 fresh trees on disk compared with bash itself in the same
    directory;
  - the finding reproducers.

The case format (`case::GlobCase`, written by
`research/ignorespec/glob/bashoracle.py`):

```
### id
config dotglob          (optional: also nocaseglob, noglobstar)
--- glob
a/**/*.[ch]             (one word of shell source)
--- tree
a/b/x.c                 (files; a trailing / is an empty directory)
e/
--- expect
a/b/x.c                 (bash's words, in order; ⟨⟩ is an empty word)
```

Bytes outside `!`..`~` are written as `⟨hh⟩`, as in `spec/cases`.

## bash 5.2

bash 5.2 differs from 5.3 only in equivalence classes and collating symbols,
in 5 of the 9,007 recorded cases:

- In 5.2, a failed `[=c=]` falls back to taking the `[` literally, so
  `[[=a=]]` also matches the name `[a]` (finding G15).
- In 5.2, an unknown `[.sym.]` matches nothing, while 5.3 matches byte 0xFF.

Everything else is the same. ignorespec follows 5.3.

## Out of scope

- `extglob` operators (`@(a|b)`, `!(x)`).
- Locales other than C: in a UTF-8 locale `?` matches a whole character.
- `GLOBIGNORE`, `GLOBSORT` and `failglob`.
- Tilde expansion and `$` expansions.
- A sequence expression that produces a backquote followed by more text:
  bash then runs command substitution, which is an error.
- `MemTree` has no symbolic links. `FsTree` follows bash: `**` does not
  descend into a symbolic link to a directory, and other segments do.
- An absolute pattern has no matches in a `MemTree`. `FsTree` resolves it
  from `/`.
- `Glob::matches` answers no for a pattern with a `..` segment. Only the
  expansion can follow `..`.
