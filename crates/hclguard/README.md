# hclguard

An HCL parser that accepts exactly the files Terraform accepts (hashicorp/hcl
v2.25.0 native syntax, with go-cty v1.19.0 values), and a linter for the
Terraform files that IaC scanners cannot read.

Security scanners such as Checkov, and many other tools, parse `.tf` files
with their own HCL parsers. When such a parser rejects a file that Terraform
accepts, the scanner typically logs a parsing error, reports no findings for
that file, and exits 0. One valid line can therefore hide every
misconfiguration in a file. [CANDIDATES-4.md](../../candidates/CANDIDATES-4.md) has the
measured case: Checkov 3.4.14 fails `tests/bypass/base.tf` (a public-read S3
bucket and SSH open to the world) on 11 checks, and on 0 once
`retry_ms = 1e3` or an empty heredoc is added, both of which Terraform
accepts. hclguard parses with Terraform's rules, names the line that the
scanner will choke on, and rewrites it to a form both read the same way.

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.
- Tokens, syntax tree, rejections and evaluated constant values are
  identical to hashicorp/hcl's (see Results).
- Bounded recursion: any input runs on a 512 KiB stack (see Differences).

## Use

```rust
let body = hclguard::parser::parse(src)?;   // Err = Terraform rejects the file
for attr in &body.attributes {
    if let Ok((value, false)) = hclguard::eval::eval_expr(&attr.expr) {
        println!("{} = {:?}", String::from_utf8_lossy(&attr.name), hclguard::eval::to_json(&value));
    }
}
for f in hclguard::lint::lint(src) {
    println!("{}:{} {} {}", f.line, f.column, f.rule.id(), f.rule.impact());
}
let fixed = hclguard::lint::fix(src);         // only rewrites that keep the syntax tree identical
```

CLI:

```
hclguard check PATH...            fail if Terraform would reject a file
hclguard lint [--json] PATH...    syntax errors + constructs other HCL parsers mishandle
hclguard fix [--stdout] PATH...   apply value-preserving rewrites (in place by default)
hclguard json FILE                attributes and blocks as JSON (constant values evaluated)
hclguard rules                    list the rules
```

