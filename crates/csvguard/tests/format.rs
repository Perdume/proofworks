//! [`csvguard::format`] against the eight reader models.
//!
//! For random tables built from awkward values (quotes, commas, line breaks, `;` `|` TAB,
//! backslashes, BOMs, NULs, non-ASCII), whenever `format` returns bytes:
//! * they pass the portable check of the requested profile;
//! * every reader model reads them as the table (exactly, under the strict profile);
//! * formatting what they parse to gives the same bytes again.
//!
//! When it refuses, the reason must hold: the named value really holds what the rule
//! forbids. The same for tables that are awkward where a data chunk of pandas starts.
mod support;

use csvguard::portable::PANDAS_CHUNK;
use csvguard::writer::needs_quotes;
use csvguard::{Dialect, FormatError, FormatOptions, Profile, Rule, check, format, lint, parse};
use std::thread;
use support::corpus::{Rng, chunk_doc, value};

/// `out`, what `format` wrote for `rows`, passes the check, is read as `rows` by every model
/// and formats to itself. `name` is the table for a message.
fn reads_back(name: &dyn std::fmt::Debug, rows: &[Vec<String>], opts: FormatOptions, out: &[u8]) {
    let profile = Profile { strict: opts.strict };
    assert_eq!(check(out, profile), [], "{name:?} {opts:?}");
    let report = lint(out, profile);
    assert!(report.table == rows, "{name:?} {opts:?}: another table");
    for rr in &report.readers {
        assert!(
            rr.difference.is_none(),
            "{name:?} {opts:?}: {} {}",
            rr.dialect.id(),
            rr.difference.as_ref().unwrap()
        );
    }
    assert!(format(parse(out).rows(), opts).unwrap() == out, "{name:?} {opts:?}: not canonical");
}

#[test]
fn formatted_tables_read_back_everywhere() {
    let mut r = Rng::new(0xF0F0);
    let (mut ok, mut refused) = (0usize, 0usize);
    let mut reasons = std::collections::BTreeMap::new();
    for i in 0..30_000 {
        let width = 1 + r.below(4);
        let rows: Vec<Vec<String>> = (0..1 + r.below(12))
            .map(|_| {
                (0..width)
                    .map(|_| {
                        let v = if r.chance(70) { value(&mut r) } else { String::from("v") };
                        // Values no portable document holds, in a quarter of the tables only.
                        if i % 4 == 0 { v } else { v.replace(['\r', '\0'], "").replace("\\\"", "\"") }
                    })
                    .collect()
            })
            .collect();
        let opts = FormatOptions { strict: i % 2 == 1, crlf: i % 3 == 0, pad: false };
        match format(&rows, opts) {
            Ok(out) => {
                ok += 1;
                reads_back(&rows, &rows, opts, &out);
            }
            Err(e) => {
                refused += 1;
                let key = match &e {
                    FormatError::Value { rule, row, field } => {
                        let v = &rows[*row][*field];
                        let holds = match rule {
                            Rule::C01 => v.contains('\r'),
                            Rule::X01 => v.contains("\\\"") || v.ends_with('\\'),
                            _ => false,
                        };
                        assert!(holds, "{e}: {v:?}");
                        rule.code().to_string()
                    }
                    FormatError::Violations(v) => {
                        assert!(
                            v.iter().all(|v| matches!(v.rule, Rule::P01 | Rule::P02 | Rule::L02)),
                            "{rows:?} {opts:?}: {e}"
                        );
                        v[0].rule.code().to_string()
                    }
                    other => panic!("{rows:?}: {other}"),
                };
                *reasons.entry(key).or_insert(0) += 1;
            }
        }
    }
    println!("format: {ok} random tables written and read back by all eight models, {refused} refused {reasons:?}");
    assert!(ok > 10_000);
}

/// Formats random table `i` of those that are awkward where a data chunk of pandas starts, and
/// returns how many values are in quotes only for that (S02); `None` if it is refused.
fn chunk_table(i: u64) -> Option<usize> {
    let doc = chunk_doc(&mut Rng::new(0xF0C4 + i));
    let text = |v: std::borrow::Cow<[u8]>| String::from_utf8(v.into_owned()).unwrap();
    let rows = parse(doc.as_bytes()).rows();
    let rows: Vec<Vec<String>> = rows.into_iter().map(|r| r.into_iter().map(text).collect()).collect();
    let strict = rows[0].len() > 1 && !doc.ends_with('\n');
    let opts = FormatOptions { strict, crlf: doc.contains("\r\n"), pad: false };
    let out = match format(&rows, opts) {
        Ok(out) => out,
        // As in the small tables: no quotes help against a line break in the first CRLF record.
        Err(FormatError::Violations(v)) if v.iter().all(|v| v.rule == Rule::L02) => return None,
        Err(e) => panic!("chunk table {i}: {e}"),
    };
    reads_back(&format_args!("chunk table {i}"), &rows, opts, &out);
    let written = parse(&out);
    let quoted = written.records.iter().flat_map(|r| &r.fields).filter(|f| {
        let v = f.value(&out);
        let blank = v.iter().all(|&b| b == b' ' || b == b'\t');
        f.quoted && !needs_quotes(&v) && !(blank && (rows[0].len() == 1 || v.is_empty()))
    });
    Some(quoted.count())
}

