//! Shared by the treeflat tests: the dump lines research/treeflat/oracle.py
//! prints, a seeded generator of API answers, and file helpers.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use treeflat::{Arrays, CellKind, ColumnKind, Options, Report};

/// SplitMix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    pub fn chance(&mut self, per_mille: u64) -> bool {
        self.below(1000) < per_mille
    }

    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

pub fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

/// The answers in a directory of tests/data (not `.opts` or `.expected`
/// files), by name.
pub fn answers_in(dir: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(data(dir))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            !n.ends_with(".opts") && !n.ends_with(".expected") && !n.ends_with(".txt.expected") && n != "python.txt"
        })
        .collect();
    v.sort();
    v
}

/// The options in `NAME.opts` next to a fixture: `path=P`, `arrays=explode`,
/// `arrays=join:SEP`.
pub fn opts_for(p: &Path) -> Options {
    let mut o = Options::default();
    let f = PathBuf::from(format!("{}.opts", p.display()));
    if let Ok(s) = std::fs::read_to_string(f) {
        for line in s.lines() {
            if let Some(v) = line.strip_prefix("path=") {
                o.path = Some(v.to_string());
            } else if line == "arrays=explode" {
                o.arrays = Arrays::Explode;
            } else if let Some(sep) = line.strip_prefix("arrays=join:") {
                o.arrays = Arrays::Join(sep.to_string());
            }
        }
    }
    o
}

pub fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r")
}

/// Findings the oracle also works out.
const RULES: &[&str] =
    &["api-error", "duplicate-key", "no-data", "outside-list", "partial-page", "same-column", "single-record-object"];

/// What research/treeflat/oracle.py `dump` prints for one file.
pub fn dump(name: &str, b: &[u8]) -> Vec<String> {
    let mut out = vec![format!("=== {name}")];
    if treeflat::parse(b).root.is_none() {
        out.push("!error".to_string());
        return out;
    }
    let modes = [("index", Arrays::Index), ("join", Arrays::Join(";".to_string())), ("explode", Arrays::Explode)];
    let reports: Vec<Report> =
        modes.iter().map(|(_, a)| treeflat::read(b, &Options { path: None, arrays: a.clone() })).collect();
    let r = &reports[0];
    out.push(format!("format\t{}", r.format.map_or("-", |f| f.as_str())));
    out.push(format!("path\t{}", r.record_path.as_deref().unwrap_or("-")));
    out.push(format!("records\t{}", r.records));
    let h = &r.header;
    let f = |v: &Option<String>| v.as_deref().map_or("~".to_string(), esc);
    out.push(format!(
        "header\t{}\t{}\t{}\t{}\t{}",
        f(&h.result_code),
        f(&h.result_msg),
        f(&h.total_count),
        f(&h.page_no),
        f(&h.num_of_rows)
    ));
    out.push(format!("error\t{}", r.api_error.as_ref().map_or("-".to_string(), |e| esc(&e.code))));
    let mut rules: Vec<&str> = r.findings.iter().map(|f| f.check.id()).filter(|id| RULES.contains(id)).collect();
    rules.sort();
    rules.dedup();
    out.push(format!("rules\t{}", if rules.is_empty() { "-".to_string() } else { rules.join(",") }));
    for ((mode, _), r) in modes.iter().zip(&reports) {
        out.push(format!("mode\t{mode}"));
        let t = &r.table;
        out.push(format!("columns{}", t.columns.iter().map(|c| format!("\t{}", esc(&c.name))).collect::<String>()));
        let kinds: String = t
            .columns
            .iter()
            .map(|c| match (c.kind, c.why) {
                (ColumnKind::Number, _) => "\tnumber".to_string(),
                (ColumnKind::Text, None) => "\ttext".to_string(),
                (ColumnKind::Text, Some(w)) => format!("\ttext:{}", w.id()),
            })
            .collect();
        out.push(format!("kinds{kinds}"));
        for row in &t.rows {
            let cells: String = row
                .iter()
                .map(|c| match c {
                    None => "\t~".to_string(),
                    Some(c) => {
                        let k = match c.kind {
                            CellKind::Str => 's',
                            CellKind::Num => 'n',
                            CellKind::Bool => 'b',
                            CellKind::Null => 'z',
                        };
                        format!("\t{k}:{}", esc(&c.text))
                    }
                })
                .collect();
            out.push(format!("row{cells}"));
        }
    }
    out
}

/// The dump of every file in `dir`, by name.
pub fn dump_dir(dir: &Path) -> String {
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()).collect();
    files.sort_by_key(|p| p.file_name().unwrap().to_os_string());
    let mut s = String::new();
    for p in files {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with(".opts") || name.ends_with(".expected") || name == "python.txt" {
            continue;
        }
        for line in dump(&name, &std::fs::read(&p).unwrap()) {
            s.push_str(&line);
            s.push('\n');
        }
    }
    s
}

// ------------------------------------------------------------ generator

