//! Rust implementations, one JSON line per (impl, case) on stdout.
//!
//!   harness OUTDIR/manifest.jsonl > out_rs.jsonl
//!
//! single-list (top .gitignore only):
//!   ignore Gitignore API   GitignoreBuilder + matched_path_or_any_parents
//!   gix-ignore             gix_ignore::Search, checking each directory on the way down
//! whole repository (every case):
//!   ignore WalkBuilder     the walker of ripgrep and fd: git_ignore, git_exclude and
//!                          git_global on, hidden files included, .ignore files off;
//!                          files it does not yield are the ignored ones
use ignore::gitignore::GitignoreBuilder;
use ignore::WalkBuilder;
use serde_json::{json, Value};
use std::io::BufRead;
use std::path::Path;

fn lines(s: &str) -> Vec<&str> {
    s.strip_suffix('\n').unwrap_or(s).split('\n').collect()
}

fn api(c: &Value) -> Result<Vec<String>, String> {
    let dir = c["dir"].as_str().unwrap();
    let mut b = GitignoreBuilder::new(dir);
    b.case_insensitive(c["ignorecase"].as_bool().unwrap()).map_err(|e| e.to_string())?;
    for l in lines(c["gitignore"].as_str().unwrap()) {
        b.add_line(None, l).map_err(|e| e.to_string())?;
    }
    let g = b.build().map_err(|e| e.to_string())?;
    let mut r = Vec::new();
    for f in c["files"].as_array().unwrap() {
        let f = f.as_str().unwrap();
        if g.matched_path_or_any_parents(Path::new(dir).join(f), false).is_ignore() {
            r.push(f.to_string());
        }
    }
    Ok(r)
}

fn gix(c: &Value) -> Result<Vec<String>, String> {
    use bstr::ByteSlice;
    let mut search = gix_ignore::Search::default();
    let text = c["gitignore"].as_str().unwrap();
    let _ = search.add_patterns_buffer(text.as_bytes(), Path::new(c["dir"].as_str().unwrap()).join(".gitignore"), None, gix_ignore::search::Ignore { support_precious: false });
    let case = if c["ignorecase"].as_bool().unwrap() { gix_glob::pattern::Case::Fold } else { gix_glob::pattern::Case::Sensitive };
    let mut r = Vec::new();
    for f in c["files"].as_array().unwrap() {
        let f = f.as_str().unwrap();
        let parts: Vec<&str> = f.split('/').collect();
        let mut ignored = false;
        for i in 1..=parts.len() {
            let p = parts[..i].join("/");
            let is_dir = i < parts.len();
            if let Some(m) = search.pattern_matching_relative_path(p.as_bytes().as_bstr(), Some(is_dir), case) {
                if m.pattern.is_negative() {
                    continue;
                }
                ignored = true;
                break;
            }
        }
        if ignored {
            r.push(f.to_string());
        }
    }
    Ok(r)
}

fn walk(c: &Value) -> Result<Vec<String>, String> {
    let dir = c["dir"].as_str().unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let w = WalkBuilder::new(dir)
        .hidden(false)
        .parents(false)
        .ignore(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(true)
        .require_git(true)
        .ignore_case_insensitive(c["ignorecase"].as_bool().unwrap())
        .filter_entry(|e| e.file_name() != ".git")
        .build();
    for e in w {
        let e = e.map_err(|e| e.to_string())?;
        if e.file_type().is_some_and(|t| t.is_file()) {
            let rel = e.path().strip_prefix(dir).unwrap().to_string_lossy().into_owned();
            seen.insert(rel);
        }
    }
    Ok(c["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).filter(|f| !seen.contains(f)).collect())
}

fn emit(imp: &str, id: &str, r: Result<Vec<String>, String>) {
    let v = match r {
        Ok(mut v) => {
            v.sort();
            json!({"impl": imp, "id": id, "ignored": v})
        }
        Err(e) => json!({"impl": imp, "id": id, "error": e}),
    };
    println!("{v}");
}

fn main() {
    let f = std::fs::File::open(std::env::args().nth(1).unwrap()).unwrap();
    for line in std::io::BufReader::new(f).lines() {
        let c: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let id = c["id"].as_str().unwrap().to_string();
        // the global gitignore is found through HOME
        unsafe { std::env::set_var("HOME", c["home"].as_str().unwrap()) };
        if c["single"].as_bool().unwrap() {
            emit("ignore Gitignore API", &id, std::panic::catch_unwind(|| api(&c)).unwrap_or_else(|_| Err("panic".into())));
            emit("gix-ignore", &id, std::panic::catch_unwind(|| gix(&c)).unwrap_or_else(|_| Err("panic".into())));
        }
        emit("ignore WalkBuilder", &id, std::panic::catch_unwind(|| walk(&c)).unwrap_or_else(|_| Err("panic".into())));
    }
}
