//! The command line: help, version, exit statuses and output shapes.

mod common;
use std::io::Write;
use std::process::{Command, Stdio};

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

fn devfacts(args: &[&str], stdin: Option<&str>) -> Out {
    let mut child = Command::new(env!("CARGO_BIN_EXE_devfacts"))
        .args(args)
        .env_remove("CLAUDE_PROJECT_DIR")
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(text) = stdin {
        child.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    Out {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

#[test]
fn help_version_and_usage_errors() {
    for flag in ["--help", "-h"] {
        let o = devfacts(&[flag], None);
        assert_eq!(o.code, 0);
        assert!(o.stdout.contains("Usage:") && o.stdout.contains("claude mcp add devfacts -- devfacts mcp"));
        assert!(o.stderr.is_empty());
    }
    let o = devfacts(&["--version"], None);
    assert_eq!((o.code, o.stdout.as_str()), (0, concat!("devfacts ", env!("CARGO_PKG_VERSION"), "\n")));
    let o = devfacts(&[], None);
    assert_eq!(o.code, 2);
    assert_eq!(o.stderr, "devfacts: missing command (mcp, tools or call)\nTry 'devfacts --help'.\n");
    let o = devfacts(&["serve"], None);
    assert_eq!((o.code, o.stderr.as_str()), (2, "devfacts: unknown command 'serve'\nTry 'devfacts --help'.\n"));
    assert_eq!(devfacts(&["mcp", "extra"], None).code, 2);
    assert_eq!(devfacts(&["tools", "--yaml"], None).code, 2);
    println!("documented: --help, --version and usage errors");
}

#[test]
fn tools_lists_and_defines() {
    let o = devfacts(&["tools"], None);
    assert_eq!(o.code, 0);
    let names: Vec<&str> = o.stdout.lines().map(|l| l.split_whitespace().next().unwrap()).collect();
    assert_eq!(names[..4], ["gitignore_check", "gitignore_whatif", "codeowners_lookup", "editorconfig_resolve"]);
    assert_eq!(names.len(), devfacts::server().tools().len());
    let o = devfacts(&["tools", "--json"], None);
    let defs = jcs::parse(o.stdout.trim()).unwrap();
    let jcs::Json::Array(defs) = defs else { panic!() };
    assert_eq!(defs.len(), names.len());
    for d in &defs {
        for key in ["name", "title", "description", "inputSchema", "outputSchema", "annotations"] {
            assert!(common::get(d, key).is_some(), "{key}");
        }
    }
}

#[test]
fn call_prints_one_json_line_and_exit_statuses() {
    let root = common::tmpdir("cli");
    common::write(&root, ".gitignore", b"*.log\n");
    let args = format!(r#"{{"root":"{}","paths":["a.log"]}}"#, root.display());
    let o = devfacts(&["call", "gitignore_check", &args], None);
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert_eq!(o.stdout.lines().count(), 1);
    let v = jcs::parse(o.stdout.trim()).unwrap();
    assert!(common::get(&v, "results").is_some());
    // arguments from standard input
    let o = devfacts(&["call", "gitignore_check", "-"], Some(&args));
    assert_eq!(o.code, 0, "{}", o.stderr);
    // the summary instead of the structured result
    let o = devfacts(&["call", "--summary", "gitignore_check", &args], None);
    assert_eq!((o.code, o.stdout.as_str()), (0, "a.log is ignored by .gitignore:1 `*.log`. Not a git repository: only .gitignore files were read.\n"));
    // a tool error: exit 1 and {"error": ...}
    let o = devfacts(&["call", "gitignore_check", r#"{"paths":["../x"]}"#], None);
    assert_eq!(o.code, 1);
    let v = jcs::parse(o.stdout.trim()).unwrap();
    assert!(matches!(common::get(&v, "error"), Some(jcs::Json::String(e)) if e.contains("'..' is not allowed")));
    let o = devfacts(&["call", "--summary", "gitignore_check", r#"{"paths":["../x"]}"#], None);
    assert_eq!(o.code, 1);
    assert!(o.stderr.starts_with("devfacts: ../x: '..' is not allowed"), "{}", o.stderr);
    // arguments outside the schema are a tool error too
    let o = devfacts(&["call", "gitignore_check", r#"{"paths":[]}"#], None);
    assert_eq!(o.code, 1, "{}", o.stdout);
    // usage errors: exit 2
    for bad in [&["call"][..], &["call", "nope"], &["call", "gitignore_check", "{"], &["call", "gitignore_check", "[]"], &["call", "--json", "gitignore_check"]] {
        let o = devfacts(bad, None);
        assert_eq!(o.code, 2, "{bad:?}: {}", o.stderr);
        assert!(o.stderr.ends_with("Try 'devfacts --help'.\n"), "{bad:?}: {}", o.stderr);
    }
    let _ = std::fs::remove_dir_all(&root);
    println!("documented: call prints one JSON line; exit 0 / 1 (tool error) / 2 (usage)");
}