A directory means every `*.tf`, `*.tfvars` and `*.hcl` file below it
(`.terraform` and `.git` are skipped). Exit status 0 clean, 1 findings, 2
usage or I/O error. `lint --json` prints one JSON object per file (JSON Lines):
`{"input", "ok", "findings": [{"rule": "hclguard/exponent-number", "code": "HG001",
"severity", "message", "line", "column", "fix"}]}` ([CLI.md](https://github.com/Perdume/proofworks/blob/main/CLI.md)).

```
$ hclguard lint tests/bypass/exp.tf
tests/bypass/exp.tf:19:14: HG001 exponent-number (fixable) - Checkov's HCL parser (bc-python-hcl2 0.4.5) rejects the whole file, so its checks are skipped
$ hclguard fix --stdout tests/bypass/exp.tf | tail -3
locals {
  retry_ms = 1000
}
```

## Rules

| id | name | fix | what it reports |
|---|---|---|---|
| HG000 | syntax-error | - | Terraform (hashicorp/hcl v2) rejects the file; the message is hcl's diagnostic summary |
| HG001 | exponent-number | decimal literal | a number written with an exponent (`1e3`, `2.5E-2`); Checkov's parser rejects the file |
| HG002 | empty-heredoc | `""` | a heredoc with an empty body; Checkov's parser rejects the file, hcl-rs 0.20 reads the following lines as heredoc text |
| HG003 | template-strip-marker | - | `${~ x ~}`, `%{~ if ~}`; python-hcl2 8.x rejects the file |
| HG100 | nesting-limit | - | input past hclguard's nesting limits (below); the file was not checked |

`fix` applies a rewrite only if the canonical syntax tree of the result,
literal values included, is identical to the original's. An HG001 rewrite
must denote the same 512-bit value and is at most 64 characters long, so
`1e400` keeps its finding.

## Results

| check | result |
|---|---|
| recorded corpora in `tests/data`: the CANDIDATES-4 corpus (1,500), hand-written regressions (181), heredoc termination fuzz (10,000), grammar fuzz (3,000), typed evaluation fuzz (3,000) | 17,681 documents; tokens, tree or rejection, and values identical to hashicorp/hcl, 0 mismatches |
| fresh seeds never recorded (`verify-full`, live oracle): byte-level lexer fuzz, grammar fuzz, mutated grammar fuzz, typed evaluation fuzz, heredoc fuzz, 20,000 each | 100,000 documents, 0 mismatches; also about 20,000 math/big.Float operations and 20,000 NFC strings identical to Go |
| during development (same oracle, other seeds) | lexer 400,000, parser 200,000, evaluation 440,000, and a further 150,000 after the last parser change: 0 mismatches |
| Checkov 3.4.14 end to end on `tests/bypass` | base.tf 11 failed checks; with `1e3` or an empty heredoc 0 failed checks and a parsing error; hclguard flags exactly that line (HG001, HG002); after `hclguard fix` the same 11 checks fail again |
| Checkov's parser (bc-python-hcl2 0.4.5) on the 1,250 Terraform-valid documents of the CANDIDATES-4 corpus | it cannot read 113; hclguard flags 113/113 and after `fix` it reads 113/113 |
| `fix` on all 17,681 recorded documents | 9,202 rewrites applied, every fixed document has the same syntax tree and values |
| robustness | 93,000 corpus and mutated documents through lex, parse, evaluation, lint and fix without a panic, about 100,000 documents/s; 20 nested shapes up to 100,000 levels deep on a 512 KiB stack |
| time | 8x the input takes 7.7-11x the time on eleven shapes (attributes, blocks, objects, tuples, for, templates, heredocs, comments, strings, ...); twice the input (256 KiB-1 MiB, then 512 KiB-2 MiB) under 3x the time on ten shapes that used to take the square of the size (`/*` with no `*/` after it, repeated: 128 KiB took 4.1 s in `lint`, now 2 MiB takes 0.15 s; a finding on every line or many on one line; object keys in descending order; two objects in a conditional; the keys of a `for` expression; lists of mixed types in a conditional) |

This is a tested claim, not a proof. It rests on the differential runs above
and on the oracle being the real hashicorp/hcl code
(`research/hclguard/oracle/go.mod.txt` pins hcl v2.25.0 and go-cty v1.19.0;
nothing is re-implemented on the Go side).

## What hclguard reproduces

These are the parts that took the most work to match.

- The Ragel scanner, token for token: heredoc termination (marker on its own
  line, after optional leading whitespace, `<<-` indentation), template
  `${`/`%{` and their escapes, strip markers, comments, CR handling, and the
  identifier classes, which admit some malformed UTF-8 (kept byte for byte).
- Number literals as 512-bit `math/big.Float` values with Go's rounding,
  printed the way cty prints them (a port of the parts of `math/big` that
  hcl and cty use).
- String literals and template parts are NFC-normalised exactly as
  `golang.org/x/text/unicode/norm` does it, tables generated from x/text.
- `<<-` heredoc flushing measures indentation in grapheme clusters.
- Evaluation with no variables (`Expr.Value(nil)`): cty's conversion and
  unification rules (tuple to list, object to map, number to string,
  dynamic types, unknowns with refinements), operators with cty's precision
  rules, short-circuit `&&`/`||`, conditionals that unify both branches,
  `for` and splat expressions, templates and directives, and which of those
  end in an error or in a Go panic.

## Differences from hashicorp/hcl

One, on purpose: hashicorp/hcl recurses without a limit (Go stacks grow).
hclguard stops at 128 levels of nesting (expressions in expressions, blocks
in blocks, template directives in directives) or at an expression tree 512
levels tall (long operator chains), and reports HG100 instead of parsing.
No hand-written file comes near either limit; the gate runs 100,000-level
inputs on a 512 KiB stack.

Out of scope: the JSON syntax (`.tf.json`) and function calls, which end in
an error as they do in hcl with no evaluation context. Number literals with
a binary exponent beyond 2^65536 (about `1e19700`) are parsed but not
printed or evaluated exactly; the differential skips them.

## Gate

```
make verify.hclguard               # from the repository root; or `make verify` here
make -C crates/hclguard verify-full
```

`verify` (about 40 s on 4 vCPU from a cold build) needs no network and no
Go: it compares the recorded hashicorp/hcl hashes in `tests/data`, runs the
bypass regression, the rule fixtures and `fix` on every recorded document,
and the robustness, stack and linear-time tests. `verify-full` (about 1.5 min once Go modules and Checkov are cached) builds the Go
oracle, re-records every label and requires them to equal `tests/data`,
runs 100,000 fresh documents plus math/big and NFC cases, installs Checkov
3.4.14 into a virtualenv and reruns the bypass end to end and its parser on
the CANDIDATES-4 corpus.

## Layout

- `src/` `lexer.rs` (the Ragel scanner), `parser.rs` (hclsyntax's parser and
  template parser), `ast.rs`, `num.rs` (math/big.Float), `nfc.rs` and the
  `tables_*.rs` (x/text NFC, grapheme and identifier tables), `eval.rs` (cty
  values, conversion, operators and hclsyntax evaluation), `canon.rs` (the
  canonical dump shared with the oracle), `lint.rs`, `bin/hclguard.rs`
- `tests/` the gate; `tests/data` the recorded corpora and labels,
  `tests/bypass` the Checkov files
- `examples/canon.rs`, `numcheck.rs`, `nfccheck.rs`, `lintcorpus.rs` the Rust
  side of the research scripts; `why.rs` tallies parse errors by token
- `../../research/hclguard/` the Go oracle (`oracle/`), the generators
  (`gen_*.py`), the differ (`diff.py`), the label recorder (`record.py`), the
  Checkov check (`checkov/check.py`) and the parser comparisons
  (`lint_eval.py`, `scanners.py`)
