//! No panics on any input, linear time, and the documented corner cases of
//! git's grammar as plain assertions.

mod common;

use common::*;
use gitconfig::edit::{self, ValuePattern};
use gitconfig::{Dialect, Reason, parse_with};

#[test]
fn no_panic_on_mutated_and_random_input() {
    let curated = curated();
    let mut n = 0usize;
    for i in 0..300_000u64 {
        let mut r = Rng::new(0x5eed, i);
        let doc = match r.below(3) {
            0 => {
                let src = r.pick(&curated).clone();
                let mut d = src;
                for _ in 0..1 + r.below(6) {
                    d = mutate(&mut r, &d);
                }
                d
            }
            1 => grammar_doc(&mut r),
            _ => (0..r.below(64)).map(|_| r.next() as u8).collect(),
        };
        for d in [Dialect::Git244, Dialect::Git245] {
            let _ = gitconfig::list(&doc, d, true);
        }
        if let Ok(cfg) = parse_with(&doc, DIALECT) {
            let _ = cfg.to_canonical();
            let _ = gitconfig::lint::lint(&doc);
        }
        if i % 4 == 0 {
            let key = ["a.b", "core.bare", "Core.x.Y", "s.k"][r.below(4)];
            let _ = edit::set(Some(&doc), key, b"v");
            let _ = edit::unset_all(Some(&doc), key, ValuePattern::Any);
            let _ = edit::remove_section(Some(&doc), "a");
            let _ = edit::rename_section(Some(&doc), "core", "x.y");
            let _ = edit::remove_section_parsed(Some(&doc), "a");
            let _ = edit::rename_section_parsed(Some(&doc), "core", "x.y");
        }
        n += 1;
    }
    println!(
        "robustness: {n} mutated/random inputs through parse, list, lint and edits without a panic"
    );
}

#[test]
fn linear_time() {
    // 4 MiB of each of the shapes that could go quadratic: one huge
    // continued value, many entries in one section, many sections.
    let mut long_value = b"[a]\n\tb = x".to_vec();
    for _ in 0..(1 << 20) {
        long_value.extend_from_slice(b"\\\nyz");
    }
    long_value.push(b'\n');
    let mut many_entries = b"[a]\n".to_vec();
    while many_entries.len() < 4 << 20 {
        many_entries.extend_from_slice(b"\tkey = value ; comment\n");
    }
    let mut many_sections = Vec::new();
    while many_sections.len() < 4 << 20 {
        many_sections.extend_from_slice(b"[s \"sub\"]\n\tk = v\n");
    }
    for (name, doc) in [
        ("continued value", &long_value),
        ("entries", &many_entries),
        ("sections", &many_sections),
    ] {
        let t = std::time::Instant::now();
        let cfg = parse_with(doc, Dialect::Git245).unwrap();
        let parse = t.elapsed();
        let t = std::time::Instant::now();
        let out = edit::set(Some(doc), "a.new", b"1").unwrap();
        let set = t.elapsed();
        assert!(out.len() > doc.len());
        let mb = doc.len() as f64 / 1048576.0;
        println!(
            "linear time: {name}: {:.1} MiB, {} entries, parse {:.0} MiB/s, set {:.0} MiB/s",
            mb,
            cfg.entries().len(),
            mb / parse.as_secs_f64(),
            mb / set.as_secs_f64()
        );
        assert!(
            parse.as_secs_f64() < 2.0 && set.as_secs_f64() < 4.0,
            "{name} too slow"
        );
    }
}

/// lint takes linear time in the number of entries for the shapes that
/// went quadratic: many insteadOf rules under one base or one section
/// each, rules shadowed by an earlier base, and long alias chains (to a
/// command, to an alias git refuses, into a loop). Each runs at n and 4n
/// entries: quadratic work takes 16 times as long, linear 4.
#[test]
fn lint_linear_time() {
    type Shape = fn(usize) -> String;
    let shapes: [(&str, Shape); 7] = [
        ("insteadOf under one base", |n| {
            let rules: String = (0..n).map(|i| format!("\tinsteadOf = x{i}\n")).collect();
            format!("[url \"https://e.example/\"]\n{rules}")
        }),
        ("insteadOf, a base each", |n| {
            (0..n)
                .map(|i| format!("[url \"https://e{i}.example/\"]\n\tinsteadOf = x{i}\n"))
                .collect()
        }),
        ("insteadOf shadowed", |n| {
            (0..n)
                .map(|i| {
                    format!(
                        "[url \"https://b{}.example/\"]\n\tinsteadOf = x{}\n",
                        i % 2,
                        i / 2
                    )
                })
                .collect()
        }),
        ("aliases git refuses", |n| {
            let a: String = (0..n).map(|i| format!("\ta{i} = -P log\n")).collect();
            format!("[alias]\n{a}")
        }),
        ("alias chain to a command", |n| {
            let a: String = (0..n).map(|i| format!("\ta{i} = a{}\n", i + 1)).collect();
            format!("[alias]\n{a}\ta{n} = log\n")
        }),
        ("alias chain to a refused alias", |n| {
            let a: String = (0..n).map(|i| format!("\ta{i} = a{}\n", i + 1)).collect();
            format!("[alias]\n{a}\ta{n} = -P log\n")
        }),
        ("alias chain into a loop", |n| {
            let a: String = (0..n).map(|i| format!("\ta{i} = a{}\n", i + 1)).collect();
            format!("[alias]\n{a}\ta{n} = a{}\n", n / 2)
        }),
    ];
    for (name, shape) in shapes {
        let time = |n: usize| {
            let doc = shape(n);
            let t = std::time::Instant::now();
            let found = gitconfig::lint::lint(doc.as_bytes()).unwrap().len();
            // What the CLI explains for every BadAlias.
            let cfg = gitconfig::parse(doc.as_bytes()).unwrap();
            let aliases: Vec<&[u8]> = cfg
                .entries()
                .iter()
                .filter(|e| e.section() == b"alias")
                .map(|e| e.name())
                .collect();
            let last: std::collections::BTreeMap<Vec<u8>, Option<&[u8]>> = cfg
                .entries()
                .iter()
                .filter(|e| e.section() == b"alias")
                .map(|e| (e.name().to_ascii_lowercase(), e.value()))
                .collect();
            let lookup = |n: &[u8]| last.get(&n.to_ascii_lowercase()).copied().flatten();
            let runs = gitconfig::lint::alias_runs(lookup, &aliases, false);
            (
                t.elapsed().as_secs_f64(),
                found,
                runs.iter().flatten().count(),
            )
        };
        let n = 15_000;
        let (small, _, _) = time(n);
        let (large, found, stops) = time(4 * n);
        println!(
            "linear time: lint {name}: {} entries in {:.0} ms ({found} findings, {stops} alias stops), {:.1}x the time of a quarter",
            4 * n,
            large * 1e3,
            large / small
        );
        assert!(
            large < 10.0 * small + 0.05,
            "{name}: {small:.3}s, then {large:.3}s at 4x"
        );
    }
}

