//! Print lockdiff's reading of lockfiles in the oracle's TSV form
//! (research/lockdiff/inventory*.js), for byte comparison with the package
//! managers' own. The format follows the file name: `*.yaml` is
//! pnpm-lock.yaml, `*.lock` is yarn.lock, `*.json` package-lock.json, and a
//! file without one of these extensions is told by its content.
//!
//!   cargo run --release -p lockdiff --example inventory -- OUT_DIR < list
//!
//! Each stdin line is "<id>\t<lockfile path>"; OUT_DIR/<id>.tsv receives one
//! sorted line per package (location, name, version, resolved, integrity,
//! flags, link target), then one "!edge" line per dependency the project's own
//! folders declare whose locked version is outside its range. A lockfile lockdiff refuses yields
//! "!error\t<message>".
use std::io::BufRead;

#[path = "../tests/common/inventory.rs"]
mod inventory;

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
        } else if path.ends_with(".lock") {
            "yarn.lock"
        } else if path.ends_with(".json") {
            "package-lock.json"
        } else {
            // a file without an extension (the realworld cache): by content
            match lockdiff::format::detect(path, &bytes) {
                Some(f) => f.info().file_names[0],
                None => "package-lock.json",
            }
        };
        let text = match lockdiff::parse_named(name, &bytes) {
            Ok(lock) => inventory::tsv(&lock),
            Err(e) => format!("!error\t{}\n", e.message),
        };
        std::fs::write(format!("{out}/{id}.tsv"), text).unwrap();
    }
}
