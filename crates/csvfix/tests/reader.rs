//! The reader equals csvguard::reader on comma input, and is the same reader for `\t` `;` `|`.

use csvfix::csv::{self, Irregular};
use csvguard::reader::{self, Problem};

fn guard(doc: &str) -> (Vec<Vec<String>>, Vec<usize>, Irregular) {
    let d = reader::parse(doc.as_bytes());
    let rows = d
        .rows()
        .into_iter()
        .map(|r| r.into_iter().map(|f| String::from_utf8(f.into_owned()).unwrap()).collect())
        .collect();
    let lines = d.records.iter().map(|r| r.line as usize).collect();
    let mut irr = Irregular::default();
    for i in &d.issues {
        match i.problem {
            Problem::QuoteInUnquoted => irr.quote_in_unquoted += 1,
            Problem::TextAfterQuote => irr.text_after_quote += 1,
            Problem::UnterminatedQuote => irr.unterminated_quote += 1,
            Problem::BareCr => irr.bare_cr += 1,
        }
    }
    (rows, lines, irr)
}

/// Every document over `alphabet` of length 0..=max.
fn each_doc(alphabet: &[&str], max: usize, mut f: impl FnMut(&str)) -> usize {
    let mut n = 0;
    let mut idx: Vec<usize> = Vec::new();
    let mut doc = String::new();
    loop {
        doc.clear();
        for &i in &idx {
            doc.push_str(alphabet[i]);
        }
        f(&doc);
        n += 1;
        // next index vector (odometer, growing in length)
        let mut k = idx.len();
        loop {
            if k == 0 {
                if idx.len() == max {
                    return n;
                }
                idx = vec![0; idx.len() + 1];
                break;
            }
            k -= 1;
            idx[k] += 1;
            if idx[k] < alphabet.len() {
                break;
            }
            idx[k] = 0;
        }
    }
}

#[test]
fn equals_csvguard_on_every_short_document() {
    let mut checked = 0;
    for (alphabet, max) in [(&["a", ",", "\"", "\n", "\r"][..], 8), (&["가", ",", "\"", "\r\n", " "][..], 6)] {
        checked += each_doc(alphabet, max, |doc| {
            let t = csv::parse(doc, b',');
            let (rows, lines, irr) = guard(doc);
            assert_eq!(t.rows, rows, "{doc:?}");
            assert_eq!(t.lines, lines, "{doc:?}");
            assert_eq!(t.irregular, irr, "{doc:?}");
        });
    }
    assert!(checked > 400_000, "{checked}");
}

#[test]
fn other_delimiters_read_the_same_records() {
    let alphabet = ["a", ",", "\"", "\n", "\r"];
    for d in *b"\t;|" {
        each_doc(&alphabet, 7, |doc| {
            let swapped = doc.replace(',', &(d as char).to_string());
            let t = csv::parse(&swapped, d);
            let base = csv::parse(doc, b',');
            let back: Vec<Vec<String>> =
                t.rows.iter().map(|r| r.iter().map(|f| f.replace(d as char, ",")).collect()).collect();
            assert_eq!(back, base.rows, "{swapped:?}");
            assert_eq!(t.lines, base.lines);
            assert_eq!(t.irregular, base.irregular);
        });
    }
}

#[test]
fn writer_round_trips() {
    let alphabet = ["a", ",", "\"", "\n", "\r", ";", ""];
    let mut rows_seen = 0;
    each_doc(&alphabet[..6], 6, |doc| {
        let t = csv::parse(doc, b',');
        for d in csv::DELIMITERS {
            for eol in ["\r\n", "\n"] {
                let mut out = String::new();
                for r in &t.rows {
                    let refs: Vec<&str> = r.iter().map(String::as_str).collect();
                    csv::write_row(&mut out, &refs, d, eol);
                }
                let back = csv::parse(&out, d);
                assert_eq!(back.rows, t.rows, "{doc:?} via {out:?}");
                assert_eq!(back.irregular, Irregular::default(), "{out:?}");
                rows_seen += t.rows.len();
            }
        }
    });
    assert!(rows_seen > 100_000);
}

#[test]
fn sniffs_the_delimiter() {
    let cases: [(&str, Option<u8>, u8); 9] = [
        ("a,b,c\n1,2,3\n", None, b','),
        ("a\tb\tc\n1\t2\t3\n", None, b'\t'),
        ("a;b;c\n1,5;2,5;3\n", None, b';'),
        ("a|b\n1|2\n", None, b'|'),
        ("one column\nno delimiters\n", None, b','),
        ("", None, b','),
        // commas inside quotes do not count
        ("\"a,b\";c\n\"1,2\";3\n", None, b';'),
        // a tab-separated file whose values contain commas
        ("이름\t주소\n김\t서울, 종로\n이\t부산, 해운대\n", None, b'\t'),
        // a tie goes to the preferred delimiter (`.tsv`)
        ("a,b\tc\n", Some(b'\t'), b'\t'),
    ];
    for (src, prefer, want) in cases {
        assert_eq!(csv::sniff(src, prefer) as char, want as char, "{src:?}");
    }
}
