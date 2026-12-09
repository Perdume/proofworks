//! Print lockdiff's reading of lockfiles in the oracle's TSV form
//! (research/lockdiff/inventory*.js for npm, yarn and pnpm; the cargo, python
//! and go oracles for the rest), for byte comparison with the package
//! managers' own. The format follows the file name: `*.yaml` is
//! pnpm-lock.yaml, `*.json` package-lock.json, a fixture name such as
//! `uv-new.lock` names its format, and any other file is told by its content.
//!
//!   cargo run --release -p lockdiff --example inventory -- OUT_DIR < list
//!
//! Each stdin line is "<id>\t<lockfile path>"; OUT_DIR/<id>.tsv receives one
//! sorted line per package (location, name, version, resolved, integrity,
//! flags, link target), then one "!edge" line per dependency the project's own
//! folders declare whose locked version is outside its range. A lockfile
//! lockdiff refuses yields "!error\t<message>".
use std::io::BufRead;

#[path = "../tests/common/inventory.rs"]
mod inventory;

/// The file name a committed fixture stands for: `uv-new.lock` is a
/// `uv.lock`, `pip-old.txt` a `requirements.txt`, `go-new.sum` a `go.sum`.
fn fixture_name(path: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);
    let (stem, ext) = base.split_once('.').unwrap_or((base, ""));
    let kind = stem.split('-').next().unwrap_or(stem);
    match (kind, ext) {
        ("cargo", _) => "Cargo.lock".into(),
        ("pip", _) => "requirements.txt".into(),
        ("gomod", _) => "go.mod".into(),
        ("gosum", _) => "go.sum".into(),
        (k, "lock") => format!("{k}.lock"),
        _ => base.into(),
    }
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .expect("usage: inventory OUT_DIR < list");
    std::fs::create_dir_all(&out).unwrap();
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let Some((id, path)) = line.split_once('\t') else {
            continue;
        };
        let bytes = std::fs::read(path).unwrap();
        let name = if path.ends_with("npm-shrinkwrap.json") {
            "npm-shrinkwrap.json"
        } else if path.ends_with(".yaml") {
            "pnpm-lock.yaml"
        } else if path.ends_with(".json") {
            "package-lock.json"
        } else {
            // `basic-yarn1.lock`, `cargo-old-v1.lock`, or a file without an
            // extension (the realworld cache): by fixture name, else by content
            path
        };
        let text = match lockdiff::parse_named(&fixture_name(name), &bytes) {
            Ok(lock)
                if matches!(
                    lock.format,
                    lockdiff::Format::Npm | lockdiff::Format::Yarn | lockdiff::Format::Pnpm
                ) =>
            {
                inventory::tsv(&lock)
            }
            Ok(lock) => inventory::pkg_tsv(&lock),
            Err(e) => format!("!error\t{}\n", e.message),
        };
        std::fs::write(format!("{out}/{id}.tsv"), text).unwrap();
    }
}
