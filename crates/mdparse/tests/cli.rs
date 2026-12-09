//! The command line tool.
use std::process::{Command, Stdio};

fn mdparse(args: &[&str], stdin: &str) -> (i32, String, String) {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_mdparse"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn html_modes() {
    assert_eq!(
        mdparse(&[], "# 제목\n\n*a* <b>x</b>\n"),
        (0, "<h1>제목</h1>\n<p><em>a</em> <b>x</b></p>\n".into(), String::new())
    );
    assert_eq!(mdparse(&["--safe"], "<b>x</b>\n").1, "<p><!-- raw HTML omitted -->x<!-- raw HTML omitted --></p>\n");
    assert_eq!(
        mdparse(&["--gfm"], "~~x~~ www.a.b\n").1,
        "<p><del>x</del> <a href=\"http://www.a.b\">www.a.b</a></p>\n"
    );
    assert_eq!(
        mdparse(&["--ai"], "**\"인용\"**을 $x$ <i>\n").1,
        "<p><strong>&quot;인용&quot;</strong>을 <span class=\"math inline\">\\(x\\)</span> &lt;i&gt;</p>\n"
    );
    assert_eq!(mdparse(&["--ai", "--pass-html"], "<i>\n").1, "<i>\n");
}

#[test]
fn json_runs_and_files() {
    let (code, out, _) = mdparse(&["--gfm", "--json"], "- [x] a\n");
    assert_eq!(code, 0);
    assert!(out.contains("\"task_checked\":true"), "{out}");
    assert_eq!(mdparse(&["--ai", "--runs"], "**a** `b`\n").1, "p [B|\"a\"] [|\" \"] [|code:\"b\"]\n");
    let dir = std::env::temp_dir().join(format!("mdparse-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.md");
    std::fs::write(&f, "> 인용\r\n").unwrap();
    assert_eq!(mdparse(&[f.to_str().unwrap()], "").1, "<blockquote>\n<p>인용</p>\n</blockquote>\n");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn errors() {
    let (code, _, err) = mdparse(&["--nope"], "");
    assert_eq!(code, 2);
    assert!(err.contains("unknown option '--nope'") && err.contains("Try 'mdparse --help'."));
    assert_eq!(mdparse(&["a.md", "b.md"], "").0, 2);
    let (code, _, err) = mdparse(&["/nonexistent/x.md"], "");
    assert_eq!(code, 2);
    assert!(err.contains("/nonexistent/x.md"));
    let (code, out, _) = mdparse(&["--help"], "");
    assert_eq!(code, 0);
    assert!(out.starts_with("usage: mdparse") && out.contains("exit status"));
    let (code, out, _) = mdparse(&["-V"], "");
    assert_eq!((code, out.as_str()), (0, concat!("mdparse ", env!("CARGO_PKG_VERSION"), "\n")));
    // After `--` an argument is a file name, even when it starts with `--`.
    let (code, _, err) = mdparse(&["--", "--nope"], "");
    assert!(code == 2 && err.contains("--nope:"), "{err}");
    assert_eq!(mdparse(&["--gfm", "--", "-"], "~a~\n").1, "<p><del>a</del></p>\n");
}
