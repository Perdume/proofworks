#![no_std]
#![forbid(unsafe_code)]
//! `lockdiff` — what a lockfile change actually does, in ten lines instead of
//! five thousand.
//!
//! Give it the lockfile before and after a change (a Dependabot PR, an
//! `npm update`, a `yarn up`, a hand edit) and it reports, per package name:
//!
//! * added, removed, upgraded and downgraded packages, each upgrade classified
//!   exactly as node-semver's `semver.diff` does (`major`, `minor`, `patch`,
//!   `premajor`, ...), whether it leaves the caret range of the old version,
//!   and whether the package is a direct dependency;
//! * names that gained or lost a duplicate version;
//! * **security signals** a line diff hides: the same name@version with a new
//!   `integrity`, a tarball from a host the old lockfile never used, a
//!   registry tarball URL that names another package or version, a new
//!   install script, a duplicated key (the package manager keeps the last
//!   one, a reviewer reads the first), an npm v2 lockfile whose two sections
//!   disagree, and more ([`SignalKind`]).
//!
//! Each lockfile format has one parser module ([`format`]) that returns the
//! same [`Lockfile`] model, and each reads the file the way its package
//! manager does, tested against the package manager itself:
//!
//! * npm `package-lock.json` (lockfileVersion 1-4), `npm-shrinkwrap.json`
//!   and `node_modules/.package-lock.json`, as npm 12's Arborist does;
//! * `yarn.lock`: Yarn 1 files as Yarn 1.22.22 does, Yarn 2+ files
//!   (`__metadata`) as Yarn 4.19.0 does;
//! * `pnpm-lock.yaml` lockfileVersion 9 as pnpm 10.34.9 does, 5.4 and 6.0 as
//!   pnpm 8.15.9 does;
//! * `Cargo.lock` (every encoding cargo reads), `uv.lock`, `poetry.lock`,
//!   `pdm.lock`, hash-pinned `requirements.txt`, `go.sum` and `go.mod` as
//!   cargo, uv, Poetry, PDM, pip and go read them.
//!
//! Versions are compared by each ecosystem's rules: node-semver, PEP 440
//! (with Poetry's caret) and Go's module versions.
//!
//! ```
//! let before = br#"{"lockfileVersion":3,"packages":{
//!   "":{"dependencies":{"ms":"^2.1.0"}},
//!   "node_modules/ms":{"version":"2.1.2","resolved":"https://registry.npmjs.org/ms/-/ms-2.1.2.tgz",
//!     "integrity":"sha512-AAAA"}}}"#;
//! let after = br#"{"lockfileVersion":3,"packages":{
//!   "":{"dependencies":{"ms":"^2.1.0"}},
//!   "node_modules/ms":{"version":"2.1.3","resolved":"https://registry.npmjs.org/ms/-/ms-2.1.3.tgz",
//!     "integrity":"sha512-BBBB"}}}"#;
//! let a = lockdiff::parse(lockdiff::Format::Npm, before).unwrap();
//! let b = lockdiff::parse(lockdiff::Format::Npm, after).unwrap();
//! let report = lockdiff::diff(&a, &b);
//! assert_eq!(report.changes.len(), 1);
//! assert_eq!(report.changes[0].kind, lockdiff::ChangeKind::Upgraded);
//! assert_eq!(report.changes[0].level, Some(lockdiff::Level::Patch));
//! assert!(report.signals.is_empty());
//! ```
//!
//! `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, no dependencies outside
//! this workspace (strict JSON from `jsonguard`, TOML from `tomlguard`, WHATWG
//! URLs from `urlguard`, node-semver and PEP 440 ordering from `verdiff` and
//! ranges from `semverreq`; the YAML reader is a port of the js-yaml loaders
//! the package managers bundle).

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

mod diff;
pub mod format;
mod json;
pub mod level;
pub mod render;
mod signals;
mod source;

#[doc(hidden)]
pub use signals::range_mismatches;
#[doc(hidden)]
pub use source::host;

pub use diff::diff;
pub use format::{Format, Versioning, detect, parse, parse_named};
pub use level::Level;
pub use source::Source;

