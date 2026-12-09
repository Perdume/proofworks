//! README.md shows real output. Every `$ proofkit ...` line inside a
//! ```console block is run, and what follows it must be exactly what the
//! binary prints. `PROOFKIT_BLESS=1 cargo test -p proofkit --test readme`
//! rewrites the blocks after an intended change.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run one documented command line: `proofkit ARGS...`, optionally fed by
/// `echo TEXT |`.
fn run(line: &str) -> String {
    let words = shlex::split(line).unwrap_or_else(|e| panic!("cannot split {line:?}: {e:?}"));
    let (stdin, args): (Option<String>, &[String]) = match words.iter().position(|w| w == "|") {
        Some(bar) => {
            assert_eq!(words[0], "echo", "only `echo TEXT | proofkit ...` pipelines are understood: {line}");
            (Some(format!("{}\n", words[1..bar].join(" "))), &words[bar + 1..])
        }
        None => (None, &words[..]),
    };
    assert_eq!(args.first().map(String::as_str), Some("proofkit"), "not a proofkit command: {line}");
    let mut command = Command::new(env!("CARGO_BIN_EXE_proofkit"));
    command.args(&args[1..]).stdout(Stdio::piped()).stderr(Stdio::piped());
    // The root of `proofkit mcp` is this directory, whoever runs the test.
    command.env_remove("CLAUDE_PROJECT_DIR");
    command.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = command.spawn().expect("the binary starts");
    if let Some(text) = stdin {
        child.stdin.take().expect("piped").write_all(text.as_bytes()).expect("the binary reads its input");
    }
    let out = child.wait_with_output().expect("the binary exits");
    let mut shown = String::from_utf8(out.stdout).expect("UTF-8 output");
    shown.push_str(&String::from_utf8(out.stderr).expect("UTF-8 errors"));
    shown
}

#[test]
fn console_examples_are_real() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/README.md");
    let readme = std::fs::read_to_string(path).expect("README.md exists");
    let bless = std::env::var_os("PROOFKIT_BLESS").is_some();

    let mut rebuilt = String::new();
    let mut examples = 0;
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
            let mut actual = run(&line[2..]);
            // Decoded bytes carry no final newline; the page shows one.
            if !actual.is_empty() && !actual.ends_with('\n') {
                actual.push('\n');
            }
            // A blank line separates one example from the next command.
            let actual_block = if lines.peek().is_some_and(|next| next.starts_with("$ ")) { format!("{actual}\n") } else { actual.clone() };
            if !bless {
                assert_eq!(documented, actual_block, "README.md is out of date for `{}` (PROOFKIT_BLESS=1 rewrites it)", &line[2..]);
            }
            rebuilt.push_str(&actual_block);
            examples += 1;
        }
    }
    if bless && rebuilt != readme {
        std::fs::write(path, rebuilt).expect("README.md is writable");
    }
    assert!(examples >= 8, "README.md lost its examples ({examples} left)");
    println!("documented: {examples} console examples in README.md reproduce byte for byte");
}
