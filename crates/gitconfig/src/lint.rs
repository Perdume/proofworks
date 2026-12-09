//! Find the constructs on which git and other readers (or git's own section
//! editor) disagree.
//!
//! Every [`Hazard`] here is a place where the same bytes are known to be
//! read two ways; `FINDINGS.md` has a reproducer for each. A file with no
//! findings reads the same in git 2.44 and 2.45+, survives
//! `git config --rename-section`/`--remove-section`, and avoids the
//! divergences measured for libgit2, gix-config, dulwich, GitPython,
//! go-git and the npm `ini` package (FINDINGS.md §4 and §8: on the 135,844
//! files of the differential corpus, every file one of those libraries
//! reads differently from git gets at least one finding).
//!
//! It also reports values git itself chokes on: a plaintext password in a
//! remote URL, an `http.<url>` section git never applies, color values and
//! typed values that make every git command reading them die, and a
//! `merge.verbosity` that makes `git merge` abort (FINDINGS.md §9-10).

use alloc::vec::Vec;

use crate::parse::{
    self, Dialect, EventKind, FLAG_COMMENT, FLAG_CONTINUED, FLAG_ESCAPED, FLAG_QUOTED, is_space,
};
use crate::{Error, parse_with};

/// A construct with more than one reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hazard {
    /// A line the line-based scanner behind `git config --rename-section`,
    /// `--remove-section` and `git branch -m/-c` classifies differently from
    /// git's parser: a continuation line starting with `[` (rewritten as if
    /// it were a header, which changes or deletes values), a header that
    /// does not start its line, or a subsection holding `]` (both missed).
    SectionScanner,
    /// A NUL byte. git cuts names and values at it, and the section
    /// rename/remove scanner drops the rest of the line, newline included.
    NulByte,
    /// Upper-case letters in a section name. The parser ignores case, but
    /// `--rename-section` and `--remove-section` compare case-sensitively.
    HeaderCase,
    /// Deprecated `[section.subsection]` header: git lower-cases the
    /// subsection, the `[section "subsection"]` form keeps its case.
    /// dulwich keeps the case; go-git rejects the file.
    DottedSubsection,
    /// Unquoted tab or CR inside a value: git up to 2.44 turns it into a
    /// space, git 2.45 and later keep it.
    WhitespaceDialect,
    /// A carriage return not followed by a line feed. git treats it as
    /// whitespace outside quotes and as data inside; writers before
    /// CVE-2025-48384's fix lost it; gix-config rejects the file.
    LoneCarriageReturn,
    /// A value continued with a backslash at the end of the line. git joins
    /// the lines; go-git keeps the line feed; libgit2 keeps the next line's
    /// indentation when the value starts there; dulwich collapses blanks.
    LineContinuation,
    /// A continuation onto an empty line, a comment-only line or the end of
    /// the file. git ends the value there. libgit2 skips such lines and
    /// keeps joining, so the following line (another variable, or a section
    /// header with every variable under it) becomes part of the value;
    /// dulwich drops a variable continued onto the end of the file.
    ContinuationGap,
    /// An escaped backslash right before a double quote (`"C:\\dir\\"`),
    /// followed on the same line by a comment or another quote. libgit2
    /// takes the quote for an escaped one when it looks for comments, so a
    /// following `# comment` ends up in the value (or a quoted `;` ends it).
    BackslashQuote,
    /// A variable on the same line as its section header (`[user] name = x`).
    /// GitPython drops it; go-git rejects the file.
    HeaderLineVariable,
    /// A header git accepts in an unusual shape: a tab or several blanks
    /// before the subsection, an empty name or subsection, or a name that
    /// does not start with a letter. dulwich and go-git reject the file.
    UnusualHeader,
    /// A backslash in a quoted subsection. git drops it and keeps the next
    /// byte (`\\x` is `x`); go-git and dulwich reject most such headers,
    /// GitPython keeps the backslashes.
    SubsectionEscape,
    /// A comment after a section header on the same line. GitPython takes
    /// it for part of the section name.
    HeaderComment,
    /// A variable without `=`. git reads it as true; go-git as an empty
    /// string (false).
    Valueless,
    /// A vertical tab or form feed. git treats them as data; libgit2,
    /// dulwich, GitPython and go-git as blanks.
    ControlWhitespace,
    /// Bytes that are not UTF-8. GitPython fails to read the file.
    NotUtf8,
    /// A `;` or `#` comment after a value. Generic INI readers keep it as
    /// part of the value.
    InlineComment,
    /// A value with double quotes or backslash escapes. Generic INI readers
    /// keep the quotes and backslashes; so does GitPython unless the quotes
    /// enclose the whole value.
    QuotedOrEscaped,
    /// A variable before the first section header. git accepts it as a key
    /// without a section; most other readers drop or reject it.
    NoSection,
    /// A UTF-8 byte order mark at the start. git skips it; go-git rejects
    /// the file.
    ByteOrderMark,
    /// A `url` or `pushurl` value with a password (`scheme://user:pass@`),
    /// whether or not the rest of the URL is well formed; or a
    /// `credential.<url>`, `http.<url>` or `url.<base>` header with one
    /// (git ignores the password when it matches `credential.<url>`); or a
    /// proxy URL with one (`http.proxy`, `http.<url>.proxy`,
    /// `remote.<name>.proxy`).
    PlaintextPassword,
    /// An `http.<url>.*` variable whose URL git's normalizer rejects (no
    /// `scheme://`, a bad port or `%` escape, `..` above the root): git never
    /// applies it, without a warning.
    IgnoredUrlSection,
    /// A color key git parses (`color.diff.meta`, `color.status.added`,
    /// `color.branch.current`, ...) whose value git does not read as a
    /// color, or that has no value. git does not skip it: every command
    /// that reads the key dies (`git status`, `log`, `diff`, `show`,
    /// `commit` for `color.diff.*`).
    BadColor,
    /// A `#rgb` color at such a key. git 2.46 and later read it; older git
    /// dies on it as on [`Hazard::BadColor`].
    ShortHexColor,
    /// A `color.grep.<slot>` that git does not know (`color.grep.lineNumbers`
    /// for `lineNumber`): `git grep`, `log`, `show` and `format-patch` die,
    /// whatever the value. Other `color.*` sections ignore unknown slots.
    UnknownGrepColor,
    /// An unquoted `#rrggbb` or `#rgb` at a color key. `#` starts a
    /// comment, so git reads the value without the color
    /// (`meta = bold #ff8800` is just bold); quote it: `"bold #ff8800"`.
    CommentedHexColor,
    /// A value git's own parser rejects for this key: not a boolean for
    /// `core.bare`, not a number or out of range for `core.compression`,
    /// and so on for the keys in research/gitconfig/typed. git does not
    /// skip it: the command that reads the key dies
    /// (`fatal: bad boolean config value 'maybe' for 'core.bare'`), and for
    /// `core.*` that is every command. Also a word git does not know at a
    /// key that takes one of a list (`push.default = currnet`,
    /// research/gitconfig/enums), and a refspec git cannot parse at
    /// `remote.<name>.fetch` or `.push` (`+refs/heads/*:refs/remotes/origin`
    /// stops `git status`, research/gitconfig/refspecs). Also a key git
    /// needs a value for, written with no `=` (`url.<base>.insteadOf`
    /// stops `git fetch` with "missing value";
    /// see [`valueless_dies`]). Also a `gpg.format` other than `openpgp`,
    /// `x509` or `ssh`, in that case: git reads it only to sign, and then
    /// dies ("invalid value for 'gpg.format': 'SSH'",
    /// research/gitconfig/signing). Also an empty `http.sslCAInfo` or
    /// `http.sslCert` (every HTTPS fetch, pull, push and clone dies, as on
    /// a missing file; see [`path_key`]), and an `http.sslBackend` that is
    /// empty or that no libcurl knows (see [`SSL_BACKENDS`]): every http
    /// and https remote operation dies (research/gitconfig/ssl). Also an
    /// `init.defaultBranch` that is no branch name (`foo bar`, `x/`):
    /// `git init` dies (research/gitconfig/defaultbranch).
    BadValue,
    /// A number git parses and then refuses (a range check):
    /// `core.compression = 10` (zlib levels are -1 to 9), `core.abbrev = 3`
    /// (4 to 40), a negative `diff.context`, and so on. git dies as on
    /// [`Hazard::BadValue`], with a message of its own.
    OutOfRange,
    /// A value that makes `git merge`, `pull`, `rebase`, `cherry-pick` and
    /// `revert` abort on an assertion in merge-ort.c and leave
    /// `.git/index.lock` behind: `merge.verbosity` outside 0 to 5 (the
    /// documentation allows "5 and above"), `diff.renameLimit` or
    /// `merge.renameLimit` below -1, a negative `core.maxTreeDepth`.
    MergeAbort,
    /// An `includeIf.<condition>.path` whose condition git does not know:
    /// anything but `gitdir:`, `gitdir/i:`, `onbranch:` and
    /// `hasconfig:remote.*.url:`, spelled exactly so (`GitDir:`,
    /// `gitdir :`, `hasconfig:remote.origin.url:` are unknown). git never
    /// includes the file, without a warning.
    UnknownCondition,
    /// A `gitdir:` (or `gitdir/i:`) pattern that cannot match the git
    /// directory of a repository with a work tree, which ends in `/.git`:
    /// a last component other than `.git` with no wildcard and no trailing
    /// `/` (`gitdir:~/work` matches only a git directory named `work`;
    /// `gitdir:~/work/` matches every repository below `~/work`), `.git/`
    /// at the end (git appends `**`, so only paths inside `.git` match), a
    /// `.`, `..` or empty component (git does not normalize the pattern),
    /// or a blank or `$` at the start (no trimming, no variables). Bare
    /// repositories named `*.git` are not reported.
    GitdirPattern,
    /// A key git does not know, close to one it does (see [`suggest`]):
    /// `user.mail` for `user.email`, `core.excludesFiles` for
    /// `core.excludesFile`, `[color "Diff"]` for `[color "diff"]` (git
    /// compares the subsection case-sensitively). git ignores it, without a
    /// warning.
    UnknownKey,
    /// An alias named after one of git's built-in commands (`alias.status`,
    /// `alias.log`): `git status` runs the command, and git never reads the
    /// alias, without a warning. git looks for a built-in command first,
    /// then a `git-NAME` program in its exec path and on `PATH`, and only
    /// then for an alias (the CLI's `doctor` looks for such programs too).
    /// Six commands are newer than git 2.43 (`backfill`, `diff-pairs`,
    /// `last-modified`, `refs`, `replay`, `repo`): an alias of that name
    /// stops working on upgrade. Not reported: `whatchanged` and
    /// `pack-redundant`, which git 2.52 deprecates and lets an alias replace.
    ShadowedAlias,
    /// An `onbranch:` pattern that matches no ordinary branch. git matches
    /// it against the short name of the checked-out branch (`main`, not
    /// `refs/heads/main`), so a pattern that starts with `refs/` matches
    /// only a branch whose name starts with `refs/`; an empty pattern, a
    /// `/` at the start, `//`, a `.` or `..` component, and a blank, `~`,
    /// `^` or `:` (which no branch name holds) match nothing.
    OnbranchPattern,
    /// A path-valued key (see [`path_key`]) whose value starts with
    /// `:(optional)`. git 2.52 added the prefix: a path that does not exist
    /// is then as if the key were unset. git 2.51 and older take the prefix
    /// for part of the path, never find the file, and act as on
    /// [`Hazard::MissingPath`] or [`Hazard::IgnoredPath`]. At
    /// `blame.ignoreRevsFile` and `fsck.skipList` (the release notes' own
    /// example), git 2.52.0 crashes when the file does not exist:
    /// `git_config_pathname` leaves the path unset and the callers free and
    /// use it (discussed on the git list in November 2025).
    OptionalPath,
    /// Reported by the CLI's `doctor`, which looks at the file system: a
    /// path-valued key names a path that does not exist, and the command
    /// that reads it dies (`blame.ignoreRevsFile = .git-blame-ignore-revs`
    /// in `~/.gitconfig` stops `git blame` in every repository without that
    /// file). Also a `~user/` path git cannot expand, which stops every
    /// command that reads the key.
    MissingPath,
    /// Reported by the CLI's `doctor`: a path-valued key names a path that
    /// does not exist, and git ignores the setting without a word
    /// (`core.hooksPath` naming a missing directory runs no hooks at all,
    /// not even `.git/hooks`).
    IgnoredPath,
    /// Reported by the CLI's `doctor`, which looks at `PATH`: a key names a
    /// command that is not installed, and the git command that runs it dies
    /// or loses its output (see [`command_key`]): `core.editor = code
    /// --wait` without `code` stops `git commit`; `core.pager = delta`
    /// without `delta` stops `git log` on a terminal on git 2.52.0, and in
    /// the shell form (`delta --dark`) every release shows only the shell's
    /// error; `filter.lfs.process = git-lfs filter-process` with
    /// `filter.lfs.required` and no git-lfs stops `git add` and `checkout`
    /// of every LFS file ("the remote end hung up unexpectedly").
    MissingCommand,
    /// A key with no `=` that git crashes on (see [`valueless_crash`]):
    /// git hands the callback that reads the key a NULL value, the callback
    /// uses it without a check, and the command dies of SIGSEGV. git 2.52.0
    /// crashes on `remote.<name>.tagOpt` and `remote.<name>.followRemoteHEAD`
    /// in `git status`, `branch`, `fetch` and `push`, on `grep.patternType`
    /// in `git log` and `grep`, on `safe.bareRepository` in any bare
    /// repository, and on a few more; git 2.43 also on every `trace2.*` key
    /// (every command), `core.notesRef`, `core.checkStat`, `diff.dirstat`,
    /// `fsck.<msg-id>` and others that git 2.44 fixed
    /// (research/gitconfig/valueless).
    ValuelessCrash,
    /// Reported by the CLI's `doctor`, which knows which file is which: a
    /// key in a file git does not read it from (see [`scoped_key`]), so it
    /// has no effect. git reads `safe.directory`, `safe.bareRepository`,
    /// `uploadpack.packObjectsHook` and `init.templateDir` only from the
    /// system and global config and the command line (a repository cannot
    /// vouch for itself), `trace2.*` only from the system and global
    /// config, and `core.bare`, `core.worktree`,
    /// `core.repositoryFormatVersion` and `extensions.*` only from the
    /// repository's own `config` (the first two also from
    /// `config.worktree`), never from a file it includes.
    WrongScope,
    /// A `url.<base>.insteadOf` or `pushInsteadOf` with an empty value:
    /// every URL starts with the empty string, so git rewrites every URL
    /// it fetches from, clones or pushes to into `<base>` followed by the
    /// URL (`[url "git@github.com:"] insteadOf =` turns
    /// `https://gitlab.com/o/r` into `git@github.com:https://gitlab.com/o/r`),
    /// unless a longer prefix matches (research/gitconfig/insteadof).
    RewritesEveryUrl,
    /// A `url.<base>.insteadOf` (or `pushInsteadOf`) prefix that another
    /// base also has, where git met that other base first: equal prefixes
    /// go to the base git met first, so git never applies this rule. A
    /// repository's config cannot take back a global
    /// `[url "git@github.com:"] insteadOf = https://github.com/` with a
    /// rule of the same prefix (see [`crate::remote::shadowed_rules`]; the
    /// CLI's `doctor` also compares the rules across files).
    ShadowedInsteadOf,
    /// A `credential.<url>` with a `*` in its host but no `scheme://`
    /// (`[credential "*.example.com"]`). git cannot normalize it, so it
    /// reads it as a partial URL and compares the host byte for byte: the
    /// `*` matches only a `*`, and the helper or user name never applies.
    /// `https://*.example.com` matches one name component, as for
    /// `http.<url>` (research/gitconfig/credential; see
    /// [`crate::credential`]).
    CredentialGlob,
    /// An alias that `git <alias>` cannot run (see [`alias_run`]): its
    /// value does not split (an unclosed quote), starts with a global
    /// option that changes the environment (`--no-pager`, `-P`,
    /// `--git-dir=...`, `-C dir`: write `!git --no-pager log` instead) or
    /// one git does not know, holds only options, runs itself, loops
    /// through other aliases, or runs the empty string (an empty value, or
    /// one that starts with a quoted space). Also an alias that starts with
    /// `--exec-path` or `--html-path`, which print a path and run nothing
    /// else (research/gitconfig/aliasdefs).
    BadAlias,
    /// A key git runs as a command without a shell whose value git does
    /// not run as written (see [`literal_program`]). git runs the whole
    /// value of `gpg.program`, `gpg.ssh.program`, `gpg.x509.program`,
    /// `core.askPass` and `core.gitProxy` as one program, so arguments
    /// become part of its name (`gpg.program = gpg2 --batch` looks for a
    /// program called `gpg2 --batch` and signing dies). It expands a
    /// leading `~` in the gpg programs only since git 2.51 (git 2.43 runs
    /// `~/bin/gpg` as is and dies), and never in `core.askPass`,
    /// `core.gitProxy` or `gpg.ssh.defaultKeyCommand`
    /// (research/gitconfig/commands).
    LiteralProgram,
    /// `http.sslBackend` (or `http.<url>.sslBackend`) names a TLS library.
    /// git hands it to libcurl before every http and https fetch, pull,
    /// push and clone, and dies where libcurl was built without that
    /// library ("Unsupported SSL backend 'openssl'. Supported SSL
    /// backends: gnutls"), for plain `http://` too. git's documentation
    /// says the option is ignored where libcurl cannot choose its TLS
    /// library at run time; measured, git dies instead. Which names work
    /// depends on how git was built: Debian and Ubuntu's git (libcurl with
    /// GnuTLS) takes only `gnutls`, a git whose libcurl has only OpenSSL
    /// only `openssl` (in any case), and `schannel` is Windows' own
    /// library, so a file shared between machines breaks on some of them
    /// (research/gitconfig/ssl). The CLI's `doctor` reports a name this
    /// machine's git cannot use. An empty value, or a name no libcurl
    /// knows, dies everywhere: [`Hazard::BadValue`].
    SslBackend,
    /// A path that starts with `~/`, `~user/`, `%(prefix)/` or
    /// `:(optional)` at a key git reads as a plain string although its
    /// documentation calls it a pathname ([`PathKey::literal`]): the files
    /// for an HTTPS proxy, `http.proxySSLCAInfo`, `http.proxySSLCert` and
    /// `http.proxySSLKey`. libcurl gets `~/certs/proxy-ca.pem` as written
    /// and every fetch, pull, push and clone through the proxy dies
    /// (`error setting certificate file: ~/certs/proxy-ca.pem`), on git
    /// 2.43 and 2.52.0 alike (research/gitconfig/ssl). Write the full path.
    LiteralPath,
    /// A password or token in plain text outside a URL: an
    /// `http.extraHeader` that sends credentials (`Authorization: Bearer
    /// ...`, `Private-Token: ...`; see [`SECRET_HEADERS`]); git's own
    /// `imap.pass`, `sendemail.smtpPass` and `gitcvs.dbPass`; and the keys
    /// other tools keep in the git config (`github.token`,
    /// `hub.oauthtoken`; see [`SECRET_NAMES`]). A value (or a header's
    /// last word) that starts with `$` is not counted: git does not expand
    /// variables, so it sends the name.
    PlaintextSecret,
    /// A name or email git writes on commits other than as set: `<`, `>`
    /// and newlines are dropped (`user.email = Ann <ann@example.com>` puts
    /// `Ann ann@example.com` on every commit), and an empty `user.email`
    /// (or one of only `<>`, quotes and the like) gives commits an empty
    /// email (`Ann <>`), on git 2.43 and 2.52.0 alike
    /// (research/gitconfig/identity; see [`crate::ident`]). A name git
    /// dies on (empty `user.name`, a name of only punctuation) is
    /// [`Hazard::BadValue`].
    IdentValue,
}