/// One lockfile, read the way its package manager reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Lockfile {
    /// The format the file was read as.
    pub format: Format,
    /// The format's own schema number (npm: `lockfileVersion`, 1 when absent;
    /// yarn: 1 for Yarn 1, `__metadata.version` for Yarn 2+; pnpm: the major
    /// of `lockfileVersion`).
    pub schema: u32,
    /// Every installed package instance, in id order.
    pub packages: Vec<Package>,
    /// Dependencies the project itself declares (the root and, for npm,
    /// workspaces). Empty when [`Lockfile::records_direct`] is false.
    pub declared: Vec<Declared>,
    /// Whether the format records which dependencies are direct (npm v1 does not).
    pub records_direct: bool,
    /// Whether the format records install scripts: npm v2+ does; npm v1,
    /// yarn.lock and pnpm-lock.yaml do not (pnpm 7/8's `requiresBuild` also
    /// marks packages pnpm never looked at).
    pub records_install_scripts: bool,
    /// Structural hazards found while reading (duplicate keys, a v2 lockfile
    /// whose `dependencies` and `packages` sections disagree, ...).
    pub hazards: Vec<Hazard>,
    /// Limits met while reading, as sentences (they are carried into
    /// [`Report::notes`]).
    pub notes: Vec<String>,
}

/// One installed package instance.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Package {
    /// Where it is installed; unique within one lockfile
    /// (npm: the location, `node_modules/a/node_modules/b`).
    pub id: String,
    /// The real package name (for an npm alias, the aliased package).
    pub name: String,
    /// The version, or empty when the lockfile does not record one
    /// (an npm v1 git dependency).
    pub version: String,
    /// Where the package manager fetches it from, as written in the lockfile
    /// (npm: `resolved`; a link's target as `file:` path relative to its folder).
    pub resolved: Option<String>,
    /// Subresource-integrity string(s), as written (`sha512-... sha1-...`).
    pub integrity: Option<String>,
    /// Only needed for development.
    pub dev: bool,
    /// Only needed through optional dependencies.
    pub optional: bool,
    /// Needed by both a dev and an optional path, by neither alone (npm `devOptional`).
    pub dev_optional: bool,
    /// Only needed as a peer dependency.
    pub peer: bool,
    /// Shipped inside another package's tarball (npm `inBundle`).
    pub bundled: bool,
    /// Runs an install script (npm `hasInstallScript`); for pnpm v5/v6 the
    /// `requiresBuild` flag as written, which is not compared (see
    /// [`Lockfile::records_install_scripts`]).
    pub install_script: bool,
    /// For a symlink (npm workspace or `file:` directory), the id it points to.
    pub link: Option<String>,
    /// Installed only on matching systems (Yarn 2+ `conditions`, such as
    /// `os=linux & cpu=x64`); Yarn records no checksum for such a package.
    pub conditional: bool,
    /// Where the package comes from, when the format states it outright
    /// (Cargo, Python and Go lockfiles). `None` derives it from
    /// [`Package::resolved`] the way npm does.
    pub origin: Option<Source>,
    /// The files the package manager may download for this package, each with
    /// its own hash: a Python release's wheels and sdist, a Go module's zip and
    /// `go.mod`. Empty when the format records one [`Package::integrity`] for
    /// the whole package (npm, Cargo, hashed `requirements.txt`).
    pub files: Vec<Artifact>,
    /// Other places the package manager may take the package from, because
    /// the lockfile does not pin one (pip's `--extra-index-url` and
    /// `--find-links`: pip picks the best match across all of them).
    pub alternates: Vec<String>,
    /// The lockfile records only this package's metadata, not its code: a
    /// `go.sum` line for a module's `go.mod` without one for its zip, kept
    /// because version selection read it. Such packages are left out of the
    /// version changes but their hashes are still compared.
    pub metadata_only: bool,
}

impl Package {
    /// Where the package comes from: [`Package::origin`] when the format says
    /// so, else derived from [`Package::resolved`].
    pub fn source(&self) -> Source {
        if self.link.is_some() {
            return Source::Link;
        }
        if let Some(o) = self.origin {
            return o;
        }
        source::classify(self.resolved.as_deref())
    }

    /// Every URL the package may be fetched from: [`Package::resolved`], each
    /// file's URL, then [`Package::alternates`].
    pub fn urls(&self) -> impl Iterator<Item = &str> {
        self.resolved
            .as_deref()
            .into_iter()
            .chain(self.files.iter().filter_map(|f| f.url.as_deref()))
            .chain(self.alternates.iter().map(String::as_str))
    }
}

/// One downloadable file of a package.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Artifact {
    /// The file name (`requests-2.32.3-py3-none-any.whl`, `go.mod`), unique
    /// within its package.
    pub name: String,
    /// Where it is downloaded from, when the lockfile records it.
    pub url: Option<String>,
    /// Its hash as written, `algorithm:digest` (`sha256:…`, `h1:…`).
    pub hash: Option<String>,
}