#[test]
fn formatted_tables_read_back_at_chunk_boundaries() {
    let part = |part: u64| (part * 16..part * 16 + 16).filter_map(chunk_table).collect::<Vec<_>>();
    let quoted: Vec<usize> = thread::scope(|s| {
        let parts: Vec<_> = (0..4).map(|i| s.spawn(move || part(i))).collect();
        parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
    });
    let (n, some) = (quoted.len(), quoted.iter().filter(|&&n| n > 0).count());
    println!("format: {n} tables read back by all eight models at chunk boundaries, {some} with quotes for that");
    assert!(n > 50 && some >= 5);

    // One line in 40,000 needs quotes: pandas would lose the first of its blanks.
    let opts = FormatOptions::default();
    let out = String::from_utf8(format(vec![["   a", "b"]; 40_000], opts).unwrap()).unwrap();
    assert_eq!(out, format!("{0}\"   a\",b\n{1}", "   a,b\n".repeat(37_449), "   a,b\n".repeat(2_550)));
    // Where PHP does not let the value be quoted, quotes before it move it.
    let mut rows = vec![vec!["   a".to_string(), "b".to_string()]; 40_000];
    rows[37_449][0] = "   C:\\".into();
    let out = format(&rows, opts).unwrap();
    reads_back(&"a path at the boundary", &rows, opts, &out);
    // A U+FEFF in the first value that quotes cannot move: refused.
    let text = "한".repeat(PANDAS_CHUNK / 3);
    let refused = format([[format!("{},ab\u{feff}", &text[3..]), "b".into()]], opts);
    assert!(matches!(refused, Err(FormatError::Violations(v)) if v[0].rule == Rule::S02));
}

#[test]
fn refusals() {
    let opts = FormatOptions::default();
    assert_eq!(format(Vec::<Vec<&str>>::new(), opts), Err(FormatError::Empty));
    assert_eq!(format([vec!["a", "b"], vec!["c"]], opts), Err(FormatError::Ragged { row: 1, got: 1, want: 2 }));
    assert_eq!(format([vec!["a", "x\r\ny"]], opts), Err(FormatError::Value { rule: Rule::C01, row: 0, field: 1 }));
    assert_eq!(format([vec!["a,\\"]], opts), Err(FormatError::Value { rule: Rule::X01, row: 0, field: 0 }));
    let strict = FormatOptions { strict: true, ..opts };
    assert!(
        matches!(format([vec!["a"], vec!["b"]], strict), Err(FormatError::Violations(v)) if v[0].rule == Rule::P02)
    );
}

#[test]
fn padding_and_quoting() {
    let pad = FormatOptions { pad: true, ..FormatOptions::default() };
    assert_eq!(format([vec!["a", "b"], vec!["c"]], pad).unwrap(), b"a,b\nc,\n");
    // A blank or empty single value is quoted, or pandas and others skip the line.
    assert_eq!(format([vec!["x"], vec![""], vec![" "]], FormatOptions::default()).unwrap(), b"x\n\"\"\n\" \"\n");
    // Strict: empty values quoted (Ruby nil), no final line break (papaparse's extra row).
    let strict = FormatOptions { strict: true, ..FormatOptions::default() };
    assert_eq!(format([vec!["a", ""], vec!["b\nc", "d\"e"]], strict).unwrap(), b"a,\"\"\n\"b\nc\",\"d\"\"e\"");
    // A trailing backslash stays unquoted when it can.
    assert_eq!(format([vec!["C:\\", "x"]], FormatOptions::default()).unwrap(), b"C:\\,x\n");
    // Values papaparse would split on get quoted.
    let out = format([vec!["a;b;c", "d"], vec!["e;f;g", "h"]], FormatOptions::default()).unwrap();
    assert_eq!(out, b"\"a;b;c\",d\n\"e;f;g\",h\n");
    for d in Dialect::ALL {
        assert_eq!(d.read(std::str::from_utf8(&out).unwrap()).table()[..2], [["a;b;c", "d"], ["e;f;g", "h"]]);
    }
}
