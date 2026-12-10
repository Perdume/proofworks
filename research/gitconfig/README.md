# research/gitconfig

Evidence behind `crates/gitconfig` (candidates/CANDIDATES-5.md ②).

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
- `urlmatch.sh` → `urlmatch.LOG.txt`: git's `--get-urlmatch` ranking
  (an exact host only outranks a `*` host pattern when it is longer).
  FINDINGS.md §6. The reproducers for §7 are held back.
- `thirdparty/readers/`: libgit2 1.9.7, gix-config 0.63.0, dulwich 1.2.22,
  GitPython 3.2.1 and go-git v5.19.4 over all 135,844 corpus files and 28
  everyday scenario files (`run.sh` → `LOG.txt`, `REPORT.txt`; the harness
  sources are kept as `.txt`). The run also checks that it reproduces
  `crates/gitconfig/tests/data/readers-divergent.txt`, the set
  `tests/readers.rs` holds `lint` to, and feeds every `write_portable`
  output to the five (`readers-portable.txt`). FINDINGS.md §8.
- `color/`: `run.sh` → `LOG.txt`. The CLI's `get`/`get-urlmatch --type
  color` against git byte for byte (stdout, stderr, exit status;
  `cli_diff.py`), and gix-config-value 0.21.2's color parser against
  `gitconfig::color` over 64,091 generated values (`gix_diff.py`, harness
  kept as `.txt`). `slots.sh` → `slots.LOG.txt`: which of 88 `color.*`
  keys make the command that reads them die on a bad value (git 2.43);
  `crates/gitconfig/tests/colors.rs` holds `lint` to it. FINDINGS.md §9.
- `typed/`: `run.sh`. The keys git's sources read with a parser that
  dies on a bad value, which everyday commands reach on git 2.43 and on a
  2.52.0 build (`battery-git-*.tsv`), and 43 to 74 values probed per key; `gen.py` writes
  `crates/gitconfig/src/lint/known.rs` and the test data
  `tests/typed.rs` holds `lint` to. Found `merge.verbosity` above 5 and
  `diff.renameLimit`/`merge.renameLimit` below -1 aborting `git merge`
  (2.43 and 2.52.0). FINDINGS.md §10.
- `includeif/`: `probe.sh < patterns.txt` (from `gen.py`) →
  `LOG-git-2.43.tsv`, `LOG-git-2.52.tsv`: for 545 `includeIf` conditions,
  which of five repositories (three with a work tree, two bare) see the
  included file. `crates/gitconfig/tests/includeif.rs` holds lint's
  `UnknownCondition` and `GitdirPattern` to it. FINDINGS.md §11.
- `includeif/onbranch.py` → `onbranch-git-*.tsv`: 65 `onbranch:` patterns
  against 14 branch names (`main`, `feature/login`, `refs/heads/main`,
  ...), which included their file where; `tests/includeif.rs` holds the
  `OnbranchPattern` lint to it. FINDINGS.md §13.
- `aliases/`: `probe.py` → `aliases-git-*.tsv`: for every built-in
  command, program in git's exec path and on `PATH`, deprecated command and
  ten everyday names, whether `git NAME` ran `alias.NAME`; `gen.py` writes
  `crates/gitconfig/src/lint/commands.rs`, which `tests/aliases.rs` holds
  to the records. FINDINGS.md §13.
- `paths/probe.py` → `paths-git-*.tsv`: for the keys git reads as a path
  (`git_config_pathname`), what the command that reads each does when the
  path does not exist (absolute, relative, behind `:(optional)`, under
  `~no-such-user/`), with a control that proves the command reads it;
  `crates/gitconfig/tests/paths.rs` holds `lint::path_key` to it.
  FINDINGS.md §14.
- `refspecs/probe.py` → `refspecs-git-*.tsv`: 6,446 refspecs (every
  string up to 4 characters over `a * : + ^ / . @`, common refspecs and
  mutations of them), each as `remote.origin.fetch` and as
  `remote.origin.push` in `git status`: whether git died with "invalid
  refspec". `crates/gitconfig/tests/refspecs.rs` holds lint to it.
  FINDINGS.md §15.
- `commands/probe.py` → `commands-git-*.tsv`: for each key whose value
  git runs as a command, what the git command that runs it does when the
  command is not installed (directly and through the shell; pagers on a
  pseudo-terminal), with a control script proving git runs it, and
  whether the control still runs with an argument after it and as
  `~/bin/<control>` (how git starts the value: shell, its own word
  split, or the whole value as one program);
  `crates/gitconfig/tests/commands.rs` holds `lint::command_key` to it.
  Run git 2.52.0 from its build tree with `GIT_EXEC_PATH` set to that
  tree (difftool, mergetool and `git daemon` come from there).
  FINDINGS.md §16 and §25.
- `signing/probe.py` → `signing-git-*.tsv`: `git commit` with
  `commit.gpgSign = true` (and `git tag` with `tag.gpgSign`) under 26
  signing setups, PATH limited to the programs each installs: real GnuPG
  with a fresh key, a stand-in ssh-keygen that logs its arguments. Exit
  status, git's first error line, ssh-keygen's arguments, and what a tag
  command made. `crates/gitconfig/tests/signing.rs` holds lint and doctor
  to it. FINDINGS.md §26.
- `valueless/probe.py` → `valueless-git-*.tsv`: each of the 1,173 keys in
  `keys/` written with no `=` to the global config of a small fixture
  (a clone with an origin, a side branch, an alternate, a remote group),
  52 commands each; the commands git or its child died of a signal in.
  `fixed.py` → `fixed-git-2.52.tsv`: what git 2.52.0 does instead where
  only git 2.43 crashed. `gen.py` writes
  `crates/gitconfig/src/lint/valueless.rs`;
  `crates/gitconfig/tests/valueless.rs` holds lint to the records.
  FINDINGS.md §17. `dies.py` → `dies-git-*.tsv`: the commands whose exit
  status changed with the key written with no value, and git's message
  (FINDINGS.md §20).
- `scopes/probe.py` → `scopes-git-*.tsv`: for the keys git reads only
  from some config files, each set in one place at a time (system,
  global, repository, worktree, a file each includes, `git -c`,
  `GIT_CONFIG_COUNT`) with a command that shows whether git used it;
  `crates/gitconfig/tests/scopes.rs` holds `lint::scoped_key` to it.
  FINDINGS.md §18.
- `insteadof/probe.py` → `insteadof-git-*.tsv`: 20,000 random cases of
  `url.<base>.insteadOf` / `pushInsteadOf` rules and a remote's `url` and
  `pushurl` lines, with what `git remote get-url [--push] --all` and
  `git ls-remote --get-url` print; `crates/gitconfig/tests/insteadof.rs`
  holds `gitconfig::remote` to it. FINDINGS.md §19.
- `credential/probe.py` → `credential-git-*.tsv`: 4,176 configs of
  `credential.*` / `credential.<url>.*` entries (48 patterns against 24
  URLs, then random lists) with the helpers `git credential fill` ran,
  the lines each got, and git's stderr; `crates/gitconfig/tests/credential.rs`
  holds `gitconfig::credential` to it. FINDINGS.md §21.
  `credential/git2.py` replays those cases (and 22 more) through git2-rs
  0.21.0's `Cred::credential_helper`, as cargo calls it, with the program
  in `git2-harness.rs.txt` (build: a scratch crate depending on
  `git2 = { version = "=0.21.0", default-features = false, features =
  ["vendored-libgit2", "cred"] }` and `url = "2"`) →
  `credential-git2-0.21.0.tsv`. FINDINGS.md §22.
  `credential/missing.sh` → `missing.LOG.txt`: what git does with a
  helper that is not installed (each form), on git 2.43 and 2.52.0.
  FINDINGS.md §24.
- `aliasdefs/probe.py` → `aliasdefs-git-*.tsv`: 147 sets of `alias.*`
  entries run as `git <name>` (quoting, every global option at the start
  of an alias, empty values, recursion, loops, chains), with git's exit
  status, first line of output and stderr; `crates/gitconfig/tests/aliasdefs.rs`
  holds `lint::alias_run` to it. FINDINGS.md §23.
- `keys/`: `run.sh` → `keys-git-2.43.txt`, `keys-git-2.52.txt`
  (`git help --config`) and `keys-source-2.52.txt` (`extract.py` over the
  2.52.0 sources); `gen.py` writes `crates/gitconfig/src/lint/keys.rs`.
  `ignored.py` → `ignored-git-*.tsv`: misspellings lint reports as
  `UnknownKey`, each run with `nonsense` in a command that dies on the real
  key; git ignores all of them. FINDINGS.md §11.
- `enums/`: `run.sh`. `battery.py` → `battery-*.tsv`: which of 528
  documented string-valued keys make a command die on `nonsense` (git 2.43
  and a 2.52.0 build); `candidates.py` and `probe.py` → `probe-git-*.tsv`:
  every value tried at those keys and whether git rejected it; `gen.py`
  writes `crates/gitconfig/src/lint/choices.rs`, which
  `crates/gitconfig/tests/choices.rs` holds to the probes. FINDINGS.md §12.
- The differential runner itself is `crates/gitconfig/examples/oracle.rs`
  (`cargo run --release -p gitconfig --example oracle -- check`, and
  `inc-check` for includes).

The round-5 probe that selected this candidate is `research/round5/gitconfig/`.