/// Text that breaks careless readers and writers.
pub const WORDS: &[&str] = &[
    "가",
    "한글",
    "서울특별시 종로구 세종대로 209",
    "    82,500",
    "00123",
    "1e999",
    "12345678901234567890",
    "0.1000",
    "-",
    "",
    "강수없음",
    "a\"b",
    "역\\슬래시",
    "탭\t글",
    "줄\n바꿈",
    "😀",
    "é",
    "<&>",
    "x y",
    "NORMAL SERVICE.",
    "-0",
    "1,234",
    "+3",
    "0500",
    "20250115",
    " 7 ",
    "true",
    "null",
    "\u{2028}",
    "'따옴표'",
    "]]>",
    "\u{1112}\u{1161}\u{11ab}",
];

pub const NUMBERS: &[&str] = &[
    "0",
    "-0",
    "42",
    "1e999",
    "12345678901234567890",
    "0.1000",
    "-3.5E-7",
    "1.5",
    "60",
    "127",
    "9007199254740993",
    "1E+2",
];

pub const KEYS: &[&str] = &[
    "item",
    "addr",
    "code",
    "sggCd",
    "dealAmount",
    "법정동코드",
    "fcstValue",
    "name",
    "pm10Value",
    "x",
    "tags",
    "nodeid",
    "baseDate",
    "floor",
    "list",
    "val",
    "이름",
    "data",
    "row",
    "a.b",
    "#text",
    "@id",
];

