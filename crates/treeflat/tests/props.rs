//! Properties: records written as JSON or XML come back as the same table;
//! paths print and read back; numbers normalize; TSV and CSV read back;
//! pages merge into the table one answer makes.
mod common;

use common::{NUMBERS, Rng, WORDS, json_string, read_delimited, xml_text};
use treeflat::{Cell, CellKind, ColumnKind, Merged, Options, Path, Seg, Table, number_text};

fn seeds() -> u64 {
    std::env::var("TREEFLAT_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000)
}

/// Element names a record may use (valid in XML too).
const NAMES: &[&str] =
    &["stationName", "dealAmount", "법정동코드", "fcstValue", "nx", "addr", "memo", "이름", "x_1", "B"];

enum V {
    Text(String),
    Num(&'static str),
    Obj(Vec<(&'static str, V)>),
}

fn text(rng: &mut Rng) -> String {
    (0..1 + rng.below(3)).map(|_| *rng.pick(WORDS)).collect()
}

fn record(rng: &mut Rng, depth: u32) -> Vec<(&'static str, V)> {
    let mut keys: Vec<&'static str> = NAMES.to_vec();
    let mut out = Vec::new();
    for _ in 0..1 + rng.below(5) {
        let k = keys.remove(rng.below(keys.len() as u64) as usize);
        let v = match rng.below(10) {
            0..=4 => V::Text(text(rng)),
            5..=7 => V::Num(rng.pick(NUMBERS)),
            _ if depth == 0 => V::Obj(record(rng, 1)),
            _ => V::Text(text(rng)),
        };
        out.push((k, v));
    }
    out
}

/// The cells a record must give: (column, text, a JSON number?).
fn cells(rec: &[(&'static str, V)], prefix: &str, out: &mut Vec<(String, String, bool)>) {
    for (k, v) in rec {
        let name = if prefix.is_empty() { k.to_string() } else { format!("{prefix}.{k}") };
        match v {
            V::Text(t) => out.push((name, t.clone(), false)),
            V::Num(n) => out.push((name, n.to_string(), true)),
            V::Obj(o) => cells(o, &name, out),
        }
    }
}

fn to_json(rec: &[(&'static str, V)], rng: &mut Rng) -> String {
    let parts: Vec<String> = rec
        .iter()
        .map(|(k, v)| {
            let v = match v {
                V::Text(t) => json_string(t, rng),
                V::Num(n) => n.to_string(),
                V::Obj(o) => to_json(o, rng),
            };
            format!("{}:{v}", json_string(k, rng))
        })
        .collect();
    format!("{{{}}}", parts.join(","))
}

fn to_xml(rec: &[(&'static str, V)], rng: &mut Rng) -> String {
    rec.iter()
        .map(|(k, v)| match v {
            V::Text(t) => format!("<{k}>{}</{k}>", xml_text(t, rng)),
            V::Num(n) => format!("<{k}>{n}</{k}>"),
            V::Obj(o) => format!("<{k}>\n  {}\n</{k}>", to_xml(o, rng)),
        })
        .collect()
}

/// Column names, and each row's cells as (text, is a number).
type Expected = (Vec<String>, Vec<Vec<Option<(String, bool)>>>);

/// The table the records make, built without any reader.
fn expected(recs: &[Vec<(&'static str, V)>], json: bool) -> Expected {
    let mut columns: Vec<String> = Vec::new();
    let rows: Vec<Vec<(String, String, bool)>> = recs
        .iter()
        .map(|r| {
            let mut c = Vec::new();
            cells(r, "", &mut c);
            for (name, _, _) in &c {
                if !columns.contains(name) {
                    columns.push(name.clone());
                }
            }
            c
        })
        .collect();
    let dense = rows
        .into_iter()
        .map(|r| columns.iter().map(|c| r.iter().find(|x| x.0 == *c).map(|x| (x.1.clone(), x.2 && json))).collect())
        .collect();
    (columns, dense)
}

#[test]
fn records_come_back_through_json_and_xml() {
    let n = seeds();
    let mut rng = Rng(11);
    let mut cells_checked = 0usize;
    for seed in 0..n {
        let recs: Vec<Vec<(&'static str, V)>> = (0..rng.below(6)).map(|_| record(&mut rng, 0)).collect();
        let total = recs.len();
        // data.go.kr shapes: one record comes as an object, none as "".
        let items_json = match total {
            0 => "\"\"".to_string(),
            1 if rng.chance(500) => format!("{{\"item\":{}}}", to_json(&recs[0], &mut rng)),
            _ => format!("{{\"item\":[{}]}}", recs.iter().map(|r| to_json(r, &mut rng)).collect::<Vec<_>>().join(",")),
        };
        let json = format!(
            "{{\"response\":{{\"header\":{{\"resultCode\":\"00\",\"resultMsg\":\"NORMAL SERVICE.\"}},\"body\":{{\"items\":{items_json},\"numOfRows\":10,\"pageNo\":1,\"totalCount\":{total}}}}}}}"
        );
        let items_xml: String = recs.iter().map(|r| format!("<item>{}</item>", to_xml(r, &mut rng))).collect();
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<response><header><resultCode>00</resultCode></header><body><items>{items_xml}</items><totalCount>{total}</totalCount></body></response>"
        );
        for (is_json, doc) in [(true, &json), (false, &xml)] {
            let r = treeflat::read(doc.as_bytes(), &Options::default());
            assert!(r.ok(), "seed {seed}: {:?}\n{doc}", r.findings);
            let (columns, rows) = expected(&recs, is_json);
            let got: Vec<&str> = r.table.columns.iter().map(|c| c.name.as_str()).collect();
            assert_eq!(got, columns, "seed {seed}: columns\n{doc}");
            assert_eq!(r.table.rows.len(), rows.len(), "seed {seed}");
            for (i, row) in rows.iter().enumerate() {
                for (j, want) in row.iter().enumerate() {
                    let cell = r.table.get(i, j);
                    match (want, cell) {
                        (None, None) => {}
                        (Some((t, num)), Some(c)) => {
                            assert_eq!(&c.text, t, "seed {seed} row {i} column {}\n{doc}", columns[j]);
                            assert_eq!(c.kind == CellKind::Num, *num, "seed {seed}: kind of {t:?}");
                            cells_checked += 1;
                        }
                        _ => panic!("seed {seed} row {i} column {}: {want:?} vs {cell:?}\n{doc}", columns[j]),
                    }
                }
            }
            for (j, c) in r.table.columns.iter().enumerate() {
                if c.kind == ColumnKind::Number {
                    for i in 0..r.table.rows.len() {
                        if let Some(cell) = r.table.get(i, j) {
                            let t = cell.text.trim_matches([' ', '\t', '\n', '\r']);
                            if !t.is_empty() && t != "-" {
                                assert_eq!(r.table.number(i, j), number_text(&cell.text), "{}", cell.text);
                                assert!(
                                    r.table.number(i, j).is_some(),
                                    "number column {} holds {:?}",
                                    c.name,
                                    cell.text
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    println!(
        "roundtrip: {n} answers written as JSON and as XML read back cell for cell ({cells_checked} cells): one record as an object, none as \"\""
    );
}

#[test]
fn paths_print_and_read_back() {
    let mut rng = Rng(5);
    let keys = ["item", "a.b", "[0]", "x\\y", "$", "$.a", "법정동", "with space", "]", "a[", "#text", "@id", "ns:x"];
    for _ in 0..20_000 {
        let segs: Vec<Seg> = (0..1 + rng.below(5))
            .map(|_| {
                if rng.chance(300) { Seg::Index(rng.below(30) as usize) } else { Seg::Key(rng.pick(&keys).to_string()) }
            })
            .collect();
        let p = Path(segs);
        let shown = p.to_string();
        assert_eq!(Path::parse(&shown), Ok(p.clone()), "{shown}");
    }
    assert_eq!(Path::parse("$"), Ok(Path::root()));
    assert_eq!(Path::parse("$.response.body"), Path::parse("response.body"));
    assert!(Path::parse("a[x]").is_err() && Path::parse("a\\").is_err() && Path::parse("a[1").is_err());
    println!("roundtrip: 20000 paths (keys with . [ ] \\ $ and Hangul, indexes) print and read back");
}

#[test]
fn numbers_normalize_for_a_spreadsheet() {
    let mut rng = Rng(9);
    for _ in 0..50_000 {
        let digits: String = (0..1 + rng.below(18))
            .map(|i| char::from(b'0' + if i == 0 { 1 + rng.below(9) } else { rng.below(10) } as u8))
            .collect();
        let grouped = if rng.chance(500) {
            let mut g = String::new();
            for (i, c) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i) % 3 == 0 {
                    g.push(',');
                }
                g.push(c);
            }
            g
        } else {
            digits.clone()
        };
        let frac = if rng.chance(300) { format!(".{}", rng.below(1000)) } else { String::new() };
        let sign = *rng.pick(&["", "-", "+"]);
        let pad = " ".repeat(rng.below(5) as usize);
        let written = format!("{pad}{sign}{grouped}{frac}{pad}");
        let want = format!("{}{digits}{frac}", if sign == "-" { "-" } else { "" });
        assert_eq!(number_text(&written).as_deref(), Some(want.as_str()), "{written:?}");
        // Broken grouping, a second sign or a letter is not a number.
        if grouped.contains(',') {
            let bad = format!("{grouped},5");
            assert_eq!(number_text(&bad), None, "{bad:?}");
        }
        assert_eq!(number_text(&format!("--{digits}")), None);
        assert_eq!(number_text(&format!("+-{digits}")), None);
        assert_eq!(number_text(&format!("{digits}원")), None);
    }
    for (t, n) in [
        ("    82,500", Some("82500")),
        ("1e999", Some("1e999")),
        ("-", None),
        ("1.", None),
        (".5", None),
        ("NaN", None),
        ("12%", None),
    ] {
        assert_eq!(number_text(t).as_deref(), n, "{t}");
    }
    println!(
        "roundtrip: 50000 written numbers (signs, thousands separators, spaces, fractions) normalize; broken ones are text"
    );
}

#[test]
fn tsv_and_csv_read_back() {
    let mut rng = Rng(3);
    for _ in 0..3000 {
        let width = 1 + rng.below(5) as usize;
        let mut t = Table::new();
        for i in 0..width {
            t.columns.push(treeflat::Column {
                name: format!("{}{i}", text(&mut rng)),
                kind: ColumnKind::Text,
                why: None,
            });
        }
        for _ in 0..rng.below(5) {
            let row = (0..width)
                .map(|_| {
                    if rng.chance(200) {
                        None
                    } else {
                        Some(Cell { text: format!("{},\"", text(&mut rng)), kind: CellKind::Str })
                    }
                })
                .collect();
            t.rows.push(row);
        }
        let want: Vec<Vec<String>> = std::iter::once(t.columns.iter().map(|c| c.name.clone()).collect())
            .chain(
                t.rows.iter().map(|r| r.iter().map(|c| c.as_ref().map_or(String::new(), |c| c.text.clone())).collect()),
            )
            .collect();
        assert_eq!(read_delimited(&t.to_tsv(), '\t'), want);
        let csv = t.to_csv();
        assert!(csv.starts_with('\u{FEFF}') && csv.ends_with("\r\n"));
        let mark = |c: &String| if treeflat::runs_as_formula(c) { format!("'{c}") } else { c.clone() };
        let marked: Vec<Vec<String>> = want.iter().map(|r| r.iter().map(mark).collect()).collect();
        assert_eq!(read_delimited(&csv, ','), marked);
        assert!(jsonguard::parse(t.to_json().as_bytes()).is_ok());
    }
    println!("roundtrip: 3000 tables with tabs, commas, quotes and line breaks in cells read back from TSV and CSV");
}

#[test]
fn pages_merge_into_the_table_of_one_answer() {
    let mut rng = Rng(21);
    for seed in 0..500 {
        let recs: Vec<String> = (0..1 + rng.below(12)).map(|_| to_json(&record(&mut rng, 0), &mut rng)).collect();
        let total = recs.len();
        let answer = |part: &[String]| {
            format!(
                "{{\"response\":{{\"header\":{{\"resultCode\":\"00\"}},\"body\":{{\"items\":{{\"item\":[{}]}},\"totalCount\":{total}}}}}}}",
                part.join(",")
            )
        };
        let whole = treeflat::read(answer(&recs).as_bytes(), &Options::default());
        let size = 1 + rng.below(4) as usize;
        let mut m = Merged::new();
        let pages: Vec<&[String]> = recs.chunks(size).collect();
        for p in &pages {
            m.add(treeflat::read(answer(p).as_bytes(), &Options::default()));
        }
        let (t, _, run) = m.finish();
        assert_eq!(t, whole.table, "seed {seed}");
        assert!(run.is_empty(), "seed {seed}: {run:?}");
        if pages.len() > 1 {
            let mut m = Merged::new();
            for p in &pages[1..] {
                m.add(treeflat::read(answer(p).as_bytes(), &Options::default()));
            }
            // One page left reports itself; several are judged together.
            let (_, per_page, run) = m.finish();
            let mut all = run.iter().chain(per_page.iter().map(|(_, f)| f));
            assert!(all.any(|f| f.check == treeflat::Check::PartialPage), "seed {seed}: a missing page");
        }
    }
    println!(
        "roundtrip: 500 answers split into pages merge into the table of the whole answer; a missing page is reported"
    );
}
