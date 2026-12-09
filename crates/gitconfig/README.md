# gitconfig

Read, check and edit git config files (`~/.gitconfig`, `.git/config`,
`.gitmodules`, `git config --file` targets) without running git, and get
exactly what git gets.

git's config format looks like INI and is not. Line continuation, quotes in
the middle of values, escapes, inline `;`/`#` comments, case rules (section
and name ignore case, subsections do not) and whitespace each have their own
rule, and other readers get them wrong in ways that change values. With
a stray backslash before a blank line, libgit2 (behind git2-rs, pygit2,
Rugged, LibGit2Sharp) moves the next section's variables into the previous
section, so `user.name` disappears; go-git returns a continued alias with
a line feed in it, rejects files with a byte order mark and reads a bare
`bare` as false; GitPython keeps quotes in the middle of a value; dulwich
drops a variable continued at the end of the file; the npm `ini` package
keeps comments and quotes and accepts files git refuses
([FINDINGS.md](FINDINGS.md) §4, §8). This crate is a line-by-line port of
git's own tokenizer and editor, checked against the git binary.

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.
- Same accept/reject decision as git, same `key -> values` list in the same
  order, same `bad config line N`.
- `git config --type=bool|int|bool-or-int` value rules.
- Edits (`set`, `add`, `unset`, `unset-all`, `replace-all`,
  `--fixed-value`, `rename-section`, `remove-section`) produce the same
  bytes as `git config`, so comments and layout survive.
- A canonical writer whose output git reads back unchanged, and a portable
  writer whose output libgit2, gix-config, dulwich, GitPython and go-git
  all read as git does.
- A linter for the constructs on which readers (and git's own section
  editor) disagree: on the 135,844 files of the differential corpus, every
  file that libgit2, gix-config, dulwich, GitPython or go-git reads
  differently from git gets a finding.
- `gitconfig doctor`: finds every config file git reads where you run it
  (system, global, repository, worktree, and what they include) and
  reports what would make git die, abort or silently ignore a setting,
  plus plaintext passwords and tokens.
- `include.path` and `includeIf` (`gitdir:`, `gitdir/i:`, `onbranch:`,
  `hasconfig:remote.*.url:`) resolved as git resolves them, with git's
  `wildmatch`, `interpolate_path` and real-path rules.
- `http.<url>.*`-style lookups (`git config --get-urlmatch`): git's URL
  normalization, `*` host components, path prefixes, user names and
  ranking.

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

Includes:

```rust
use gitconfig::include::{load, Options, StdEnv};
// The current process: cwd, $PWD, $HOME, the repository found from cwd.
let mut env = StdEnv::from_process()?;
let loaded = load(&mut env, &[b"/home/me/.gitconfig".as_slice(), b".git/config"], Options::default());
loaded.result()?;                       // git's fatal errors, with file and line
let cfg = loaded.config();              // merged view: get, get_bool, ...
for e in loaded.entries() { /* e.path: the file it came from */ }
```

