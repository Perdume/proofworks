//! `proofkit <tool> ARGS`: the workspace's developer tools as subcommands of
//! the one binary, run exactly as their own binaries run them.

use proofkit::json::{self, Json};
use proofkit::tools::{self, TOOLS};
use std::io::Write;
use std::process::{Command, Stdio};

/// `proofkit ARGS` with `stdin` as standard input: exit status, stdout, stderr.
fn proofkit(args: &[&str], stdin: &str) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_proofkit"))
        .args(args)
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary starts");
    child.stdin.take().expect("piped").write_all(stdin.as_bytes()).expect("the binary reads its input");
    let out = child.wait_with_output().expect("the binary exits");
    (out.status.code().expect("an exit status"), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn every_tool_answers_help_version_and_a_usage_error_under_its_proofkit_name() {
    let mut names: Vec<&str> = TOOLS.iter().map(|tool| tool.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), TOOLS.len(), "a tool is listed twice");
    for tool in TOOLS {
        let hosted = format!("proofkit {}", tool.name);
        assert_eq!(tools::find(tool.name), Some(tool));
        // Every name the help shows is a subcommand, and none hides one of proofkit's own.
        assert!(!["scan", "check", "canon", "encode", "decode", "hash", "sh", "explain", "list", "mcp", "help"].contains(&tool.name));

        let (status, out, err) = proofkit(&[tool.name, "--help"], "");
        assert_eq!((status, err.as_str()), (0, ""), "{hosted} --help");
        assert!(out.contains(&hosted), "{hosted} --help does not name it:\n{out}");
        let (status, out, _) = proofkit(&[tool.name, "--version"], "");
        assert_eq!((status, out), (0, format!("{hosted} {}\n", proofkit::VERSION)));
        let (status, out, err) = proofkit(&[tool.name, "--no-such-option"], "");
        assert!(status == 2 && out.is_empty() && !err.is_empty(), "{hosted} --no-such-option: {status} {err}");
        if err.contains("Try '") {
            assert!(err.contains(&format!("Try '{hosted} --help'.")), "{hosted}: {err}");
        }
    }
    assert!(tools::find("no-such-tool").is_none() && tools::run("no-such-tool").is_none());
    println!("documented: {} tools run as proofkit subcommands: help, version and usage errors name 'proofkit <tool>'", TOOLS.len());
}

#[test]
fn a_tool_reads_its_arguments_and_input_as_its_own_binary() {
    // Arguments after the tool's name are the tool's.
    let (status, out, _) = proofkit(&["shlex", "split", "git commit -m 'it works'"], "");
    assert_eq!((status, out.as_str()), (0, "git\ncommit\n-m\nit works\n"));
    // Standard input is the tool's.
    let (status, out, _) = proofkit(&["checksum", "crc32"], "123456789");
    assert_eq!((status, out.as_str()), (0, "cbf43926\n"));
    // Exit status 1 is the tool's answer "no", not a failure of proofkit.
    let (status, out, _) = proofkit(&["numguard", "detect", "--json", "010"], "");
    assert_eq!(status, 1);
    let line = json::parse(out.trim_end()).expect("one JSON line");
    assert_eq!(json::get(&line, "ok"), Some(&Json::Bool(false)));
    let (status, out, _) = proofkit(&["globdiff", "*.js", "src/app.js"], "");
    assert!(status == 1 && out.contains("yes    gitignore") && out.contains("no     minimatch11") && out.ends_with("=> DIFFER\n"), "{out}");
    // A tool's option that proofkit also has belongs to the tool.
    let (status, out, _) = proofkit(&["semverreq", "--json", "^0.2.3", "0.3.0"], "");
    assert_eq!((status, out.as_str()), (1, "{\"input\":\"0.3.0\",\"ok\":false,\"range\":\"^0.2.3\"}\n"));
}

#[test]
fn proofkit_lists_the_tools_and_points_to_their_help() {
    let (status, out, _) = proofkit(&["--help"], "");
    assert_eq!(status, 0);
    for tool in TOOLS {
        assert!(out.lines().any(|line| line.trim_start().starts_with(&format!("{} ", tool.name))), "--help does not list {}", tool.name);
    }
    let (status, out, _) = proofkit(&["list", "--json", "tools"], "");
    assert_eq!(status, 0);
    let listed = json::parse(out.trim_end()).expect("one JSON object");
    let listed = json::get(&listed, "tools").and_then(json::as_array).expect("a list of tools");
    assert_eq!(listed.len(), TOOLS.len());
    let (status, out, _) = proofkit(&["help", "lockdiff"], "");
    assert!(status == 0 && out.contains("proofkit lockdiff --help"), "{out}");
    // Options of proofkit's own before a tool's name are a mistake that says how to fix it.
    let (status, _, err) = proofkit(&["--json", "globdiff", "x"], "");
    assert!(status == 2 && err.starts_with("proofkit: 'globdiff' takes its options after its name: proofkit globdiff [OPTION...]"), "{err}");
}