#[derive(Clone, Debug)]
pub enum Gen {
    Null,
    Bool(bool),
    Num(&'static str),
    Str(String),
    Arr(Vec<Gen>),
    Obj(Vec<(String, Gen)>),
}

pub fn gen_scalar(rng: &mut Rng) -> Gen {
    match rng.below(10) {
        0..=4 => Gen::Str(rng.pick(WORDS).to_string()),
        5..=7 => Gen::Num(rng.pick(NUMBERS)),
        8 => Gen::Bool(rng.chance(500)),
        _ => Gen::Null,
    }
}

pub fn gen_value(rng: &mut Rng, depth: u32) -> Gen {
    let r = rng.below(100);
    if depth > 3 || r < 55 {
        gen_scalar(rng)
    } else if r < 80 {
        Gen::Obj((0..rng.below(5)).map(|_| (rng.pick(KEYS).to_string(), gen_value(rng, depth + 1))).collect())
    } else {
        Gen::Arr((0..rng.below(4)).map(|_| gen_value(rng, depth + 1)).collect())
    }
}

pub fn gen_record(rng: &mut Rng) -> Gen {
    Gen::Obj((0..1 + rng.below(6)).map(|_| (rng.pick(KEYS).to_string(), gen_value(rng, 1))).collect())
}

pub fn json_string(s: &str, rng: &mut Rng) -> String {
    let ascii = rng.chance(300);
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str(if rng.chance(500) { "\\\\" } else { "\\u005C" }),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '/' if rng.chance(300) => o.push_str("\\/"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c if ascii && !c.is_ascii() => {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    o.push_str(&format!("\\u{:04X}", u));
                }
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn to_json(v: &Gen, rng: &mut Rng) -> String {
    let sp = if rng.chance(200) { " " } else { "" };
    match v {
        Gen::Null => "null".to_string(),
        Gen::Bool(b) => b.to_string(),
        Gen::Num(n) => n.to_string(),
        Gen::Str(s) => json_string(s, rng),
        Gen::Arr(xs) => format!("[{}]", xs.iter().map(|x| to_json(x, rng)).collect::<Vec<_>>().join(&format!(",{sp}"))),
        Gen::Obj(ps) => format!(
            "{{{}}}",
            ps.iter()
                .map(|(k, x)| format!("{}:{sp}{}", json_string(k, rng), to_json(x, rng)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

/// XML character data for `s`: escapes, sometimes character references,
/// sometimes CDATA.
pub fn xml_text(s: &str, rng: &mut Rng) -> String {
    if !s.contains("]]>") && !s.contains('\r') && rng.chance(150) {
        return format!("<![CDATA[{s}]]>");
    }
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' if rng.chance(500) || s.contains("]]>") => o.push_str("&gt;"),
            '"' if rng.chance(300) => o.push_str("&quot;"),
            '\r' => o.push_str("&#13;"),
            c if !c.is_ascii() && rng.chance(100) => {
                if rng.chance(500) {
                    o.push_str(&format!("&#{};", c as u32))
                } else {
                    o.push_str(&format!("&#x{:X};", c as u32))
                }
            }
            c => o.push(c),
        }
    }
    o
}

pub const XML_NAMES: &[&str] = &[
    "item",
    "addr",
    "code",
    "sggCd",
    "dealAmount",
    "법정동코드",
    "fcstValue",
    "name",
    "pm10Value",
    "x",
    "ns1:val",
    "이름",
];

/// One XML element named `name` with random content.
pub fn xml_element(rng: &mut Rng, name: &str, depth: u32) -> String {
    let mut attrs = String::new();
    if rng.chance(200) {
        for a in ["id", "unit", "ns1:kind"].iter().take(1 + rng.below(3) as usize) {
            let v = rng.pick(WORDS).replace('\r', "");
            let v = v.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;").replace('\t', "&#9;");
            let v = if rng.chance(500) { v.replace('\n', "&#10;") } else { v };
            attrs.push_str(&format!(" {a}=\"{v}\""));
        }
    }
    if depth > 2 || rng.chance(600) {
        if rng.chance(100) {
            return format!("<{name}{attrs}/>");
        }
        let text = match gen_scalar(rng) {
            Gen::Str(s) => s,
            Gen::Num(n) => n.to_string(),
            Gen::Bool(b) => b.to_string(),
            _ => String::new(),
        };
        let mut body = xml_text(&text, rng);
        if rng.chance(50) && !body.starts_with("<![CDATA[") {
            body.push_str("<!-- 주석 -->");
        }
        return format!("<{name}{attrs}>{body}</{name}>");
    }
    let sep = *rng.pick(&["", "\n", "\n  ", "\r\n"]);
    let mut kids = Vec::new();
    for _ in 0..1 + rng.below(4) {
        let k = rng.pick(XML_NAMES).to_string();
        kids.push(xml_element(rng, &k, depth + 1));
        if rng.chance(200) {
            kids.push(xml_element(rng, &k, depth + 1));
        }
    }
    let mixed = if rng.chance(100) { xml_text("섞인 글", rng) } else { String::new() };
    format!("<{name}{attrs}>{sep}{}{mixed}{sep}</{name}>", kids.join(sep))
}

/// A random answer, JSON or XML, in one of the shapes APIs send.
pub fn answer(rng: &mut Rng) -> (bool, String) {
    let n = rng.below(6) as usize;
    let total = n + if rng.chance(300) { rng.below(20) as usize } else { 0 };
    let code = *rng.pick(&["00", "00", "00", "00", "00", "03", "30", "INFO-000", "000"]);
    if rng.chance(500) {
        let recs: Vec<Gen> = (0..n).map(|_| gen_record(rng)).collect();
        let v = match rng.below(5) {
            0..=2 => {
                let items = if n == 1 && rng.chance(600) {
                    Gen::Obj(vec![("item".into(), recs[0].clone())])
                } else if n == 0 && rng.chance(500) {
                    Gen::Str(String::new())
                } else if rng.chance(800) {
                    Gen::Obj(vec![("item".into(), Gen::Arr(recs))])
                } else {
                    Gen::Arr(recs)
                };
                let header = Gen::Obj(vec![
                    ("resultCode".into(), Gen::Str(code.into())),
                    ("resultMsg".into(), Gen::Str("NORMAL SERVICE.".into())),
                ]);
                let body = Gen::Obj(vec![
                    ("items".into(), items),
                    ("numOfRows".into(), Gen::Num("10")),
                    ("pageNo".into(), Gen::Num("1")),
                    ("totalCount".into(), Gen::Str(total.to_string())),
                ]);
                Gen::Obj(vec![("response".into(), Gen::Obj(vec![("header".into(), header), ("body".into(), body)]))])
            }
            3 => Gen::Obj(vec![
                ("currentCount".into(), Gen::Str(n.to_string())),
                ("data".into(), Gen::Arr(recs)),
                ("totalCount".into(), Gen::Str(total.to_string())),
            ]),
            _ => Gen::Arr(recs),
        };
        (true, to_json(&v, rng))
    } else {
        let items: String = (0..n).map(|_| xml_element(rng, "item", 1)).collect();
        let ns = *rng.pick(&[" xmlns:ns1=\"urn:x\"", " xmlns=\"urn:d\" xmlns:ns1=\"urn:x\""]);
        let decl = *rng.pick(&["", "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"]);
        let items = if n > 0 || rng.chance(500) { format!("<items>{items}</items>") } else { "<items/>".to_string() };
        let doc = if rng.chance(600) {
            format!(
                "{decl}<response{ns}><header><resultCode>{code}</resultCode><resultMsg>NORMAL SERVICE.</resultMsg></header><body>{items}<numOfRows>10</numOfRows><pageNo>1</pageNo><totalCount>{total}</totalCount></body></response>"
            )
        } else {
            let rows: String = (0..n).map(|_| xml_element(rng, "row", 1)).collect();
            format!("{decl}<rows{ns}>{rows}</rows>")
        };
        (false, doc)
    }
}

/// Reads TSV or CSV as treeflat writes it: `"` quotes a cell, `""` is a
/// quote, CRLF or LF ends a row.
pub fn read_delimited(s: &str, sep: char) -> Vec<Vec<String>> {
    let s = s.strip_prefix('\u{FEFF}').unwrap_or(s);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut chars = s.chars().peekable();
    let mut quoted = false;
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' && cell.is_empty() {
            quoted = true;
        } else if c == sep {
            row.push(std::mem::take(&mut cell));
        } else if c == '\r' && chars.peek() == Some(&'\n') {
        } else if c == '\n' {
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
            any = false;
        } else {
            cell.push(c);
        }
    }
    if any {
        row.push(cell);
        rows.push(row);
    }
    rows
}
