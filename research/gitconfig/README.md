# research/gitconfig

Evidence behind `crates/gitconfig` (CANDIDATES-5.md ②).

- `gitbugs.sh` → `gitbugs.LOG.txt`: git's own section editor
  (`--rename-section`, `--remove-section`, and `git branch -m/-c/-d`,
  `git remote rename/remove`, which share its code) disagreeing with git's
  parser, and git 2.43's `--fixed-value` segfault. FINDINGS.md §1-2.
- `thirdparty/`: the same files read by git, go-git v5.19.4 and npm
  `ini` 7.0.0 (`run.sh` → `LOG.txt`). FINDINGS.md §4.
- `includes.sh` → `includes.LOG.txt`: git 2.36-2.52 crashing on a
  valueless `remote.*.url` once any `hasconfig:` condition exists (also
  `git status` and every other command in such a repository), and go-git
  ignoring `include.path` (`thirdparty/gogit-include.go.txt`).
  FINDINGS.md §4-5.
- `urlmatch.sh` → `urlmatch.LOG.txt`: git's URL normalizer accepting a
  `..` above the root only when its buffer reallocates mid-path, and
  `transfer.credentialsInUrl=die` letting through password URLs that the
  normalizer rejects (a raw `%` in the password). FINDINGS.md §6-7.
- The differential runner itself is `crates/gitconfig/examples/oracle.rs`
  (`cargo run --release -p gitconfig --example oracle -- check`, and
  `inc-check` for includes).

The round-5 probe that selected this candidate is `research/round5/gitconfig/`.
