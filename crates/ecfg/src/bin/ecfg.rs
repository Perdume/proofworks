//! `ecfg` CLI: resolve EditorConfig properties for a path by walking the real
//! filesystem, or test a single section pattern.
//!
//!   ecfg <absolute-path>                  # resolve properties
//!   ecfg match <config-path> <pat> <path> # 1 if the section matches, else 0

use std::fs;
use std::path::{Path, PathBuf};

use ecfg::{matches, resolve, EcFile};

fn collect(target: &str) -> Vec<EcFile> {
    let mut files = Vec::new();
    let mut dir = Path::new(target).parent().map(PathBuf::from);
    while let Some(d) = dir {
        let p = d.join(".editorconfig");
        if let Ok(text) = fs::read_to_string(&p) {
            files.push(EcFile { path: p.to_string_lossy().into_owned(), text });
        }
        dir = d.parent().map(PathBuf::from);
        if d == Path::new("/") {
            break;
        }
    }
    files
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: ecfg <path> | ecfg match <config> <pattern> <path>");
        std::process::exit(2);
    }
    if args[0] == "match" && args.len() == 4 {
        println!("{}", if matches(&args[1], &args[2], &args[3]) { 1 } else { 0 });
        return;
    }
    let target = &args[0];
    let files = collect(target);
    for (k, v) in resolve(target, &files) {
        println!("{k}={v}");
    }
}
