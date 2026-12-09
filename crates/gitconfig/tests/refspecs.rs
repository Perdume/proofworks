//! Refspecs git cannot parse, against git itself.
//!
//! research/gitconfig/refspecs/probe.py ran `git -c remote.origin.KIND=SPEC
//! status` for every string up to 4 characters over `a * : + ^ / . @`, the
//! refspecs people write, and mutations of those, as a fetch and as a push
//! refspec, on git 2.43 and 2.52.0 (the records are identical): git dies
//! with "invalid refspec" or reads it. lint must report BadValue for
//! exactly the refspecs git died on.

use gitconfig::lint::{Hazard, lint, suggest_refspec};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/refspecs/refspecs-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/refspecs/refspecs-git-2.52.tsv"),
    ),
];

fn hex(s: &str) -> Vec<u8> {
    if s == "-" {
        return Vec::new();
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// `[remote "origin"] KIND = "SPEC"`, quoted so that blanks and `#` stay.
fn reported(kind: &str, spec: &[u8]) -> bool {
    let mut text = format!("[remote \"origin\"]\n\t{kind} = \"").into_bytes();
    for &c in spec {
        match c {
            b'"' | b'\\' => text.extend_from_slice(&[b'\\', c]),
            b'\t' => text.extend_from_slice(b"\\t"),
            _ => text.push(c),
        }
    }
    text.extend_from_slice(b"\"\n");
    lint(&text)
        .unwrap()
        .iter()
        .any(|f| f.hazard == Hazard::BadValue)
}

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, record) in RECORDS {
        let (mut total, mut died, mut repaired) = (0, 0, 0);
        for line in record.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let (kind, spec, dies) = (f[0], hex(f[1]), f[2] == "1");
            total += 1;
            died += dies as usize;
            assert_eq!(
                reported(kind, &spec),
                dies,
                "git {version}: remote.origin.{kind} = {:?}",
                String::from_utf8_lossy(&spec)
            );
            if dies {
                if let Some(r) = suggest_refspec(format!("remote.origin.{kind}").as_bytes(), &spec)
                {
                    assert!(!reported(kind, &r), "{r:?}");
                    repaired += 1;
                }
            }
        }
        summary.push(format!(
            "git {version}: lint agrees on {total} refspecs ({died} refused; a repair offered \
             for {repaired})"
        ));
    }
    println!("refspecs: {}", summary.join("; "));
}

#[test]
fn examples() {
    let fetch = |s: &str| reported("fetch", s.as_bytes());
    let push = |s: &str| reported("push", s.as_bytes());
    for ok in [
        "+refs/heads/*:refs/remotes/origin/*",
        "^refs/heads/tmp/*",
        "refs/heads/main",
        "",
        "+refs/pull/*/head:refs/remotes/origin/pr/*",
    ] {
        assert!(!fetch(ok), "{ok}");
    }
    for bad in [
        "+refs/heads/*:refs/remotes/origin",
        "+refs/heads/*",
        "refs/heads/**:refs/remotes/o/**",
        "refs/heads/a b:refs/x",
        "^refs/heads/x:refs/y",
    ] {
        assert!(fetch(bad), "{bad}");
    }
    assert!(!push(":") && !push("+:") && !push("HEAD:refs/heads/main") && !push("@"));
    // An empty destination: "do not store" in a fetch, an error in a push.
    assert!(!fetch(":") && !fetch("refs/heads/main:") && push("refs/heads/main:"));
    assert_eq!(
        suggest_refspec(b"remote.origin.fetch", b"+refs/heads/*:refs/remotes/origin").as_deref(),
        Some(&b"+refs/heads/*:refs/remotes/origin/*"[..])
    );
    assert_eq!(
        suggest_refspec(b"remote.up.push", b"refs/heads/* : refs/heads/*").as_deref(),
        Some(&b"refs/heads/*:refs/heads/*"[..])
    );
}
