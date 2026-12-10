# dockerguard

A Dockerfile parser that reads every file the way `docker build` does
(moby/buildkit v0.35.1, byte for byte), and a linter for the Dockerfiles that
other parsers read differently.

IaC scanners and Dockerfile linters mostly use their own parsers, written in
Python, JavaScript or Rust. Those parsers disagree with buildkit on heredocs,
line continuation, parser directives and Unicode, and every disagreement is a
line the scanner checks that `docker build` never runs, or a line `docker
build` runs that the scanner never sees. The best-known case is in
[CANDIDATES-5.md](../../candidates/CANDIDATES-5.md): a `USER 1000` written inside a
`RUN <<END` heredoc is shell text to buildkit, so the image runs as root, but
Checkov 3.4.14 reads it as a USER instruction and passes its root-user check.
dockerguard parses with buildkit's rules, so it sees the image buildkit
builds, and it points at the lines where the two readings split.

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.
- Linear time; no recursion deeper than 256 levels (see Differences).

## Use

```rust
let df = dockerguard::parse(src)?;           // Err = buildkit rejects the file
for node in &df.children {
    let name = String::from_utf8_lossy(&node.value);  // as written; see resolve_command
    println!("{name} line {}", node.start_line);
    for h in &node.heredocs {
        println!("  heredoc {} ({} bytes)", String::from_utf8_lossy(&h.name), h.content.len());
    }
}

let report = dockerguard::lint(src);
for f in &report.findings {
    println!("{}:{} {} {}", f.line, f.rule.code, f.severity.as_str(), f.message);
}
```

`parse` returns buildkit's AST: instruction, flags, arguments (with the
ONBUILD sub-instruction), JSON or shell form, heredocs, line numbers, the
comment before each instruction, and buildkit's parser warnings.

CLI:

```
dockerguard lint [--json] [--fail-on error|warning|info|never] FILE...
dockerguard parse [--json] FILE
dockerguard dump FILE...       # canonical dump, identical to the Go oracle's
dockerguard explain [RULE]
```

