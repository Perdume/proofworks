//! The `globdiff` binary: exit codes, error format, JSON lines.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: Option<&str>) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_globdiff"));
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = c.spawn().unwrap();
    if let Some(s) = stdin {
        child.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    }
    let o = child.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

#[test]
fn cli() {
    let mut checks = 0;
    let mut check = |args: &[&str], stdin: Option<&str>, code: i32, out: &str, err: &str| {
        let (c, o, e) = run(args, stdin);
        assert_eq!(c, code, "{args:?}: exit {c}\nstdout: {o}\nstderr: {e}");
        assert!(o.contains(out), "{args:?}: stdout {o:?} lacks {out:?}");
        assert!(e.contains(err), "{args:?}: stderr {e:?} lacks {err:?}");
        if code == 2 && !err.is_empty() {
            assert!(e.starts_with("globdiff: ") && e.ends_with("Try 'globdiff --help'.\n"), "{args:?}: {e:?}");
        }
        checks += 1;
    };
    check(&["--help"], None, 0, "Usage:", "");
    check(&["-h"], None, 0, "Usage:", "");
    check(&["--version"], None, 0, "globdiff ", "");
    check(&["*.js", "a.js"], None, 0, "=> agree", "");
    check(&["**/*.js", "a.js"], None, 1, "no     fnmatch", "");
    check(&["-d", "minimatch10,picomatch4,bash,gitignore", "**/*.js", "a.js"], None, 0, "=> agree", "");
    check(&["compare", "a/**", "a"], None, 1, "=> DIFFER", "");
    check(&["x[!a]", "xa"], None, 1, "=> DIFFER", "");
    check(&["-d", "minimatch10,picomatch4,picomatch2", "--posix", "x[!a]", "xa"], None, 0, "=> agree", "");
    check(&["match", "-d", "gopath", "a*[", "b"], None, 1, "throws\tb\tgo: syntax error", "");
    check(&["match", "-d", "gofilepath", "a*[", "b"], None, 1, "no\tb", "");
    check(&["match", "-d", "pathlib312", "*.py", "a/b.py"], None, 0, "yes\ta/b.py", "");
    check(&["match", "-d", "fullmatch", "*.py", "a/b.py"], None, 1, "no\ta/b.py", "");
    check(
        &["list", "-d", "dockerignore", "-p", "*", "-p", "!README.md", "README.md", "a.txt"],
        None,
        1,
        "no\tREADME.md\tline 2: !README.md",
        "",
    );
    check(&["match", "-d", "gitignore", "*.js", "a.js", "src/b.js"], None, 0, "yes\tsrc/b.js", "");
    check(&["match", "-d", "minimatch10", "*.js", "a.js", "src/b.js"], None, 1, "no\tsrc/b.js", "");
    check(&["match", "-d", "minimatch10", "[[:alpha:]]#", "a#"], None, 1, "", "");
    check(&["match", "-d", "bash", "@(a|b)", "a"], None, 2, "n/a", "");
    check(&["match", "-d", "gitignore", "--stdin", "*.js"], Some("a.js\nb.js\n"), 0, "yes\tb.js", "");
    check(&["list", "-d", "gitignore", "-p", "*.js", "-p", "!b/*.js", "a.js", "b/c.js"], None, 1, "line 2: !b/*.js", "");
    // An excluded parent directory decides: git never looks inside it, so
    // the `!` line cannot re-include the file (this used to panic).
    check(
        &["list", "-d", "gitignore", "-p", "build/", "-p", "!build/keep.js", "build/keep.js"],
        None,
        0,
        "yes\tbuild/keep.js\tparent directory build/ excluded by line 1: build/",
        "",
    );
    check(
        &["list", "-d", "gitignore", "--json", "-p", "build/", "-p", "!build/keep.js", "build/keep.js"],
        None,
        0,
        "\"line\":1,\"pattern\":\"build/\",\"excluded_parent\":\"build\",\"excluded_parent_line\":1}",
        "",
    );
    check(&["list", "-d", "gitignore", "-p", "build/*", "-p", "!build/keep.js", "build/keep.js"], None, 1, "no\tbuild/keep.js\tline 2: !build/keep.js", "");
    check(&["*.js"], Some("a.js\nb.js\r\n\n"), 0, "b.js", "");
    check(&["*.js"], Some(""), 2, "", "missing PATH");
    check(&["match", "-d", "gitignore", "--json", "*.js", "a.js"], None, 0, "{\"input\":\"a.js\",\"ok\":true,", "");
    check(&["list", "-d", "gitignore", "--json", "-p", "*.js", "b.ts"], None, 1, "{\"input\":\"b.ts\",\"ok\":false,", "");
    check(&["dialects"], None, 0, "picomatch403", "");
    check(&["dialects", "--json"], None, 0, "\"id\":\"editorconfig\"", "");
    // GitHub Actions filters: `**/` may match nothing before the name, so
    // `**/README.md` matches `xREADME.md` (recorded on github.com).
    check(&["match", "-d", "gha", "**/README.md", "xREADME.md", "docs/README.md"], None, 0, "yes\txREADME.md", "");
    check(&["match", "-d", "gha", "a/***", "a/b"], None, 1, "throws\ta/b\tGitHub refuses the workflow", "");
    check(&["match", "-d", "gha", "\\pL", "x"], None, 2, "n/a", "");
    check(&["list", "-d", "gha", "-p", "*.md", "-p", "!README.md", "hello.md", "README.md"], None, 1, "no\tREADME.md\tline 2: !README.md", "");
    check(
        &["list", "-d", "gha", "--filter", "paths", "-p", "sub-project/**", "-p", "!sub-project/docs/**", "sub-project/docs/readme.md"],
        None,
        1,
        "=> does not run (paths)",
        "",
    );
    check(&["list", "-d", "gha", "--filter", "paths-ignore", "-p", "docs/**", "docs/a.md", "src/b.rs"], None, 0, "not ignored\tsrc/b.rs\n=> runs (paths-ignore)", "");
    check(
        &["list", "-d", "gha", "--filter", "branches", "--json", "-p", "releases/**", "-p", "!releases/**-alpha", "releases/10"],
        None,
        0,
        "{\"input\":\"releases/10\",\"ok\":true,\"filter\":\"branches\",\"runs\":true}",
        "",
    );
    check(&["list", "-d", "gha", "--filter", "paths", "--json", "-p", "docs/**", "a", "docs/b"], None, 0, "{\"input\":[\"a\",\"docs/b\"],\"ok\":true,", "");
    check(&["list", "-d", "gitignore", "--filter", "paths", "-p", "a", "a"], None, 2, "", "--filter needs -d gha");
    check(&["list", "-d", "gha", "--filter", "nope", "-p", "a", "a"], None, 2, "", "unknown filter 'nope'");
    // CODEOWNERS: GitHub's syntax check refuses `[`; a line without owners
    // unowns what an earlier line gave an owner.
    check(&["match", "-d", "codeowners", "docs/*", "docs/a.md", "docs/x/a.md"], None, 1, "no\tdocs/x/a.md", "");
    check(&["match", "-d", "codeowners", "[ab]", "a"], None, 1, "throws", "");
    check(&["list", "-d", "codeowners", "-p", "/apps/ @octocat", "-p", "/apps/github", "apps/github/x"], None, 1, "no\tapps/github/x\tline 2: /apps/github", "");
    check(&["--bogus"], None, 2, "", "unknown option '--bogus'");
    check(&["match", "-d", "nope", "x", "y"], None, 2, "", "unknown dialect 'nope'");
    check(&["match", "x"], None, 2, "", "missing -d DIALECT");
    check(&["compare"], None, 2, "", "missing PATTERN");
    let (c, o, _) = run(&["--json", "--nocase", "*", ".env", "a"], None);
    assert_eq!(c, 1);
    let lines: Vec<&str> = o.lines().collect();
    assert_eq!(lines.len(), 2, "{o}");
    assert!(lines.iter().all(|l| l.starts_with('{') && l.ends_with('}') && l.contains("\"nocase\":true")), "{o}");
    assert!(lines[0].starts_with("{\"input\":\".env\",\"ok\":false,"), "{o}");
    checks += 1;
    println!("cli: {checks} checks of exit codes, errors and JSON lines");
}
