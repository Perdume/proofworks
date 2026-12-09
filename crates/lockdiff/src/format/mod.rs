//! Lockfile formats. Each format is one module with one `parse` function
//! returning the common [`Lockfile`] model, and one row in [`FORMATS`].
//! Adding a format (yarn, pnpm, Cargo, Python, Go) means adding a module, a
//! [`Format`] variant and a row; nothing else changes.

use crate::{Lockfile, ParseError};

mod arborist;
mod js;
mod npa;
pub mod npm;
pub mod pnpm;
mod yaml;
pub mod yarn;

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
        format: Format::Pnpm,
        name: "pnpm",
        file_names: &["pnpm-lock.yaml"],
        parse: pnpm::parse,
    },
    FormatInfo {
        format: Format::Yarn,
        name: "yarn",
        file_names: &["yarn.lock"],
        parse: yarn::parse,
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
    /// A label for one file of this format, e.g. `npm lockfile v3`.
    pub fn label(self, schema: u32) -> alloc::string::String {
        match self {
            Format::Npm => alloc::format!("npm lockfile v{schema}"),
            Format::Pnpm => alloc::format!("pnpm lockfile v{schema}"),
            Format::Yarn if schema == 1 => alloc::string::String::from("yarn lockfile v1"),
            Format::Yarn => alloc::format!("yarn lockfile v{schema} (Yarn 2+)"),
        }
    }
}

/// Pick the format from the file name (last path component), falling back to
/// the content: a JSON object with `lockfileVersion`, `packages` or
/// `dependencies` near the top is an npm lockfile, a `# yarn lockfile v1`
/// comment or a top-level `__metadata:` a yarn.lock, and a top-level
/// `lockfileVersion:` a pnpm-lock.yaml.
pub fn detect(file_name: &str, bytes: &[u8]) -> Option<Format> {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    if let Some(f) = FORMATS.iter().find(|f| f.file_names.contains(&base)) {
        return Some(f.format);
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
                "cannot tell the lockfile format of {file_name:?} (known: {})",
                FORMATS
                    .iter()
                    .flat_map(|f| f.file_names.iter().copied())
                    .collect::<alloc::vec::Vec<_>>()
                    .join(", ")
            ),
        }),
    }
}