/// How much a [`Hazard`] matters to someone who only uses git.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// git itself dies or aborts on it (in the commands that read the key,
    /// or in some supported release).
    Breaks,
    /// git silently does something other than what the file seems to say.
    Silent,
    /// A secret in the file.
    Secret,
    /// git is fine; other readers, other git releases or git's section
    /// editor read or rewrite it differently.
    Portability,
}

impl Hazard {
    /// How much it matters.
    pub fn severity(self) -> Severity {
        use Hazard::*;
        match self {
            BadColor | ShortHexColor | UnknownGrepColor | BadValue | OutOfRange | MergeAbort
            | OptionalPath | MissingPath | MissingCommand | ValuelessCrash | RewritesEveryUrl
            | BadAlias | LiteralProgram | LiteralPath => Severity::Breaks,
            IgnoredUrlSection | CommentedHexColor | NulByte | UnknownCondition | GitdirPattern
            | UnknownKey | ShadowedAlias | OnbranchPattern | IgnoredPath | WrongScope
            | ShadowedInsteadOf | CredentialGlob | IdentValue => Severity::Silent,
            PlaintextPassword | PlaintextSecret => Severity::Secret,
            _ => Severity::Portability,
        }
    }

    /// One line on what goes wrong (the variant's documentation has more).
    pub fn summary(self) -> &'static str {
        use Hazard::*;
        match self {
            SectionScanner => {
                "git config --rename-section/--remove-section and git branch -m/-d mis-edit this line"
            }
            NulByte => "NUL byte: git cuts the name or value here",
            HeaderCase => {
                "upper case in a section name: --rename-section and --remove-section miss it"
            }
            DottedSubsection => {
                "[section.sub] lower-cases the subsection; dulwich keeps the case, go-git rejects it"
            }
            WhitespaceDialect => "unquoted tab or CR in a value: git 2.44 and older read a space",
            LoneCarriageReturn => {
                "carriage return without a line feed: gix-config rejects the file"
            }
            LineContinuation => {
                "backslash-continued value: go-git, libgit2 and dulwich join it differently"
            }
            ContinuationGap => {
                "continued onto an empty or comment line: libgit2 joins the following lines too"
            }
            BackslashQuote => {
                "\\\\ before a quote: libgit2 reads the comment after it into the value"
            }
            HeaderLineVariable => {
                "variable on its header's line: GitPython drops it, go-git rejects it"
            }
            UnusualHeader => "unusual header shape: dulwich and go-git reject the file",
            SubsectionEscape => "backslash in a subsection: GitPython keeps it, go-git rejects it",
            HeaderComment => "comment after a header: GitPython reads it as part of the name",
            Valueless => "no '=': git reads true, go-git an empty string (false)",
            ControlWhitespace => "vertical tab or form feed: other readers take it for a blank",
            NotUtf8 => "not UTF-8: GitPython cannot read the file",
            InlineComment => "comment after a value: generic INI readers keep it in the value",
            QuotedOrEscaped => "quotes or escapes: generic INI readers and GitPython keep them",
            NoSection => "variable before any section: most other readers drop it",
            ByteOrderMark => "byte order mark: go-git rejects the file",
            PlaintextPassword => "password in a URL, in plain text",
            IgnoredUrlSection => "git cannot parse this http.<url> section's URL and ignores it",
            BadColor => "git does not read this as a color: commands that read the key die",
            ShortHexColor => "#rgb color: git 2.45 and older die on it",
            UnknownGrepColor => "unknown color.grep slot: git log, show and grep die",
            CommentedHexColor => "unquoted #rrggbb starts a comment: the color is dropped",
            BadValue => "git cannot parse this value: commands that read the key die",
            OutOfRange => "out of range for git: commands that read the key die",
            MergeAbort => {
                "git merge, rebase and cherry-pick abort on it and leave .git/index.lock behind"
            }
            UnknownCondition => {
                "git does not know this includeIf condition and never includes the file"
            }
            GitdirPattern => {
                "gitdir: pattern that matches no repository below the directory it names"
            }
            UnknownKey => "git does not know this key and ignores it (a misspelling?)",
            ShadowedAlias => "alias named after a git command: git runs the command instead",
            OnbranchPattern => {
                "onbranch: pattern that matches no ordinary branch (write main, not refs/heads/main)"
            }
            OptionalPath => {
                "':(optional)' needs git 2.52, and git 2.52.0 crashes on it at some keys"
            }
            MissingPath => "names a path that does not exist: the command that reads it dies",
            IgnoredPath => "names a path that does not exist: git ignores the setting",
            MissingCommand => "names a command that is not installed: git dies when it runs it",
            ValuelessCrash => "no '=' at a key git crashes on: commands that read it segfault",
            WrongScope => "git does not read this key from this file: it has no effect here",
            RewritesEveryUrl => "empty insteadOf: git rewrites every URL to start with the base",
            ShadowedInsteadOf => "an earlier url.<base> has the same prefix: git never uses this",
            CredentialGlob => {
                "* without scheme://: git compares the host as text and never matches"
            }
            BadAlias => "git cannot run this alias: it stops before running a command",
            LiteralProgram => {
                "git runs this without a shell: arguments or ~ become part of the program's name"
            }
            SslBackend => "git dies on every http(s) remote where libcurl lacks this TLS library",
            LiteralPath => "git does not expand ~ or :(optional) here: the file is never found",
            PlaintextSecret => "password or token, in plain text",
            IdentValue => "git writes another name or email on commits (<, > dropped, or empty)",
        }
    }
}

/// One finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Finding {
    /// 1-based line number.
    pub line: usize,
    /// What was found.
    pub hazard: Hazard,
}

fn line_of(starts: &[usize], offset: usize) -> usize {
    match starts.binary_search(&offset) {
        Ok(i) => i + 1,
        Err(i) => i,
    }
}

