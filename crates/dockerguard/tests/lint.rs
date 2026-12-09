//! Linter behaviour: the CANDIDATES-5 bypass regression (gate 4), one fixture
//! per rule, and agreement with what `docker run` really did.

mod common;

use dockerguard::lint::{Severity, lint};

fn codes(src: &[u8]) -> Vec<(&'static str, Severity)> {
    lint(src)
        .findings
        .iter()
        .map(|f| (f.rule.code, f.severity))
        .collect()
}

fn has(src: &[u8], code: &str) -> bool {
    lint(src).findings.iter().any(|f| f.rule.code == code)
}

#[test]
fn bypass_files_heredoc_body_is_shell_text() {
    let dir = common::corpus::crate_dir().join("corpus/bypass");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let src = std::fs::read(&p).unwrap();
        let df = dockerguard::parse(&src).unwrap();
        // buildkit: FROM, RUN, RUN(heredoc), CMD - no USER instruction anywhere.
        let kws: Vec<&str> = df
            .children
            .iter()
            .map(|n| dockerguard::resolve_command(&n.value).unwrap())
            .collect();
        assert_eq!(kws, ["from", "run", "run", "cmd"], "{}", p.display());
        assert!(!kws.contains(&"user"));
        let body = &df.children[2].heredocs[0].content;
        let hidden = body.windows(9).any(|w| w == b"USER 1000");
        let c = codes(&src);
        assert!(
            c.contains(&("DG201", Severity::Error)),
            "{}: root not reported",
            p.display()
        );
        if hidden {
            assert!(
                c.contains(&("DG101", Severity::Error)),
                "{}: phantom USER not reported",
                p.display()
            );
            let rep = lint(&src);
            let msg = &rep
                .findings
                .iter()
                .find(|f| f.rule.code == "DG201")
                .unwrap()
                .message;
            assert!(msg.contains("inside a heredoc"), "{msg}");
        } else {
            assert!(!c.iter().any(|(k, _)| *k == "DG101"));
        }
        n += 1;
    }
    assert_eq!(n, 3);
    println!("bypass regression: 3 files, USER inside heredocs never counted, root reported");
}

#[test]
fn rule_fixtures() {
    let cases: &[(&str, &[u8], bool)] = &[
        ("DG001", b"FROM a\nRUN <<EOF\nx\n", true),
        ("DG001", b"FROM a\nUSER 1000\n", false),
        (
            "DG101",
            b"FROM a\nRUN python3 <<PY\nfrom os import path\nPY\nUSER 1\n",
            true,
        ),
        ("DG101", b"FROM a\nRUN <<EOF\necho hi\nEOF\nUSER 1\n", false),
        ("DG102", b"FROM a\nRUN <<END\necho\nEND\nUSER 1\n", true),
        ("DG102", b"FROM a\nRUN <<EOF\necho\nEOF\nUSER 1\n", false),
        (
            "DG103",
            "FROM a\nENTRYPO\u{130}NT [\"/x\"]\nUSER 1\n".as_bytes(),
            true,
        ),
        ("DG103", b"FROM a\nentrypoint [\"/x\"]\nUSER 1\n", false),
        ("DG104", b"FROM a\nFROB x\nUSER 1\n", true),
        ("DG105", b"FROM a\nRUN echo a<<EOF\nUSER 1\nEOF\n", true),
        ("DG105", b"FROM a\nRUN cat <<EOF\nx\nEOF\nUSER 1\n", false),
        ("DG106", b"# escape=`\nFROM a\nRUN a `\n b\nUSER 1\n", true),
        ("DG106", b"FROM a\nRUN a \\\n b\nUSER 1\n", false),
        ("DG107", b"FROM a\n# escape=`\nUSER 1\n", true),
        ("DG107", b"FROM a\n# check=skip=all\nUSER 1\n", false),
        ("DG108", b"FROM a\nRUN a \\\n\n b\nUSER 1\n", true),
        ("DG108", b"FROM a\nRUN a \\\n# c\n b\nUSER 1\n", false),
        ("DG109", "FROM a\nENV a\u{a0}b c\nUSER 1\n".as_bytes(), true),
        (
            "DG110",
            "FROM a\nCOPY --chown=\u{e9} a b\nUSER 1\n".as_bytes(),
            true,
        ),
        ("DG110", b"FROM a\nCOPY --chown=1 a b\nUSER 1\n", false),
        ("DG111", b"FROM a\nRUN <<EOF\nx\nEOF\r\nUSER 1\n", true),
        ("DG112", b"FROM a\nRUN <<-EOF\n\tx\n\tEOF\nUSER 1\n", true),
        ("DG112", b"FROM a\nRUN <<-EOF\n\tx\nEOF\nUSER 1\n", false),
        ("DG201", b"FROM a\nRUN x\n", true),
        ("DG201", b"FROM a\nUSER 1000\n", false),
        ("DG201", b"FROM a\nUSER 00\n", true),
        ("DG201", b"FROM a\nUSER :1000\n", true),
        ("DG201", b"FROM a\nUSER \"root\"\n", true),
        ("DG201", b"FROM a AS b\nUSER 1000\nFROM a\n", true),
        ("DG201", b"FROM a AS b\nUSER 1000\nFROM b\n", false),
        ("DG201", b"FROM a AS b\nONBUILD USER 1000\nFROM b\n", false),
        ("DG201", b"FROM a\nONBUILD USER 1000\n", true),
        ("DG202", b"FROM a\nARG U=1000\nUSER $U\n", true),
    ];
    for (code, src, want) in cases {
        assert_eq!(
            has(src, code),
            *want,
            "{code} on {:?}: {:?}",
            String::from_utf8_lossy(src),
            codes(src)
        );
    }
    println!("rule fixtures: {} cases", cases.len());
}

#[test]
fn verdicts_match_docker_run() {
    let root = common::corpus::crate_dir().join("../../research/dockerguard/runtime/cases");
    let table = std::fs::read_to_string(common::corpus::crate_dir().join("tests/data/runtime.tsv"))
        .unwrap();
    let mut n = 0;
    for line in table.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let src = std::fs::read(root.join(format!("{}.Dockerfile", f[0]))).unwrap();
        let uid0 = f[1] == "0";
        assert_eq!(
            has(&src, "DG201"),
            uid0,
            "{}: docker ran it with uid {}",
            f[0],
            f[1]
        );
        n += 1;
    }
    assert_eq!(n, 12);
    println!("docker run: {n} cases, DG201 exactly when the container ran as uid 0");
}
