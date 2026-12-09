//! Shared test helpers: call a tool in-process exactly as `tools/call` does
//! (input schema check included) and check every structured result against
//! the tool's output schema.
#![allow(dead_code)]

#[allow(unused_imports)]
pub use devfacts::val::{arr, b, get, n, null, obj, s};
pub use mcpserve::Json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Call `tool`; panics if the result does not match its output schema.
pub fn call(tool: &str, args: Json) -> mcpserve::ToolResult {
    let server = devfacts::server();
    let result = match server.call(tool, &args) {
        Ok(r) => r,
        Err(_) => panic!("unknown tool {tool}"),
    };
    if !result.is_error {
        let t = server.tools().iter().find(|t| t.name == tool).unwrap();
        let schema = t.output_schema.as_ref().expect("every tool has an output schema");
        let value = result.structured.as_ref().expect("a successful call has a structured result");
        if let Err(e) = mcpserve::schema::validate(schema, value) {
            panic!("{tool}: result does not match the output schema: {e}\n{}", mcpserve::json::to_string(value));
        }
    }
    result
}

/// Call `tool` and return the structured result; panics on a tool error.
pub fn ok(tool: &str, args: Json) -> Json {
    let r = call(tool, args);
    assert!(!r.is_error, "{tool} failed: {}", r.summary);
    r.structured.unwrap()
}

/// Call `tool` and return the error message; panics if it succeeds.
pub fn err(tool: &str, args: Json) -> String {
    let r = call(tool, args);
    assert!(r.is_error, "{tool} should have failed, got: {}", r.summary);
    r.summary
}

pub fn str_of<'a>(v: &'a Json, key: &str) -> &'a str {
    match get(v, key) {
        Some(Json::String(t)) => t,
        other => panic!("{key}: expected a string, got {other:?}"),
    }
}

pub fn bool_of(v: &Json, key: &str) -> bool {
    match get(v, key) {
        Some(Json::Bool(t)) => *t,
        other => panic!("{key}: expected a boolean, got {other:?}"),
    }
}

pub fn num_of(v: &Json, key: &str) -> usize {
    match get(v, key) {
        Some(Json::Number(x)) => *x as usize,
        other => panic!("{key}: expected a number, got {other:?}"),
    }
}

pub fn arr_of<'a>(v: &'a Json, key: &str) -> &'a [Json] {
    match get(v, key) {
        Some(Json::Array(items)) => items,
        other => panic!("{key}: expected an array, got {other:?}"),
    }
}

pub fn strings(items: &[&str]) -> Json {
    arr(items.iter().map(|x| s(*x)).collect())
}

/// A fresh, empty temporary directory (canonical path).
pub fn tmpdir(tag: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let k = COUNTER.fetch_add(1, Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("devfacts-{tag}-{}-{k}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(&d).unwrap()
}

/// Write `contents` to `root/rel`, creating directories.
pub fn write(root: &Path, rel: &str, contents: &[u8]) {
    let p = root.join(rel);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(p, contents).unwrap();
}

/// Run git in `dir` with `args`; panics on failure. Returns stdout.
pub fn git(dir: &Path, args: &[&str]) -> Vec<u8> {
    git_in(dir, args, None)
}

pub fn git_in(dir: &Path, args: &[&str], stdin: Option<&[u8]>) -> Vec<u8> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("git must be installed for the oracle tests");
    if let Some(input) = stdin {
        child.stdin.take().unwrap().write_all(input).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    // check-ignore exits 1 when nothing matched
    let code = out.status.code().unwrap_or(-1);
    let tolerated = args.first() == Some(&"check-ignore") && code == 1;
    assert!(out.status.success() || tolerated, "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

/// `git --version`, e.g. "git version 2.43.0".
pub fn git_version() -> String {
    String::from_utf8(git(Path::new("."), &["--version"])).unwrap().trim().to_string()
}

/// A tiny deterministic generator (xorshift64*).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
    pub fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}
