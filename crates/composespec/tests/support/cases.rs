//! Running one corpus case (the oracle's JSON Lines format) through the engine.
#![allow(dead_code)]

use super::json::{quote, J};
use composespec::{config, MemFs, Options};

pub struct Outcome {
    pub ok: bool,
    pub yaml: String,
    pub error: String,
    pub unsupported: bool,
    pub warnings: Vec<String>,
}

pub fn run(case: &J) -> Outcome {
    let dir = case.str("dir");
    let mut fs = MemFs::new();
    fs.mkdir(&dir);
    for (name, content) in case.map("files") {
        let p = format!("{dir}/{name}");
        if let Some(d) = p.strip_suffix('/') {
            fs.mkdir(d);
        } else {
            fs.insert(&p, content.into_bytes());
        }
    }
    let cwd = case.str("cwd");
    let cwd = if cwd.is_empty() { dir.clone() } else { composespec::gostd::join(&[&dir, &cwd]) };
    let o = Options {
        cwd,
        env: case.map("env"),
        config_files: case.strs("config_files"),
        env_files: case.strs("env_files"),
        profiles: case.strs("profiles"),
        project_name: case.str("project_name"),
        project_dir: case.str("project_dir"),
    };
    match config(&o, &fs) {
        Ok(p) => Outcome {
            ok: true,
            yaml: p.yaml,
            error: String::new(),
            unsupported: false,
            warnings: p.warnings.iter().map(|w| format!("warning: {}", w.message)).collect(),
        },
        Err(e) => Outcome {
            ok: false,
            yaml: String::new(),
            unsupported: e.kind == composespec::ErrorKind::Unsupported,
            error: e.message,
            warnings: e.warnings.iter().map(|w| format!("warning: {}", w.message)).collect(),
        },
    }
}

/// The oracle's result line for an outcome.
pub fn result_line(id: &str, o: &Outcome) -> String {
    let warnings: Vec<String> = o.warnings.iter().map(|w| quote(w)).collect();
    if o.ok {
        format!("{{\"id\":{},\"ok\":true,\"yaml\":{},\"warnings\":[{}]}}", quote(id), quote(&o.yaml), warnings.join(","))
    } else {
        format!(
            "{{\"id\":{},\"ok\":false,\"error\":{},\"unsupported\":{},\"warnings\":[{}]}}",
            quote(id),
            quote(&o.error),
            o.unsupported,
            warnings.join(",")
        )
    }
}