/// Check a file. Fails like [`crate::parse`] if git would reject it.
///
/// ```
/// use gitconfig::lint::{lint, Hazard};
/// let f = lint(b"[a]\n\tx = one\\\n[b]\n").unwrap();
/// assert!(f.iter().any(|f| f.hazard == Hazard::SectionScanner && f.line == 3));
/// ```
pub fn lint(input: &[u8]) -> Result<Vec<Finding>, Error> {
    let new = parse_with(input, Dialect::Git245)?;
    let old = parse_with(input, Dialect::Git244)?;
    let (doc, _) = parse::parse_doc(input, Dialect::Git245);

    let mut starts = Vec::new();
    starts.push(0usize);
    for (i, &c) in input.iter().enumerate() {
        if c == b'\n' && i + 1 < input.len() {
            starts.push(i + 1);
        }
    }
    let mut out = Vec::new();
    let mut push = |offset: usize, hazard: Hazard| {
        out.push(Finding {
            line: line_of(&starts, offset),
            hazard,
        })
    };

    if input.starts_with(&[0xEF, 0xBB, 0xBF]) {
        push(0, Hazard::ByteOrderMark);
    }
    if let Err(e) = core::str::from_utf8(input) {
        push(e.valid_up_to(), Hazard::NotUtf8);
    }
    for (i, &c) in input.iter().enumerate() {
        if c == 0 {
            push(i, Hazard::NulByte);
        }
        if c == b'\r' && input.get(i + 1) != Some(&b'\n') {
            push(i, Hazard::LoneCarriageReturn);
        }
        if c == 0x0b || c == 0x0c {
            push(i, Hazard::ControlWhitespace);
        }
    }

    // Headers as the parser sees them.
    let mut headers = Vec::new();
    for ev in doc.events.iter().filter(|e| e.kind == EventKind::Section) {
        headers.push(ev.begin);
        let name_end = input[ev.begin + 1..ev.end]
            .iter()
            .position(|&c| c == b']' || is_space(c))
            .map_or(ev.end, |p| ev.begin + 1 + p);
        let name = &input[ev.begin + 1..name_end];
        if name.iter().any(u8::is_ascii_uppercase) {
            push(ev.begin, Hazard::HeaderCase);
        }
        if ev.plain_header && name.contains(&b'.') {
            push(ev.begin, Hazard::DottedSubsection);
        }
        // git's section scanner stops at the first `]`, so it never matches
        // a subsection that contains one (`[http "https://[::1]/"]`).
        let close = input[ev.begin..ev.end]
            .iter()
            .rposition(|&c| c == b']')
            .map_or(ev.end, |p| ev.begin + p);
        if input[ev.begin..close].contains(&b']') {
            push(ev.begin, Hazard::SectionScanner);
        }
        if unusual_header(&input[ev.begin..ev.end]) {
            push(ev.begin, Hazard::UnusualHeader);
        }
        if !ev.plain_header && input[ev.begin..ev.end].contains(&b'\\') {
            push(ev.begin, Hazard::SubsectionEscape);
        }
        let after = input[ev.end.min(input.len())..]
            .iter()
            .find(|&&c| !matches!(c, b' ' | b'\t'));
        if matches!(after, Some(b'#' | b';')) {
            push(ev.begin, Hazard::HeaderComment);
        }
    }
    // Headers as git's section rename/remove scanner sees them.
    let mut pos = 0;
    while pos < input.len() {
        let end = input[pos..]
            .iter()
            .position(|&c| c == b'\n')
            .map_or(input.len(), |p| pos + p + 1);
        let line = parse::cstr(&input[pos..end]);
        let mut i = 0;
        while i < line.len() && is_space(line[i]) {
            i += 1;
        }
        if line.get(i) == Some(&b'[') && headers.binary_search(&(pos + i)).is_err() {
            push(pos + i, Hazard::SectionScanner);
        }
        pos = end;
    }
    for &h in &headers {
        let ls = starts[line_of(&starts, h) - 1];
        if !input[ls..h].iter().all(|&c| is_space(c)) {
            push(h, Hazard::SectionScanner);
        }
    }

    let shadowed = crate::remote::shadowed_rules(new.entries());
    // Each alias's last definition, by lower-case name.
    let mut aliases = alloc::collections::BTreeMap::new();
    for (i, e) in new.entries().iter().enumerate() {
        if let (b"alias", None) = (e.section(), e.subsection()) {
            aliases.insert(e.name().to_ascii_lowercase(), i);
        }
    }
    let alias_lookup = |n: &[u8]| {
        aliases
            .get(&n.to_ascii_lowercase())
            .and_then(|&i| new.entries()[i].value())
    };
    // Whether git stops on each alias (by its last definition's index),
    // worked out for all of them at once.
    let last: alloc::vec::Vec<usize> = aliases
        .values()
        .copied()
        .filter(|&i| new.entries()[i].value().is_some())
        .collect();
    let names: alloc::vec::Vec<&[u8]> = last.iter().map(|&i| new.entries()[i].name()).collect();
    let stops: alloc::collections::BTreeSet<usize> = last
        .iter()
        .zip(alias::alias_stops(alias_lookup, &names, false))
        .filter_map(|(&i, stop)| stop.then_some(i))
        .collect();
    for (i, raw) in doc.entries.iter().enumerate() {
        let e = &new.entries()[i];
        if let (b"url", Some(base), b"insteadof" | b"pushinsteadof") =
            (e.section(), e.subsection(), e.name())
        {
            // An empty base rewrites a URL to itself.
            if e.value() == Some(b"".as_slice()) && !base.is_empty() {
                push(e.span().start, Hazard::RewritesEveryUrl);
            }
            if shadowed.binary_search_by_key(&i, |&(s, _)| s).is_ok() {
                push(e.span().start, Hazard::ShadowedInsteadOf);
            }
        }
        let at = e.span().start;
        if raw.flags & FLAG_CONTINUED != 0 {
            push(at, Hazard::LineContinuation);
            if continuation_gap(input, e.span()) {
                push(at, Hazard::ContinuationGap);
            }
        }
        if backslash_quote(input, e.span()) {
            push(at, Hazard::BackslashQuote);
        }
        let ls = starts[line_of(&starts, at) - 1];
        if !input[ls..at].iter().all(|&c| is_space(c)) {
            push(at, Hazard::HeaderLineVariable);
        }
        if e.value().is_none() {
            push(at, Hazard::Valueless);
        }
        if raw.flags & FLAG_COMMENT != 0 {
            push(at, Hazard::InlineComment);
        }
        if raw.flags & (FLAG_QUOTED | FLAG_ESCAPED) != 0 {
            push(at, Hazard::QuotedOrEscaped);
        }
        if e.value() != old.entries()[i].value() {
            push(at, Hazard::WhitespaceDialect);
        }
        if !e.key().contains(&b'.') {
            push(at, Hazard::NoSection);
        }
        if (matches!(e.name(), b"url" | b"pushurl")
            || matches!((e.section(), e.name()), (b"http" | b"remote", b"proxy")))
            && e.value().is_some_and(has_password)
            || matches!(e.section(), b"credential" | b"http" | b"url")
                && e.subsection().is_some_and(has_password)
        {
            push(at, Hazard::PlaintextPassword);
        }
        if plaintext_secret(e.section(), e.name(), e.value()) {
            push(at, Hazard::PlaintextSecret);
        }
        if let (b"credential", Some(sub)) = (e.section(), e.subsection()) {
            if crate::urlmatch::Url::parse_pattern(sub).is_err()
                && crate::credential::partial_url(sub)
                    .is_ok_and(|r| r.host.is_some_and(|h| h.contains(&b'*')))
            {
                push(at, Hazard::CredentialGlob);
            }
        }
        if let (b"http", Some(sub)) = (e.section(), e.subsection()) {
            if crate::urlmatch::Url::parse_pattern(sub).is_err() {
                push(at, Hazard::IgnoredUrlSection);
            }
        }
        if e.value().is_none() && valueless_crash(e.key()).is_some() {
            push(at, Hazard::ValuelessCrash);
        }
        // ValuelessCrash already says what git 2.52.0 does instead.
        if e.value().is_none()
            && valueless_dies(e.key()).is_some()
            && valueless_crash(e.key()).is_none()
        {
            push(at, Hazard::BadValue);
        }
        if let Some(h) = typed_value(e.key(), e.value())
            .or_else(|| choice_value(e.key(), e.value()))
            .or_else(|| signing_format(e.key(), e.value()))
            .or_else(|| refspec_value(e.key(), e.value()))
            .or_else(|| tls_value(e.key(), e.value()))
            .or_else(|| default_branch(e.key(), e.value()))
            .or_else(|| ident_value(e.key(), e.value()))
        {
            push(at, h);
        }
        // An unknown color.grep slot is not ignored: git dies on it
        // (UnknownGrepColor).
        if (e.section(), e.subsection()) != (b"color", Some(b"grep")) && suggest(e.key()).is_some()
        {
            push(at, Hazard::UnknownKey);
        }
        if let (b"includeif", Some(cond), b"path") = (e.section(), e.subsection(), e.name()) {
            if let Some(h) = include_condition(cond) {
                push(at, h);
            }
        }
        if let (Some(v), Some(k)) = (e.value(), path_key(e.key())) {
            if k.literal && unexpanded(v) {
                push(at, Hazard::LiteralPath);
            } else if !k.literal && v.starts_with(b":(optional)") {
                push(at, Hazard::OptionalPath);
            }
        }
        if e.value()
            .is_some_and(|v| literal_program(e.key(), v).is_some())
        {
            push(at, Hazard::LiteralProgram);
        }
        if let (b"alias", None) = (e.section(), e.subsection()) {
            if builtin_command(e.name()).is_some() {
                push(at, Hazard::ShadowedAlias);
            } else if stops.contains(&i) {
                push(at, Hazard::BadAlias);
            }
        }
        match color_slot(e.section(), e.subsection(), e.name()) {
            Slot::None => {}
            Slot::UnknownGrep => push(at, Hazard::UnknownGrepColor),
            Slot::Color if raw.flags & FLAG_COMMENT != 0 && hex_comment(input, e.span()) => {
                push(at, Hazard::CommentedHexColor);
                check_color(e.value(), &mut push, at);
            }
            Slot::Color => check_color(e.value(), &mut push, at),
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// [`Hazard::UnknownCondition`] or [`Hazard::GitdirPattern`] for an
/// `includeIf` condition.
fn include_condition(cond: &[u8]) -> Option<Hazard> {
    let (pattern, icase) = if let Some(p) = cond.strip_prefix(b"gitdir:") {
        (p, false)
    } else if let Some(p) = cond.strip_prefix(b"gitdir/i:") {
        (p, true)
    } else if let Some(p) = cond.strip_prefix(b"onbranch:") {
        return onbranch_matches_no_branch(p).then_some(Hazard::OnbranchPattern);
    } else if cond.starts_with(b"hasconfig:remote.*.url:") {
        return None;
    } else {
        return Some(Hazard::UnknownCondition);
    };
    gitdir_matches_no_work_tree(pattern, icase).then_some(Hazard::GitdirPattern)
}

/// Whether an `onbranch:` pattern matches no ordinary branch name (see
/// [`Hazard::OnbranchPattern`]). git appends `**` after a trailing `/` and
/// matches the short name with `wildmatch(WM_PATHNAME)`.
fn onbranch_matches_no_branch(p: &[u8]) -> bool {
    if p.is_empty() || p.starts_with(b"refs/") || p.starts_with(b"/") {
        return true;
    }
    let trailing = p.last() == Some(&b'/');
    let body = if trailing { &p[..p.len() - 1] } else { p };
    if body
        .split(|&c| c == b'/')
        .any(|c| c.is_empty() || c == b"." || c == b"..")
    {
        return true;
    }
    // Bytes no branch name holds (git check-ref-format), unless a bracket
    // expression or an escape could stand for something else.
    !p.iter().any(|&c| matches!(c, b'[' | b'\\'))
        && p.iter()
            .any(|&c| c < 0x20 || c == 0x7f || matches!(c, b' ' | b'~' | b'^' | b':'))
}

/// Whether git has a built-in command `name` (see [`Hazard::ShadowedAlias`]):
/// `Some("")` when every recorded release (git 2.43 and 2.52.0) has it,
/// `Some(release)` for the newer release that has it. `name` is lower case,
/// as key names are.
pub fn builtin_command(name: &[u8]) -> Option<&'static str> {
    commands::BUILTINS
        .binary_search_by(|(n, _)| n.as_bytes().cmp(name))
        .ok()
        .map(|i| commands::BUILTINS[i].1)
}

/// A key git reads as a path (`git_config_pathname`, or as a string that
/// libcurl opens where [`PathKey::literal`]), with what git does when the
/// path does not exist, as measured on git 2.43 and 2.52.0
/// (research/gitconfig/paths for local commands, research/gitconfig/ssl
/// for the `http.*` files libcurl reads, which also apply as
/// `http.<url>.*`). A relative path is taken from the top of the work
/// tree; `~/`, `~user/` and `%(prefix)/` are expanded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathKey {
    /// The key as documented (`blame.ignoreRevsFile`).
    pub name: &'static str,
    /// The path names a directory, not a file.
    pub directory: bool,
    /// When the path does not exist, the command that reads the key dies
    /// ([`Hazard::MissingPath`]); otherwise git ignores the setting without
    /// a word ([`Hazard::IgnoredPath`]).
    pub dies: bool,
    /// What happens then ("git blame dies").
    pub effect: &'static str,
    /// git 2.52.0 crashes on a `:(optional)` path here when the path does
    /// not exist (see [`Hazard::OptionalPath`]).
    pub optional_crashes: bool,
    /// git reads the value as a plain string although its documentation
    /// calls it a pathname: `~/`, `%(prefix)/` and `:(optional)` are not
    /// expanded (see [`Hazard::LiteralPath`]).
    pub literal: bool,
}

const PATH_KEYS: [PathKey; 17] = [
    PathKey {
        name: "blame.ignoreRevsFile",
        directory: false,
        dies: true,
        effect: "git blame dies",
        optional_crashes: true,
        literal: false,
    },
    PathKey {
        name: "commit.template",
        directory: false,
        dies: true,
        effect: "git commit dies unless given a message (-m)",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "core.attributesFile",
        directory: false,
        dies: false,
        effect: "git applies none of its attributes, without a word",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "core.excludesFile",
        directory: false,
        dies: false,
        effect: "git applies none of its ignore patterns, without a word",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "core.hooksPath",
        directory: true,
        dies: false,
        effect: "git runs no hooks, not even those in .git/hooks, without a word",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "diff.orderFile",
        directory: false,
        dies: true,
        effect: "git diff dies",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "format.signatureFile",
        directory: false,
        dies: true,
        effect: "git format-patch dies",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "fsck.skipList",
        directory: false,
        dies: true,
        effect: "git fsck dies",
        optional_crashes: true,
        literal: false,
    },
    PathKey {
        name: "mailmap.file",
        directory: false,
        dies: false,
        effect: "git maps no names from it, without a word",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "http.sslCAInfo",
        directory: false,
        dies: true,
        effect: "every HTTPS fetch, pull, push and clone dies (\"Problem with the SSL CA cert \
                 (path? access rights?)\" where git's libcurl uses GnuTLS, \"error setting \
                 certificate file\" where it uses OpenSSL), unless http.sslVerify is false",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "http.sslCert",
        directory: false,
        dies: true,
        effect: "every HTTPS fetch, pull, push and clone dies (\"error reading X.509 key or \
                 certificate file\" where git's libcurl uses GnuTLS; where it uses OpenSSL, git \
                 asks for the certificate's password and stops: \"refusing to work with \
                 credential missing host field\")",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "http.sslKey",
        directory: false,
        dies: true,
        effect: "with http.sslCert set, every HTTPS fetch, pull, push and clone dies \
                 (\"error reading X.509 key or certificate file\" where git's libcurl uses \
                 GnuTLS; where it uses OpenSSL, git asks for the certificate's password and \
                 stops: \"refusing to work with credential missing host field\")",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "http.pinnedPubkey",
        directory: false,
        dies: true,
        effect: "every HTTPS fetch, pull, push and clone dies (\"SSL: public key does not match \
                 pinned public key\"), even with http.sslVerify false",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "http.cookieFile",
        directory: false,
        dies: false,
        effect: "git sends none of its cookies, without a word",
        optional_crashes: false,
        literal: false,
    },
    PathKey {
        name: "http.proxySSLCAInfo",
        directory: false,
        dies: true,
        effect: "every fetch, pull, push and clone through an HTTPS proxy dies (\"Problem with \
                 the SSL CA cert (path? access rights?)\" where git's libcurl uses GnuTLS, \
                 \"error setting certificate file\" where it uses OpenSSL), even with \
                 http.sslVerify false",
        optional_crashes: false,
        literal: true,
    },
    PathKey {
        name: "http.proxySSLCert",
        directory: false,
        dies: true,
        effect: "every fetch, pull, push and clone through an HTTPS proxy dies (\"error reading \
                 X.509 key or certificate file\" where git's libcurl uses GnuTLS; where it uses \
                 OpenSSL, git asks for the certificate's password and stops: \"refusing to work \
                 with credential missing host field\")",
        optional_crashes: false,
        literal: true,
    },
    PathKey {
        name: "http.proxySSLKey",
        directory: false,
        dies: true,
        effect: "with http.proxySSLCert set, every fetch, pull, push and clone through an HTTPS \
                 proxy dies (\"error reading X.509 key or certificate file\" where git's libcurl \
                 uses GnuTLS; where it uses OpenSSL, git asks for the certificate's password and \
                 stops: \"refusing to work with credential missing host field\")",
        optional_crashes: false,
        literal: true,
    },
];

/// A value git would expand at a pathname key (`~`, `%(prefix)/`,
/// `:(optional)`).
fn unexpanded(v: &[u8]) -> bool {
    let v = parse::cstr(v);
    v.starts_with(b"~") || v.starts_with(b"%(prefix)/") || v.starts_with(b":(optional)")
}

/// The [`PathKey`] for a key (any case), if git reads it as a path and
/// research/gitconfig/paths or research/gitconfig/ssl measured it. The
/// `http.*` keys also match as `http.<url>.*`. `http.sslCAPath` is not one:
/// a directory that does not exist changes nothing that a missing
/// `http.sslCAInfo` would not (git 2.43 and 2.52.0 fail as with neither
/// set, and succeed when `http.sslCAInfo` names the right file).
pub fn path_key(key: &[u8]) -> Option<&'static PathKey> {
    let (sec, sub, name) = crate::key::split3(key);
    PATH_KEYS.iter().find(|p| match sub {
        // `http.<url>.sslCAInfo`: the http keys apply per URL.
        Some(_) => {
            let (psec, _, pname) = crate::key::split3(p.name.as_bytes());
            psec == b"http" && sec.eq_ignore_ascii_case(psec) && name.eq_ignore_ascii_case(pname)
        }
        None => p.name.as_bytes().eq_ignore_ascii_case(key),
    })
}