/// A dependency the project declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    /// Id of the declaring package: empty for the root, else the workspace id.
    pub from: String,
    /// The name it is installed under (an alias name for `npm:` aliases).
    pub name: String,
    /// The specifier, e.g. `^1.2.0`, `npm:other@^2`, `github:u/r`.
    pub spec: String,
    /// Which dependency list it is in.
    pub kind: DepKind,
    /// The package id this declaration resolves to, if it is installed.
    pub resolved_id: Option<String>,
}

/// Which dependency list a declaration is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DepKind {
    /// `dependencies`
    Prod,
    /// `devDependencies`
    Dev,
    /// `optionalDependencies`
    Optional,
    /// `peerDependencies`
    Peer,
    /// `peerDependencies` marked optional in `peerDependenciesMeta`
    PeerOptional,
}

impl DepKind {
    /// The short name used in output (`prod`, `dev`, `optional`, `peer`, `peerOptional`).
    pub fn name(self) -> &'static str {
        match self {
            DepKind::Prod => "prod",
            DepKind::Dev => "dev",
            DepKind::Optional => "optional",
            DepKind::Peer => "peer",
            DepKind::PeerOptional => "peerOptional",
        }
    }
}

/// A structural problem in one lockfile, found while reading it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hazard {
    /// What kind of problem.
    pub kind: HazardKind,
    /// Where: a JSON path (`packages["node_modules/a"].resolved`) or a package id.
    pub path: String,
    /// The package concerned, when there is one.
    pub name: String,
    /// Its version, when known.
    pub version: String,
    /// One line of detail.
    pub detail: String,
}

/// Kinds of [`Hazard`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HazardKind {
    /// An object has the same key twice. `JSON.parse` keeps the last value;
    /// a reviewer reading the diff sees the first.
    DuplicateKey,
    /// npm lockfileVersion 2: the `dependencies` section (read by npm 6 and
    /// tools that only know v1) and the `packages` section (read by npm 7 and
    /// later) describe a package differently.
    SectionsDisagree,
}

impl HazardKind {
    /// Short name used in output (the name of the signal it raises).
    pub fn name(self) -> &'static str {
        match self {
            HazardKind::DuplicateKey => "duplicate-key",
            HazardKind::SectionsDisagree => "sections-disagree",
        }
    }
}

/// What happened to one package name (or one version of it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Package name.
    pub name: String,
    /// What happened.
    pub kind: ChangeKind,
    /// The version before (none for [`ChangeKind::Added`] / [`ChangeKind::AddedVersion`]).
    pub from: Option<String>,
    /// The version after (none for [`ChangeKind::Removed`] / [`ChangeKind::RemovedVersion`]).
    pub to: Option<String>,
    /// node-semver `diff(from, to)` for upgrades and downgrades of valid versions.
    pub level: Option<Level>,
    /// For an upgrade: the new version is outside `^from` (node-semver), so a
    /// caret range on the old version would not have picked it.
    pub breaking: bool,
    /// How the project declares this name directly (root or workspace), or
    /// `None` for a transitive dependency. When [`Report::records_direct`] is
    /// false (npm v1 on both sides) nothing is known to be direct.
    pub direct: Option<DepKind>,
    /// Every instance of the name is a dev-only dependency.
    pub dev: bool,
    /// Distinct versions of the name before and after the change.
    pub versions_before: usize,
    /// See [`Change::versions_before`].
    pub versions_after: usize,
}

/// Kinds of [`Change`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChangeKind {
    /// The name is new.
    Added,
    /// The name is gone.
    Removed,
    /// One version replaced by a higher one.
    Upgraded,
    /// One version replaced by a lower one.
    Downgraded,
    /// One version replaced by another that is not a comparable semver
    /// (git commits, tarball URLs).
    Changed,
    /// The name stays and gains another version (a new duplicate).
    AddedVersion,
    /// The name stays and loses one of its versions (one duplicate fewer).
    RemovedVersion,
}

impl ChangeKind {
    /// Short name used in output.
    pub fn name(self) -> &'static str {
        match self {
            ChangeKind::Added => "added",
            ChangeKind::Removed => "removed",
            ChangeKind::Upgraded => "upgraded",
            ChangeKind::Downgraded => "downgraded",
            ChangeKind::Changed => "changed",
            ChangeKind::AddedVersion => "added-version",
            ChangeKind::RemovedVersion => "removed-version",
        }
    }
}

/// How urgent a [`Signal`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Hygiene: worth knowing, rarely a problem.
    Low,
    /// Legitimate changes that alter what runs or where code comes from.
    Medium,
    /// What lockfile tampering looks like; verify before merging.
    High,
}

