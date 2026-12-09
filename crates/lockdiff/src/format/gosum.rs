//! Go `go.sum` (and `go.work.sum`), read as the `go` command reads it
//! (`readGoSum` and `haveModSumLocked` in `cmd/go/internal/modfetch/fetch.go`,
//! Go 1.24):
//!
//! * a line is split on Unicode white space (`strings.Fields`); a blank line
//!   is skipped and any other line must have exactly three fields
//!   (`module version hash`), or the `go` command stops with
//!   `malformed go.sum ... wrong number of fields`;
//! * a line whose hash is the hash of an empty `go.mod`
//!   (`h1:G7mAYYxgmS0lVkHyy2hEOLQCFB0DlQFTMLWggykrydY=`, written by an old
//!   bug) is dropped;
//! * `v1.2.3/go.mod` is the hash of the module's `go.mod`, `v1.2.3` the hash
//!   of its zip; one module line may have several hashes, and the `go`
//!   command verifies a download against the first `h1:` one.
//!
//! A module version with a zip hash is a [`Package`] whose code Go downloaded
//! and verified; one with only a `go.mod` hash is
//! [`Package::metadata_only`]: version selection read its requirements, but
//! none of its code is built. Each package carries one [`Artifact`] per file
//! (`zip`, `go.mod`) with the hash Go checks.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{Artifact, Format, Hazard, HazardKind, Lockfile, Package, ParseError, Source};

/// The hash of a module tree holding one empty `go.mod`.
const EMPTY_GO_MOD_HASH: &str = "h1:G7mAYYxgmS0lVkHyy2hEOLQCFB0DlQFTMLWggykrydY=";

/// `strings.Fields`: split on Unicode white space (Rust's `char::is_whitespace`
/// is the same `White_Space` set as Go's `unicode.IsSpace`).
fn fields(line: &str) -> Vec<&str> {
    line.split(char::is_whitespace)
        .filter(|f| !f.is_empty())
        .collect()
}

/// Whether one line looks like a `go.sum` line (for content sniffing):
/// `path version h1:hash`.
pub fn looks_like_line(l: &str) -> bool {
    let f = fields(l);
    f.len() == 3
        && f[1].starts_with('v')
        && f[2].contains(':')
        && f[0].chars().all(|c| !c.is_control())
}

/// One module version's hashes, in file order.
#[derive(Default)]
struct Sums {
    zip: Vec<String>,
    gomod: Vec<String>,
}

/// The hashes Go may accept for one file: every hash up to and including the
/// first `h1:` one (`haveModSumLocked` stops at the first `h1:` hash that
/// does not match).
fn effective(hashes: &[String]) -> Option<String> {
    if hashes.is_empty() {
        return None;
    }
    let end = hashes
        .iter()
        .position(|h| h.starts_with("h1:"))
        .map(|i| i + 1)
        .unwrap_or(hashes.len());
    let mut out: Vec<&str> = Vec::new();
    for h in &hashes[..end] {
        if !out.contains(&h.as_str()) {
            out.push(h);
        }
    }
    Some(out.join(" "))
}