/// [`Hazard::BadValue`] for an `init.defaultBranch` that is no branch
/// name (`check_refname_format("refs/heads/<name>")` fails: a blank, `..`,
/// a trailing `/` or `.lock`, `~^:?*[\\`, an empty value): `git init`
/// dies ("invalid branch name: init.defaultBranch = foo bar"), and git
/// 2.43's `git clone` too, also of a repository with commits; git 2.52.0
/// clones (research/gitconfig/defaultbranch).
fn default_branch(key: &[u8], value: Option<&[u8]>) -> Option<Hazard> {
    if key != b"init.defaultbranch" {
        return None;
    }
    let mut name = b"refs/heads/".to_vec();
    name.extend_from_slice(parse::cstr(value?));
    (!refspec::refname_ok(&name, false)).then_some(Hazard::BadValue)
}

/// `user.name`, `user.email`, `author.*` and `committer.*`: a name `git
/// commit` dies on (`user.name` empty, any name of only crud) is
/// [`Hazard::BadValue`]; a value git writes without its `<`, `>` or
/// newlines, or as an empty email, is [`Hazard::IdentValue`]. An empty
/// `author.*` or `committer.*` is not counted: git falls back to `user.*`
/// (research/gitconfig/identity).
fn ident_value(key: &[u8], value: Option<&[u8]>) -> Option<Hazard> {
    let v = parse::cstr(value?);
    let user = key.starts_with(b"user.");
    match key {
        b"user.name" | b"author.name" | b"committer.name" => {
            if (user && v.is_empty()) || (!v.is_empty() && v.iter().all(|&c| crate::ident::crud(c)))
            {
                Some(Hazard::BadValue)
            } else {
                crate::ident::mangled(v).then_some(Hazard::IdentValue)
            }
        }
        b"user.email" | b"author.email" | b"committer.email" => ((user || !v.is_empty())
            && crate::ident::written(v).is_empty()
            || crate::ident::mangled(v))
        .then_some(Hazard::IdentValue),
        _ => None,
    }
}

/// A `core.*` key that `git init` and `git clone` either write into every
/// new repository's config or leave to the file system's kind, as
/// measured on git 2.43 and 2.52.0 (research/gitconfig/initkeys). The CLI's
/// `doctor` reports a written key in the system or global config (it never
/// applies in a repository git made) and a platform value on a machine of
/// another kind (where it applies, and does harm).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InitKey {
    /// The key as documented (`core.fileMode`).
    pub name: &'static str,
    /// `git init` and `git clone` write the key into every new repository's
    /// config, which wins over the system and global config.
    pub written: bool,
    /// For a key git does not write: the value that belongs to another
    /// kind of machine (`false` for `core.symlinks`), and what it does
    /// where it applies.
    pub foreign: Option<(&'static str, &'static str)>,
}

/// The keys of [`InitKey`]. git init also writes `core.bare` and
/// `core.repositoryFormatVersion`, which git reads only from a
/// repository's own config anyway ([`scoped_key`]).
pub const INIT_KEYS: [InitKey; 4] = [
    InitKey {
        name: "core.fileMode",
        written: true,
        foreign: None,
    },
    InitKey {
        name: "core.ignoreCase",
        written: false,
        foreign: Some((
            "true",
            "git takes names that differ only in case for one file: an untracked readme \
             beside a tracked README is never shown",
        )),
    },
    InitKey {
        name: "core.symlinks",
        written: false,
        foreign: Some((
            "false",
            "git checks out symbolic links as plain files that hold the link's target",
        )),
    },
    InitKey {
        name: "core.autocrlf",
        written: false,
        foreign: Some((
            "true",
            "git writes CRLF line endings into every text file it checks out",
        )),
    },
];

/// The [`InitKey`] for a key (any case).
pub fn init_key(key: &[u8]) -> Option<&'static InitKey> {
    INIT_KEYS
        .iter()
        .find(|k| k.name.as_bytes().eq_ignore_ascii_case(key))
}

/// The TLS libraries libcurl can be built with, by the names
/// `curl_global_sslset` takes (in any case) for `http.sslBackend`: those of
/// curl 8 and the older `nss`, `gskit`, `mesalink`, `axtls`, `polarssl` and
/// `cyassl`. A given git takes only the ones its libcurl was built with
/// ([`Hazard::SslBackend`]); a name not listed here is
/// [`Hazard::BadValue`] everywhere.
pub const SSL_BACKENDS: [&str; 14] = [
    "openssl",
    "gnutls",
    "schannel",
    "secure-transport",
    "wolfssl",
    "mbedtls",
    "bearssl",
    "rustls",
    "nss",
    "gskit",
    "mesalink",
    "axtls",
    "polarssl",
    "cyassl",
];

/// [`Hazard::BadValue`] or [`Hazard::SslBackend`] at `http.sslBackend`,
/// and [`Hazard::BadValue`] for an empty `http.sslCAInfo` or
/// `http.sslCert` (also as `http.<url>.*`). An empty `http.sslKey` matters
/// only with a certificate (the CLI's `doctor` looks at both).
fn tls_value(key: &[u8], value: Option<&[u8]>) -> Option<Hazard> {
    let (b"http", _, name) = crate::key::split3(key) else {
        return None;
    };
    let v = parse::cstr(value?);
    match name {
        b"sslbackend" => Some(
            if SSL_BACKENDS
                .iter()
                .any(|b| b.as_bytes().eq_ignore_ascii_case(v))
            {
                Hazard::SslBackend
            } else {
                Hazard::BadValue
            },
        ),
        b"sslcainfo" | b"sslcert" if v.is_empty() => Some(Hazard::BadValue),
        _ => None,
    }
}

/// A key git crashes on when it has no value (`[grep] patternType` with no
/// `=`), and where, as measured on git 2.43 and 2.52.0 with 52 commands
/// (research/gitconfig/valueless).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValuelessCrash {
    /// The key as git documents it (`remote.<name>.tagOpt`).
    pub name: &'static str,
    /// The commands git 2.43 crashes in (empty when it does not crash, or
    /// when `every_2_43`).
    pub git_2_43: &'static [&'static str],
    /// git 2.43 crashes in every command.
    pub every_2_43: bool,
    /// The commands git 2.52.0 crashes in, as for `git_2_43`.
    pub git_2_52: &'static [&'static str],
    /// git 2.52.0 crashes in every command.
    pub every_2_52: bool,
    /// For a key only git 2.43 crashes on, what git 2.52.0 does instead:
    /// `dies: MESSAGE`, `warns: MESSAGE` or `ignores`.
    pub git_2_52_instead: &'static str,
}

/// A key git dies on when it has no value (`url.<base>.insteadOf` with no
/// `=`: "missing value for 'url.x.insteadof'"), and where, as measured on
/// git 2.43 and 2.52.0 with 52 commands (research/gitconfig/valueless).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValuelessDies {
    /// The key as git documents it (`url.<base>.insteadOf`).
    pub name: &'static str,
    /// The commands git 2.43 dies in (empty when it does not, or when
    /// `every_2_43`).
    pub git_2_43: &'static [&'static str],
    /// git 2.43 dies in every command.
    pub every_2_43: bool,
    /// The commands git 2.52.0 dies in, as for `git_2_43`.
    pub git_2_52: &'static [&'static str],
    /// git 2.52.0 dies in every command.
    pub every_2_52: bool,
    /// git's message (git 2.52.0's when it dies, else git 2.43's), with
    /// `{key}` where git names the key.
    pub message: &'static str,
}

/// The [`ValuelessDies`] for a key (as [`Entry::key`] spells it), by its
/// own name or with any subsection.
///
/// ```
/// use gitconfig::lint::valueless_dies;
/// let d = valueless_dies(b"url.git@github.com:.insteadof").unwrap();
/// assert!(d.git_2_52.contains(&"fetch"));
/// assert!(valueless_dies(b"core.bare").is_none()); // no value is true
/// ```
///
/// [`Entry::key`]: crate::Entry::key
pub fn valueless_dies(key: &[u8]) -> Option<&'static ValuelessDies> {
    lookup(valueless::DIES, key)
}

/// An entry of a table sorted by key, by the key's own name or with any
/// subsection (`section.*.name`), or any name (`section.*`) for a key
/// without one.
fn lookup<T>(table: &'static [(&'static [u8], T)], key: &[u8]) -> Option<&'static T> {
    let find = |k: &[u8]| {
        table
            .binary_search_by(|(c, _)| (*c).cmp(k))
            .ok()
            .map(|i| &table[i].1)
    };
    if let Some(c) = find(key) {
        return Some(c);
    }
    let (sec, sub, name) = crate::key::split3(key);
    let mut star = [0u8; 96];
    if sub.is_none() {
        let buf = star.get_mut(..sec.len() + 2)?;
        buf[..sec.len()].copy_from_slice(sec);
        buf[sec.len()..].copy_from_slice(b".*");
        return find(buf);
    }
    let buf = star.get_mut(..sec.len() + 3 + name.len())?;
    buf[..sec.len()].copy_from_slice(sec);
    buf[sec.len()..sec.len() + 3].copy_from_slice(b".*.");
    buf[sec.len() + 3..].copy_from_slice(name);
    find(buf)
}

