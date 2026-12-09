//! Rust-side globbing. Reads JOBS.jsonl, prints one JSON line per (impl, job).
//!
//!   glob-rs-harness JOBS.jsonl > out_rs.jsonl
//!
//! glob (glob_with over the laid-out tree; MatchOptions as documented for
//! shell-like matching: require_literal_separator, require_literal_leading_dot)
//! and globset (a matcher, asked about every path of the tree, for a pattern
//! ending in / a directory also as "dir/"; literal_separator(true), as its docs suggest for paths).
use serde_json::{json, Value};
use std::io::{BufRead, Write};

fn main() {
    let f = std::fs::File::open(std::env::args().nth(1).unwrap()).unwrap();
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    for line in std::io::BufReader::new(f).lines() {
        let j: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let (id, root, word) = (
            j["id"].as_str().unwrap(),
            j["root"].as_str().unwrap(),
            j["word"].as_str().unwrap(),
        );
        let opts = glob::MatchOptions {
            case_sensitive: true,
            require_literal_separator: true,
            require_literal_leading_dot: true,
        };
        let pat = format!("{}/{}", glob::Pattern::escape(root), word);
        let r = match glob::glob_with(&pat, opts) {
            Ok(paths) => {
                let v: Vec<String> = paths
                    .filter_map(|p| p.ok())
                    .map(|p| {
                        p.strip_prefix(root)
                            .map(|q| q.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    })
                    .collect();
                json!({"id": id, "impl": "rust glob", "out": v})
            }
            Err(e) => json!({"id": id, "impl": "rust glob", "error": e.to_string()}),
        };
        writeln!(out, "{r}").unwrap();
        let r = match globset::GlobBuilder::new(word)
            .literal_separator(true)
            .build()
        {
            Ok(g) => {
                let m = g.compile_matcher();
                let v: Vec<&str> = j["paths"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|e| {
                        let p = e[0].as_str().unwrap();
                        m.is_match(p)
                            || (word.ends_with('/')
                                && e[1].as_bool().unwrap()
                                && m.is_match(format!("{p}/")))
                    })
                    .map(|e| e[0].as_str().unwrap())
                    .collect();
                json!({"id": id, "impl": "globset", "out": v})
            }
            Err(e) => json!({"id": id, "impl": "globset", "error": e.to_string()}),
        };
        writeln!(out, "{r}").unwrap();
    }
}
