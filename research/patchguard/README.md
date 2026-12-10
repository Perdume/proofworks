# patchguard research harness

Scripts behind `crates/patchguard` (candidates/CANDIDATES-2.md §2.4). The round-2 probe
that selected the candidate is in `research/round2/patchguard/`; this folder
holds what the implementation is measured with. Raw outputs: `LOG.txt`.

| file | what it does |
|---|---|
| `setup.sh` | installs the pinned oracles into `/tmp/r2` (jsdiff 8.0.4, patch-ng 1.19.1, a diffy 0.4.2 binary built from `diffy-oracle/`); git 2.43 and GNU patch 2.7.6 come from the system |
| `oracles.py` | runs git apply, GNU patch (fuzz 2 and `-F0`), jsdiff (fuzz 0 and 2), diffy and patch-ng over the exported drift benchmark and writes `crates/patchguard/bench/oracle-record.tsv` |
| `history.py` | replays real commits: `git diff` through patchguard (refuse or exact), `patchguard diff` through patchguard, git apply, GNU patch -F0 and GNU patch (all exact), `reanchor` (exact) |
| `repos.txt`, `clone_repos.sh` | the six public repositories of `make history-ext` |
| `history-ext.json` | per-repository counts from that run |

Reproduce:

```sh
research/patchguard/setup.sh
cargo run --release -p patchguard --example bench -- export /tmp/pgbench
python3 research/patchguard/oracles.py /tmp/pgbench --write crates/patchguard/bench/oracle-record.tsv
PG_BLESS=1 cargo test --release -p patchguard --test bench      # regenerates bench/BENCH.md
make -C crates/patchguard history history-ext
```

## Findings worth keeping

- **git apply's choice is fully explained by its candidate set.** The
  in-crate model (git's four matching conditions from apply.c, plus
  `find_pos` order: stated line, +1, -1, +2, ...) reproduces git apply 2.43
  on all 6,900 benchmark runs, byte for byte.
- **Unique as a whole is not enough.** The first generator widened context
  until the whole hunk matched once. On the mixed set its patches still
  misapplied 36 times out of 1,500: the only distinguishing line was often
  the *next* function's header, and moving or deleting a neighbouring
  block recreated the hunk next to another identical copy. Requiring the
  context on each side of the change to be unique by itself (two-sided
  anchors) brought that to 2; anchoring on the first and last *removed*
  line rather than the whole changed span (so a join inside a multi-change
  hunk cannot pass) brought it to 0.
- **A side that reaches end-of-file is not an anchor for git.** git pins a
  hunk to the end of the file only when it has no trailing context at all.
  The exhaustive small model found the counterexample
  (`a b a b b b`, insert before the last `b`, delete the second `a`); the
  generator now marks such hunks as anchored on one side only.
- **GNU patch and asymmetric context.** GNU patch 2.7.6 applies a hunk with
  less trailing than leading context in mid-file only "with fuzz 2"
  (checked by hand: `Hunk #1 succeeded at 10 with fuzz 2`); less leading
  than trailing is fine. The generator pads trailing context accordingly.
- **Fuzz defeats anchors.** GNU patch with its default fuzz and jsdiff with
  fuzz 2 still misapply anchored patches (281 and 317 of 2,000) because they
  drop context lines before matching. With `-F0` GNU patch has 0.
- **Ambiguity at birth is common enough to matter.** 1.36% of the 8,002
  hunks `git diff` produced in 1,800 recent commits of ripgrep, serde,
  requests, express, cobra and flask match more than one place in their own
  file (requests: 4.53%). Two-sided anchoring needed more than 3 lines of
  context for 10.9% of hunks (+4,262 context lines over 7,874 hunks).
