//! Helpers shared by the patch tool tests.
#![allow(dead_code)]

use mcpserve::json::{self, Json};
use mcpserve::{Server, ToolResult};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The devfacts server, built once per test binary.
pub fn server() -> &'static Server {
    static S: OnceLock<Server> = OnceLock::new();
    S.get_or_init(devfacts::server)
}

/// Call a tool through the same path as `tools/call` (input schema check,
/// output schema guard) and check the structured result against the tool's
/// declared output schema once more.
pub fn call(tool: &str, args: &Json) -> ToolResult {
    let r = server().call(tool, args).unwrap_or_else(|e| panic!("{e}"));
    if !r.is_error {
        let t = server().tools().iter().find(|t| t.name == tool).unwrap();
        let st = r.structured.as_ref().expect("structured result");
        mcpserve::schema::validate(t.output_schema.as_ref().unwrap(), st)
            .unwrap_or_else(|e| panic!("{tool}: output schema: {e}\n{}", json::to_string(st)));
        assert!(!r.summary.is_empty());
    }
    r
}

pub fn structured(r: &ToolResult) -> &Json {
    assert!(!r.is_error, "tool error: {}", r.summary);
    r.structured.as_ref().unwrap()
}

pub fn get<'a>(v: &'a Json, path: &str) -> &'a Json {
    let mut cur = v;
    for k in path.split('.') {
        cur = match k.parse::<usize>() {
            Ok(i) => {
                &json::as_array(cur).unwrap_or_else(|| panic!("{path}: not an array at {k}"))[i]
            }
            Err(_) => json::get(cur, k)
                .unwrap_or_else(|| panic!("{path}: no {k} in {}", json::to_string(cur))),
        };
    }
    cur
}

pub fn str_at<'a>(v: &'a Json, path: &str) -> &'a str {
    json::as_str(get(v, path)).unwrap_or_else(|| panic!("{path} is not a string"))
}

pub fn u_at(v: &Json, path: &str) -> u64 {
    json::as_u64(get(v, path)).unwrap_or_else(|| panic!("{path} is not an integer"))
}

pub fn bool_at(v: &Json, path: &str) -> bool {
    json::as_bool(get(v, path)).unwrap_or_else(|| panic!("{path} is not a boolean"))
}

pub fn has(v: &Json, path: &str) -> bool {
    let (head, last) = match path.rsplit_once('.') {
        Some((h, l)) => (Some(h), l),
        None => (None, path),
    };
    let parent = match head {
        Some(h) => get(v, h),
        None => v,
    };
    json::get(parent, last).is_some()
}

pub fn ints(v: &Json, path: &str) -> Vec<u64> {
    json::as_array(get(v, path))
        .unwrap()
        .iter()
        .map(|x| json::as_u64(x).unwrap())
        .collect()
}

/// Arguments object from (key, value) pairs.
pub fn args(pairs: &[(&str, Json)]) -> Json {
    json::obj(pairs.iter().map(|(k, v)| (*k, v.clone())).collect())
}

/// A scratch directory removed on drop.
pub struct Dir(pub PathBuf);

impl Dir {
    pub fn new(name: &str) -> Dir {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let k = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("devfacts-patch-{}-{name}-{k}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Dir(std::fs::canonicalize(&p).unwrap())
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn root(&self) -> Json {
        json::s(self.0.display().to_string())
    }
    pub fn write(&self, rel: &str, content: &str) {
        self.write_bytes(rel, content.as_bytes());
    }
    pub fn write_bytes(&self, rel: &str, content: &[u8]) {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }
    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.0.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }
    pub fn exists(&self, rel: &str) -> bool {
        std::fs::symlink_metadata(self.0.join(rel)).is_ok()
    }
    /// Every file under the directory with its content, sorted (a snapshot
    /// to prove that a refused call changed nothing).
    pub fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
        fn walk(base: &Path, d: &Path, out: &mut Vec<(String, Vec<u8>)>) {
            let mut es: Vec<_> = std::fs::read_dir(d)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            es.sort();
            for p in es {
                let m = std::fs::symlink_metadata(&p).unwrap();
                let rel = p.strip_prefix(base).unwrap().display().to_string();
                if m.file_type().is_symlink() {
                    out.push((
                        rel + " ->",
                        std::fs::read_link(&p)
                            .unwrap()
                            .display()
                            .to_string()
                            .into_bytes(),
                    ));
                } else if m.is_dir() {
                    out.push((rel.clone() + "/", Vec::new()));
                    walk(base, &p, out);
                } else {
                    out.push((rel, std::fs::read(&p).unwrap()));
                }
            }
        }
        let mut v = Vec::new();
        walk(&self.0, &self.0, &mut v);
        v
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The workspace's `target` directory (for binaries other crates build).
pub fn target_dir() -> PathBuf {
    match std::env::var_os("CARGO_TARGET_DIR") {
        Some(d) => PathBuf::from(d),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"),
    }
}

/// The `patchguard` CLI: `$PATCHGUARD_BIN`, else a built one in target/.
/// `make verify` builds it and sets the variable, so there the
/// comparison always runs.
pub fn patchguard_bin() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PATCHGUARD_BIN") {
        let p = PathBuf::from(p);
        assert!(p.is_file(), "PATCHGUARD_BIN={} does not exist", p.display());
        return Some(p);
    }
    ["release", "debug"]
        .iter()
        .map(|prof| target_dir().join(prof).join("patchguard"))
        .find(|p| p.is_file())
}

/// `git`, if installed.
pub fn git() -> Option<&'static str> {
    std::process::Command::new("git")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|_| "git")
}