/// The [`ValuelessCrash`] for a key (as [`Entry::key`] spells it: section
/// and name in lower case), by its own name or with any subsection.
///
/// ```
/// use gitconfig::lint::valueless_crash;
/// let c = valueless_crash(b"remote.origin.tagopt").unwrap();
/// assert_eq!(c.name, "remote.<name>.tagOpt");
/// assert!(c.git_2_52.contains(&"status"));
/// assert!(valueless_crash(b"user.name").is_none());
/// ```
///
/// [`Entry::key`]: crate::Entry::key
pub fn valueless_crash(key: &[u8]) -> Option<&'static ValuelessCrash> {
    lookup(valueless::CRASHES, key)
}

/// One of the places a setting can come from, as research/gitconfig/scopes
/// tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    /// `/etc/gitconfig` or `$GIT_CONFIG_SYSTEM`.
    System,
    /// A file the system config includes.
    SystemInclude,
    /// `~/.gitconfig`, `~/.config/git/config` or `$GIT_CONFIG_GLOBAL`.
    Global,
    /// A file the global config includes.
    GlobalInclude,
    /// The repository's `config`.
    Local,
    /// A file the repository's `config` includes.
    LocalInclude,
    /// A worktree's `config.worktree`.
    Worktree,
    /// A file `config.worktree` includes.
    WorktreeInclude,
    /// `git -c`.
    CommandLine,
    /// `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_<n>`, `GIT_CONFIG_VALUE_<n>`.
    Environment,
}

impl Place {
    /// Every place, in the order of the records.
    pub const ALL: [Place; 10] = [
        Place::System,
        Place::SystemInclude,
        Place::Global,
        Place::GlobalInclude,
        Place::Local,
        Place::LocalInclude,
        Place::Worktree,
        Place::WorktreeInclude,
        Place::CommandLine,
        Place::Environment,
    ];

    /// How a message names it ("the global config", "a file the
    /// repository's config includes").
    pub fn describe(self) -> &'static str {
        match self {
            Place::System => "the system config",
            Place::SystemInclude => "a file the system config includes",
            Place::Global => "the global config",
            Place::GlobalInclude => "a file the global config includes",
            Place::Local => "the repository's config",
            Place::LocalInclude => "a file the repository's config includes",
            Place::Worktree => "config.worktree",
            Place::WorktreeInclude => "a file config.worktree includes",
            Place::CommandLine => "git -c",
            Place::Environment => "GIT_CONFIG_COUNT",
        }
    }
}

/// A key git reads only from some places, as measured on git 2.43 and
/// 2.52.0 (research/gitconfig/scopes): set anywhere else, it has no effect,
/// without a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScopedKey {
    /// The key, or `section.*` for every key in a section.
    pub name: &'static str,
    /// Where git 2.52.0 reads it.
    pub read_from: &'static [Place],
    /// Where git reads it, for a message ("only from the system and global
    /// config and the command line").
    pub where_read: &'static str,
    /// What the key does where git reads it.
    pub effect: &'static str,
    /// Where git 2.43 differs, or empty.
    pub git_2_43: &'static str,
}

const PROTECTED: &[Place] = &[
    Place::System,
    Place::SystemInclude,
    Place::Global,
    Place::GlobalInclude,
    Place::CommandLine,
    Place::Environment,
];
const EARLY: &[Place] = &[
    Place::System,
    Place::SystemInclude,
    Place::Global,
    Place::GlobalInclude,
];
const FORMAT: &[Place] = &[Place::Local];
const FORMAT_AND_WORKTREE: &[Place] = &[Place::Local, Place::Worktree];

const PROTECTED_TEXT: &str = "only from the system and global config and the command line \
                              (a repository cannot vouch for itself)";

/// The keys git reads only from some places (research/gitconfig/scopes).
pub static SCOPED_KEYS: [ScopedKey; 9] = [
    ScopedKey {
        name: "safe.directory",
        read_from: PROTECTED,
        where_read: PROTECTED_TEXT,
        effect: "lets git work in a repository someone else owns",
        git_2_43: "",
    },
    ScopedKey {
        name: "safe.bareRepository",
        read_from: PROTECTED,
        where_read: PROTECTED_TEXT,
        effect: "decides whether git works in a bare repository it finds",
        git_2_43: "",
    },
    ScopedKey {
        name: "uploadpack.packObjectsHook",
        read_from: EARLY,
        where_read: "only from the system and global config (a repository cannot vouch for \
                     itself; `git -c` on a clone does not reach the upload-pack it starts)",
        effect: "runs a command in place of pack-objects when someone fetches from here",
        git_2_43: "",
    },
    ScopedKey {
        name: "init.templateDir",
        read_from: PROTECTED,
        where_read: PROTECTED_TEXT,
        effect: "names the template directory git init copies",
        git_2_43: "git 2.43 read it from the repository's config when git init ran again \
                   in that repository",
    },
    ScopedKey {
        name: "trace2.*",
        read_from: EARLY,
        where_read: "only from the system and global config, which git reads before it finds \
                     the repository (not even from git -c)",
        effect: "sets up trace2 tracing",
        git_2_43: "",
    },
    ScopedKey {
        name: "core.bare",
        read_from: FORMAT_AND_WORKTREE,
        where_read: "only from the repository's own config and config.worktree, not from a \
                     file they include",
        effect: "says whether the repository has a work tree",
        git_2_43: "",
    },
    ScopedKey {
        name: "core.worktree",
        read_from: FORMAT_AND_WORKTREE,
        where_read: "only from the repository's own config and config.worktree, not from a \
                     file they include",
        effect: "names the work tree",
        git_2_43: "",
    },
    ScopedKey {
        name: "core.repositoryFormatVersion",
        read_from: FORMAT,
        where_read: "only from the repository's own config, not from a file it includes",
        effect: "is the repository's format version",
        git_2_43: "",
    },
    ScopedKey {
        name: "extensions.*",
        read_from: FORMAT,
        where_read: "only from the repository's own config, not from config.worktree or a \
                     file it includes",
        effect: "turns on a repository extension",
        git_2_43: "",
    },
];

/// The [`ScopedKey`] for a key (any case), if git reads it only from some
/// places.
///
/// ```
/// use gitconfig::lint::{Place, scoped_key};
/// let k = scoped_key(b"safe.directory").unwrap();
/// assert!(!k.read_from.contains(&Place::Local));
/// assert!(scoped_key(b"trace2.normalTarget").is_some());
/// assert!(scoped_key(b"core.abbrev").is_none());
/// ```
pub fn scoped_key(key: &[u8]) -> Option<&'static ScopedKey> {
    SCOPED_KEYS.iter().find(|k| match k.name.strip_suffix('*') {
        Some(section) => {
            key.len() > section.len()
                && key[..section.len()].eq_ignore_ascii_case(section.as_bytes())
                && !key[section.len()..].contains(&b'.')
        }
        None => k.name.as_bytes().eq_ignore_ascii_case(key),
    })
}

/// A key whose value is a command git runs, and what goes wrong when the
/// command is not installed, as measured on git 2.43 and 2.52.0
/// (research/gitconfig/commands). Only keys where a git command dies,
/// stops with a conflict or loses its output are here: a missing
/// `credential.helper` or `core.fsmonitor` only warns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandKey {
    /// The key, with `*` for any subsection (`diff.*.textconv`), or
    /// `pager.*` for `pager.<command>`.
    pub name: &'static str,
    /// An environment variable that takes precedence over the key
    /// (`GIT_EDITOR` over `core.editor`).
    pub env: Option<&'static str>,
    /// The key matters only when `filter.<driver>.required` is true
    /// (otherwise git warns and goes on).
    pub needs_required: bool,
    /// How git starts the value.
    pub launch: Launch,
    /// What happens when git runs the command directly (no shell syntax).
    pub effect: &'static str,
    /// What happens when git hands it to the shell (`cmd --flag`).
    pub shell_effect: &'static str,
}

/// How git starts a command-valued key, as measured by running a control
/// script with an argument after it and as `~/bin/<script>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Directly when the value has no shell syntax, through `sh -c`
    /// otherwise: arguments and `~/` work.
    Shell,
    /// The whole value is one program's path, run without a shell:
    /// arguments become part of the name. git expands a leading `~` from
    /// the release given (`gpg.program` is a pathname since git 2.51), or
    /// never.
    Program {
        /// The first release that expands `~/`, if any.
        tilde_since: Option<&'static str>,
    },
    /// git splits the value into words itself (as for an alias), without a
    /// shell: arguments work, `~` does not.
    Words,
}

const SIGN: &str = "signing (commit -S, commit.gpgSign, tag -s) dies";
const SIGN_SSH: &str = "signing with gpg.format = ssh (commit -S, commit.gpgSign, tag -s) dies";

const COMMAND_KEYS: [CommandKey; 21] = [
    CommandKey {
        name: "core.editor",
        env: Some("GIT_EDITOR"),
        needs_required: false,
        launch: Launch::Shell,
        effect: "git commit without -m dies",
        shell_effect: "git commit without -m dies",
    },
    CommandKey {
        name: "sequence.editor",
        env: Some("GIT_SEQUENCE_EDITOR"),
        needs_required: false,
        launch: Launch::Shell,
        effect: "git rebase -i dies",
        shell_effect: "git rebase -i dies",
    },
    CommandKey {
        name: "core.pager",
        env: Some("GIT_PAGER"),
        needs_required: false,
        launch: Launch::Shell,
        effect: "on a terminal, git 2.52.0 dies in every paged command (log, diff, show); \
                 git 2.43 prints an error and the output unpaged",
        shell_effect: "on a terminal, paged commands (log, diff, show) print nothing but the \
                       shell's error",
    },
    CommandKey {
        name: "pager.*",
        env: Some("GIT_PAGER"),
        needs_required: false,
        launch: Launch::Shell,
        effect: "on a terminal, git 2.52.0 dies in this command; git 2.43 prints an error and \
                 the output unpaged",
        shell_effect: "on a terminal, this command prints nothing but the shell's error",
    },
    CommandKey {
        name: "gpg.program",
        env: None,
        needs_required: false,
        launch: Launch::Program {
            tilde_since: Some("2.51"),
        },
        effect: SIGN,
        shell_effect: SIGN,
    },
    CommandKey {
        name: "gpg.openpgp.program",
        env: None,
        needs_required: false,
        launch: Launch::Program {
            tilde_since: Some("2.51"),
        },
        effect: SIGN,
        shell_effect: SIGN,
    },
    CommandKey {
        name: "gpg.ssh.program",
        env: None,
        needs_required: false,
        launch: Launch::Program {
            tilde_since: Some("2.51"),
        },
        effect: SIGN_SSH,
        shell_effect: SIGN_SSH,
    },
    CommandKey {
        name: "gpg.x509.program",
        env: None,
        needs_required: false,
        launch: Launch::Program {
            tilde_since: Some("2.51"),
        },
        effect: "signing with gpg.format = x509 (commit -S, commit.gpgSign, tag -s) dies",
        shell_effect: "signing with gpg.format = x509 (commit -S, commit.gpgSign, tag -s) dies",
    },
    CommandKey {
        name: "gpg.ssh.defaultKeyCommand",
        env: None,
        needs_required: false,
        launch: Launch::Words,
        effect: "signing with gpg.format = ssh and no user.signingKey dies",
        shell_effect: "signing with gpg.format = ssh and no user.signingKey dies",
    },
    CommandKey {
        name: "core.sshCommand",
        env: Some("GIT_SSH_COMMAND"),
        needs_required: false,
        launch: Launch::Shell,
        effect: "fetch, pull, push and clone over ssh die",
        shell_effect: "fetch, pull, push and clone over ssh die",
    },
    CommandKey {
        name: "core.gitProxy",
        env: Some("GIT_PROXY_COMMAND"),
        needs_required: false,
        launch: Launch::Program { tilde_since: None },
        effect: "fetch, pull and clone of git:// URLs die",
        shell_effect: "fetch, pull and clone of git:// URLs die",
    },
    CommandKey {
        name: "core.askPass",
        env: Some("GIT_ASKPASS"),
        needs_required: false,
        launch: Launch::Program { tilde_since: None },
        effect: "fetch and push that need a password ask on the terminal instead, and die \
                 without one (an editor's git panel, a script)",
        shell_effect: "fetch and push that need a password ask on the terminal instead, and die \
                       without one (an editor's git panel, a script)",
    },
    CommandKey {
        name: "diff.external",
        env: Some("GIT_EXTERNAL_DIFF"),
        needs_required: false,
        launch: Launch::Shell,
        effect: "git diff dies",
        shell_effect: "git diff dies",
    },
    CommandKey {
        name: "diff.*.command",
        env: None,
        needs_required: false,
        launch: Launch::Shell,
        effect: "git diff of files with this diff driver dies",
        shell_effect: "git diff of files with this diff driver dies",
    },
    CommandKey {
        name: "diff.*.textconv",
        env: None,
        needs_required: false,
        launch: Launch::Shell,
        effect: "git diff of files with this diff driver dies",
        shell_effect: "git diff of files with this diff driver dies",
    },
    CommandKey {
        name: "merge.*.driver",
        env: None,
        needs_required: false,
        launch: Launch::Shell,
        effect: "git merge of files with this merge driver stops with a conflict and leaves \
                 this side's version",
        shell_effect: "git merge of files with this merge driver stops with a conflict and \
                       leaves this side's version",
    },
    CommandKey {
        name: "difftool.*.cmd",
        env: None,
        needs_required: false,
        launch: Launch::Shell,
        effect: "git difftool with this tool dies",
        shell_effect: "git difftool with this tool dies",
    },
    CommandKey {
        name: "mergetool.*.cmd",
        env: None,
        needs_required: false,
        launch: Launch::Shell,
        effect: "git mergetool with this tool dies and leaves the conflict",
        shell_effect: "git mergetool with this tool dies and leaves the conflict",
    },
    CommandKey {
        name: "filter.*.clean",
        env: None,
        needs_required: true,
        launch: Launch::Shell,
        effect: "git add of files with this filter dies (filter.<driver>.required)",
        shell_effect: "git add of files with this filter dies (filter.<driver>.required)",
    },
    CommandKey {
        name: "filter.*.process",
        env: None,
        needs_required: true,
        launch: Launch::Shell,
        effect: "git add and checkout of files with this filter die (filter.<driver>.required)",
        shell_effect: "git add and checkout of files with this filter die \
                       (filter.<driver>.required)",
    },
    CommandKey {
        name: "filter.*.smudge",
        env: None,
        needs_required: true,
        launch: Launch::Shell,
        effect: "git checkout of files with this filter dies (filter.<driver>.required)",
        shell_effect: "git checkout of files with this filter dies (filter.<driver>.required)",
    },
];

