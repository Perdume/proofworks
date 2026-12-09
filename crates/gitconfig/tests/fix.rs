//! `fix`: repairs change exactly what they say, git then reads the repaired
//! entries as meant and every other entry as before, and lint confirms each
//! repair.

mod common;

use common::*;
use gitconfig::fix::{Fix, apply, fixes};
use gitconfig::lint::{Hazard, Severity, lint};

fn fixed(input: &str) -> String {
    let f = fixes(input.as_bytes()).unwrap();
    String::from_utf8(apply(input.as_bytes(), &f)).unwrap()
}

#[test]
fn examples() {
    let cases: &[(&str, &str)] = &[
        // A misspelt name, the value and spacing kept.
        (
            "[user]\n  mail=me@example.com\n",
            "[user]\n  email=me@example.com\n",
        ),
        (
            "[Core]\n\tAutoCRFL = input\r\n",
            "[Core]\n\tautocrlf = input\r\n",
        ),
        (
            "[commit]\n\tgpgsing = true\n",
            "[commit]\n\tgpgSign = true\n",
        ),
        (
            "[remote \"origin\"]\n\tulr = https://example.com/r.git\n",
            "[remote \"origin\"]\n\turl = https://example.com/r.git\n",
        ),
        // A misspelt word; a comment after it is kept, a value that needs
        // quotes gets them.
        (
            "[push]\n\tdefault = currnet # see docs\n",
            "[push]\n\tdefault = current # see docs\n",
        ),
        (
            "[push]\n\tdefault = \"currnet\";x\n",
            "[push]\n\tdefault = current ;x\n",
        ),
        ("[gpg]\n\tformat = SSH\r\n", "[gpg]\n\tformat = ssh\r\n"),
        ("[core]\n\tbare = flase\n", "[core]\n\tbare = false\n"),
        (
            "[merge]\n\tconflictStyle = zdiff\n",
            "[merge]\n\tconflictStyle = zdiff3\n",
        ),
        // A refspec with one repair.
        (
            "[remote \"o\"]\n\tfetch = +refs/heads/*:refs/remotes/o\n",
            "[remote \"o\"]\n\tfetch = +refs/heads/*:refs/remotes/o/*\n",
        ),
        // Colors.
        (
            "[color \"diff\"]\n\tmeta = \"bold #fa0\"\n",
            "[color \"diff\"]\n\tmeta = \"bold #ffaa00\"\n",
        ),
        (
            "[color \"diff\"]\n\tmeta = #ff0000\n",
            "[color \"diff\"]\n\tmeta = \"#ff0000\"\n",
        ),
        (
            "[color \"diff\"]\n\tmeta = bold   #ff0000  \n",
            "[color \"diff\"]\n\tmeta = \"bold #ff0000\"  \n",
        ),
        // An alias git may not run as written.
        (
            "[alias]\n\tlg = --no-pager log --oneline\n",
            "[alias]\n\tlg = !git --no-pager log --oneline\n",
        ),
    ];
    for (input, want) in cases {
        assert_eq!(&fixed(input), want, "{input:?}");
    }
}

#[test]
fn left_alone() {
    // Config quotes are not the alias's: git runs `log a b` either way.
    assert_eq!(
        fixed("[alias]\n\tlg = --no-pager log \"a b\"\n"),
        "[alias]\n\tlg = !git --no-pager log a b\n"
    );
    for input in [
        // The suggestion is in another section or subsection: renaming the
        // header would move other keys.
        "[usr]\n\temail = y\n",
        "[color \"Diff\"]\n\tmeta = red\n",
        // The key is set already: the rename would change the value git uses.
        "[core]\n\teditor = nano\n\teditr = vim\n",
        // No word is close, or no value.
        "[push]\n\tdefault = sideways\n",
        "[user]\n\tname\n",
        // Continued over two lines.
        "[push]\n\tdefault = curr\\\nnet\n",
        // A shell would read the alias differently.
        "[alias]\n\tlg = --no-pager log $x\n",
        "[alias]\n\tlg = --no-pager log \\\"a b\\\"\n",
        // The failing alias is another one.
        "[alias]\n\ta = lg\n\tlg = --no-pager log $x\n",
        // A comment that is more than a color.
        "[color \"diff\"]\n\tmeta = bold #ff0000 important\n",
        // Fine as it is.
        "[user]\n\temail = me@example.com\n[color \"diff\"]\n\tmeta = \"#ff0000\"\n",
    ] {
        assert_eq!(fixed(input), input, "{input:?}");
    }
    // Git cannot read it.
    assert!(fixes(b"[broken\n").is_err());
}

