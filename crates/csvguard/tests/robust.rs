//! No input makes csvguard panic, and its cost grows linearly with the input.
mod support;

use csvguard::{Dialect, FormatOptions, Profile, Report, Summary, check, format, lint, lint_summary, parse};
use std::time::Instant;
use support::corpus::Rng;

#[test]
fn random_bytes_never_panic() {
    let mut r = Rng::new(0xBAD);
    let pieces: &[&[u8]] = &[
        b"a",
        b",",
        b"\"",
        b"\r",
        b"\n",
        b"\r\n",
        b" ",
        b"\\",
        b"\0",
        b"\xff",
        b"\xef\xbb\xbf",
        "é".as_bytes(),
        b";",
        b"\t",
    ];
    for _ in 0..20_000 {
        let mut src = Vec::new();
        for _ in 0..r.below(40) {
            src.extend_from_slice(r.pick(pieces));
        }
        let doc = parse(&src);
        assert_eq!(doc.to_bytes(), src);
        for strict in [false, true] {
            let v = check(&src, Profile { strict });
            let report = lint(&src, Profile { strict });
            assert_eq!(report.violations, v);
            assert_eq!(lint_summary(&src, Profile { strict }), summary(&report), "{:?}", String::from_utf8_lossy(&src));
            if v.is_empty() {
                assert!(report.disagreeing().next().is_none(), "{:?}", String::from_utf8_lossy(&src));
            }
            if let Ok(out) = format(doc.rows(), FormatOptions { strict, ..FormatOptions::default() }) {
                assert!(check(&out, Profile { strict }).is_empty());
            }
        }
    }
    println!(
        "robustness: 20000 random inputs, no panic, verbatim, lint == check == lint_summary, format output portable"
    );
}

/// What `lint_summary` must return, computed from the full report.
fn summary(r: &Report) -> Summary {
    Summary {
        violations: r.violations.clone(),
        utf8: !r.readers.is_empty(),
        rows: r.table.len(),
        width: r.table.iter().map(Vec::len).max().unwrap_or(0),
        readers: r.readers.iter().map(|x| (x.dialect, x.difference.clone())).collect(),
    }
}

#[test]
fn lint_summary_matches_lint_on_the_corpus() {
    // every 16th document of each corpus family, both profiles (the random inputs above
    // are all checked): the summary is the report without the readings
    let mut docs = 0;
    for f in support::corpus::families() {
        for doc in f.docs.iter().step_by(16) {
            for strict in [false, true] {
                let p = Profile { strict };
                assert_eq!(lint_summary(doc.as_bytes(), p), summary(&lint(doc.as_bytes(), p)), "{doc:?}");
            }
            docs += 1;
        }
    }
    println!("lint summary: equals lint on {docs} corpus documents (every 16th) x 2 profiles");
}

fn big(rows: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..rows {
        out.extend_from_slice(format!("{i},\"name, {i}\",\"a \"\"quote\"\"\nand a line\",x{i}\n").as_bytes());
    }
    out
}

fn time<F: FnMut()>(mut f: F) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64()
}

#[test]
fn linear_time() {
    let small = big(20_000);
    let large = big(160_000);
    let mut ratios = Vec::new();
    for (name, f) in [
        ("parse", &(|s: &[u8]| drop(parse(s))) as &dyn Fn(&[u8])),
        ("check", &|s: &[u8]| drop(check(s, Profile::default()))),
        ("python model", &|s: &[u8]| drop(Dialect::Python.read(std::str::from_utf8(s).unwrap()))),
    ] {
        let a = (0..3).map(|_| time(|| f(&small))).fold(f64::MAX, f64::min);
        let b = (0..3).map(|_| time(|| f(&large))).fold(f64::MAX, f64::min);
        ratios.push(format!("{name} x{:.1}", b / a));
        assert!(b / a < 8.0 * 3.0, "{name}: 8x the input took {:.1}x the time", b / a);
    }
    let mb = large.len() as f64 / 1e6;
    let t = (0..3).map(|_| time(|| drop(parse(&large)))).fold(f64::MAX, f64::min);
    println!("linear time: 8x the input costs {} (parse {:.0} MB/s)", ratios.join(", "), mb / t);
}

/// A document of one line: `unit` again and again.
fn one_line(unit: &str, bytes: usize) -> Vec<u8> {
    unit.repeat(bytes / unit.len()).into_bytes()
}

#[test]
fn linear_time_on_one_long_line() {
    // What used to take the square of the size, each on a line without a line break:
    // quoted fields (the papaparse model looked for the next line break to the end of the
    // input after every field), a problem at every field (the reader and the check counted
    // the line's characters from its start for each), and plain fields for comparison.
    let shapes: &[(&str, &str)] =
        &[("quoted fields", "\"a\"\"b\","), ("a problem at every field", ",\";"), ("plain fields", "ab,")];
    let all = |s: &[u8]| Dialect::ALL.iter().for_each(|d| drop(d.read(std::str::from_utf8(s).unwrap())));
    let mut report = Vec::new();
    for &(shape, unit) in shapes {
        let small = one_line(unit, 1 << 18);
        let large = one_line(unit, 1 << 21);
        for (name, f) in [
            ("parse", &(|s: &[u8]| drop(parse(s))) as &dyn Fn(&[u8])),
            ("check", &|s: &[u8]| drop(check(s, Profile { strict: true }))),
            ("the eight models", &all),
            ("lint_summary", &|s: &[u8]| drop(lint_summary(s, Profile::default()))),
        ] {
            let a = (0..3).map(|_| time(|| f(&small))).fold(f64::MAX, f64::min);
            let b = (0..3).map(|_| time(|| f(&large))).fold(f64::MAX, f64::min);
            // 8x the input. The square would be 64x; three times linear leaves room for
            // the allocator and the caches, and for a timer that is coarse on a small run.
            assert!(
                b / a.max(1e-4) < 8.0 * 3.0,
                "{shape}, {name}: 8x the input took {:.1}x the time ({a:.4} s, {b:.4} s)",
                b / a
            );
            if name == "lint_summary" {
                report.push(format!("{shape} {:.2} s", b));
            }
        }
    }
    println!(
        "linear time: one line of 2 MiB, lint_summary: {} (8x the input costs under 24x for parse, check, the models and lint)",
        report.join(", ")
    );
}
