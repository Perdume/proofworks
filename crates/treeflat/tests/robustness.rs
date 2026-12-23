//! Random and mutated inputs never panic and keep the report's invariants;
//! nesting past the limit is refused without running out of stack; time
//! grows linearly with the input.
mod common;

use common::{Rng, answer, answers_in, read_delimited};
use std::time::Instant;
use treeflat::{Arrays, Check, MAX_DEPTH, MAX_PER_CHECK, Options, Severity};

const TOKENS: &[&[u8]] = &[
    b"<",
    b">",
    b"&",
    b"&#",
    b"&#x",
    b"&amp;",
    b"&nbsp;",
    b"\"",
    b"'",
    b"\\",
    b"\\u",
    b"\\ud800",
    b"\\udc00",
    b"{",
    b"}",
    b"[",
    b"]",
    b":",
    b",",
    b"<![CDATA[",
    b"]]>",
    b"<!--",
    b"-->",
    b"<?",
    b"?>",
    b"<!DOCTYPE x [",
    b"\0",
    b"\xff",
    b"\xef\xbb\xbf",
    b"\xff\xfe",
    b"NaN",
    b"1e999",
    b"00",
    b"<item>",
    b"</item>",
    b"\"item\":",
    b"\r",
    b"\n",
    b"\t",
    "가".as_bytes(),
    b"\xea\xb0",
    b"</",
    b"/>",
    b"=\"",
    b"xmlns:a=\"u\"",
    b"<html>",
];

fn invariants(b: &[u8], opts: &Options) {
    let r = treeflat::read(b, opts);
    for w in r.findings.windows(2) {
        assert!(
            w[0].severity() > w[1].severity() || (w[0].severity() == w[1].severity() && w[0].line <= w[1].line),
            "findings out of order: {:?}",
            r.findings
        );
    }
    for c in Check::ALL {
        let n = r.findings.iter().filter(|f| f.check == *c).count();
        assert!(n <= MAX_PER_CHECK + 1, "{} listed {n} times", c.id());
    }
    assert_eq!(r.ok(), !r.findings.iter().any(|f| f.severity() == Severity::High));
    let t = &r.table;
    let mut names: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), t.columns.len(), "a column name twice");
    for row in &t.rows {
        assert_eq!(row.len(), t.columns.len(), "a row narrower or wider than the columns");
    }
    if opts.arrays != Arrays::Explode {
        assert_eq!(t.rows.len(), r.records);
    }
    for json in [r.to_json(), t.to_json()] {
        assert!(!json.contains('\n') && !json.contains('\u{2028}'), "JSON on more than one line");
        assert!(jsonguard::parse(json.as_bytes()).is_ok(), "not JSON: {json}");
    }
    assert_eq!(read_delimited(&t.to_tsv(), '\t').len(), t.rows.len() + 1);
    assert_eq!(read_delimited(&t.to_csv(), ',').len(), t.rows.len() + 1);
}

fn mutate(rng: &mut Rng, b: &mut Vec<u8>) {
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(b.len() as u64 + 1) as usize;
        match rng.below(6) {
            0 if !b.is_empty() => {
                let i = at.min(b.len() - 1);
                b[i] ^= 1 << rng.below(8);
            }
            1 => {
                let end = (at + rng.below(16) as usize).min(b.len());
                b.drain(at..end);
            }
            2 => {
                b.truncate(at);
            }
            3 if at < b.len() => {
                let end = (at + rng.below(64) as usize).min(b.len());
                let piece = b[at..end].to_vec();
                b.splice(at..at, piece);
            }
            _ => {
                let t = rng.pick(TOKENS);
                b.splice(at..at, t.iter().copied());
            }
        }
    }
}

