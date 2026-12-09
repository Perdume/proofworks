# spdx

A zero-dependency **SPDX license-expression** parser and validator —
**byte-for-byte compatible with [`spdx-expression-parse`](https://www.npmjs.com/package/spdx-expression-parse)
v5.0.0**, the validator **npm itself** uses for the `license` field of
`package.json`.

```text
MIT
GPL-2.0-or-later
(MIT OR Apache-2.0) AND BSD-3-Clause
GPL-2.0 WITH Classpath-exception-2.0
DocumentRef-spdx-tool-1.2:LicenseRef-MIT-Style-2
```

A license expression is the machine-readable statement of how a package may be
used. It is the `license` field of every npm/Cargo/Composer/Gem manifest and
the license field of every SBOM (CycloneDX, SPDX). If a compliance gate accepts
an expression the next tool rejects — or two tools parse `A OR B AND C` into
different trees — license policy silently diverges.

## What it does

`spdx::parse` runs the tokenizer + operator-precedence grammar and returns the
AST; `canonical()` re-emits a stable S-expression, and `infix()` re-emits the
canonical infix form: a valid SPDX expression with upper-case operators, single
spaces and only the parentheses the tree needs, so every spelling of the same
tree prints the same string.

```rust
assert!(spdx::is_valid("MIT or Apache-2.0"));   // AND/OR/WITH case-insensitive
assert!(!spdx::is_valid("mit OR Apache-2.0"));  // license ids case-sensitive

// AND binds tighter than OR; parentheses are structural only
assert_eq!(
    spdx::canonical("MIT OR Apache-2.0 AND BSD-3-Clause").unwrap(),
    "(or MIT (and Apache-2.0 BSD-3-Clause))"
);

// canonical infix form: parses back to the same tree
assert_eq!(
    spdx::infix("((MIT) or (Apache-2.0 and BSD-3-Clause))").unwrap(),
    "MIT OR Apache-2.0 AND BSD-3-Clause"
);

assert!(spdx::is_valid("GPL-2.0+"));
assert!(!spdx::is_valid("GPL-2.0 +"));          // no space before `+`
assert!(!spdx::is_valid("GPL-2.0 WITH MIT"));   // WITH binds an exception id only

assert!(spdx::is_known_license("Apache-2.0"));
assert!(spdx::is_known_exception("LLVM-exception"));

// deprecated ids are still valid, but the SPDX list replaces them
assert!(spdx::is_valid("GPL-3.0") && spdx::is_deprecated_license("GPL-3.0"));
assert!(spdx::license_ids().contains(&"GPL-3.0-only"));
```

### License policy checks (`satisfies`)

`satisfies(expression, &approved)` answers "does this dependency's license
satisfy our policy?" exactly as npm [`spdx-satisfies`](https://www.npmjs.com/package/spdx-satisfies)
v6.0.1, including GPL-family version ranges (`-or-later` / `+`):

```rust
assert_eq!(spdx::satisfies("MIT", &["ISC", "MIT"]), Ok(true));
assert_eq!(spdx::satisfies("Apache-2.0 AND MIT", &["MIT", "Apache-2.0"]), Ok(true));
assert_eq!(spdx::satisfies("GPL-3.0", &["GPL-2.0-or-later"]), Ok(true));
assert_eq!(spdx::satisfies("GPL-2.0", &["GPL-3.0-or-later"]), Ok(false));
// Approved licenses must be simple; invalid input is an error.
assert!(spdx::satisfies("MIT", &["MIT OR ISC"]).is_err());
```

Faithfully reproduced behavior: case-insensitive `AND`/`OR`/`WITH` vs
case-sensitive license ids, the "no space before `+`" rule, `WITH` accepting
only exception ids, `AND` tighter than `OR` with right-associativity,
parentheses as pure grouping, and `LicenseRef-` / `DocumentRef-...:LicenseRef-`
references.

`satisfies` also keeps spdx-satisfies' own quirks, because it parses with the
older spdx-expression-parse 3.0.1 it bundles: `AND`/`OR`/`WITH` must be
upper-case there (`MIT or ISC` parses but `satisfies` returns `Err`), a
`LicenseRef-` cannot take `WITH`, and comparing a `GFDL-*-invariants-or-later`
id with any other license is an error, exactly where the npm package throws.

```rust
assert!(spdx::parse("MIT or ISC").is_ok());
assert!(spdx::satisfies("MIT or ISC", &["MIT"]).is_err());
assert_eq!(spdx::satisfies("MIT OR ISC", &["MIT"]), Ok(true));
```

## Why this crate

- **Zero dependencies.** `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`,
  no external crates, builds for `wasm32-unknown-unknown`. The license and
  exception id sets (734 + 66) are embedded and matched by binary search, so a
  scanner, a WASM policy sandbox, or an offline compliance gate can validate
  expressions with no network and no supply-chain surface.
- **Differentially verified.** Every build checks parse validity and the
  canonical AST against npm spdx-expression-parse v5.0.0 across 11,471 inputs
  (3,785 valid), **0 mismatches**, and license satisfaction against npm
  spdx-satisfies v6.0.1 across 8,047 policy cases, **0 mismatches** — plus every
  one of the 734 license ids and 66 exception ids individually.
- **Panic-free.** 400k fuzzed inputs never panic and are deterministic.

## Scope

This crate matches npm spdx-expression-parse (parsing) and spdx-satisfies
(policy satisfaction) exactly, including their id and GPL-range tables
(`spdx-license-ids` 3.0.24, `spdx-exceptions` 2.5.0, `spdx-ranges` 2.1.1). It
validates, parses, and checks satisfaction; it does not compute the
union/intersection of two expressions.

## CLI

With the default `std` feature:

```
$ spdx 'MIT OR Apache-2.0' 'GPL-2.0 +'
MIT OR Apache-2.0	(or MIT Apache-2.0)
GPL-2.0 +	INVALID
$ spdx --infix '(MIT or Apache-2.0) and ISC'
(MIT or Apache-2.0) and ISC	(MIT OR Apache-2.0) AND ISC
```

Exits non-zero if any input is invalid, so it works as a batch validator.

## Verify

```
make verify.spdx        # from the repo root: hygiene + wasm + oracle + robustness
make verify-full.spdx   # also re-derives the corpus + id tables from the pinned npm packages and diffs them
```

The parse corpus and embedded id tables are generated by
`research/round29/spdx/gen.py` (spdx-expression-parse v5.0.0); the satisfaction
corpus and GPL-range table by `research/round30/spdxsat/gen.py`
(spdx-satisfies v6.0.1).