impl Severity {
    /// `high`, `medium` or `low`.
    pub fn name(self) -> &'static str {
        match self {
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
        }
    }
    /// Parse `high`, `medium` or `low`.
    pub fn from_name(s: &str) -> Option<Severity> {
        match s {
            "high" => Some(Severity::High),
            "medium" => Some(Severity::Medium),
            "low" => Some(Severity::Low),
            _ => None,
        }
    }
}

/// A security-relevant fact about the change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    /// What was found.
    pub kind: SignalKind,
    /// Package name (empty for file-level signals).
    pub name: String,
    /// Package version after the change (or before, for removals).
    pub version: String,
    /// Package id (npm location) or JSON path.
    pub id: String,
    /// The old value, where one exists.
    pub before: Option<String>,
    /// The new value.
    pub after: Option<String>,
    /// How many further places the same signal applies to (grouped, e.g. all
    /// packages fetched from one new host).
    pub more: usize,
}

impl Signal {
    /// The signal's severity (fixed per kind).
    pub fn severity(&self) -> Severity {
        self.kind.severity()
    }
}

/// Kinds of [`Signal`]. Each kind has a fixed [`Severity`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SignalKind {
    /// High: the same name@version has a different digest under the same hash
    /// algorithm. Either the registry served a different tarball or the
    /// lockfile was edited to point at one.
    IntegrityChanged,
    /// High: a registry tarball URL (`.../<name>/-/<name>-<version>.tgz`) names
    /// a different package or version than its lockfile entry.
    ResolvedMismatch,
    /// High: a package is fetched from a host that no package in the old
    /// lockfile used, and that is not the npm registry.
    NewHost,
    /// High: the new lockfile repeats a key (the package manager reads the
    /// last value), or has two Yarn 2+ entries Yarn takes for one package.
    DuplicateKey,
    /// High: the new v2 lockfile's `dependencies` and `packages` sections
    /// disagree, so npm 6 and npm 7+ install different things.
    SectionsDisagree,
    /// Medium: a package that had no install script now has one (or a new
    /// package arrives with one).
    InstallScript,
    /// Medium: a package now comes from git, a non-registry tarball URL or a
    /// local file instead of a registry.
    NonRegistrySource,
    /// Medium: a name@version that had an integrity hash lost it.
    IntegrityRemoved,
    /// Medium: a directly declared dependency is locked to a version outside
    /// its declared range (npm ls reports it invalid). A Yarn 1 lockfile
    /// records no declarations, so there every entry key's range is checked.
    RangeMismatch,
    /// Low: a package is fetched over plain `http:` or `git:`.
    InsecureUrl,
    /// Low: a registry package new in a lockfile that records integrity
    /// (npm v2+, yarn, pnpm) has no integrity hash.
    IntegrityMissing,
}

impl SignalKind {
    /// Every kind, most severe first.
    pub const ALL: [SignalKind; 11] = [
        SignalKind::IntegrityChanged,
        SignalKind::ResolvedMismatch,
        SignalKind::NewHost,
        SignalKind::DuplicateKey,
        SignalKind::SectionsDisagree,
        SignalKind::InstallScript,
        SignalKind::NonRegistrySource,
        SignalKind::IntegrityRemoved,
        SignalKind::RangeMismatch,
        SignalKind::InsecureUrl,
        SignalKind::IntegrityMissing,
    ];