`-` reads standard input. Exit status 0 means no finding at or above
`--fail-on` (default `error`), 1 findings, 2 a usage or I/O error.
`lint --json` prints one JSON object per file (JSON Lines):
`{"input", "ok", "findings": [{"rule": "dockerguard/runs-as-root", "code": "DG201",
"severity": "high", "message", "line"}]}`, with `error`/`warning`/`info` mapped to
`high`/`medium`/`low` as in every proofworks tool ([CLI.md](https://github.com/Perdume/proofworks/blob/main/CLI.md)).

```
$ dockerguard lint corpus/bypass/bypass-custom-delim.Dockerfile
corpus/bypass/bypass-custom-delim.Dockerfile:1: error DG201 [runs-as-root] the image runs as root: no USER instruction in the final stage (the USER text on line 5 is inside a heredoc and does not count)
corpus/bypass/bypass-custom-delim.Dockerfile:3: info DG102 [heredoc-fragile] heredoc `END` (delimiter is not EOF) is outside what hard-coded heredoc preprocessors handle
corpus/bypass/bypass-custom-delim.Dockerfile:5: error DG101 [heredoc-phantom-instruction] `USER 1000` is heredoc text of the RUN at line 3 (shell, not an instruction); parsers without heredoc support read it as USER
```

## What is guaranteed

For every input, `dockerguard::dump::canonical(&parse(src))` equals the dump
of buildkit v0.35.1's `parser.Parse` (research/dockerguard/oracle): the same
instructions, flags, arguments, JSON flags, heredoc names, bodies and
expansion flags, line numbers, comments, warnings, and on rejection the same
error text. The user DG201 reports is the `User` of the image config that
buildkit's `dockerfile2llb` produces for the final stage.

This is a tested claim, not a proof. It rests on the differential runs
below, on the pinned buildkit version, and on the Go oracle being the real
buildkit code (`go.mod` pins v0.35.1; nothing is re-implemented on the Go
side).

## Rules

`dockerguard explain` prints each rule.

| code | name | severity | what it reports |
|---|---|---|---|
| DG001 | parse-error | error | buildkit rejects the file |
| DG101 | heredoc-phantom-instruction | error for USER, warning for FROM/HEALTHCHECK, info otherwise | a heredoc body line that reads as an instruction to parsers without heredoc support |
| DG102 | heredoc-fragile | info | heredoc forms beyond the plain `RUN <<EOF`: custom or quoted delimiters, `<<-`, several heredocs on one line, COPY/ADD/ONBUILD heredocs |
| DG103 | homoglyph-instruction | warning | a non-ASCII instruction keyword that buildkit still resolves to an instruction (Go's Unicode lowercasing) |
| DG104 | unknown-instruction | error | buildkit parses the line but `docker build` stops at it |
| DG105 | heredoc-not-recognized | warning | `<<WORD` with a matching later line, where buildkit opens no heredoc and runs the lines in between as instructions |
| DG106 | escape-directive | info | `# escape=` changes line continuation |
| DG107 | late-directive | warning | an `escape`/`syntax` directive after the directive block, which buildkit ignores |
| DG108 | continuation-gap | info | an empty line inside a continued instruction (buildkit warns and skips it) |
| DG109 | unicode-space | warning | non-ASCII whitespace inside an instruction |
| DG110 | flag-not-ascii | warning | a builder flag with non-ASCII bytes (buildkit re-encodes them as Latin-1) |
| DG111 | heredoc-terminator-cr | warning | a heredoc terminator with a trailing CR, which buildkit accepts |
| DG112 | heredoc-terminator-tab | info | a `<<-` heredoc closed by a tab-indented terminator |
| DG201 | runs-as-root | error | the built image runs as uid 0 |
| DG202 | user-dynamic | info | the final USER depends on a build argument |

DG201 follows the stage chain the way `dockerfile2llb` does: `FROM <stage>`
inherits that stage's USER and runs its ONBUILD triggers, `FROM` finds a
stage only by its lowercased name, and quotes are removed from the USER value. It
counts every spelling the container runtime resolves to uid 0 (`root`, `0`,
`00`, `+0`, an empty user name as in `:1000`), not only the word `root`.
Base images legitimately run as root; use `--fail-on never` or filter DG201
for them.

## Results

| check | result |
|---|---|
| corpus: our edge cases (96), the round-5 probe corpus (65), the CANDIDATES-5 bypass files (3), buildkit's parser testfiles (38) and the 544 Dockerfile literals in buildkit's Go tests | 746 documents, canonical dump identical to buildkit, 0 mismatches |
| generated: heredoc 10k, mixed 10k, mutate 10k, continuation 5k, long lines 300, multi-stage 5k (recorded buildkit hashes in `tests/data`) | 40,300 documents, 0 mismatches |
| fresh seeds never recorded (`verify-full`, live oracle) | 100,000 documents, 0 mismatches |
| effective USER vs `dockerfile2llb` image config | 4,630 recorded + 18,483 fresh multi-stage files, 0 mismatches |
| real files: every Dockerfile of 47 Docker Official Images at pinned commits | 1,078 parsed identically to buildkit; effective USER equal on all 1,070 with a fixed USER (the other 8 take it from a build argument) |
| findings on those 1,078 files | DG201 on 930 (base images that run as root), DG202 on 8, DG108 on 3; no heredoc, keyword or whitespace finding |
| `docker run` (Docker 29.9.3) on 12 USER/heredoc/multi-stage cases | DG201 reported exactly on the 8 that ran as uid 0 |
| Checkov 3.4.14 on `corpus/bypass` | its root-user check fails the plain `<<EOF` file and passes the `<<END` and `<<-EOF` files; DG201 on all three |
| robustness | 300,000 generated and mutated documents, no panic, about 120k documents/s |
| time | linear: 4x the input takes 4-5.5x the time on six shapes (instructions, continuation, heredoc bodies, heredoc words, stages, JSON); 2 MiB takes under 3x the time of 1 MiB on files of only FROM lines, one RUN line with a heredoc per word, and a word inside 250 nested `${a:-...}` (which also costs under 3x one level) |

## Differences from buildkit

One, on purpose: buildkit recurses without a limit on `${...}` nesting and on
ONBUILD chains, and very deep input exhausts its goroutine stack. dockerguard
stops at 256 levels and returns a `ParseError` that says so. No real
Dockerfile comes near the limit; the gate runs 100,000-level inputs on a
512 KiB stack.

## What buildkit does that other parsers miss

These are the behaviours dockerguard had to reproduce to reach zero
mismatches; each is covered by `corpus/edge` and the generated families.

- Heredocs on RUN, COPY, ADD and ONBUILD, with any delimiter, quoted
  delimiters, `<<-` tab stripping, several heredocs on one line, and `<< WORD`
  with a space. Whether `<<WORD` opens a heredoc is decided by buildkit's
  shell lexer on the processed words, so quoting and `${...}` change it.
- A heredoc terminator line may end in CR.
- Lines are read with Go's `bufio.Scanner`: a line over 64 KiB is an error.
- Parser directives (`# escape=`, `# syntax=`, `# check=`) are read only
  before the first non-directive line; a BOM is stripped only on line 1.
- Empty lines and comment lines inside a continued instruction are skipped;
  empty ones produce a warning.
- Instruction keywords are lowercased with Go's Unicode tables before
  dispatch.
- Words are split on `[\t\v\f\r ]` in some places and on Go's `unicode.IsSpace`
  in others; builder flags (`--chown=...`) are processed byte by byte and
  re-encoded as Latin-1.
- `["a", "b"]` is JSON form only if Go's `encoding/json` accepts it as an
  array of strings; a syntax error falls back to shell form, while a valid
  array with a non-string element is an error.

## Gate

```
make verify.dockerguard              # from the repository root; or `make verify` here
make -C crates/dockerguard verify-full
make -C crates/dockerguard runtime   # needs a Docker daemon; not part of a gate
```

`verify` (about 20 s on 4 vCPU from a warm build) needs no network and no Go:
it replays the recorded buildkit dumps and hashes in `tests/data` against the
corpus and regenerated documents, checks the bypass regression, the rule
fixtures and the `docker run` verdicts, and runs the robustness and
linear-time tests. `verify-full` (about 2.5 min) builds the buildkit oracle,
re-records every label and requires them to equal `tests/data`, runs 100,000
fresh documents, downloads the 1,078 official-image Dockerfiles by pinned
commit and sha256, and reruns Checkov on `corpus/bypass`.

## Layout

- `src/` `parser.rs` (buildkit's `parser` package: line scanner, directives,
  continuation, heredocs, per-instruction argument parsers), `shlex.rs`
  (buildkit's shell lexer, as far as heredoc detection and USER expansion
  need it), `gojson.rs`, `gostr.rs` and `tables.rs` (Go's string, UTF-8,
  JSON and Unicode semantics; tables generated from Go 1.26.8), `model.rs`
  (stages and the effective user), `lint.rs`, `dump.rs` (the canonical
  dump shared with the oracle), `bin/dockerguard.rs`
- `tests/` the gate; `tests/common/generate.rs` is the document generator
- `examples/difftool.rs` generator, dumper and differ used by the research
  scripts
- `corpus/edge`, `corpus/round5`, `corpus/bypass`, `corpus/buildkit`
  (buildkit test files, Apache-2.0, see its README)
- `../../research/dockerguard/` the Go oracle (`oracle/`), the label
  recorder (`record.sh`), the official-image fetcher (`realworld/`), the
  `docker run` cases (`runtime/`) and the Checkov check (`checkov/`)