/// Parse a `go.sum` file.
pub fn parse(bytes: &[u8]) -> Result<Lockfile, ParseError> {
    let mut mods: BTreeMap<(String, String), Sums> = BTreeMap::new();
    let mut hazards = Vec::new();
    let mut offset = 0usize;
    let mut lineno = 0usize;
    let mut data = bytes;
    while !data.is_empty() {
        lineno += 1;
        let (line, rest) = match data.iter().position(|&b| b == b'\n') {
            Some(i) => (&data[..i], &data[i + 1..]),
            None => (data, &data[data.len()..]),
        };
        let start = offset;
        offset += line.len() + 1;
        data = rest;
        let text = String::from_utf8_lossy(line);
        let f = fields(&text);
        if f.is_empty() {
            continue;
        }
        if f.len() != 3 {
            return Err(ParseError {
                offset: Some(start),
                message: format!(
                    "malformed go.sum: line {lineno}: wrong number of fields {}",
                    f.len()
                ),
            });
        }
        if f[2] == EMPTY_GO_MOD_HASH {
            continue;
        }
        let (version, is_mod) = match f[1].strip_suffix("/go.mod") {
            Some(v) => (v, true),
            None => (f[1], false),
        };
        let e = mods
            .entry((f[0].to_string(), version.to_string()))
            .or_default();
        let list = if is_mod { &mut e.gomod } else { &mut e.zip };
        // a second, different hash for a line whose first `h1:` hash Go
        // already checks against: a reviewer may read the wrong one
        if let Some(first) = list.iter().find(|h| h.starts_with("h1:")) {
            if first != f[2] {
                hazards.push(Hazard {
                    kind: HazardKind::DuplicateKey,
                    path: format!("{} {} (line {lineno})", f[0], f[1]),
                    name: f[0].to_string(),
                    version: version.to_string(),
                    detail: format!(
                        "{} {} is listed twice with different hashes; go verifies against the first ({first}), not {}",
                        f[0], f[1], f[2]
                    ),
                });
            }
        }
        list.push(f[2].to_string());
    }
    let mut packages = Vec::with_capacity(mods.len());
    for ((path, version), s) in &mods {
        let mut files = Vec::new();
        if let Some(h) = effective(&s.zip) {
            files.push(Artifact {
                name: String::from("zip"),
                url: None,
                hash: Some(h),
            });
        }
        if let Some(h) = effective(&s.gomod) {
            files.push(Artifact {
                name: String::from("go.mod"),
                url: None,
                hash: Some(h),
            });
        }
        packages.push(Package {
            id: format!("{path}@{version}"),
            name: path.clone(),
            version: version.clone(),
            origin: Some(Source::Registry),
            files,
            metadata_only: s.zip.is_empty(),
            ..Package::default()
        });
    }
    packages.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Lockfile {
        format: Format::GoSum,
        schema: 1,
        packages,
        declared: Vec::new(),
        records_direct: false,
        records_install_scripts: false,
        hazards,
        notes: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads() {
        let src = b"golang.org/x/text v0.3.0/go.mod h1:AAA=\n\
golang.org/x/text v0.14.0 h1:BBB=\r\n\
golang.org/x/text v0.14.0/go.mod h1:CCC=\n\
\n\
example.com/m v1.0.0/go.mod h1:G7mAYYxgmS0lVkHyy2hEOLQCFB0DlQFTMLWggykrydY=\n";
        let l = parse(src).unwrap();
        assert_eq!(l.packages.len(), 2);
        let p = &l.packages[0];
        assert_eq!(
            (p.name.as_str(), p.version.as_str()),
            ("golang.org/x/text", "v0.14.0")
        );
        assert!(!p.metadata_only);
        assert_eq!(p.files.len(), 2);
        assert_eq!(p.files[0].hash.as_deref(), Some("h1:BBB="));
        assert!(l.packages[1].metadata_only);
        assert!(l.hazards.is_empty());
    }

    #[test]
    fn errors_and_hazards() {
        let e = parse(b"a v1.0.0 h1:x\nb v1.0.0\n").unwrap_err();
        assert_eq!(
            e.message,
            "malformed go.sum: line 2: wrong number of fields 2"
        );
        let l = parse(b"a v1.0.0 h1:x\na v1.0.0 h1:y\n").unwrap();
        assert_eq!(l.hazards.len(), 1);
        assert_eq!(l.packages[0].files[0].hash.as_deref(), Some("h1:x"));
        // Unicode white space separates fields, as strings.Fields does
        let l = parse("a\u{3000}v1.0.0\u{a0}h1:x\n".as_bytes()).unwrap();
        assert_eq!(l.packages[0].name, "a");
        assert!(looks_like_line("golang.org/x/net v0.1.0/go.mod h1:abc="));
        assert!(!looks_like_line("module example.com/m"));
    }
}