#[test]
fn documented_corners() {
    let p = |s: &[u8]| parse_with(s, Dialect::Git245);
    let old = |s: &[u8]| parse_with(s, Dialect::Git244);
    let list = |s: &[u8]| String::from_utf8(p(s).unwrap().list(false)).unwrap();

    // Line continuation joins lines without a newline (go-git keeps it).
    assert_eq!(list(b"[core]\n\tfoo = a\\\n b\n"), "core.foo=a b\n");
    // Tabs inside values: kept since 2.45, a space before.
    assert_eq!(list(b"[a]\nb = x\ty\n"), "a.b=x\ty\n");
    assert_eq!(old(b"[a]\nb = x\ty\n").unwrap().list(false), b"a.b=x y\n");
    // Section and name are case-insensitive, subsection is not, except
    // with the deprecated dotted form which lower-cases it.
    assert_eq!(
        list(b"[A \"B\"]\nC = 1\n[A.B]\nC = 2\n"),
        "a.B.c=1\na.b.c=2\n"
    );
    // Valueless variable vs empty value.
    let c = p(b"[a]\n\tb\n\tc =\n").unwrap();
    assert_eq!(c.get("a.b").unwrap().value(), None);
    assert_eq!(c.get("a.c").unwrap().value(), Some(&b""[..]));
    assert_eq!(c.get_bool("a.b"), Some(Ok(true)));
    assert_eq!(c.get_bool("a.c"), Some(Ok(false)));
    // A variable before any section is accepted.
    assert_eq!(list(b"foo = bar\n"), "foo=bar\n");
    // `[ "x"]`: empty section name with a subsection.
    assert_eq!(list(b"[ \"x\"]\na = 1\n"), ".x.a=1\n");
    // NUL ends names and values, like C strings.
    assert_eq!(p(b"[a]\nb = x\0y\n").unwrap().list(false), b"a.b=x\n");
    // Errors carry git's line number.
    let e = p(b"[a]\nb = 1\nc = \"\n").unwrap_err();
    assert_eq!((e.line(), e.reason()), (3, Reason::UnterminatedQuote));
    assert_eq!(e.entries_before().len(), 1);
    assert_eq!(
        p(b"[a]\n\tb ;c\n").unwrap_err().reason(),
        Reason::BadVariable
    );
    assert_eq!(
        p(b"\xef\xbb[a]\n").unwrap_err().reason(),
        Reason::PartialBom
    );
    // Writing quotes CR (CVE-2025-48384) and round-trips everything.
    let v = b" a;\"b\\\r\n\t#";
    let out = edit::set(None, "x.y", v).unwrap();
    assert_eq!(p(&out).unwrap().get("x.y").unwrap().value(), Some(&v[..]));
}

#[test]
fn readme_examples() {
    // README "Use" section.
    let text = b"[user]\n\tname = Ada\n[remote \"origin\"]\n\turl = git@example.com:r.git\n";
    let cfg = gitconfig::parse(text).unwrap();
    assert_eq!(cfg.get_str("user.name"), Some("Ada"));
    let edited = edit::set(
        Some(text),
        "remote.origin.url",
        b"https://example.com/r.git",
    )
    .unwrap();
    assert_eq!(
        edited,
        b"[user]\n\tname = Ada\n[remote \"origin\"]\n\turl = https://example.com/r.git\n"
    );
    let added = edit::add(
        Some(&edited),
        "remote.origin.fetch",
        b"+refs/heads/*:refs/remotes/origin/*",
    )
    .unwrap();
    assert!(added.ends_with(b"\tfetch = +refs/heads/*:refs/remotes/origin/*\n"));
    let removed = edit::unset(Some(&added), "user.name", ValuePattern::Any).unwrap();
    assert_eq!(&removed[..20], b"[remote \"origin\"]\n\tu");

    // README colors.
    use gitconfig::color::{self, Spec};
    let c = color::parse(b"bold brightred #1e1e2e").unwrap();
    assert_eq!((c.fg, c.bg), (Spec::Ansi(91), Spec::Rgb(0x1e, 0x1e, 0x2e)));
    assert_eq!(c.to_ansi(), b"\x1b[1;91;48;2;30;30;46m");
    assert!(color::parse_before_2_46(b"#f80").is_err());
    assert_eq!(color::parse(b"#f80").unwrap().fg, Spec::Rgb(0xff, 0x88, 0));
}
