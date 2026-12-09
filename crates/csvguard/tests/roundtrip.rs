//! The reader keeps every byte and the writer is its inverse.
//!
//! * Every byte string of up to 8 bytes over `a , " CR LF 0xFF` (and the BOM) parses and
//!   prints back to itself, and its fields' spans tile the input.
//! * Random tables written with every [`WriteOptions`] read back as the same table, with
//!   no issue, under [`parse_strict`].
//! * The clear RFC 4180 cases of `tests/data/rfc4180.tsv` read as their expected tables.
mod support;

use csvguard::{LineBreak, WriteOptions, parse, parse_strict, write};
use support::corpus::{Rng, value};

fn all_bytes(alphabet: &[&[u8]], max: usize) -> Vec<Vec<u8>> {
    let mut out = vec![Vec::new()];
    let mut layer = vec![Vec::new()];
    for _ in 0..max {
        let mut next = Vec::new();
        for s in &layer {
            for a in alphabet {
                let mut t: Vec<u8> = s.clone();
                t.extend_from_slice(a);
                next.push(t);
            }
        }
        out.extend(next.iter().cloned());
        layer = next;
    }
    out
}

#[test]
fn every_short_input_round_trips() {
    let depth = std::env::var("CSVGUARD_DEPTH").map_or(6, |d| d.parse().unwrap()) + 2;
    let docs = all_bytes(&[b"a", b",", b"\"", b"\r", b"\n", b"\xff"], depth);
    let mut with_issues = 0;
    for src in &docs {
        let doc = parse(src);
        assert_eq!(doc.to_bytes(), *src, "{:?}", String::from_utf8_lossy(src));
        // The pieces tile the input: fields, commas between them, line breaks.
        let mut at = 0;
        for rec in &doc.records {
            assert_eq!(rec.span.start, at);
            for (k, f) in rec.fields.iter().enumerate() {
                if k > 0 {
                    assert_eq!(src[at], b',');
                    at += 1;
                }
                assert_eq!(f.span.start, at);
                at = f.span.end;
            }
            assert_eq!(rec.span.end, at);
            assert_eq!(&src[at..at + rec.line_break.as_bytes().len()], rec.line_break.as_bytes());
            at += rec.line_break.as_bytes().len();
        }
        assert_eq!(at, src.len());
        if !doc.issues.is_empty() {
            with_issues += 1;
            assert!(parse_strict(src).is_err());
            continue;
        }
        // Clean input: the writer gives back an input that reads the same.
        let rows = doc.rows();
        let lf = doc.records.iter().all(|r| r.line_break != LineBreak::CrLf);
        let opts =
            WriteOptions { line_break: if lf { LineBreak::Lf } else { LineBreak::CrLf }, ..WriteOptions::default() };
        if rows.iter().all(|r| !r.is_empty()) {
            let again = write(&rows, opts).unwrap();
            assert_eq!(parse_strict(&again).unwrap().rows(), rows, "{:?}", String::from_utf8_lossy(src));
        }
    }
    let bom = parse(b"\xef\xbb\xbfa,b\r\n");
    assert!(bom.bom);
    assert_eq!(bom.to_bytes(), b"\xef\xbb\xbfa,b\r\n");
    assert_eq!(bom.rows(), vec![vec![&b"a"[..], b"b"]]);
    println!(
        "verbatim: {} inputs of up to {depth} bytes round-trip ({} with RFC 4180 issues)",
        docs.len(),
        with_issues
    );
}

#[test]
fn written_tables_read_back() {
    let mut r = Rng::new(4180);
    let options = [
        WriteOptions::default(),
        WriteOptions { line_break: LineBreak::Lf, ..WriteOptions::default() },
        WriteOptions { final_line_break: false, ..WriteOptions::default() },
        WriteOptions { quote_all: true, ..WriteOptions::default() },
    ];
    for _ in 0..50_000 {
        let rows: Vec<Vec<String>> =
            (0..1 + r.below(6)).map(|_| (0..1 + r.below(5)).map(|_| value(&mut r)).collect()).collect();
        for opts in options {
            let out = write(&rows, opts).unwrap();
            let doc = parse_strict(&out).unwrap_or_else(|e| panic!("{rows:?} {opts:?}: {e}"));
            let back: Vec<Vec<String>> = doc
                .rows()
                .into_iter()
                .map(|r| r.into_iter().map(|v| String::from_utf8(v.into_owned()).unwrap()).collect())
                .collect();
            assert_eq!(back, rows, "{opts:?}: {:?}", String::from_utf8_lossy(&out));
            assert_eq!(doc.to_bytes(), out);
        }
    }
    println!("writer: 50000 random tables x {} option sets read back exactly by parse_strict", options.len());
}

/// `tests/data/rfc4180.tsv`: `input<TAB>expected`, with `\n \r \t \\ \"` escapes; the
/// expected table is rows split by `|` and fields by `^`, `!` for an error.
#[test]
fn rfc4180_cases() {
    let data = include_str!("data/rfc4180.tsv");
    let mut n = 0;
    for line in data.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let (input, want) = line.split_once('\t').unwrap();
        let input = unescape(input);
        let got = match parse_strict(input.as_bytes()) {
            Err(_) => "!".to_string(),
            Ok(doc) => doc
                .rows()
                .iter()
                .map(|r| r.iter().map(|v| String::from_utf8_lossy(v).into_owned()).collect::<Vec<_>>().join("^"))
                .collect::<Vec<_>>()
                .join("|"),
        };
        assert_eq!(got, unescape(want), "input {input:?}");
        n += 1;
    }
    println!("rfc4180: {n} cases read as expected");
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}