/// A config whose entries lint finds fault with, many of them fixable,
/// in varied spelling.
fn faulty_doc(r: &mut Rng) -> Vec<u8> {
    const SECTIONS: &[(&str, &[&str])] = &[
        (
            "[user]",
            &[
                "mail = me@example.com",
                "email = me@example.com",
                "nmae = Me",
                "name = Me",
            ],
        ),
        (
            "[Core]",
            &[
                "autocrfl = input",
                "AutoCRLF = ture",
                "bare = flase",
                "editr = vim",
                "editor = nano",
            ],
        ),
        (
            "[push]",
            &[
                "default = currnet",
                "default = Current",
                "default = simpel",
                "default = sideways",
            ],
        ),
        (
            "[gpg]",
            &["format = SSH", "format = opnpgp", "format = x509"],
        ),
        (
            "[merge]",
            &[
                "conflictStyle = zdiff",
                "conflictstyle = diff3",
                "tool = vimdif",
            ],
        ),
        (
            "[color \"diff\"]",
            &[
                "meta = #abc",
                "meta = \"#abc\"",
                "frag = bold #fa0",
                "old = \"red #123\"",
                "new = #ff0000",
                "commit = blue   #00ff00",
                "whitespace = #12",
            ],
        ),
        (
            "[remote \"o\"]",
            &[
                "url = https://example.com/r.git",
                "ulr = x",
                "fetch = +refs/heads/*:refs/remotes/o",
                "fetch = refs/heads/main:refs/remotes/o/main",
            ],
        ),
        (
            "[alias]",
            &[
                "lg = --no-pager log",
                "st = --paginate status",
                "x = -c a=b log",
                "y = --git-dir=. status",
                "z = --no-pager log $y",
                "a = lg",
                "lg = !git log",
            ],
        ),
    ];
    let mut out = Vec::new();
    let eol: &[u8] = if r.chance(20) { b"\r\n" } else { b"\n" };
    for _ in 0..1 + r.below(6) {
        let (header, lines) = r.pick(SECTIONS);
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(eol);
        for _ in 0..1 + r.below(4) {
            let line = *r.pick(lines);
            out.extend_from_slice([&b"\t"[..], b"  ", b""][r.below(3)]);
            let (k, v) = line.split_once(" = ").unwrap();
            out.extend_from_slice(k.as_bytes());
            out.extend_from_slice([&b" = "[..], b"=", b" =  "][r.below(3)]);
            if r.chance(15) && !v.contains('"') && !v.contains('#') {
                out.push(b'"');
                out.extend_from_slice(v.as_bytes());
                out.push(b'"');
            } else {
                out.extend_from_slice(v.as_bytes());
            }
            match r.below(6) {
                0 => out.extend_from_slice(b" # note"),
                1 => out.extend_from_slice(b";x"),
                2 => out.extend_from_slice(b"  "),
                _ => {}
            }
            out.extend_from_slice(eol);
        }
    }
    out
}

/// What git reads, entry by entry: key and value.
fn read(doc: &[u8]) -> Vec<(Vec<u8>, Option<Vec<u8>>, usize)> {
    let cfg = gitconfig::parse(doc).unwrap();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(
            doc.iter()
                .enumerate()
                .filter(|(_, c)| **c == b'\n')
                .map(|(i, _)| i + 1),
        )
        .collect();
    cfg.entries()
        .iter()
        .map(|e| {
            (
                e.key().to_vec(),
                e.value().map(<[u8]>::to_vec),
                starts.partition_point(|&s| s <= e.span().start),
            )
        })
        .collect()
}

