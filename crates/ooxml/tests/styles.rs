//! Per-cell looks: plain looks change nothing; each look gets the fill, font and number
//! format it asks for, and values are untouched.
mod common;
use common::tables::{Rng, table, values};
use ooxml::reader::{self, Cell};
use ooxml::xml::{Token, tokenize};
use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};

fn parts(pkg: &ooxml::Package) -> Vec<(&str, &[u8])> {
    pkg.parts.iter().map(|p| (p.name.as_str(), p.data.as_slice())).collect()
}

/// (numFmtId, fontId, fillId) of a cellXfs entry.
type Xf = (usize, usize, usize);

/// Every cellXfs entry, and the fills' foreground colours.
fn xfs(pkg: &ooxml::Package) -> (Vec<Xf>, Vec<Option<String>>) {
    let s = std::str::from_utf8(pkg.part("xl/styles.xml").unwrap()).unwrap();
    let toks = tokenize(s).expect("styles.xml well-formed");
    let (mut in_xfs, mut in_fills) = (false, false);
    let mut out = Vec::new();
    let mut fills: Vec<Option<String>> = Vec::new();
    for t in toks {
        match t {
            Token::Start { name, attrs, .. } => {
                let a = |k: &str| attrs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone());
                match name {
                    "cellXfs" => in_xfs = true,
                    "fills" => in_fills = true,
                    "xf" if in_xfs => out.push((
                        a("numFmtId").unwrap().parse().unwrap(),
                        a("fontId").unwrap().parse().unwrap(),
                        a("fillId").unwrap().parse().unwrap(),
                    )),
                    "fill" if in_fills => fills.push(None),
                    "fgColor" if in_fills => *fills.last_mut().unwrap() = a("rgb"),
                    _ => {}
                }
            }
            Token::End(name) => match name {
                "cellXfs" => in_xfs = false,
                "fills" => in_fills = false,
                _ => {}
            },
            _ => {}
        }
    }
    (out, fills)
}

#[test]
fn plain_looks_write_the_same_bytes() {
    let mut rng = Rng(77);
    for _ in 0..200 {
        let (h, w) = (1 + rng.below(20), 1 + rng.below(8));
        let t = table(&mut rng, h, w);
        let opts =
            SheetOptions { header_rows: rng.below(2), text_columns: vec![rng.below(8)], autofilter: rng.below(2) == 0 };
        let mut a = WorkbookWriter::new();
        let mut b = WorkbookWriter::new();
        a.start_sheet("s", opts.clone());
        b.start_sheet("s", opts);
        for row in &t {
            let v = values(row);
            a.push_row(&v);
            let styled: Vec<(Value, Look)> = v.iter().map(|&x| (x, Look::default())).collect();
            b.push_row_styled(&styled);
        }
        let (a, b) = (a.finish(), b.finish());
        assert_eq!(a.parts, b.parts);
    }
    println!("styles: 200 tables written with default looks are byte-identical to push_row");
}

#[test]
fn looks_are_applied() {
    let looks = [
        Look { fill: Fill::Added, ..Look::default() },
        Look { fill: Fill::Removed, bold: true, ..Look::default() },
        Look { fill: Fill::Changed, text: true, ..Look::default() },
        Look { bold: true, ..Look::default() },
        Look::default(),
    ];
    let mut w = WorkbookWriter::new();
    w.start_sheet("비교", SheetOptions { header_rows: 1, ..SheetOptions::default() });
    let header: Vec<(Value, Look)> = ["추가", "삭제", "변경", "굵게", "보통"]
        .iter()
        .map(|&h| (Value::Text(h), Look { fill: Fill::Changed, ..Look::default() }))
        .collect();
    w.push_row_styled(&header);
    let rows = [
        [Value::Text("새 값"), Value::Text("옛 값"), Value::Text("007"), Value::Number("12.5"), Value::Text("x")],
        [Value::Number("3"), Value::Number("-0.25"), Value::Number("1000"), Value::Text("굵은 글"), Value::Number("4")],
    ];
    for r in &rows {
        let styled: Vec<(Value, Look)> = r.iter().copied().zip(looks).collect();
        w.push_row_styled(&styled);
    }
    let pkg = w.finish();
    let sheets = reader::read(&parts(&pkg)).unwrap();
    let s = &sheets[0];
    assert_eq!(s.rows[1][2], Cell::Text("007".into()));
    assert_eq!(s.rows[2][1], Cell::Number("-0.25".into()));
    let (xf, fills) = xfs(&pkg);
    assert_eq!(fills[2..], [Some("FFC6EFCE".into()), Some("FFFFC7CE".into()), Some("FFFFEB9C".into())]);
    let colour = |fill: usize| fills[fill].clone();
    // header: bold (header) + yellow
    let h = xf[s.styles[&(0, 0)]];
    assert_eq!((h.1, colour(h.2)), (1, Some("FFFFEB9C".into())));
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            let style = s.styles.get(&(r + 1, c)).copied().unwrap_or(0);
            let (fmt, font, fill) = xf[style];
            let look = looks[c];
            assert_eq!(font == 1, look.bold, "r{r} c{c}");
            assert_eq!(
                fill,
                match look.fill {
                    Fill::None => 0,
                    Fill::Added => 2,
                    Fill::Removed => 3,
                    Fill::Changed => 4,
                },
                "r{r} c{c}"
            );
            let want_fmt = match v {
                Value::Number("12.5") => 164,
                Value::Number("-0.25") => 165,
                Value::Number(_) => 1,
                Value::Text(_) if look.text => 49,
                _ => 0,
            };
            assert_eq!(fmt, want_fmt, "r{r} c{c} {v:?}");
        }
    }
    // only the looks used are added, once each
    assert_eq!(xf.len(), 19 + 9, "nine distinct (format, bold, fill) combinations");
    println!("styles: fills, bold and text format land on the cells that ask for them; values unchanged");
}

#[test]
fn split_sheets_repeat_header_looks() {
    let mut w = WorkbookWriter::new();
    w.start_sheet("big", SheetOptions { header_rows: 1, ..SheetOptions::default() });
    w.push_row_styled(&[(Value::Text("h"), Look { fill: Fill::Added, ..Look::default() })]);
    for _ in 0..ooxml::MAX_ROWS {
        w.push_row(&[Value::Number("1")]);
    }
    let pkg = w.finish();
    let sheets = reader::read(&parts(&pkg)).unwrap();
    assert_eq!(sheets.len(), 2);
    let (xf, _) = xfs(&pkg);
    for s in &sheets {
        assert_eq!(s.rows[0][0], Cell::Text("h".into()));
        assert_eq!(xf[s.styles[&(0, 0)]], (0, 1, 2));
    }
}
