//! README.md shows real output. The ```console blocks run in order in one
//! empty directory: every `$ ` line is a shell command (`sh -c`) with the
//! devfacts binary first on PATH, and what follows it must be exactly what it
//! prints. `DEVFACTS_BLESS=1 cargo test -p devfacts --test readme` rewrites
//! the blocks after an intended change.

mod common;
use std::process::Command;

fn run(dir: &std::path::Path, line: &str) -> String {
    let bin = std::path::Path::new(env!("CARGO_BIN_EXE_devfacts")).parent().unwrap().to_path_buf();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new("sh")
        .arg("-c")
        .arg(line)
        .current_dir(dir)
        .env("PATH", path)
        .env_remove("CLAUDE_PROJECT_DIR")
        .output()
        .expect("sh runs");
    let mut shown = String::from_utf8(out.stdout).expect("UTF-8 output");
    shown.push_str(&String::from_utf8(out.stderr).expect("UTF-8 errors"));
    shown
}

#[test]
fn console_examples_are_real() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/README.md");
    let readme = std::fs::read_to_string(path).expect("README.md exists");
    let bless = std::env::var_os("DEVFACTS_BLESS").is_some();
    let dir = common::tmpdir("readme");

    let mut rebuilt = String::new();
    let mut examples = 0;
    let mut failures = Vec::new();
    let mut in_console = false;
    let mut lines = readme.lines().peekable();
    while let Some(line) = lines.next() {
        rebuilt.push_str(line);
        rebuilt.push('\n');
        if line.trim_end() == "```console" {
            in_console = true;
        } else if line.starts_with("```") {
            in_console = false;
        } else if in_console && line.starts_with("$ ") {
            let mut documented = String::new();
            while let Some(next) = lines.peek() {
                if next.starts_with("$ ") || next.starts_with("```") {
                    break;
                }
                documented.push_str(next);
                documented.push('\n');
                lines.next();
            }
            let actual = run(&dir, &line[2..]);
            if actual != documented {
                failures.push(format!("{line}\n--- README\n{documented}--- actual\n{actual}"));
            }
            rebuilt.push_str(&actual);
            examples += 1;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    if bless {
        std::fs::write(path, rebuilt).expect("README.md is writable");
        return;
    }
    assert!(failures.is_empty(), "README examples differ:\n{}", failures.join("\n"));
    assert!(examples >= 10, "only {examples} examples");
    println!("documented: all {examples} console commands in README.md reproduce byte for byte");
}
