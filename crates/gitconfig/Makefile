# gitconfig gate. Run from the repository root as `make verify.gitconfig`,
# or here as `make verify`.
#
# verify (quick, no git needed; about 40 s on 4 vCPU from a cold build,
# under 15 s warm):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/,
#             src/wildmatch.rs identical to ignorespec's (one verified port)
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - recorded git verdicts: 225,660 generated cases (every value
#               up to 5 bytes and every header up to 4 bytes over the grammar's
#               byte classes, random and mutated files, typed --get,
#               set/add/unset/unset-all/replace-all/--fixed-value/rename-section/
#               remove-section edits, and --get-urlmatch for every URL up to
#               4 bytes, every config key URL up to 3 bytes and random
#               configs, --type=color for every value of up to 3 words
#               and up to 4 bytes) whose git 2.43 outcomes (exit status, stdout,
#               resulting file bytes, "bad config line N", URL error) are
#               recorded as one digest per 500 cases; gitconfig must predict
#               every block
#             - include verdicts: 34,061 generated directory trees (a
#               repository, configs including each other through relative,
#               absolute, ~/, %(prefix)/ and symlinked paths, cycles,
#               directories, includeIf gitdir:/gitdir/i:/onbranch:/
#               hasconfig:remote.*.url: with $PWD/$HOME variations) whose
#               `git config -f TOP --includes --show-origin --list [-z]`
#               outcomes are recorded per 500 trees; gitconfig's
#               include::load + StdEnv must predict every block
#             - include records: on the same trees, Loaded::includes lists
#               every include entry once with its outcome; the files it
#               says were read are exactly the files git read, in order,
#               and the missing ones are Loaded::missing
#             - other readers: every corpus file that libgit2, gix-config,
#               dulwich, GitPython or go-git reads differently from git
#               (recorded by research/gitconfig/thirdparty/readers) gets a
#               lint finding or is rejected, as git rejects it
#             - portable writer: write_portable output reads back as the
#               same entries, is a fixed point, and matches the recorded
#               outputs the five libraries all read as git does
#             - color slots: lint flags a bad color at each of the 88
#               color keys git 2.43 died on and at none of those it ignored
#               (research/gitconfig/color/slots.sh)
#             - typed values: lint's BadValue/OutOfRange/MergeAbort match
#               git 2.43 on every probe of 149 typed keys, and git 2.52.0
#               on 156 keys (where 2.52 relaxed a check, lint keeps 2.43's)
#               (research/gitconfig/typed)
#             - canonical writer: parse(write(x)) lists like x, write is a
#               fixed point, and both dialects read it the same
#             - section ops: the parser-based rename/remove equal git's own
#               byte for byte on hazard-free files, and on all files touch
#               exactly the named section (git's scanner is measured too)
#             - 300,000 mutated/random inputs without a panic, linear time
#             - lint and doctor take linear time on 11 large shapes (insteadOf
#               rules, url sections, shadowed keys, bad values, alias chains,
#               credential helpers, ...)
#             - choice values: lint's BadValue matches git 2.43 and 2.52.0
#               on every probe of the keys whose values are a list of
#               words (research/gitconfig/enums)
#             - includeIf conditions: lint's UnknownCondition and
#               GitdirPattern on 545 conditions whose effect git 2.43 and
#               2.52.0 recorded (research/gitconfig/includeif): nothing
#               reported ever applied in a work tree
#             - onbranch patterns: lint's OnbranchPattern on 65 patterns
#               and 14 branch names, recorded on git 2.43 and 2.52.0:
#               nothing reported included a file on an ordinary branch
#             - aliases: lint's ShadowedAlias is exactly the built-in
#               commands whose alias git 2.43 or 2.52.0 never ran
#               (research/gitconfig/aliases)
#             - refspecs: lint's BadValue at remote.*.fetch/push is exactly
#               the refspecs git 2.43 and 2.52.0 died on, of 12,892
#               (research/gitconfig/refspecs)
#             - commands: lint::command_key holds the keys whose command,
#               when not installed, makes git 2.43 or 2.52.0 die, stop a
#               merge with a conflict or lose the output, and how git
#               starts each (shell, its own word split, or the whole value
#               as one program, with or without ~) (research/gitconfig/commands)
#             - valueless crashes: lint's ValuelessCrash is exactly the keys
#               with no `=` that git 2.43 or 2.52.0 died of a signal on,
#               of 1,173 keys in 52 commands (research/gitconfig/valueless)
#             - valueless dies: lint's BadValue covers every key that git
#               2.43 or 2.52.0 stopped on with no `=` ("missing value for"),
#               with the commands it stopped in
#             - scoped keys: lint::scoped_key places each key exactly where
#               git 2.52.0 used it, of the system, global, repository and
#               worktree config, their includes, -c and GIT_CONFIG_COUNT
#               (research/gitconfig/scopes); git 2.43 differs only where noted
#             - url rewriting: gitconfig::remote prints what git 2.43 and
#               2.52.0 print for 20,000 random insteadOf / pushInsteadOf /
#               url / pushurl cases each (research/gitconfig/insteadof);
#               removing a rule lint reports as shadowed changes nothing;
#               Rewrites::rule names the rule that made each rewrite
#             - credential helpers: gitconfig::credential predicts the
#               helpers git 2.43 and 2.52.0 run, with the lines they get,
#               and the prompt, for 4,176 credential.<url> configs each
#               (research/gitconfig/credential); no helper of an entry
#               lint reports as CredentialGlob ever runs;
#               credential::git2_settings predicts the helpers git2-rs
#               0.21.0 (cargo) runs, with their input, in all 4,198 cases
#               replayed through it
#             - alias values: of 147 alias definitions run with git 2.43
#               and 2.52.0, lint::alias_run gives git's exit status and
#               message for the 116 git stops on, and nothing for those
#               where git runs a command (research/gitconfig/aliasdefs);
#               lint's BadAlias matches it
#             - signing: lint's BadValue at gpg.format is exactly the
#               values git 2.43 and 2.52.0 refused when signing, of 26
#               signing setups each (research/gitconfig/signing); doctor
#               quotes git's own messages for signing that cannot work
#             - merge tools: lint::TOOLS is exactly the tools git 2.43 and
#               2.52.0 list for git mergetool and git difftool, with the
#               programs each looks for (research/gitconfig/tools); doctor
#               reports unknown tools and missing programs in git's words
#             - init keys: lint::INIT_KEYS says which core.* keys git init
#               and clone write into every repository (a global value never
#               applies) and which a global value reaches (core.symlinks,
#               ignoreCase, autocrlf), as git 2.43 and 2.52.0 did
#               (research/gitconfig/initkeys)
#             - default branch: lint's BadValue at init.defaultBranch is
#               exactly the 19 of 29 names git 2.43 and 2.52.0 refused in
#               git init (and 2.43 in git clone) (research/gitconfig/defaultbranch)
#             - identity: ident::Identity predicts the author and
#               committer git 2.43 and 2.52.0 wrote, or git's fatal message,
#               in all 56 of 59 cases where git did not guess from the
#               account; lint's BadValue and IdentValue are exactly the
#               values git dies on or changes (research/gitconfig/identity)
#             - secrets: passwords in URLs (remote, proxy) and tokens in
#               http.extraHeader, smtpPass, imap.pass and tools' keys are
#               reported, and no output format prints them
#             - report formats: lint --format json and github give the same
#               findings as the text format (file, line, kind, message),
#               with every severity and the escapes each format needs
#             - fix: on 40,000 random and mutated configs, each repair is
#               confirmed by lint, git reads every other entry as before,
#               a second run repairs nothing, and repairs take linear time
#             - tls files: of 72 configurations run against a local HTTPS
#               server and HTTPS proxies on git 2.43 (GnuTLS) and 2.52.0
#               (OpenSSL), lint::path_key holds the CA file, certificate,
#               key, pinned key and the proxy's files git dies on, in the
#               TLS library's words, the cookie file it ignores, and what
#               rescues them; the proxy's files are not expanded (`~/`
#               stays, LiteralPath); http.sslBackend takes one library's
#               names, and lint reports every value (research/gitconfig/ssl)
#             - path keys: lint::path_key holds the path-valued keys git
#               2.43 and 2.52.0 die on or ignore when the path is missing,
#               as recorded (research/gitconfig/paths), and the keys where
#               2.52.0 crashes on a missing `:(optional)` path
#             - key typos: git 2.43 and 2.52.0 ignore every one of 1,667
#               misspellings lint reports as UnknownKey while dying on the
#               keys themselves (research/gitconfig/keys); no key git
#               knows is reported
#             - doctor: the files `gitconfig doctor` reads (system, XDG,
#               global, repository, linked worktree, bare, $GIT_DIR,
#               includes) in 9 layouts, its findings and its exit codes
#             - documented corners and README examples, doctests
#
# verify-full (needs git 2.43.x, the recorded oracle; GIT=/path/to/git):
#   check     re-run git on all 225,660 cases: 0 mismatches
#   record    re-record and compare with tests/data byte for byte (oracle drift)
#   fresh     FRESH_N cases from a seed never recorded: 0 mismatches
#   inc-*     the same three for the 34,061 include trees (inc-fresh also
#             uses bare relative gitdir: patterns, which the record avoids)
#   doctor    git's config --list --show-origin names the same files as
#             `gitconfig doctor --files` in each layout of tests/doctor.rs

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
GIT ?= git
FRESH_N ?= 20000
FRESH_SEED ?= 5eed2026
ORACLE := $(ROOT)/target/release/examples/oracle
REC := tests/data/oracle-git-2.43.tsv
INC_REC := tests/data/oracle-includes-git-2.43.tsv
INC_FRESH_N ?= 10000
INC_FRESH_SEED ?= 1c1dbeef

.PHONY: verify verify-full hygiene wasm test oracle-bin git-version check record fresh inc-check inc-record inc-fresh doctor

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'gitconfig: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'gitconfig: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'no `unsafe`' || { echo 'gitconfig: unsafe in src/'; exit 1; }
	@cmp -s src/wildmatch.rs ../ignorespec/src/wildmatch.rs || { echo 'gitconfig: src/wildmatch.rs differs from ignorespec/src/wildmatch.rs'; exit 1; }
	@echo 'gitconfig: no_std, forbid(unsafe_code), no unsafe blocks, wildmatch shared with ignorespec'

wasm:
	$(CARGO) build -q -p gitconfig --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'gitconfig: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/gitconfig-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p gitconfig -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(recorded git verdicts|include verdicts|other readers|portable writer|canonical writer|color slots|typed values|choice values|aliases|onbranch patterns|path keys|refspecs|commands|valueless crashes|valueless dies|scoped keys|url rewriting|url rewriting lint|credential helpers|alias values|signing|merge tools|report formats|fix|tls files|default branch|init keys|identity|includeIf conditions|key typos|doctor files|section ops|robustness|linear time):.*' $(LOG)

verify-full: verify git-version check record fresh inc-check inc-record inc-fresh doctor

oracle-bin:
	$(CARGO) build -q --release -p gitconfig --example oracle

git-version:
	@v="$$($(GIT) --version)"; echo "gitconfig: oracle $$v"; \
	case "$$v" in "git version 2.43."*) ;; *) echo "gitconfig: verify-full needs git 2.43.x (the recorded oracle); set GIT=/path/to/git-2.43"; exit 1;; esac