`load` delivers entries in git's order (an included file's entries right
after the `include.path` that names it), follows relative paths from the
directory of the *including* file, expands `~/`, `~user/` and `%(prefix)/`,
skips missing files, stops where git stops (directories, valueless
`include.path`, unknown `~user`, more than 10 levels, a `remote.*.url` inside
a file a `hasconfig:` condition included), and evaluates `gitdir:` against
the git dir's real path and then its `$PWD`-based absolute path, as git
does. Everything outside the bytes goes through the `Env` trait, so the
resolver is `no_std` too; `StdEnv` is the file system implementation
(git's `strbuf_realpath`, `$PWD` handling, repository discovery, `HEAD`).

URL-scoped settings:

```rust
let cfg = gitconfig::parse(b"[http]\n\tsslVerify = true\n\
    [http \"https://*.corp.example\"]\n\tsslVerify = false\n")?;
let m = cfg.get_urlmatch("http.sslVerify", "https://git.corp.example/team/repo.git")?;
assert_eq!(m.get(b"sslverify").unwrap().value(), Some(&b"false"[..]));
let url = gitconfig::urlmatch::Url::parse("HTTPS://Git.Corp.Example:443/a/./b/../c")?;
assert_eq!(url.as_bytes(), b"https://git.corp.example/a/c");
```

Colors (`color.diff.meta`, `color.branch.current`, ... and
`git config --type=color`):

```rust
use gitconfig::color::{self, Spec};
let c = color::parse(b"bold brightred #1e1e2e")?;
assert_eq!((c.fg, c.bg), (Spec::Ansi(91), Spec::Rgb(0x1e, 0x1e, 0x2e)));
assert_eq!(c.to_ansi(), b"\x1b[1;91;48;2;30;30;46m");  // what git prints
assert!(color::parse_before_2_46(b"#f80").is_err());     // #rgb is new in 2.46
```

`color::parse` is a port of git's `color_parse_mem`: words split on git's
four blanks only (space, tab, line feed, carriage return), names and `reset`
in any case, attributes only in lower case, numbers the way C's `strtol`
reads them (`+7`, `007`, `-0`, a leading vertical tab), at most two colors,
and the value cut at a NUL. A value git rejects here makes every command
that reads the key die (FINDINGS.md §9), so `#rgb` in a shared
`~/.gitconfig` stops `git status` on a machine with git 2.45 or older.

`lint` reports a color git would die on at every key git parses as a
color (`BadColor`), `#rgb` that git before 2.46 dies on (`ShortHexColor`),
a `color.grep.<slot>` typo, which kills `git log` (`UnknownGrepColor`),
and an unquoted `#rrggbb` that git reads as a comment (`CommentedHexColor`).

`lint` reports a value git's own parser rejects (`BadValue`) for 156 keys
git reads as booleans or numbers (`core.fileMode = flase` stops every git
command), a number git parses and then refuses (`OutOfRange`:
`core.compression = 10`, `core.abbrev = 3`), and values that make
`git merge` abort on an assertion and leave `.git/index.lock` behind
(`MergeAbort`: `merge.verbosity = 6`, `merge.renameLimit = -2`), all
measured on git 2.43 and on a git 2.52.0 build (FINDINGS.md §10).

`lint` also knows the keys whose value is one of a list of words, as
measured on git 2.43 and 2.52.0 (FINDINGS.md §12): `push.default = currnet`
or `advice.detachedHead = flase` stops every git command, and `lint`
reports it as `BadValue` with the word it most likely means
(`lint::suggest_value`; the CLI prints "did you mean 'current'?").
It also parses `remote.<name>.fetch` and `.push` as git does (FINDINGS.md
§15): `fetch = +refs/heads/*:refs/remotes/origin`, with the `/*` missing,
stops `git status`, `branch`, `fetch` and `push`, and the CLI offers
`+refs/heads/*:refs/remotes/origin/*` (`lint::suggest_refspec`).

`gitconfig::remote` computes a remote's fetch and push URLs as git does,
`url.<base>.insteadOf` and `pushInsteadOf` included (the longest prefix
wins; equal prefixes go to the base git met first), matching git 2.43 and
2.52.0 on 20,000 random cases each (FINDINGS.md §19); the CLI's
`remote-url` prints them. `lint` reports an empty `insteadOf`, which
rewrites every URL (`RewritesEveryUrl`), and a rule git never applies
because an earlier base has the same prefix (`ShadowedInsteadOf`: a
repository cannot take back a global `insteadOf` that way).

`gitconfig::credential` computes which credential helpers git runs for a
URL, in order, and what it sends them, matching git 2.43 and 2.52.0 on
4,176 configs each (FINDINGS.md §21): every matching `credential.<url>`
section applies (helpers add up until an empty `helper =`), and a
`<url>` git cannot normalize (`example.com`, `/repo`) is compared field by
field, byte for byte. The CLI's `credential URL [FILE...]` prints the
helper commands, the user name, whether the path is sent, the prompt, and
the entries for the same host that do not apply and why (a path that
misses `.git`, another port, a user name only `credential.username`
gives). `lint` reports `[credential "*.example.com"]`, which matches no
host (`CredentialGlob`; `https://*.example.com` works).
cargo picks helpers its own way (git2-rs's `CredentialHelper`: the URL as
written, then `<scheme>://<host>`, then `credential.helper`, one value
each), alike with git in 153 of 1,196 measured cases (FINDINGS.md §22);
`credential::git2_settings` models it and the CLI shows cargo's list
when it differs. Helpers that are not installed (`osxkeychain` on Linux,
the old `manager-core`) are marked there, and `doctor` reports them
(`MissingHelper`): git prints an error each time it asks one, then goes
on (FINDINGS.md §24).

`lint` reports aliases git cannot run (`BadAlias`, FINDINGS.md §23,
measured on git 2.43 and 2.52.0): `lg = --no-pager log` (an option that
changes git's environment: write `!git --no-pager log`), an unclosed
quote, only options (`-c k=v`), an empty value or a quoted leading space,
`--exec-path` at the start, recursion and loops through other aliases.

`git config --global core.fileMode false` never applies: `git init` and
`git clone` write `core.fileMode` into every repository. A global
`core.symlinks = false`, `core.ignoreCase = true` or `core.autocrlf = true`
copied from Windows or macOS applies on Linux, and checks symbolic links
out as plain files, hides new files that differ in case, or writes CRLF.
`doctor` reports these (`WrongScope`, `PlatformMismatch`; FINDINGS.md §31).

A global `author.email` beats the `user.email` a repository sets for
itself, and `author.email` without `user.email` gives every commit an
empty committer email (`Ann <>`); `author.name` without `user.name` stops
`git commit` (FINDINGS.md §32, git 2.43 and 2.52.0 alike). `doctor`
reports these (`ShadowedIdent`, `EmptyEmail`, `IdentDies`) and `lint`
reports names and emails git changes (`user.email = Ann <ann@example.com>`
becomes `Ann ann@example.com`, `IdentValue`) or dies on (`BadValue`).
`gitconfig::ident` predicts the author and committer of a commit.

An `init.defaultBranch` that is no branch name (`foo bar`, `main/`, an
empty value) makes `git init` die, and on git 2.43 every `git clone` too
(FINDINGS.md §30); `lint` reports it as `BadValue`.

HTTPS settings travel badly (FINDINGS.md §28, measured with a local HTTPS
server on git 2.43, whose libcurl uses GnuTLS, and 2.52.0 with OpenSSL).
`http.sslBackend = openssl` makes Debian and Ubuntu's git die on every
http and https fetch, pull, push and clone ("Unsupported SSL backend
'openssl'"), though git's documentation says the option is then ignored;
`schannel` exists only on Windows. `lint` reports every `http.sslBackend`
as a portability note (`SslBackend`), and an empty one, or a name no
libcurl knows, as `BadValue`, with an empty `http.sslCAInfo` or
`http.sslCert`. `doctor` reports a backend this machine's git lacks
(`UnsupportedBackend`) and a CA file, certificate or key that names
nothing. The files for an HTTPS proxy (`http.proxySSLCAInfo`,
`proxySSLCert`, `proxySSLKey`) are documented as pathnames, but git hands
them to libcurl as written: `~/certs/proxy-ca.pem` names no file and every
fetch through the proxy dies (`LiteralPath`, FINDINGS.md §29). A missing
`http.pinnedPubkey` file fails every HTTPS operation like a wrong key, and a
missing `http.cookieFile` (`~/.gitcookies`) sends no cookies without a
word; `doctor` reports both.

A line with no `=` is `true` to git, but 21 keys crash git 2.52.0 when
they have no value, and 106 crash git 2.43 (FINDINGS.md §17, measured
over 1,173 keys and 52 commands). A bare `tagOpt` or `followRemoteHEAD`
under `[remote "origin"]` makes `git status`, `fetch` and `push` die of
SIGSEGV; a bare `trace2.*` key crashes every git 2.43 command. `lint`
reports these as `ValuelessCrash`, and the CLI names the commands and
what git 2.52.0 does instead (`lint::valueless_crash`). 345 more keys stop
git 2.52.0 with "missing value" when they have no `=` (`user.name`,
`core.editor`, `include.path`, `url.<base>.insteadOf`; FINDINGS.md §20):
`lint` reports them as `BadValue` (`lint::valueless_dies`).

`lint` reports settings git ignores without a word (FINDINGS.md §11): a key
git does not know that is one or two edits from one it does (`UnknownKey`;
`lint::suggest(b"user.mail")` is `Some("user.email")`; measured: git
ignores each of 1,667 such misspellings of keys whose real spelling makes
it die), an `includeIf` condition git does not know (`UnknownCondition`:
`GitDir:`, `hasconfig:remote.origin.url:`), and a `gitdir:` pattern that
matches no repository below the directory it names (`GitdirPattern`:
`gitdir:~/work` without the trailing `/`, `gitdir:~/work/proj/.git/`).

`lint` also reports every `url`/`pushurl` value with a plaintext password,
whether or not the URL is otherwise well formed (`PlaintextPassword`; also
a proxy URL with one), other passwords and tokens kept in plain text
(`PlaintextSecret`): an `http.extraHeader` that sends credentials
(`AUTHORIZATION: basic ...`, as `actions/checkout` writes into
`.git/config`, or `Private-Token:`), git's own `sendemail.smtpPass`,
`imap.pass` and `gitcvs.dbPass`, and tools' keys such as `github.token`.
The messages name the key or header, never the secret. It also reports
`http.<url>.*` sections git ignores because their URL does not parse
(`[http "example.com"]`).

CLI:

```
gitconfig list [-z] [--includes] [--show-origin] FILE   # git config -f FILE --list
gitconfig get-urlmatch [-z] [--type T] FILE NAME URL     # git config -f FILE --get-urlmatch
gitconfig get [--type bool|int|bool-or-int|color] [--all] FILE KEY
gitconfig set|add FILE KEY VALUE
gitconfig unset|unset-all FILE KEY [--fixed-value V]
gitconfig replace-all FILE KEY VALUE [--fixed-value V]
gitconfig rename-section [--git-scanner] FILE OLD NEW
gitconfig remove-section [--git-scanner] FILE NAME
gitconfig canonical FILE
gitconfig portable [--valueless-true] FILE     # every library reads what git reads
gitconfig lint [--format F] FILE...            # exit 1 if anything found
gitconfig fix [--dry-run] FILE...              # repair what has one clear fix
gitconfig doctor [--all | --files] [--format F]  # every file git reads here
```

`--format json` prints one object per finding and line, `{"file", "line",
"kind", "severity", "message"}`. `severity` is `breaks`, `silent`, `secret`
or `portability`, and `kind` is the `Hazard` name or doctor's own
(`MissingHelper`, `UnknownTool`, `GitRefuses` for a file git cannot read).
`--format github` prints GitHub Actions annotations: errors for what breaks
git and secrets, warnings for what git silently ignores, and notices for
portability. A dotfiles repository can check its config on every push:

```yaml
- run: cargo install --git https://github.com/Perdume/proofworks gitconfig
- run: gitconfig lint --format github .gitconfig
```

## Repairing what lint finds

`gitconfig fix FILE` repairs, in place, the findings that have one clear
fix, and prints each repair:

```
$ gitconfig fix ~/.gitconfig
/home/me/.gitconfig:2: UnknownKey: 'mail' -> 'email'
/home/me/.gitconfig:6: BadValue: 'currnet' -> 'current'
/home/me/.gitconfig:9: CommentedHexColor: 'bold #ff0000' -> '"bold #ff0000"'
/home/me/.gitconfig:14: BadAlias: '--no-pager log' -> '!git --no-pager log'
fix: 4 repairs, 1 finding left (gitconfig lint shows them)
```

It repairs:
- a misspelt variable name, when the key it most likely means is in the
  same section and not set already (`[user] mail`);
- a misspelt word (`push.default = currnet`, `gpg.format = SSH`) or a
  refspec git refuses that has one repair (`...:refs/remotes/origin`
  gains `/*`);
- `#rgb` colors, which git 2.45 and older die on, as `#rrggbb`;
- a color git takes for a comment (`meta = bold #ff0000`, quoted);
- an alias that starts with an option git refuses in an alias
  (`--no-pager`, `-c`), as a `!git` shell alias, when a shell reads its
  value the same.

Values are written as `git config set` writes them, an inline comment
after a value is kept, and nothing else in the file changes. Every repair
is checked with lint before the file is written: lint must no longer
report it, and must report nothing new on that line but portability
notes. `tests/fix.rs` checks on 40,000 random and mutated configs that
git reads every other entry as before and a second run repairs nothing.
`--dry-run` prints the repairs without writing. In a library:
`fix::fixes` and `fix::apply`.

## Checking the configuration git actually uses

`gitconfig doctor` lints every file a git command run in the current
directory reads, in git's order: the system file (`$GIT_CONFIG_SYSTEM`,
else `/etc/gitconfig`; none with `$GIT_CONFIG_NOSYSTEM`), the global files
(`$GIT_CONFIG_GLOBAL`, else `$XDG_CONFIG_HOME/git/config` or
`~/.config/git/config`, then `~/.gitconfig`), the repository's `config`
(in the common directory for a linked worktree), the worktree's
`config.worktree` when `extensions.worktreeConfig` is set, and every file
they include whose `includeIf` condition holds here.

```
$ gitconfig doctor
/home/me/.gitconfig:4: UnknownKey: git does not know this key and ignores it: did you mean user.email?
/home/me/.gitconfig:9: GitdirPattern: gitdir: pattern that matches no repository below the directory it names
/home/me/.gitconfig:12: ShortHexColor: #rgb color: git 2.45 and older die on it
/work/app/.git/config:7: MergeAbort: git merge, rebase and cherry-pick abort on it and leave .git/index.lock behind
/work/app/.git/creds.cfg:3: PlaintextPassword: password in a URL, in plain text
doctor: 4 files read, 5 findings, 2 more notes (--all)
```

By default it shows three kinds of findings:

- what breaks git: a value it dies on; a key with no `=` that it
  crashes on; a path that names nothing where
  the command that reads it dies (`blame.ignoreRevsFile =
  .git-blame-ignore-revs` in `~/.gitconfig` stops `git blame` in every
  repository without that file; also `commit.template`, `diff.orderFile`,
  `format.signatureFile`, `fsck.skipList`); git 2.52's `:(optional)`
  prefix, which older git takes for part of the path and on which 2.52.0
  crashes at two keys; a command that is not installed where git runs
  one (`core.editor = code --wait` without `code` stops `git commit`;
  `core.pager = delta` without `delta` stops `git log` on a terminal on
  git 2.52.0; git-lfs filters without git-lfs stop `git add` and
  `checkout`; a missing `core.sshCommand` stops every ssh fetch and push,
  a missing merge driver turns every merge of its files into a
  conflict), unless `GIT_EDITOR` or the like takes precedence; a value
  git runs without a shell and so not as written (`gpg.program = gpg2
  --batch` looks for a program called `gpg2 --batch`; git 2.50 and older
  do not expand `~/` in `gpg.program`, and no release does in
  `core.askPass`); signing that cannot work (`commit.gpgSign = true`
  without gpg, ssh signing without `user.signingKey`, `gpg.format =
  SSH`, which git refuses only when it signs); a `merge.tool` or
  `diff.tool` that git does not know (`vimdif`: git says so, then guesses
  another tool or stops; `vscode` before git 2.47; `kompare` for merges)
  or whose program is not installed (`meld` without `meld` stops `git
  mergetool` and `git difftool`); an `http.sslCAInfo`, `http.sslCert` or
  (with a certificate) `http.sslKey` that names nothing, also per URL,
  which stops every HTTPS fetch, pull, push and clone unless
  `http.sslVerify` is off for the CA file or a `GIT_SSL_*` variable takes
  precedence; an `http.sslBackend` this machine's git does not have;
- what git silently ignores: a misspelt key, with the key it most likely
  means; a key in a file git does not read it from (`safe.directory` in a
  repository's config, `core.worktree` in `~/.gitconfig` or an included
  file, `trace2.*` anywhere but the system and global config); an `includeIf` that can never apply, such as
  `onbranch:refs/heads/main`; an alias named after a git command, or after
  a `git-NAME` program in git's exec path or on `PATH`, which git runs
  instead; a color it drops; an `http.<url>` section it cannot parse, with
  the `https://` spelling that works; a `core.hooksPath`,
  `core.excludesFile`, `core.attributesFile` or `mailmap.file` that names
  nothing;
- secrets.

`--all` adds the portability notes about other readers
and the include files git skipped because they do not exist. It exits 0 when
nothing is shown, 1 when something is, and 2 when git itself cannot read
the configuration (a file it cannot parse, an include of a directory), as
`git status` would then die. `--files` only lists the files.
`--format json` and `--format github` print the same findings for
programs and CI, as for `lint`.

The file list is checked against git: `tests/doctor.rs` builds system,
`$HOME`, XDG, repository, linked worktree, bare repository, `$GIT_DIR` and
include layouts, and with `GITCONFIG_ORACLE_GIT=/path/to/git` (part of
`make verify-full`) git's `config --list --show-origin` must name the same
files in the same order; git 2.43 and 2.52.0 do. In a library,
`include::StdEnv::config_files` gives the same list for `include::load`.
`Loaded::includes` lists each `include.path` and `includeIf` entry of the
files read, with its condition, whether the condition held, the file it
named and whether git read it, found it missing or stopped there;
`remote::Rewrites::rule` names the `insteadOf` or `pushInsteadOf` rule
behind a rewrite. devfacts' `gitconfig_explain` tool is built on these.
`Hazard::severity` and `Hazard::summary` give the grouping and the
one-line explanations.

## Writing a config every library reads the same

`write::write_portable` (CLI: `gitconfig portable`) rewrites a config so
that git and libgit2, gix-config, dulwich, GitPython and go-git get the
same values from it: one header per section run, `name = value` lines, and
any value that is not plain written whole in double quotes (the only
quoting all of them handle) with `\\`, `\"`, `\n` and `\t` escapes.
Continuations, inline comments and the header shapes some of them reject
are gone. What cannot be made portable is refused with the reason: a
variable before the first section, a carriage return in a value (go-git
drops it even in quotes), a subsection that is empty (go-git) or needs an
escape (dulwich), a section name not starting with a letter (go-git),
non-UTF-8 bytes (GitPython), and a valueless variable unless you accept
`= true` (`--valueless-true`; go-git reads a bare `bare` as false).

```
$ cat config
[alias]
	st = status -sb  ; short status
[core]
	bare
	editor = "code --wait"
	pager = less	-R
[remote.origin]
	url = https://example.com/r.git
$ gitconfig portable --valueless-true config
[alias]
	st = status -sb
[core]
	bare = true
	editor = code --wait
	pager = "less\t-R"
[remote "origin"]
	url = https://example.com/r.git
```

(go-git rejects the original file because of `[remote.origin]` and reads
`bare` as false; the unquoted tab reads as a space in git 2.44 and earlier.)

Checked on the corpus: 66,801 of the 80,710 files git reads are portable,
git reads every output back as the same entries in both dialects, and all
five libraries read each of the 30,462 distinct outputs as git does
(`research/gitconfig/thirdparty/readers`; `make verify` holds the writer
to that recorded set).

## What "same as git" means and how it is checked

The oracle is git 2.43 (Ubuntu's build with the 2.43.7 security fixes).
`make verify` replays a recorded differential run of 225,660 cases, without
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
| urlq<=4 | 30,941 | `--get-urlmatch http http://S` for **every** S of up to 4 bytes over `a A 0 . : / @ % * [ ? # ~`, against 22 config keys that cover each normalization and ranking rule |
| urlp<=3 | 14,280 | **every** config key URL `http://S` (S up to 3 bytes, same alphabet) after two glob keys it has to outrank, asked about 6 URLs (4 derived from S) |
| urlmatch | 12,000 | random `http`/`https`/`credential` configs (half the keys derived from the URL asked about: globbed hosts, path prefixes, users, ports, case), `--type`, `-z`, malformed URLs |
| colorw<=3 | 14,425 | `--get --type=color` for **every** value of up to 3 words from 24 that cover each rule of `color_parse_mem` (names, case, `bright`, `default`, `normal`, `reset`, attributes and `no`/`no-`, numbers -2 to 256, `+3`, `#rrggbb`, `#rgb`, junk) |
| colorb<=4 | 16,105 | **every** color value of up to 4 bytes over `0 1 9 - + # a f` SP TAB VT |
| color | 8,000 | random color values (names, attributes, numbers, hex, junk, line feeds and carriage returns between words), several per key, valueless entries, a bad line after them, `--get-all` |

For each case git's exit status, standard output, the file afterwards,
the line number in `bad config line N` and, for `--get-urlmatch`, the URL
error git died with are folded into one digest per 500 cases; gitconfig has
to reproduce every digest. `make verify-full` runs git on all 225,660 cases
again (0 mismatches, and the record reproduces byte for byte) and on 20,000
cases from a seed that was never recorded (0 mismatches).

Includes are checked the same way, on 34,061 generated directory trees. Each
tree has a repository (odd names: `[`, `*`, `?`, `\`, spaces, mixed case),
config files that include each other, symbolic links to the repository, to
files and to nothing, a home directory (real, symlinked, missing, empty,
unset), and git runs in it as
`git config -f TOP --includes --show-origin --list [-z]` with varying
`$PWD`. Both git and gitconfig read the same tree, so `StdEnv` is tested
along with the resolver; the root path is replaced by a token before
hashing, so the record does not depend on where it was made.

| family | trees | what |
|---|---:|---|
| inc-curated | 61 | every rule above, one at a time |
| inc-graph | 8,000 | random include graphs: relative, `./`, `../`, absolute, `~/`, `~user/`, `%(prefix)/`, through links, dangling links, directories, cycles, depth, valueless and quoted paths, `[Include] PATH`, `[include "x"]`, syntax errors in included files |
| inc-gitdir | 8,000 | `gitdir:`/`gitdir/i:` patterns derived from the repository name (wildcards, classes, escapes, case flips), `./`, `../`, `~/` with a symlinked or broken `$HOME`, real path vs `$PWD` path |
| inc-branch | 4,000 | `onbranch:` patterns against branch names, detached and non-branch `HEAD`, chained symbolic refs, invalid ref names |
| inc-url | 10,000 | `hasconfig:remote.*.url:` as a wildmatch oracle: random URLs and patterns over `a b / * ? [ ] ! ^ - \ . : A` |
| inc-hasconfig | 4,000 | URLs in included files and after the condition, forbidden URLs in `hasconfig:`-included files, valueless URLs, conditions on keys other than `path` |

On every tree, the include entries `Loaded::includes` records (71,133 in
all) agree with the files loaded: those it marks read are exactly the
files after the top one, in order, the missing ones are `Loaded::missing`,
and a load that stops has at most one failing entry, at the error's file
and line (`tests/include_records.rs`).

The include oracle found git crashing too ([FINDINGS.md](FINDINGS.md) §5);
the corpus has 39 such trees and gitconfig predicts each crash
(`ValuelessUrl::Fail`; the default follows the fix in git's master).

The linter's coverage is measured the same way: the corpus's 135,844
distinct files went through libgit2 1.9.7, gix-config 0.63.0, dulwich
1.2.22, GitPython 3.2.1 and go-git v5.19.4
(`research/gitconfig/thirdparty/readers`). 92,882 of them are read
differently from git by at least one of the five; `make verify` checks,
from the recorded set, that `lint` has a finding for every one git reads
(48,972) and rejects the rest, as git does. FINDINGS.md §8 has the
everyday cases.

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

`lint` and `doctor` take linear time (up to a log factor) in the number of
entries, too, and `make verify` checks seven lint shapes and four CLI shapes
at four times the size. Before this was checked, 120,000 `insteadOf` lines
under one `[url]` took 52 s to lint (now 0.35 s), 60,000 `[url]` sections
22 s (0.24 s), 60,000 shadowed keys or bad values over two minutes (0.7 s
and 0.3 s), and 30,000 credential helpers 8.7 s in `doctor` (0.4 s): the
shadowing checks compared every pair of rules, every finding searched the
whole file for its line, and alias chains were walked again from every alias.