    /// Kebab-case name used in output.
    pub fn name(self) -> &'static str {
        match self {
            SignalKind::IntegrityChanged => "integrity-changed",
            SignalKind::ResolvedMismatch => "resolved-mismatch",
            SignalKind::NewHost => "new-host",
            SignalKind::DuplicateKey => "duplicate-key",
            SignalKind::SectionsDisagree => "sections-disagree",
            SignalKind::InstallScript => "install-script",
            SignalKind::NonRegistrySource => "non-registry-source",
            SignalKind::IntegrityRemoved => "integrity-removed",
            SignalKind::RangeMismatch => "range-mismatch",
            SignalKind::InsecureUrl => "insecure-url",
            SignalKind::IntegrityMissing => "integrity-missing",
        }
    }

    /// The fixed severity of this kind.
    pub fn severity(self) -> Severity {
        match self {
            SignalKind::IntegrityChanged
            | SignalKind::ResolvedMismatch
            | SignalKind::NewHost
            | SignalKind::DuplicateKey
            | SignalKind::SectionsDisagree => Severity::High,
            SignalKind::InstallScript
            | SignalKind::NonRegistrySource
            | SignalKind::IntegrityRemoved
            | SignalKind::RangeMismatch => Severity::Medium,
            SignalKind::InsecureUrl | SignalKind::IntegrityMissing => Severity::Low,
        }
    }

    /// One sentence: what it means and what to check.
    pub fn explain(self) -> &'static str {
        match self {
            SignalKind::IntegrityChanged => {
                "same name and version, different hash (npm integrity, Cargo checksum, wheel or sdist hash, go.sum line): the registry served other bytes or the lockfile was edited; compare with the registry (`npm view <name>@<version> dist.integrity`, PyPI's JSON API, sum.golang.org)"
            }
            SignalKind::ResolvedMismatch => {
                "the download (npm tarball URL, Python wheel or sdist file name) is for another package or version than the entry says; the package manager installs what it fetches"
            }
            SignalKind::NewHost => {
                "packages now come from a host the old lockfile never used; confirm it is your registry"
            }
            SignalKind::DuplicateKey => {
                "something is written twice and the tool reads one copy: a JSON or yarn.lock key (the package manager uses the last value), two Yarn 2+ entries that are one package (Yarn keeps the last), a go.sum line with a second hash (go checks the first); a diff reviewer may read the other"
            }
            SignalKind::SectionsDisagree => {
                "lockfileVersion 2 keeps two copies; npm 6 installs from `dependencies`, npm 7+ from `packages`, and they differ"
            }
            SignalKind::InstallScript => {
                "the package runs code when installed: an npm preinstall/install/postinstall script, or a Python package with no wheel (sdist, git, directory) whose build runs"
            }
            SignalKind::NonRegistrySource => {
                "the package now comes from git, a tarball URL, a local path or (Go) another module rather than a registry"
            }
            SignalKind::IntegrityRemoved => {
                "the entry lost its hash, so the package manager can no longer verify the download"
            }
            SignalKind::RangeMismatch => {
                "the locked version does not satisfy the range the project declares (npm ls: invalid; uv: the project's requires-dist), or for yarn.lock v1 the range in the entry's key; an override (npm and pnpm `overrides`, yarn `resolutions`) can explain it"
            }
            SignalKind::InsecureUrl => "fetched over plain http: or git: (no transport security)",
            SignalKind::IntegrityMissing => {
                "a new registry package without a hash; npm 7+, yarn, pnpm, cargo, uv, Poetry, PDM and hashed requirements files always record one"
            }
        }
    }
}

/// Counts for the one-line summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Package instances before.
    pub packages_before: usize,
    /// Package instances after.
    pub packages_after: usize,
    /// Distinct names before.
    pub names_before: usize,
    /// Distinct names after.
    pub names_after: usize,
    /// Names added.
    pub added: usize,
    /// Names removed.
    pub removed: usize,
    /// Upgrades by node-semver level: major (incl. premajor).
    pub major: usize,
    /// Upgrades: minor (incl. preminor).
    pub minor: usize,
    /// Upgrades: patch (incl. prepatch).
    pub patch: usize,
    /// Upgrades: prerelease only.
    pub prerelease: usize,
    /// Upgrades that leave the old version's caret range.
    pub breaking: usize,
    /// Downgrades.
    pub downgraded: usize,
    /// Changes between non-semver versions.
    pub changed: usize,
    /// Names with more than one version, before.
    pub duplicated_before: usize,
    /// Names with more than one version, after.
    pub duplicated_after: usize,
}

/// Everything `lockdiff` says about one change.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// Format and schema before, e.g. (`Npm`, 2).
    pub before: (Format, u32),
    /// Format and schema after.
    pub after: (Format, u32),
    /// Summary counts.
    pub counts: Counts,
    /// Security signals, most severe first.
    pub signals: Vec<Signal>,
    /// Package changes, most significant first.
    pub changes: Vec<Change>,
    /// Notes on what could not be compared (e.g. "the old lockfile is npm v1,
    /// which does not record install scripts").
    pub notes: Vec<String>,
    /// Whether either lockfile records direct dependencies, i.e. whether a
    /// change with `direct: None` is known to be transitive.
    pub records_direct: bool,
}

impl Report {
    /// The most severe signal, if any.
    pub fn max_severity(&self) -> Option<Severity> {
        self.signals.iter().map(|s| s.severity()).max()
    }
}

/// Why a lockfile could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// Byte offset, when the problem has a position.
    pub offset: Option<usize>,
    /// What is wrong.
    pub message: String,
}

impl core::fmt::Display for ParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.offset {
            Some(o) => write!(f, "{} (byte {})", self.message, o),
            None => f.write_str(&self.message),
        }
    }
}