/// The [`CommandKey`] for a key (`core.pager`, `diff.jupyter.textconv`,
/// `pager.log`), if git runs its value as a command.
pub fn command_key(key: &[u8]) -> Option<&'static CommandKey> {
    let (sec, sub, name) = crate::key::split3(key);
    COMMAND_KEYS.iter().find(|k| {
        let mut parts = k.name.split('.');
        let (ksec, kmid, klast) = (parts.next(), parts.next(), parts.next());
        match (klast, sub) {
            (Some(kname), Some(sub)) => {
                kmid.is_some_and(|m| m == "*" || m.as_bytes() == sub)
                    && ksec.is_some_and(|s| s.as_bytes() == sec)
                    && kname.as_bytes().eq_ignore_ascii_case(name)
            }
            (None, None) if kmid == Some("*") => ksec.is_some_and(|s| s.as_bytes() == sec),
            (None, None) => {
                ksec.is_some_and(|s| s.as_bytes() == sec)
                    && kmid.is_some_and(|m| m.as_bytes().eq_ignore_ascii_case(name))
            }
            _ => false,
        }
    })
}

/// What git runs for a [`Launch::Program`] key's value: the whole value,
/// or for `core.gitProxy` the part before ` for <domain>`. `None` for
/// other keys, an empty value, and `none` (no proxy).
///
/// ```
/// use gitconfig::lint::{command_key, program_value};
/// let proxy = command_key(b"core.gitproxy").unwrap();
/// assert_eq!(program_value(proxy, b"socks-gw for example.com"), Some(&b"socks-gw"[..]));
/// assert_eq!(program_value(proxy, b"none for example.com"), None);
/// let gpg = command_key(b"gpg.program").unwrap();
/// assert_eq!(program_value(gpg, b"/opt/My Tools/gpg"), Some(&b"/opt/My Tools/gpg"[..]));
/// ```
pub fn program_value<'v>(key: &CommandKey, value: &'v [u8]) -> Option<&'v [u8]> {
    if !matches!(key.launch, Launch::Program { .. }) {
        return None;
    }
    let mut program = value;
    if key.name == "core.gitProxy" {
        if let Some(at) = value.windows(5).position(|w| w == b" for ") {
            program = &value[..at];
        }
        if program == b"none" {
            return None;
        }
    }
    (!program.is_empty()).then_some(program)
}

/// Why git cannot run a command-valued key as written (see
/// [`Hazard::LiteralProgram`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Literal<'v> {
    /// A [`Launch::Program`] value with arguments: git looks for a program
    /// named by the whole value. Holds the program the value starts with.
    Arguments(&'v [u8]),
    /// A value that starts with `~`, which git runs as is: in every
    /// release (`None`), or before the release given.
    Tilde(Option<&'static str>),
}

/// Whether git runs a command-valued key's value as something other than
/// what it seems to name: arguments after a program git runs without a
/// shell, or a `~` git does not expand there (research/gitconfig/commands).
///
/// ```
/// use gitconfig::lint::{literal_program, Literal};
/// assert_eq!(literal_program(b"gpg.program", b"gpg2 --batch"), Some(Literal::Arguments(b"gpg2")));
/// assert_eq!(literal_program(b"gpg.program", b"~/bin/gpg"), Some(Literal::Tilde(Some("2.51"))));
/// assert_eq!(literal_program(b"core.askpass", b"~/bin/askpass"), Some(Literal::Tilde(None)));
/// assert_eq!(literal_program(b"gpg.program", b"/Applications/GPG Keychain.app/gpg2"), None);
/// assert_eq!(literal_program(b"core.editor", b"~/bin/vim --nofork"), None);
/// ```
pub fn literal_program<'v>(key: &[u8], value: &'v [u8]) -> Option<Literal<'v>> {
    let k = command_key(key)?;
    match k.launch {
        Launch::Shell => None,
        Launch::Words => value
            .trim_ascii_start()
            .starts_with(b"~")
            .then_some(Literal::Tilde(None)),
        Launch::Program { tilde_since } => {
            let program = program_value(k, value)?;
            if program.starts_with(b"~") {
                return Some(Literal::Tilde(tilde_since));
            }
            let args = program
                .windows(2)
                .position(|w| matches!(w[0], b' ' | b'\t') && w[1] == b'-')?;
            Some(Literal::Arguments(program[..args].trim_ascii_end()))
        }
    }
}

/// The program git (or the shell) looks up on `PATH` to run `cmd`, and
/// whether git hands `cmd` to the shell. git runs a command directly when
/// it holds none of its shell characters (blanks, quotes, a backslash, a
/// backtick, `| & ; < > ( ) $ * ? [ # ~ = %`), and as `sh -c` otherwise,
/// where the program is the first word. `None` when the first word is
/// shell syntax this does not follow (quotes, variables, an assignment, a
/// builtin such as `exec` or `true`).
///
/// ```
/// use gitconfig::lint::command_program;
/// assert_eq!(command_program(b"vim"), Some((&b"vim"[..], false)));
/// assert_eq!(command_program(b"code --wait"), Some((&b"code"[..], true)));
/// assert_eq!(command_program(b"\"C:/Program Files/x.exe\""), None);
/// assert_eq!(command_program(b"LESS=FRX less"), None);
/// ```
pub fn command_program(cmd: &[u8]) -> Option<(&[u8], bool)> {
    const META: &[u8] = b"|&;<>()$`\\\"' \t\n*?[#~=%";
    let cmd = parse::cstr(cmd);
    if cmd.is_empty() {
        return None;
    }
    if !cmd.iter().any(|c| META.contains(c)) {
        return Some((cmd, false));
    }
    let end = cmd
        .iter()
        .position(|&c| matches!(c, b' ' | b'\t' | b'\n'))
        .unwrap_or(cmd.len());
    let word = &cmd[..end];
    let builtin = [
        &b"exec"[..],
        b"true",
        b"false",
        b":",
        b"cd",
        b"echo",
        b"test",
        b"[",
        b"command",
        b"eval",
        b".",
        b"exit",
        b"set",
        b"export",
        b"if",
        b"for",
        b"while",
        b"until",
        b"case",
        b"{",
        b"!",
        b"printf",
        b"read",
        b"type",
        b"env",
    ];
    let shell_syntax = word.iter().any(|c| META.contains(c) && *c != b'~')
        || word.first() == Some(&b'~') && !word.starts_with(b"~/");
    if word.is_empty() || shell_syntax || builtin.contains(&word) {
        return None;
    }
    Some((word, true))
}

/// Whether a `gitdir:` pattern can match no `.../.git` directory (see
/// [`Hazard::GitdirPattern`]). git anchors a pattern that starts with `/`,
/// `~` (home), `%(prefix)/` or `./` (the config file's directory), puts
/// `**/` before any other, and `**` after a trailing `/`.
fn gitdir_matches_no_work_tree(p: &[u8], icase: bool) -> bool {
    let Some(&first) = p.first() else {
        return false;
    };
    if matches!(first, b' ' | b'\t' | b'$') {
        return true;
    }
    let eq = |a: &[u8], b: &[u8]| {
        if icase {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    let trailing = p.last() == Some(&b'/');
    let body = if trailing { &p[..p.len() - 1] } else { p };
    let mut last: &[u8] = b"";
    for (i, c) in body.split(|&c| c == b'/').enumerate() {
        let anchor = i == 0 && (c.is_empty() || c[0] == b'~' || c == b"." || c == b"%(prefix)");
        if !anchor && (c.is_empty() || c == b"." || c == b"..") {
            return true;
        }
        last = c;
    }
    if trailing {
        return eq(last, b".git");
    }
    let wild = last.iter().any(|c| b"*?[\\".contains(c));
    let bare = last.len() >= 4 && eq(&last[last.len() - 4..], b".git");
    !wild && !bare
}

/// A header other than `[name]`, `[name.sub]` or `[name "sub"]` with one
/// space, a non-empty subsection and a name starting with a letter.
fn unusual_header(h: &[u8]) -> bool {
    let inner = &h[1..h.len().saturating_sub(1).max(1)];
    let name_end = inner
        .iter()
        .position(|&c| c == b'"' || is_space(c))
        .unwrap_or(inner.len());
    let name = &inner[..name_end];
    if !name.first().is_some_and(u8::is_ascii_alphabetic) {
        return true;
    }
    if name_end == inner.len() {
        return false;
    }
    let rest = &inner[name_end..];
    !rest.starts_with(b" \"") || rest.starts_with(b" \"\"")
}

/// A continuation (an odd run of backslashes before the line end) followed
/// by a line that is empty, holds only a comment, or is the end of input.
fn continuation_gap(input: &[u8], span: core::ops::Range<usize>) -> bool {
    let end = span.end.min(input.len());
    for p in span.start..end {
        if input[p] != b'\n' {
            continue;
        }
        let mut q = p;
        if q > span.start && input[q - 1] == b'\r' {
            q -= 1;
        }
        let run = input[span.start..q]
            .iter()
            .rev()
            .take_while(|&&c| c == b'\\')
            .count();
        if run % 2 == 0 {
            continue;
        }
        let mut j = p + 1;
        while j < input.len() && matches!(input[j], b' ' | b'\t') {
            j += 1;
        }
        if j == input.len() || matches!(input[j], b'\n' | b'\r' | b'#' | b';') {
            return true;
        }
    }
    false
}

/// An even run of two or more backslashes right before a double quote,
/// with a `;`, `#` or `"` after it on the same line: libgit2 takes the
/// quote for an escaped one when it looks for the comment.
fn backslash_quote(input: &[u8], span: core::ops::Range<usize>) -> bool {
    let mut run = 0;
    for i in span.start..span.end.min(input.len()) {
        let c = input[i];
        if c == b'"' && run >= 2 && run % 2 == 0 {
            let rest = &input[i + 1..];
            let eol = rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len());
            if rest[..eol].iter().any(|c| b";#\"".contains(c)) {
                return true;
            }
        }
        run = if c == b'\\' { run + 1 } else { 0 };
    }
    false
}

mod alias;
pub use alias::{AliasFailure, AliasRun, alias_run, alias_runs, split_cmdline};
mod choices;
mod commands;
mod keys;
mod known;
mod refspec;
mod tools;
pub use tools::{TOOLS, Tool, merge_tool, suggest_tool};
mod valueless;

/// A key whose value git checks against a list of words
/// (research/gitconfig/enums).
struct Choice {
    /// `section.name`, or `section.*.name` for any subsection.
    key: &'static [u8],
    /// git's boolean words and numbers are accepted too.
    boolean: bool,
    /// No `=` is accepted.
    valueless: bool,
    /// Words, compared exactly.
    words: &'static [&'static [u8]],
    /// Words, compared ignoring ASCII case.
    words_icase: &'static [&'static [u8]],
    /// When not empty, a list of words separated by any of these.
    separators: &'static [u8],
}

/// The [`Choice`] for a key, by its own name or with any subsection.
fn choice(key: &[u8]) -> Option<&'static Choice> {
    let find = |k: &[u8]| {
        choices::CHOICES
            .binary_search_by(|c| c.key.cmp(k))
            .ok()
            .map(|i| &choices::CHOICES[i])
    };
    if let Some(c) = find(key) {
        return Some(c);
    }
    let (sec, sub, name) = crate::key::split3(key);
    sub?;
    let mut star = [0u8; 96];
    let buf = star.get_mut(..sec.len() + 3 + name.len())?;
    buf[..sec.len()].copy_from_slice(sec);
    buf[sec.len()..sec.len() + 3].copy_from_slice(b".*.");
    buf[sec.len() + 3..].copy_from_slice(name);
    find(buf)
}

/// The signing formats git knows (`gpg.format`), compared exactly.
pub const SIGNING_FORMATS: [&str; 3] = ["openpgp", "x509", "ssh"];

/// [`Hazard::BadValue`] for a `gpg.format` git does not know. git reads
/// the key only when it signs, so other commands do not mind.
fn signing_format(key: &[u8], value: Option<&[u8]>) -> Option<Hazard> {
    if key != b"gpg.format" {
        return None;
    }
    let v = parse::cstr(value?);
    (!SIGNING_FORMATS.iter().any(|f| f.as_bytes() == v)).then_some(Hazard::BadValue)
}

