# codeowners

Zero-dependency CODEOWNERS matcher that resolves ownership under **both** the
GitHub and gitignore dialects and flags where they disagree.

`#![no_std]` (uses `alloc`), no external dependencies, `#![forbid(unsafe_code)]`,
builds for `wasm32-unknown-unknown`.

## Why

A `CODEOWNERS` file maps path patterns to owners, but the two dialects in the
wild interpret the *same* file differently:

* **GitHub** compiles each pattern with its own (gitignore-*flavoured* but not
  identical) algorithm. A trailing single wildcard like `apps/*` matches only
  the files directly inside `apps/`, never `apps/foo/bar`.
* **gitignore** — used by GitLab-style tooling and most CI ownership linters
  (the `ignore` crate, `codeowners-utils`, …) — treats a matched directory as
  owning everything beneath it, so `apps/*` *does* own `apps/foo/bar`.

When a review gate uses the wrong dialect it silently mis-assigns ownership: a
file you believe is owned has no required reviewer, or an unexpected team is
pulled onto a review. This crate makes the divergence explicit.

```rust
use codeowners::{Dialect, Hazard, Ruleset};

let rs = Ruleset::parse("apps/* @team-apps\n").unwrap();
assert_eq!(rs.owners_string(Dialect::GitHub,    "apps/foo/bar"), "");            // unowned
assert_eq!(rs.owners_string(Dialect::Gitignore, "apps/foo/bar"), "@team-apps"); // owned
assert_eq!(rs.divergence("apps/foo/bar"), Some(Hazard::GithubUnowned));
```

## API

* `Ruleset::parse(text) -> Result<Ruleset, ParseError>` — strict parse mirroring
  GitHub's parser (blank lines and `#` comments ignored; `\` escapes in
  patterns; invalid characters are errors).
* `Ruleset::owners(Dialect, path) -> &[String]` — last matching rule wins (as in
  both GitHub and gitignore tooling).
* `Ruleset::owners_string(Dialect, path) -> String` — comma-joined owners.
* `Ruleset::divergence(path) -> Option<Hazard>` — `GithubUnowned`,
  `GitignoreUnowned`, or `DifferentOwner`; `None` if the dialects agree.
* `Ruleset::is_divergent(path) -> bool`.

A `codeowners` CLI (feature `std`) prints, per path,
`<path>\t<github-owners>\t<gitignore-owners>\t<hazard>` and exits non-zero if any
path diverges — usable as a CI guard.

## Verification

`make verify` (from the repo root: `make verify.codeowners`) checks, with no
network:

* **hygiene** — `no_std`, `forbid(unsafe_code)`, zero dependencies, wasm build;
* **oracle** — `owners()` equals two runnable reference implementations on 5352
  cases across 461 CODEOWNERS files (307 dialect-divergent):
  * GitHub dialect: [`github.com/hmarr/codeowners`](https://github.com/hmarr/codeowners)
    v1.2.1 (the de-facto reference for GitHub's algorithm),
  * gitignore dialect: [`codeowners-utils`](https://www.npmjs.com/package/codeowners-utils)
    (which matches via the `ignore` package),

  and the divergence flag coincides with the two oracles disagreeing;
* **robustness** — 120k random files parse without panicking; 120k random
  rulesets resolve deterministically with a consistent divergence flag.

The corpus is regenerated from the oracles by `research/round26/co/gen.py`
(`make verify-full` re-derives it with the pinned Go module and npm package and
fails on any byte difference; see research/ORACLES.md).

## Scope

The pattern vocabulary is the realistic CODEOWNERS space: literals, `*`, `?`,
and a single `**` per path position (leading, middle, or trailing), with
optional leading/trailing slashes. Adjacent double-stars (`**/**`) — which no
real CODEOWNERS file uses and which the `ignore` engine compiles irregularly —
are normalized to a single `**`. Range-expression ecosystems and GitLab
`[section]` headers are out of scope.
