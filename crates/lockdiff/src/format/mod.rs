//! Lockfile formats. Each format is one module with one `parse` function
//! returning the common [`Lockfile`] model, and one row in [`FORMATS`].
//! Adding a format (yarn, pnpm, ...) means adding a module, a [`Format`]
//! variant and a row, plus how its versions compare ([`Format::versioning`])
//! when that is not one of the schemes already here.

use crate::{Lockfile, ParseError};

mod arborist;
pub mod cargo;
pub mod gomod;
pub mod gosum;
mod gounicode;
mod js;
mod npa;
pub mod npm;
pub mod pdm;
pub mod pip;
pub mod pnpm;
pub mod poetry;
mod python;
pub mod uv;
mod yaml;
pub mod yarn;

pub use python::{canonical_name, python_file_name};

/// A lockfile format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Format {
    /// npm `package-lock.json`, `npm-shrinkwrap.json`, `node_modules/.package-lock.json`
    /// (lockfileVersion 1-4).
    Npm,
    /// pnpm `pnpm-lock.yaml` (lockfileVersion 5.4, 6.0 and 9.0), read the way
    /// pnpm 8 (5.4, 6.0) and pnpm 10 (9.0) read it.
    Pnpm,
    /// Yarn `yarn.lock`: Yarn 1 (`# yarn lockfile v1`) read the way Yarn
    /// 1.22.22 reads it, Yarn 2+ (`__metadata`) the way Yarn 4.19.0 does.
    Yarn,
    /// Cargo `Cargo.lock` (the unversioned v1/v2 encodings, `version = 3` and `4`).
    Cargo,
    /// Poetry `poetry.lock` (lock-version 1.0 to 2.1).
    Poetry,
    /// uv `uv.lock` (`version = 1`).
    Uv,
    /// PDM `pdm.lock` (lock_version 4.x).
    Pdm,
    /// pip requirements files (`requirements.txt`, usually pinned with
    /// `--hash` by pip-compile or `uv pip compile`).
    Pip,
    /// Go `go.mod`: the module's requirements (since Go 1.17 every module
    /// that provides a package to the build).
    GoMod,
    /// Go `go.sum` (and `go.work.sum`): the hashes Go checks downloads against.
    GoSum,
}

/// How a format's versions are ordered and how big a change between two of
/// them is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Versioning {
    /// SemVer 2.0.0 as node-semver reads it (npm; Cargo's `semver` orders
    /// versions the same way).
    Semver,
    /// PEP 440, as Python's `packaging` reads it.
    Pep440,
    /// Go module versions (`v1.2.3`, pseudo-versions, `+incompatible`), and
    /// Go toolchain versions (`1.21`, `1.21rc1`, `1.21.0`) for the `go` and
    /// `toolchain` lines of `go.mod`.
    Go,
}

/// One registered format: its name, the file names it owns and its parser.
pub struct FormatInfo {
    /// The format.
    pub format: Format,
    /// Name used on the command line (`--format npm`) and in output.
    pub name: &'static str,
    /// File names (last path component) that select this format.
    pub file_names: &'static [&'static str],
    /// The parser.
    pub parse: fn(&[u8]) -> Result<Lockfile, ParseError>,
}

/// Every format this build reads.
pub const FORMATS: &[FormatInfo] = &[
    FormatInfo {
        format: Format::Npm,
        name: "npm",
        file_names: &[
            "package-lock.json",
            "npm-shrinkwrap.json",
            ".package-lock.json",
        ],
        parse: npm::parse,
    },
    FormatInfo {
        format: Format::Yarn,
        name: "yarn",
        file_names: &["yarn.lock"],
        parse: yarn::parse,
    },
    FormatInfo {
        format: Format::Pnpm,
        name: "pnpm",
        file_names: &["pnpm-lock.yaml"],
        parse: pnpm::parse,
    },
    FormatInfo {
        format: Format::Cargo,
        name: "cargo",
        file_names: &["Cargo.lock"],
        parse: cargo::parse,
    },
    FormatInfo {
        format: Format::Poetry,
        name: "poetry",
        file_names: &["poetry.lock"],
        parse: poetry::parse,
    },
    FormatInfo {
        format: Format::Uv,
        name: "uv",
        file_names: &["uv.lock"],
        parse: uv::parse,
    },
    FormatInfo {
        format: Format::Pdm,
        name: "pdm",
        file_names: &["pdm.lock"],
        parse: pdm::parse,
    },
    FormatInfo {
        format: Format::Pip,
        name: "pip",
        file_names: &["requirements.txt"],
        parse: pip::parse,
    },
    FormatInfo {
        format: Format::GoMod,
        name: "gomod",
        file_names: &["go.mod"],
        parse: gomod::parse,
    },
    FormatInfo {
        format: Format::GoSum,
        name: "gosum",
        file_names: &["go.sum", "go.work.sum"],
        parse: gosum::parse,
    },
];