/// Whether `key` holds refspecs: `Some(true)` for `remote.<name>.fetch`,
/// `Some(false)` for `remote.<name>.push`.
fn refspec_key(key: &[u8]) -> Option<bool> {
    match crate::key::split3(key) {
        (b"remote", Some(_), b"fetch") => Some(true),
        (b"remote", Some(_), b"push") => Some(false),
        _ => None,
    }
}

/// [`Hazard::BadValue`] for a refspec git cannot parse at
/// `remote.<name>.fetch` or `remote.<name>.push` (`+refs/heads/*:refs/remotes/origin`,
/// a pattern on one side only): `git status`, `branch`, `fetch` and `push`
/// die with "invalid refspec".
fn refspec_value(key: &[u8], value: Option<&[u8]>) -> Option<Hazard> {
    let fetch = refspec_key(key)?;
    let v = parse::cstr(value?);
    (!refspec::refspec_ok(v, fetch)).then_some(Hazard::BadValue)
}

/// For a refspec git cannot parse at `remote.<name>.fetch` or
/// `remote.<name>.push`, one close to it that git parses: blanks removed,
/// or `/*` added to the side of a pattern that lacks it.
///
/// ```
/// use gitconfig::lint::suggest_refspec;
/// assert_eq!(
///     suggest_refspec(b"remote.origin.fetch", b"+refs/heads/*:refs/remotes/origin").as_deref(),
///     Some(&b"+refs/heads/*:refs/remotes/origin/*"[..])
/// );
/// assert_eq!(suggest_refspec(b"remote.origin.fetch", b"+refs/heads/*:refs/remotes/origin/*"), None);
/// ```
pub fn suggest_refspec(key: &[u8], value: &[u8]) -> Option<Vec<u8>> {
    let fetch = refspec_key(key)?;
    let v = parse::cstr(value);
    if refspec::refspec_ok(v, fetch) {
        return None;
    }
    refspec::repair(v, fetch)
}

/// [`Hazard::BadValue`] for a value git does not accept at a [`Choice`]
/// key.
fn choice_value(key: &[u8], value: Option<&[u8]>) -> Option<Hazard> {
    let c = choice(key)?;
    let Some(v) = value else {
        return (!c.valueless).then_some(Hazard::BadValue);
    };
    let v = parse::cstr(v);
    let word = |w: &[u8]| {
        c.words.contains(&w)
            || c.words_icase.iter().any(|x| x.eq_ignore_ascii_case(w))
            || (c.boolean && crate::value::boolean(Some(w)).is_ok())
    };
    if word(v) {
        return None;
    }
    if !c.separators.is_empty() && v.iter().any(|b| c.separators.contains(b)) {
        let mut items = v
            .split(|b| c.separators.contains(b))
            .filter(|i| !i.is_empty());
        if items.all(word) {
            return None;
        }
    }
    Some(Hazard::BadValue)
}

/// For a value git rejects at a key whose values are words (a list of
/// them, or git's boolean words), the word it most likely misspells (one
/// edit away, two for words of five letters or more). `None` when the
/// value is fine, the key takes other values, or no word is close.
///
/// ```
/// use gitconfig::lint::suggest_value;
/// assert_eq!(suggest_value(b"push.default", b"currnet"), Some("current"));
/// assert_eq!(suggest_value(b"merge.conflictStyle", b"zdiff"), Some("zdiff3"));
/// assert_eq!(suggest_value(b"core.bare", b"flase"), Some("false"));
/// assert_eq!(suggest_value(b"push.default", b"simple"), None);
/// ```
pub fn suggest_value(key: &[u8], value: &[u8]) -> Option<&'static str> {
    let (sec, _, name) = crate::key::split3(key);
    let mut buf = [0u8; 128];
    let k = buf.get_mut(..key.len())?;
    k.copy_from_slice(key);
    // Section and name in lower case, as git and the table hold them.
    k[..sec.len()].make_ascii_lowercase();
    let n = k.len() - name.len();
    k[n..].make_ascii_lowercase();
    let k = &*k;
    const BOOL: &[&[u8]] = &[b"true", b"false", b"yes", b"no", b"on", b"off"];
    let none: &'static [&'static [u8]] = &[];
    const FORMATS: &[&[u8]] = &[b"openpgp", b"x509", b"ssh"];
    let (words, icase, boolean) = match (choice(k), typed_value(k, Some(value))) {
        (None, _) if k == b"gpg.format" => {
            signing_format(k, Some(value))?;
            (FORMATS, none, false)
        }
        (Some(c), _) => {
            choice_value(k, Some(value))?;
            (c.words, c.words_icase, c.boolean)
        }
        (None, Some(Hazard::BadValue)) => {
            let t = &known::KNOWN[known::KNOWN.binary_search_by(|t| t.key.cmp(k)).ok()?];
            (
                t.words,
                t.words_icase,
                matches!(t.kind, Kind::Bool | Kind::BoolOrInt),
            )
        }
        _ => return None,
    };
    let mut lower = [0u8; 64];
    let v = lowered(parse::cstr(value), &mut lower)?;
    let limit = if v.len() <= 4 { 1 } else { 2 };
    let mut best: Option<(usize, &'static [u8])> = None;
    let bools = if boolean { BOOL } else { none };
    for &w in words.iter().chain(icase).chain(bools) {
        if w.is_empty() || w.iter().all(u8::is_ascii_digit) {
            continue;
        }
        let mut wl = [0u8; 64];
        let Some(lw) = lowered(w, &mut wl) else {
            continue;
        };
        if let Some(d) = distance(v, lw, limit) {
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, w));
            }
        }
    }
    best.and_then(|(_, w)| core::str::from_utf8(w).ok())
}

/// For a key git does not know, the documented key it most likely
/// misspells; `None` for a key git knows and for one close to none.
///
/// Known keys are those `git help --config` lists in git 2.43 and 2.52.0
/// and those the git 2.52.0 sources read (research/gitconfig/keys).
/// Close means, within the same section, a name one edit away (two for
/// names of five letters or more; an edit inserts, deletes or changes a
/// letter, or swaps two adjacent ones), a subsection that differs in case
/// or by one edit, or a missing subsection (`remote.url`); or a section one
/// edit away with the same name (`usr.name`). The section and name are
/// compared without regard to case, as git does.
///
/// ```
/// use gitconfig::lint::suggest;
/// assert_eq!(suggest(b"user.mail"), Some("user.email"));
/// assert_eq!(suggest(b"remote.origin.ulr"), Some("remote.<name>.url"));
/// assert_eq!(suggest(b"color.Diff.meta"), Some("color.diff.meta"));
/// assert_eq!(suggest(b"user.email"), None);
/// assert_eq!(suggest(b"mytool.option"), None);
/// ```
pub fn suggest(key: &[u8]) -> Option<&'static str> {
    let (sec, sub, name) = crate::key::split3(key);
    if sec.is_empty() || name.is_empty() {
        return None;
    }
    let (mut sbuf, mut nbuf) = ([0u8; 64], [0u8; 64]);
    let (Some(sec), Some(name)) = (lowered(sec, &mut sbuf), lowered(name, &mut nbuf)) else {
        return None;
    };
    let rows = section_rows(sec);
    let fits = |s: Option<&str>| match (s, sub) {
        (None, None) => true,
        (Some("*"), Some(_)) => true,
        (Some(l), Some(t)) => l.as_bytes() == t,
        _ => false,
    };
    if rows
        .iter()
        .any(|r| fits(r.1) && (r.2 == "*" || r.2.as_bytes() == name))
    {
        return None;
    }
    let limit = if name.len() <= 4 { 1 } else { 2 };
    let mut best: Option<(usize, &'static str)> = None;
    let mut consider = |d: usize, spelling: &'static str| {
        if !spelling.is_empty() && best.is_none_or(|(b, _)| d < b) {
            best = Some((d, spelling));
        }
    };
    if rows.is_empty() {
        if sec.len() < 3 {
            return None;
        }
        let mut i = 0;
        while i < keys::KEYS.len() {
            let other = keys::KEYS[i].0;
            let n = keys::KEYS[i..].partition_point(|r| r.0 == other);
            if distance(sec, other.as_bytes(), 1).is_some() {
                for r in &keys::KEYS[i..i + n] {
                    if fits(r.1) && r.2.as_bytes() == name {
                        consider(1, r.3);
                    }
                }
            }
            i += n;
        }
        return best.map(|(_, s)| s);
    }
    for r in rows {
        if r.2 == "*" {
            continue;
        }
        let d = distance(name, r.2.as_bytes(), limit);
        match (r.1, sub) {
            (None, None) | (Some("*"), Some(_)) => {
                if let Some(d) = d {
                    consider(d, r.3);
                }
            }
            (Some(l), Some(t)) => {
                let l = l.as_bytes();
                if l == t {
                    if let Some(d) = d {
                        consider(d, r.3);
                    }
                } else if d == Some(0) && (l.eq_ignore_ascii_case(t) || distance(t, l, 1).is_some())
                {
                    consider(1, r.3);
                }
            }
            (Some(_), None) => {
                if d == Some(0) {
                    consider(1, r.3);
                }
            }
            (None, Some(_)) => {}
        }
    }
    best.map(|(_, s)| s)
}

/// `s` in lower case, in `buf`; `None` when it does not fit.
fn lowered<'a>(s: &[u8], buf: &'a mut [u8]) -> Option<&'a [u8]> {
    let out = buf.get_mut(..s.len())?;
    for (o, c) in out.iter_mut().zip(s) {
        *o = c.to_ascii_lowercase();
    }
    Some(out)
}

/// The rows of [`keys::KEYS`] for one section.
fn section_rows(
    sec: &[u8],
) -> &'static [(
    &'static str,
    Option<&'static str>,
    &'static str,
    &'static str,
)] {
    let k = keys::KEYS;
    let start = k.partition_point(|r| r.0.as_bytes() < sec);
    let end = start + k[start..].partition_point(|r| r.0.as_bytes() == sec);
    &k[start..end]
}

/// The optimal string alignment distance between `a` and `b` (inserts,
/// deletes, changes, adjacent swaps), when it is at most `limit`.
fn distance(a: &[u8], b: &[u8], limit: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > limit || a.len() > 63 || b.len() > 63 {
        return None;
    }
    // Rows i, i - 1 and i - 2 of the dynamic programming table, at i % 3.
    let mut rows = [[0usize; 64]; 3];
    for (j, v) in rows[0].iter_mut().enumerate().take(b.len() + 1) {
        *v = j;
    }
    for i in 1..=a.len() {
        let (cur, prev, pp) = (i % 3, (i + 2) % 3, (i + 1) % 3);
        rows[cur][0] = i;
        let mut low = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (rows[prev][j] + 1)
                .min(rows[cur][j - 1] + 1)
                .min(rows[prev][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(rows[pp][j - 2] + 1);
            }
            rows[cur][j] = v;
            low = low.min(v);
        }
        if low > limit {
            return None;
        }
    }
    let d = rows[a.len() % 3][b.len()];
    (d <= limit).then_some(d)
}

/// How git parses a key's value.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// `git_config_bool`
    Bool,
    /// `git_config_bool_or_int`
    BoolOrInt,
    /// `git_config_int`
    Int,
    /// `git_config_ulong`
    Ulong,
    /// Read as an `int` by one command and an `unsigned long` by another.
    IntAndUlong,
}

/// A key git reads with a parser that dies on a bad value.
struct Known {
    key: &'static [u8],
    kind: Kind,
    /// Words git accepts before it calls the parser, compared exactly.
    words: &'static [&'static [u8]],
    /// The same, compared ignoring ASCII case.
    words_icase: &'static [&'static [u8]],
    /// The numbers git accepts after parsing.
    range: (i64, i64),
    /// The numbers merge-ort.c's assertions accept.
    no_abort: (i64, i64),
}

/// [`Hazard::BadValue`], [`Hazard::OutOfRange`] or [`Hazard::MergeAbort`]
/// for a value of `key`.
fn typed_value(key: &[u8], value: Option<&[u8]>) -> Option<Hazard> {
    use crate::value::{self, BoolOrInt};
    let i = known::KNOWN.binary_search_by(|k| k.key.cmp(key)).ok()?;
    let k = &known::KNOWN[i];
    if let Some(v) = value {
        let v = parse::cstr(v);
        if k.words.contains(&v) || k.words_icase.iter().any(|w| w.eq_ignore_ascii_case(v)) {
            return None;
        }
    }
    let n: i64 = match k.kind {
        Kind::Bool => return value::boolean(value).is_err().then_some(Hazard::BadValue),
        Kind::BoolOrInt => match value::bool_or_int(value) {
            Err(_) => return Some(Hazard::BadValue),
            Ok(BoolOrInt::Bool(_)) => return None,
            Ok(BoolOrInt::Int(n)) => n.into(),
        },
        Kind::Int => match value::int(value) {
            Ok(n) => n.into(),
            Err(_) => return Some(Hazard::BadValue),
        },
        Kind::Ulong => return value::ulong(value).is_err().then_some(Hazard::BadValue),
        Kind::IntAndUlong => match (value::int(value), value::ulong(value)) {
            (Ok(n), Ok(_)) => n.into(),
            _ => return Some(Hazard::BadValue),
        },
    };
    let inside = |(lo, hi): (i64, i64)| lo <= n && n <= hi;
    if !inside(k.no_abort) {
        Some(Hazard::MergeAbort)
    } else if !inside(k.range) {
        Some(Hazard::OutOfRange)
    } else {
        None
    }
}