check: oracle-bin
	GIT=$(GIT) $(ORACLE) check

record: oracle-bin
	GIT=$(GIT) $(ORACLE) record /tmp/gitconfig-record.tsv > /tmp/gitconfig-record.log 2>&1 || { tail -20 /tmp/gitconfig-record.log; exit 1; }
	@cmp -s <(grep -v '^#' /tmp/gitconfig-record.tsv) <(grep -v '^#' $(REC)) \
	  || { echo 'gitconfig: git outcomes differ from $(REC) (oracle drift?)'; exit 1; }
	@echo 'gitconfig: recorded git outcomes reproduce byte for byte'

fresh: oracle-bin
	GIT=$(GIT) $(ORACLE) fresh $(FRESH_N) $(FRESH_SEED)

inc-check: oracle-bin
	GIT=$(GIT) $(ORACLE) inc-check

inc-record: oracle-bin
	GIT=$(GIT) $(ORACLE) inc-record /tmp/gitconfig-inc-record.tsv > /tmp/gitconfig-inc-record.log 2>&1 || { tail -20 /tmp/gitconfig-inc-record.log; exit 1; }
	@cmp -s <(grep -v '^#' /tmp/gitconfig-inc-record.tsv) <(grep -v '^#' $(INC_REC)) \
	  || { echo 'gitconfig: git --includes outcomes differ from $(INC_REC) (oracle drift?)'; exit 1; }
	@echo 'gitconfig: recorded git --includes outcomes reproduce byte for byte'

inc-fresh: oracle-bin
	GIT=$(GIT) $(ORACLE) inc-fresh $(INC_FRESH_N) $(INC_FRESH_SEED)

doctor:
	@set -o pipefail; GITCONFIG_ORACLE_GIT="$$(command -v $(GIT))" $(CARGO) test -q --release -p gitconfig --test doctor -- --nocapture 2>&1 | grep -E 'doctor files:|panicked|left:|right:'