/// For random faulty configs, and mutated and generated ones: the repairs
/// do not overlap and stay on their line; git reads every entry not
/// repaired as before; a renamed entry has the key lint suggested and the
/// same value; lint no longer reports what was repaired and reports nothing
/// new but portability notes on repaired lines; and a second run finds
/// nothing more to repair.
#[test]
fn repairs_hold() {
    let curated = curated();
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let (mut docs, mut repaired_docs) = (0usize, 0usize);
    for i in 0..40_000u64 {
        let mut r = Rng::new(0xf1c5, i);
        let doc = match r.below(4) {
            0 | 1 => faulty_doc(&mut r),
            2 => {
                let mut d = r.pick(&curated).clone();
                for _ in 0..1 + r.below(3) {
                    d = mutate(&mut r, &d);
                }
                d
            }
            _ => grammar_doc(&mut r),
        };
        let Ok(fs) = fixes(&doc) else {
            continue;
        };
        docs += 1;
        if fs.is_empty() {
            continue;
        }
        repaired_docs += 1;
        let show = String::from_utf8_lossy(&doc);
        for w in fs.windows(2) {
            assert!(w[0].range.end <= w[1].range.start, "{show:?}");
        }
        let line_of = |at: usize| 1 + doc[..at].iter().filter(|&&c| c == b'\n').count();
        for f in &fs {
            assert_eq!(line_of(f.range.start), f.line, "{show:?}");
            assert_eq!(line_of(f.range.end), f.line, "{show:?}");
            assert!(!f.replacement.contains(&b'\n'), "{show:?}");
            *counts.entry(format!("{:?}", f.hazard)).or_default() += 1;
        }
        let out = apply(&doc, &fs);
        let after = read(&out);
        let before = read(&doc);
        assert_eq!(before.len(), after.len(), "{show:?}");
        let fixed_lines: Vec<usize> = fs.iter().map(|f| f.line).collect();
        for (b, a) in before.iter().zip(&after) {
            assert_eq!(b.2, a.2, "{show:?}");
            match fs.iter().find(|f| f.line == b.2) {
                None => assert_eq!((&b.0, &b.1), (&a.0, &a.1), "{show:?}"),
                Some(Fix {
                    hazard: Hazard::UnknownKey,
                    ..
                }) => {
                    let want = gitconfig::lint::suggest(&b.0).unwrap();
                    let name = want.rsplit('.').next().unwrap().to_ascii_lowercase();
                    assert!(a.0.ends_with(format!(".{name}").as_bytes()), "{show:?}");
                    assert_eq!(b.1, a.1, "{show:?}");
                }
                Some(Fix {
                    hazard: Hazard::BadValue,
                    ..
                }) => {
                    assert_eq!(b.0, a.0, "{show:?}");
                    let v = b.1.as_deref().unwrap();
                    let want = gitconfig::lint::suggest_value(&b.0, v)
                        .map(|w| w.as_bytes().to_vec())
                        .or_else(|| gitconfig::lint::suggest_refspec(&b.0, v));
                    assert_eq!(a.1, want, "{show:?}");
                }
                Some(_) => assert_eq!(b.0, a.0, "{show:?}"),
            }
        }
        let old = lint(&doc).unwrap();
        let new = lint(&out).unwrap();
        for f in &fs {
            assert!(
                !new.iter().any(|n| n.line == f.line && n.hazard == f.hazard),
                "{:?} left on line {}: {show:?}",
                f.hazard,
                f.line
            );
        }
        for n in &new {
            assert!(
                old.contains(n)
                    || fixed_lines.contains(&n.line)
                        && n.hazard.severity() == Severity::Portability,
                "new {n:?}: {show:?}"
            );
        }
        assert_eq!(fixes(&out).unwrap(), vec![], "{show:?}");
    }
    println!(
        "fix: {docs} configs, {repaired_docs} repaired ({counts:?}); git reads every other entry as before"
    );
    for k in [
        "UnknownKey",
        "BadValue",
        "ShortHexColor",
        "CommentedHexColor",
        "BadAlias",
    ] {
        assert!(counts.get(k).copied().unwrap_or(0) > 100, "{k}: {counts:?}");
    }
}