/// [`Hazard::BadColor`] and [`Hazard::ShortHexColor`] for a value at a
/// color key.
fn check_color(value: Option<&[u8]>, push: &mut impl FnMut(usize, Hazard), at: usize) {
    match value {
        None => push(at, Hazard::BadColor),
        Some(v) if crate::color::parse(v).is_err() => push(at, Hazard::BadColor),
        Some(v) if crate::color::parse_before_2_46(v).is_err() => push(at, Hazard::ShortHexColor),
        Some(_) => {}
    }
}

/// The entry's comment starts with a hex color: `#` and 3 or 6 hex digits,
/// then a blank or the end of the line.
fn hex_comment(input: &[u8], span: core::ops::Range<usize>) -> bool {
    let text = &input[span.start..span.end.min(input.len())];
    let (mut quoted, mut i) = (false, 0);
    while i < text.len() {
        match text[i] {
            b'\\' => i += 1,
            b'"' => quoted = !quoted,
            b';' if !quoted => return false,
            b'#' if !quoted => {
                let rest = &text[i + 1..];
                let n = rest.iter().take_while(|c| c.is_ascii_hexdigit()).count();
                return (n == 3 || n == 6)
                    && rest
                        .get(n)
                        .is_none_or(|&c| matches!(c, b' ' | b'\t' | b'\r' | b'\n'));
            }
            _ => {}
        }
        i += 1;
    }
    false
}

/// The color slots git parses in a config callback, where a value that is
/// not a color is fatal: from git 2.52's sources (advice.c, builtin/branch.c,
/// log-tree.c, diff.c, grep.c, builtin/clean.c, builtin/push.c,
/// builtin/commit.c), each checked against git 2.43 by
/// research/gitconfig/color/slots.sh. git compares slots ignoring case.
/// Not here: `color.transport.*` (read only for a rejected push to a color
/// terminal), `color.remote.*` and `color.blame.repeatedLines` (a bad value
/// is ignored or only warned about), `color.blame.highlightRecent` (another
/// syntax), `color.interactive.*` beyond `git clean`'s slots (`git add -i`
/// falls back to its default).
const COLOR_SLOTS: &[(&[u8], &[&[u8]])] = &[
    (b"advice", &[b"reset", b"hint"]),
    (
        b"branch",
        &[
            b"reset",
            b"plain",
            b"remote",
            b"local",
            b"current",
            b"upstream",
            b"worktree",
        ],
    ),
    (
        b"decorate",
        &[
            b"branch",
            b"remotebranch",
            b"tag",
            b"stash",
            b"head",
            b"grafted",
        ],
    ),
    (
        b"diff",
        &[
            b"context",
            b"plain",
            b"meta",
            b"frag",
            b"func",
            b"old",
            b"new",
            b"commit",
            b"whitespace",
            b"oldmoved",
            b"oldmovedalternative",
            b"oldmoveddimmed",
            b"oldmovedalternativedimmed",
            b"newmoved",
            b"newmovedalternative",
            b"newmoveddimmed",
            b"newmovedalternativedimmed",
            b"contextdimmed",
            b"olddimmed",
            b"newdimmed",
            b"contextbold",
            b"oldbold",
            b"newbold",
        ],
    ),
    (
        b"grep",
        &[
            b"context",
            b"filename",
            b"function",
            b"linenumber",
            b"column",
            b"match",
            b"matchcontext",
            b"matchselected",
            b"selected",
            b"separator",
        ],
    ),
    (
        b"interactive",
        &[b"error", b"header", b"help", b"plain", b"prompt", b"reset"],
    ),
    (b"push", &[b"reset", b"error"]),
    (
        b"status",
        &[
            b"header",
            b"added",
            b"updated",
            b"changed",
            b"untracked",
            b"nobranch",
            b"unmerged",
            b"localbranch",
            b"remotebranch",
            b"branch",
        ],
    ),
];

enum Slot {
    None,
    Color,
    UnknownGrep,
}

/// How git treats the key `section.subsection.name` (as git spells it:
/// section and name in lower case, subsection as written) as a color.
fn color_slot(section: &[u8], subsection: Option<&[u8]>, name: &[u8]) -> Slot {
    let group = match (section, subsection) {
        (b"color", Some(g)) => g,
        // The old spellings `diff.color.<slot>` and `status.color.<slot>`.
        (b"diff" | b"status", Some(b"color")) => section,
        _ => return Slot::None,
    };
    let Some((_, slots)) = COLOR_SLOTS.iter().find(|(g, _)| *g == group) else {
        return Slot::None;
    };
    if slots.iter().any(|s| s.eq_ignore_ascii_case(name)) {
        Slot::Color
    } else if group == b"grep" {
        Slot::UnknownGrep
    } else {
        Slot::None
    }
}

/// `scheme://user:password@...`: a `:` in the user information, which ends
/// at the first `@` before the first `/`, `?` or `#`.
/// The HTTP headers that carry credentials, compared ignoring case:
/// [`Hazard::PlaintextSecret`] at `http.extraHeader`.
pub const SECRET_HEADERS: [&str; 8] = [
    "authorization",
    "proxy-authorization",
    "private-token",
    "job-token",
    "deploy-token",
    "x-api-key",
    "x-auth-token",
    "cookie",
];

/// Variable names (the last part of a key, in lower case) that hold a
/// password or token: git's `imap.pass`, `sendemail.smtpPass` and
/// `gitcvs.dbPass`, and names other tools use (`github.token`,
/// `hub.oauthtoken`). [`Hazard::PlaintextSecret`].
pub const SECRET_NAMES: [&str; 18] = [
    "pass",
    "smtppass",
    "dbpass",
    "password",
    "passwd",
    "token",
    "oauthtoken",
    "oauth-token",
    "accesstoken",
    "access-token",
    "apitoken",
    "api-token",
    "apikey",
    "api-key",
    "secret",
    "secrettoken",
    "clientsecret",
    "client-secret",
];

/// [`Hazard::PlaintextSecret`]: `section` and `name` in lower case.
fn plaintext_secret(section: &[u8], name: &[u8], value: Option<&[u8]>) -> bool {
    let Some(v) = value.map(|v| parse::cstr(v).trim_ascii()) else {
        return false;
    };
    let real = |v: &[u8]| !v.is_empty() && !v.starts_with(b"$");
    if (section, name) == (b"http", b"extraheader") {
        let Some(colon) = v.iter().position(|&c| c == b':') else {
            return false;
        };
        let header = v[..colon].trim_ascii();
        // The credential is the last word (`Bearer TOKEN`, `basic B64`).
        let last = v[colon + 1..]
            .split(u8::is_ascii_whitespace)
            .rfind(|w| !w.is_empty());
        return last.is_some_and(real)
            && SECRET_HEADERS
                .iter()
                .any(|h| h.as_bytes().eq_ignore_ascii_case(header));
    }
    real(v) && SECRET_NAMES.iter().any(|n| n.as_bytes() == name)
}

fn has_password(url: &[u8]) -> bool {
    let Some(i) = url.windows(3).position(|w| w == b"://") else {
        return false;
    };
    if i == 0
        || !url[..i]
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || b"+.-".contains(&c))
    {
        return false;
    }
    let rest = &url[i + 3..];
    let end = rest
        .iter()
        .position(|c| b"/?#".contains(c))
        .unwrap_or(rest.len());
    match rest[..end].iter().position(|&c| c == b'@') {
        Some(at) => rest[..at].contains(&b':'),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_keys_sorted() {
        assert!(known::KNOWN.windows(2).all(|w| w[0].key < w[1].key));
        let f = lint(
            b"[core]\n\tbare = maybe\n\tabbrev = no\n\tabbrev = 3000000000\n\
              \tautocrlf = Input\n\tabbrev = 3\n\tcompression = 9\n\
              [merge]\n\tverbosity = 6\n\tverbosity = 5\n\trenameLimit = -2\n",
        )
        .unwrap();
        let got: Vec<(usize, Hazard)> = f
            .iter()
            .filter(|f| {
                matches!(
                    f.hazard,
                    Hazard::BadValue | Hazard::OutOfRange | Hazard::MergeAbort
                )
            })
            .map(|f| (f.line, f.hazard))
            .collect();
        assert_eq!(
            got,
            [
                (2, Hazard::BadValue),
                (4, Hazard::BadValue),
                (6, Hazard::OutOfRange),
                (9, Hazard::MergeAbort),
                (11, Hazard::MergeAbort),
            ]
        );
    }

    #[test]
    fn summaries() {
        use Hazard::*;
        let all = [
            SectionScanner,
            NulByte,
            HeaderCase,
            DottedSubsection,
            WhitespaceDialect,
            LoneCarriageReturn,
            LineContinuation,
            ContinuationGap,
            BackslashQuote,
            HeaderLineVariable,
            UnusualHeader,
            SubsectionEscape,
            HeaderComment,
            Valueless,
            ControlWhitespace,
            NotUtf8,
            InlineComment,
            QuotedOrEscaped,
            NoSection,
            ByteOrderMark,
            PlaintextPassword,
            IgnoredUrlSection,
            BadColor,
            ShortHexColor,
            UnknownGrepColor,
            CommentedHexColor,
            BadValue,
            OutOfRange,
            MergeAbort,
            UnknownCondition,
            GitdirPattern,
            UnknownKey,
            ShadowedAlias,
            OnbranchPattern,
            OptionalPath,
            MissingPath,
            IgnoredPath,
            MissingCommand,
            ValuelessCrash,
            WrongScope,
            RewritesEveryUrl,
            ShadowedInsteadOf,
            CredentialGlob,
            BadAlias,
            LiteralProgram,
            SslBackend,
            LiteralPath,
            PlaintextSecret,
            IdentValue,
        ];
        let mut seen = alloc::vec::Vec::new();
        for h in all {
            let s = h.summary();
            assert!(!s.is_empty() && s.len() <= 90, "{h:?}: {s}");
            assert!(!seen.contains(&s), "{h:?}: {s}");
            seen.push(s);
        }
        let breaks = all
            .iter()
            .filter(|h| h.severity() == Severity::Breaks)
            .count();
        assert_eq!(breaks, 14);
        assert_eq!(PlaintextPassword.severity(), Severity::Secret);
        assert_eq!(IgnoredUrlSection.severity(), Severity::Silent);
    }

    #[test]
    fn colors() {
        let f = lint(
            b"[color \"diff\"]\n\tmeta = bold underline\n\tfrag = bold #f80\n\tfunc = \"#f80\"\n\
              \tnew\n\ttypo = nonsense\n[color \"grep\"]\n\tlineNumbers = red\n\tlinenumber = red # ok\n\
              [color.Status]\n\tAdded = Bold\n[color \"Status\"]\n\tadded = Bold\n\
              [diff \"color\"]\n\tmeta = -2\n[color]\n\tdiff = auto\n[color \"branch\"]\n\
              \tcurrent = \"x\" #abc\n\tlocal = \"#abc\" ;#abc\n",
        )
        .unwrap();
        let got: Vec<(usize, Hazard)> = f
            .iter()
            .filter(|f| {
                matches!(
                    f.hazard,
                    Hazard::BadColor
                        | Hazard::ShortHexColor
                        | Hazard::UnknownGrepColor
                        | Hazard::CommentedHexColor
                )
            })
            .map(|f| (f.line, f.hazard))
            .collect();
        assert_eq!(
            got,
            [
                (2, Hazard::BadColor),
                (3, Hazard::CommentedHexColor),
                (4, Hazard::ShortHexColor),
                (5, Hazard::BadColor),
                (8, Hazard::UnknownGrepColor),
                (11, Hazard::BadColor),
                (15, Hazard::BadColor),
                (19, Hazard::BadColor),
                (19, Hazard::CommentedHexColor),
                (20, Hazard::ShortHexColor),
            ]
        );
    }

    #[test]
    fn urls() {
        let f = lint(
            b"[remote \"o\"]\n\turl = https://u:pass@h/r.git\n\turl = https://tok@h/r\n\
              [http \"example.com\"]\n\tsslVerify = false\n[http \"https://ok.example\"]\n\tproxy = x\n",
        )
        .unwrap();
        let got: Vec<(usize, Hazard)> = f.iter().map(|f| (f.line, f.hazard)).collect();
        assert!(got.contains(&(2, Hazard::PlaintextPassword)));
        assert!(!got.contains(&(3, Hazard::PlaintextPassword)));
        assert!(got.contains(&(5, Hazard::IgnoredUrlSection)));
        let f = lint(
            b"[credential \"*.example.com\"]\n\thelper = store\n\
              [credential \"https://*.example.com\"]\n\thelper = store\n\
              [credential \"https://me:tok@example.com\"]\n\thelper = store\n\
              [credential \"example.com\"]\n\thelper = store\n\
              [url \"https://me:tok@example.com/\"]\n\tinsteadOf = gh:\n",
        )
        .unwrap();
        let got: Vec<(usize, Hazard)> = f.iter().map(|f| (f.line, f.hazard)).collect();
        assert_eq!(
            got,
            [
                (2, Hazard::CredentialGlob),
                (6, Hazard::PlaintextPassword),
                (10, Hazard::PlaintextPassword),
            ]
        );
        assert!(
            !got.iter()
                .any(|&(l, h)| l == 7 && h == Hazard::IgnoredUrlSection)
        );
    }
}
