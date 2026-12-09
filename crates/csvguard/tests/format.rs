//! [`csvguard::format`] against the eight reader models.
//!
//! For random tables built from awkward values (quotes, commas, line breaks, `;` `|` TAB,
//! backslashes, BOMs, NULs, non-ASCII), whenever `format` returns bytes:
//! * they pass the portable check of the requested profile;
//! * every reader model reads them as the table (exactly, under the strict profile);
//! * formatting what they parse to gives the same bytes again.
//!
//! When it refuses, the reason must hold: the named value really holds what the rule
//! forbids.
mod support;

use csvguard::{Dialect, FormatError, FormatOptions, Profile, Rule, check, format, lint, parse};
use support::corpus::{Rng, value};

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
                let profile = Profile { strict: opts.strict };
                assert!(check(&out, profile).is_empty(), "{rows:?}: {:?}", String::from_utf8_lossy(&out));
                let report = lint(&out, profile);
                assert_eq!(report.table, rows);
                for rr in &report.readers {
                    assert!(
                        rr.difference.is_none(),
                        "{rows:?} {opts:?}: {} {}",
                        rr.dialect.id(),
                        rr.difference.as_ref().unwrap()
                    );
                }
                let again = format(parse(&out).rows(), opts).unwrap();
                assert_eq!(again, out, "not canonical");
            }
            Err(e) => {
                refused += 1;
                let key = match &e {
                    FormatError::Value { rule, row, field } => {
                        let v = &rows[*row][*field];
                        let holds = match rule {
                            Rule::C01 => v.contains('\r'),
                            Rule::N01 => v.contains('\0'),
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