/// Repairs take linear time: each shape runs at n and 4n entries, where
/// quadratic work takes 16 times as long.
#[test]
fn fix_linear_time() {
    type Shape = fn(usize) -> String;
    let shapes: [(&str, Shape); 5] = [
        ("misspelt keys", |n| {
            format!("[user]\n{}", "\tmail = me@example.com\n".repeat(n))
        }),
        ("misspelt words", |n| {
            format!("[push]\n{}", "\tdefault = currnet # x\n".repeat(n))
        }),
        ("colors", |n| {
            format!(
                "[color \"diff\"]\n{}",
                "\tmeta = bold #ff0000\n\tfrag = \"#abc\"\n".repeat(n / 2)
            )
        }),
        ("aliases", |n| {
            let a: String = (0..n)
                .map(|i| format!("\ta{i} = --no-pager log\n"))
                .collect();
            format!("[alias]\n{a}")
        }),
        ("alias chain to a refused alias", |n| {
            let a: String = (0..n).map(|i| format!("\ta{i} = a{}\n", i + 1)).collect();
            format!("[alias]\n{a}\ta{n} = --no-pager log\n")
        }),
    ];
    for (name, shape) in shapes {
        let time = |n: usize| {
            let doc = shape(n);
            let t = std::time::Instant::now();
            let fs = fixes(doc.as_bytes()).unwrap();
            let out = apply(doc.as_bytes(), &fs);
            (t.elapsed().as_secs_f64(), fs.len(), out.len())
        };
        let n = 15_000;
        let (small, _, _) = time(n);
        let (large, repaired, _) = time(4 * n);
        println!(
            "linear time: fix {name}: {} entries in {:.0} ms ({repaired} repairs), {:.1}x the time of a quarter",
            4 * n,
            large * 1e3,
            large / small
        );
        assert!(
            large < 10.0 * small + 0.05,
            "fix {name}: {small:.3}s -> {large:.3}s"
        );
    }
}

/// `gitconfig fix FILE`: prints each repair, writes the file (not with
/// `--dry-run`), and exits 1 while lint still finds something.
#[test]
fn cli() {
    const BIN: &str = env!("CARGO_BIN_EXE_gitconfig");
    let dir = std::env::temp_dir().join(format!("gitconfig-fix-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config");
    let text = "[user]\n\tmail = me@example.com\n[push]\n\tdefault = currnet\n";
    std::fs::write(&path, text).unwrap();
    let run = |args: &[&str]| {
        let out = std::process::Command::new(BIN)
            .arg("fix")
            .args(args)
            .arg(&path)
            .output()
            .unwrap();
        (
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
            out.status.code().unwrap(),
        )
    };
    let p = path.to_str().unwrap();
    let listed =
        format!("{p}:2: UnknownKey: 'mail' -> 'email'\n{p}:4: BadValue: 'currnet' -> 'current'\n");
    let (out, err, status) = run(&["--dry-run"]);
    assert_eq!((out.as_str(), status), (listed.as_str(), 0));
    assert_eq!(
        err,
        "fix: 2 repairs (not written: --dry-run), 0 findings left\n"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    let (out, _, status) = run(&[]);
    assert_eq!((out.as_str(), status), (listed.as_str(), 0));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "[user]\n\temail = me@example.com\n[push]\n\tdefault = current\n"
    );
    // Nothing more to do; then a finding fix cannot repair.
    let (out, _, status) = run(&[]);
    assert_eq!((out.as_str(), status), ("", 0));
    std::fs::write(&path, "[push]\n\tdefault = sideways\n").unwrap();
    let (out, err, status) = run(&[]);
    assert_eq!((out.as_str(), status), ("", 1));
    assert_eq!(
        err,
        "fix: 0 repairs, 1 finding left (gitconfig lint shows them)\n"
    );
    std::fs::write(&path, "[broken\n").unwrap();
    let (out, _, status) = run(&[]);
    assert_eq!(
        (out.as_str(), status),
        (
            format!("{p}:1: rejected by git (BadSectionHeader)\n").as_str(),
            2
        )
    );
    let _ = std::fs::remove_dir_all(&dir);
}