#[test]
fn random_and_mutated_inputs_never_panic() {
    let n: usize = std::env::var("TREEFLAT_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(40_000);
    let mut rng = Rng(2026);
    let fixtures: Vec<Vec<u8>> =
        ["answers", "edge", "pages"].iter().flat_map(|d| answers_in(d)).map(|p| std::fs::read(p).unwrap()).collect();
    let modes = [Arrays::Index, Arrays::Join(";".to_string()), Arrays::Explode];
    for i in 0..n {
        let mut b = if i % 3 == 0 { rng.pick(&fixtures).clone() } else { answer(&mut rng).1.into_bytes() };
        if i % 4 != 0 {
            mutate(&mut rng, &mut b);
        }
        let mut opts = Options { path: None, arrays: modes[i % 3].clone() };
        if i % 17 == 0 {
            opts.path = Some(
                rng.pick(&["$", "response.body.items.item", "data[0]", "rows.row[1].x", "a\\.b", "[", "x[y]"])
                    .to_string(),
            );
        }
        invariants(&b, &opts);
    }
    println!(
        "robustness: {n} random and mutated inputs without a panic: findings ordered and capped, rows as wide as the columns, JSON on one line, TSV and CSV read back"
    );
}

#[test]
fn deep_nesting_is_refused_without_overflowing_the_stack() {
    for (name, deep) in [
        ("JSON arrays", "[".repeat(1_000_000)),
        ("JSON objects", "{\"a\":".repeat(1_000_000)),
        ("XML elements", "<a>".repeat(1_000_000)),
        ("XML elements, closed", "<a>".repeat(300_000) + &"</a>".repeat(300_000)),
    ] {
        let r = treeflat::read(deep.as_bytes(), &Options::default());
        assert!(r.findings.iter().any(|f| f.check == Check::TooDeep), "{name}: {:?}", r.findings);
    }
    // Just inside the limit: read and flattened in every mode.
    let json = format!("{}1{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
    let xml = format!("{}1{}", "<a>".repeat(MAX_DEPTH), "</a>".repeat(MAX_DEPTH));
    for doc in [json, xml] {
        for arrays in [Arrays::Index, Arrays::Join(";".into()), Arrays::Explode] {
            let r = treeflat::read(doc.as_bytes(), &Options { path: None, arrays });
            assert!(r.ok(), "{:?}", r.findings);
            assert_eq!(r.table.rows.len(), 1);
        }
    }
    println!(
        "robustness: a million levels of JSON and XML refused as too deep without a crash; {MAX_DEPTH} levels read in every mode"
    );
}

fn per_mb(build: &dyn Fn(usize) -> Vec<u8>, opts: &Options, small: usize, big: usize) -> (f64, f64) {
    let time = |b: &[u8]| {
        let mut best = f64::MAX;
        for _ in 0..3 {
            let t = Instant::now();
            let r = treeflat::read(b, opts);
            std::hint::black_box(&r);
            best = best.min(t.elapsed().as_secs_f64());
        }
        best
    };
    let (a, b) = (build(small), build(big));
    (time(&a) / (a.len() as f64 / 1e6), time(&b) / (b.len() as f64 / 1e6))
}

#[test]
fn time_is_linear_in_the_input() {
    // Sizes past the caches, best of three, and a generous bound: a runner
    // that is busy for a moment must not fail the gate.
    let records_json = |n: usize| {
        let mut s = String::from("{\"response\":{\"header\":{\"resultCode\":\"00\"},\"body\":{\"items\":{\"item\":[");
        let mut i = 0u64;
        while s.len() < n {
            s.push_str(&format!(
                "{{\"baseDate\":\"20250115\",\"fcstValue\":\"강수없음\",\"nx\":{},\"amt\":\"    82,500\",\"memo\":\"a\\\"b\\u00e9\"}},",
                i % 997
            ));
            i += 1;
        }
        s.push_str("{}]},\"totalCount\":1}}}");
        s.into_bytes()
    };
    let records_xml = |n: usize| {
        let mut s = String::from("<response><header><resultCode>00</resultCode></header><body><items>");
        while s.len() < n {
            s.push_str("<item><baseDate>20250115</baseDate><fcstValue>강수없음</fcstValue><nx>60</nx><amt unit=\"만원\">    82,500</amt></item>\n");
        }
        s.push_str("</items></body></response>");
        s.into_bytes()
    };
    let long_string = |n: usize| {
        let mut s = String::from("[{\"memo\":\"");
        while s.len() < n {
            s.push_str("가나다\\n\\\"&<>\\u00e9 ");
        }
        s.push_str("\"}]");
        s.into_bytes()
    };
    let wide_object = |n: usize| {
        let mut s = String::from("{\"meta\":{");
        let mut i = 0u64;
        while s.len() < n {
            s.push_str(&format!("\"k{i:08}\":{i},"));
            i += 1;
        }
        s.push_str("\"k\":0},\"data\":[{\"a\":1}]}");
        s.into_bytes()
    };
    let many_names = |n: usize| {
        let mut s = String::from("<response><header>");
        let mut i = 0u64;
        while s.len() < n {
            s.push_str(&format!("<f{i:08}>{i}</f{i:08}>"));
            i += 1;
        }
        s.push_str("</header><body><items><item><a>1</a></item></items></body></response>");
        s.into_bytes()
    };
    let entities = |n: usize| {
        let mut s = String::from("<rows><row><memo>");
        while s.len() < n {
            s.push_str("&amp;&#xAC00;&lt;&#44032;a&gt;");
        }
        s.push_str("</memo></row></rows>");
        s.into_bytes()
    };
    let explode = |n: usize| {
        let mut s = String::from("[");
        while s.len() < n {
            s.push_str("{\"id\":\"A1\",\"tags\":[\"x\",\"y\",\"z\"],\"menus\":[{\"n\":\"a\",\"p\":1},{\"n\":\"b\",\"p\":2},{\"n\":\"c\",\"p\":3}]},");
        }
        s.push_str("{}]");
        s.into_bytes()
    };
    // Arrays everywhere: every one is a candidate for the record list.
    let wide_arrays = |n: usize| {
        let mut s = String::from("{");
        let mut i = 0u64;
        while s.len() < n {
            s.push_str(&format!("\"k{i:08}\":[{i},{{\"a\":1}}],"));
            i += 1;
        }
        s.push_str("\"k\":[]}");
        s.into_bytes()
    };
    // Keys with dots that make the same column as nested keys.
    let same_columns = |n: usize| {
        let mut s = String::from("[{");
        let mut i = 0u64;
        while s.len() < n {
            s.push_str(&format!("\"k{i:08}.x\":1,\"k{i:08}\":{{\"x\":2}},"));
            i += 1;
        }
        s.push_str("\"k\":0}]");
        s.into_bytes()
    };
    // Two wide elements joined key by key.
    let join_wide = |n: usize| {
        let mut one = String::from("{");
        let mut i = 0u64;
        while one.len() < n / 2 {
            one.push_str(&format!("\"k{i:08}\":{i},"));
            i += 1;
        }
        one.push_str("\"k\":0}");
        format!("[{{\"a\":[{one},{one}]}}]").into_bytes()
    };
    // Elements with a key each: joining would be mostly empty parts.
    let join_sparse = |n: usize| {
        let mut s = String::from("[{\"a\":[");
        let mut i = 0u64;
        while s.len() < n {
            s.push_str(&format!("{{\"k{i:08}\":{i}}},"));
            i += 1;
        }
        s.push_str("{}]}]");
        s.into_bytes()
    };
    let index = Options::default();
    let exploding = Options { path: None, arrays: Arrays::Explode };
    let joining = Options { path: None, arrays: Arrays::Join(";".to_string()) };
    let mut worst: f64 = 0.0;
    for (name, f, opts) in [
        ("JSON records", &records_json as &dyn Fn(usize) -> Vec<u8>, &index),
        ("XML records", &records_xml, &index),
        ("one long string", &long_string, &index),
        ("wide object", &wide_object, &index),
        ("wide object of arrays", &wide_arrays, &index),
        ("same columns", &same_columns, &index),
        ("many element names", &many_names, &index),
        ("entities", &entities, &index),
        ("explode", &explode, &exploding),
        ("join wide elements", &join_wide, &joining),
        ("join sparse elements", &join_sparse, &joining),
    ] {
        let (small, big) = per_mb(f, opts, 2 << 20, 16 << 20);
        let ratio = big / small;
        worst = worst.max(ratio);
        println!(
            "linear time: {name}: {:.1} ms/MB at 2 MB, {:.1} ms/MB at 16 MB ({ratio:.2}x)",
            small * 1e3,
            big * 1e3
        );
        assert!(ratio < 3.0, "{name}: {ratio:.2}x per MB at 8 times the size");
    }
    println!("linear time: 16 MB inputs cost at most {worst:.2}x per MB of 2 MB ones");
}