impl Format {
    /// The registration row of this format.
    pub fn info(self) -> &'static FormatInfo {
        FORMATS
            .iter()
            .find(|f| f.format == self)
            .expect("every format is registered")
    }
    /// Short name (`npm`).
    pub fn name(self) -> &'static str {
        self.info().name
    }
    /// Look a format up by its short name.
    pub fn from_name(name: &str) -> Option<Format> {
        FORMATS.iter().find(|f| f.name == name).map(|f| f.format)
    }
    /// The short names of every format, comma separated (for messages).
    pub fn names() -> alloc::string::String {
        FORMATS
            .iter()
            .map(|f| f.name)
            .collect::<alloc::vec::Vec<_>>()
            .join(", ")
    }
    /// How this format's versions compare.
    pub fn versioning(self) -> Versioning {
        match self {
            Format::Poetry | Format::Uv | Format::Pdm | Format::Pip => Versioning::Pep440,
            Format::GoMod | Format::GoSum => Versioning::Go,
            _ => Versioning::Semver,
        }
    }
    /// Registry hosts a package of this format may come from without a
    /// `new-host` signal.
    pub fn default_hosts(self) -> &'static [&'static str] {
        match self {
            Format::Npm | Format::Yarn | Format::Pnpm => &crate::source::DEFAULT_REGISTRY_HOSTS,
            Format::Cargo => &[crate::source::CRATES_IO],
            Format::Poetry | Format::Uv | Format::Pdm | Format::Pip => &crate::source::PYPI_HOSTS,
            _ => &[],
        }
    }
    /// The separator between algorithm and digest in this format's hashes
    /// (`-` for npm's SRI `sha512-…`, `:` for `sha256:…` and `h1:…`).
    pub fn hash_separator(self) -> char {
        match self {
            Format::Npm | Format::Yarn | Format::Pnpm => '-',
            _ => ':',
        }
    }
    /// A label for one file of this format, e.g. `npm lockfile v3`.
    pub fn label(self, schema: u32) -> alloc::string::String {
        use alloc::format;
        let dotted = |s: u32| format!("{}.{}", s / 100, s % 100);
        match self {
            Format::Npm => format!("npm lockfile v{schema}"),
            Format::Pnpm => format!("pnpm lockfile v{schema}"),
            Format::Yarn if schema == 1 => alloc::string::String::from("yarn lockfile v1"),
            Format::Yarn => format!("yarn lockfile v{schema} (Yarn 2+)"),
            Format::Cargo => format!("Cargo.lock v{schema}"),
            Format::Poetry => format!("poetry.lock {}", dotted(schema)),
            Format::Uv => format!("uv.lock v{schema}"),
            Format::Pdm => format!("pdm.lock {}", dotted(schema)),
            Format::Pip => alloc::string::String::from("requirements file"),
            Format::GoMod => alloc::string::String::from("go.mod"),
            Format::GoSum => alloc::string::String::from("go.sum"),
        }
    }
}

/// Pick the format from the file name (last path component), falling back to
/// the content: an npm JSON lockfile, a `# yarn lockfile v1` comment or a
/// top-level `__metadata:` (yarn.lock), a top-level `lockfileVersion:`
/// (pnpm-lock.yaml), the header Cargo, Poetry and PDM write, uv's
/// `version`/`revision` preamble, a `module` line, `go.sum` lines, or
/// `--hash=` options.
pub fn detect(file_name: &str, bytes: &[u8]) -> Option<Format> {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    if let Some(f) = FORMATS.iter().find(|f| f.file_names.contains(&base)) {
        return Some(f.format);
    }
    let lower = base.to_ascii_lowercase();
    if lower.ends_with(".txt") && (lower.contains("requirements") || lower.contains("constraints"))
    {
        return Some(Format::Pip);
    }
    let head = &bytes[..bytes.len().min(4096)];
    let text = alloc::string::String::from_utf8_lossy(head);
    let t = text.trim_start_matches('\u{feff}').trim_start();
    if t.starts_with('{')
        && (t.contains("\"lockfileVersion\"")
            || t.contains("\"packages\"")
            || t.contains("\"dependencies\""))
    {
        return Some(Format::Npm);
    }
    let lines = || t.lines().map(|l| l.trim_end_matches('\r'));
    if lines().any(|l| l.starts_with('#') && l.contains("yarn lockfile v1"))
        || lines().any(|l| l == "__metadata:")
    {
        return Some(Format::Yarn);
    }
    if lines().any(|l| l.starts_with("lockfileVersion:")) {
        return Some(Format::Pnpm);
    }
    if t.starts_with("# This file is automatically @generated by Cargo.") {
        return Some(Format::Cargo);
    }
    if t.starts_with("# This file is automatically @generated by Poetry") {
        return Some(Format::Poetry);
    }
    if t.starts_with("# This file is @generated by PDM.") {
        return Some(Format::Pdm);
    }
    let first = t.lines().next().unwrap_or("").trim();
    if first.starts_with("version = ") && t.contains("\n[[package]]") {
        // uv writes `version`, then `revision` / `requires-python`; Cargo
        // writes `version` and then packages with a `checksum` or `source = "`
        if t.contains("\nrequires-python = ") || t.contains("\nrevision = ") {
            return Some(Format::Uv);
        }
        return Some(Format::Cargo);
    }
    if first.starts_with("module ") || first.starts_with("module\t") {
        return Some(Format::GoMod);
    }
    if !first.is_empty() && t.lines().take(5).all(gosum::looks_like_line) {
        return Some(Format::GoSum);
    }
    if t.contains("--hash=") {
        return Some(Format::Pip);
    }
    None
}

/// Parse a lockfile of a known format.
pub fn parse(format: Format, bytes: &[u8]) -> Result<Lockfile, ParseError> {
    (format.info().parse)(bytes)
}

/// Detect the format from the file name and content, then parse.
pub fn parse_named(file_name: &str, bytes: &[u8]) -> Result<Lockfile, ParseError> {
    match detect(file_name, bytes) {
        Some(f) => parse(f, bytes),
        None => Err(ParseError {
            offset: None,
            message: alloc::format!(
                "cannot tell the lockfile format of {file_name:?} (known: {}, requirements*.txt)",
                FORMATS
                    .iter()
                    .flat_map(|f| f.file_names.iter().copied())
                    .collect::<alloc::vec::Vec<_>>()
                    .join(", ")
            ),
        }),
    }
}
