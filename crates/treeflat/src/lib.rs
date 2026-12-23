//! JSON and XML API answers to one table.
//!
//! `treeflat` reads the JSON or XML that public data APIs send (공공데이터포털
//! data.go.kr, 서울 열린데이터광장, odcloud and the like), finds the list of
//! records in it, and turns each record into a row whose columns are the
//! paths below it. Nothing is rounded or retyped on the way: numbers stay as
//! written, text stays as written (`"    82,500"`, `"00123"`), and each
//! column gets a kind a spreadsheet writer can trust.
//!
//! ```
//! let xml = "<response><header><resultCode>00</resultCode><resultMsg>NORMAL SERVICE.</resultMsg></header>\
//!   <body><items><item><법정동>11110</법정동><dealAmount>    82,500</dealAmount><floor>5</floor></item>\
//!   <item><법정동>01110</법정동><dealAmount>120,000</dealAmount><floor>12</floor></item></items>\
//!   <numOfRows>10</numOfRows><pageNo>1</pageNo><totalCount>2</totalCount></body></response>";
//! let r = treeflat::read(xml.as_bytes(), &treeflat::Options::default());
//! assert!(r.ok());
//! assert_eq!(r.record_path.as_deref(), Some("response.body.items.item"));
//! assert_eq!(r.header.total_count.as_deref(), Some("2"));
//! let t = &r.table;
//! let names: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
//! assert_eq!(names, ["법정동", "dealAmount", "floor"]);
//! assert_eq!(t.get(0, 1).unwrap().text, "    82,500"); // as written
//! assert_eq!(t.number(0, 1).as_deref(), Some("82500")); // for the spreadsheet
//! assert_eq!(t.columns[0].kind, treeflat::ColumnKind::Text); // 01110 keeps its 0
//! assert_eq!(t.columns[2].kind, treeflat::ColumnKind::Number);
//!
//! // One result comes as an object, not an array; no result as "".
//! let one = r#"{"response":{"header":{"resultCode":"00"},"body":{"items":{"item":{"a":1}},"totalCount":1}}}"#;
//! assert_eq!(treeflat::read(one.as_bytes(), &Default::default()).table.rows.len(), 1);
//! let none = r#"{"response":{"header":{"resultCode":"00"},"body":{"items":"","totalCount":0}}}"#;
//! assert!(treeflat::read(none.as_bytes(), &Default::default()).table.rows.is_empty());
//!
//! // An API error is explained, not turned into a table.
//! let err = "<OpenAPI_ServiceResponse><cmmMsgHeader><errMsg>SERVICE ERROR</errMsg>\
//!   <returnAuthMsg>SERVICE_KEY_IS_NOT_REGISTERED_ERROR</returnAuthMsg>\
//!   <returnReasonCode>30</returnReasonCode></cmmMsgHeader></OpenAPI_ServiceResponse>";
//! let r = treeflat::read(err.as_bytes(), &Default::default());
//! assert!(!r.ok());
//! assert!(r.api_error.unwrap().explain.contains("등록되지 않은 인증키"));
//! ```
//!
//! Pages of one answer go into one table with [`Merged`]; [`Table`] writes
//! TSV, CSV (for Excel) and JSON. The checks are listed in [`Check`] with
//! [`Check::about`]; each [`Finding`] has a Korean message.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod data;
mod decode;
mod findings;
mod flat;
mod json;
mod node;
mod records;
mod table;
mod xml;

use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ops::Range;

pub use decode::Encoding;
pub use findings::{Check, Finding, MAX_PER_CHECK, Severity};
pub use flat::{Arrays, MAX_EXPLODE};
pub use json::MAX_DEPTH;
pub use node::{Node, NumKind, Path, Seg, num_kind};
pub use records::{ApiError, Header, explain};
pub use table::{
    Cell, CellKind, Column, ColumnKind, Table, TextWhy, code_like, column_kind, json_str, number_text, runs_as_formula,
};

use findings::Sink;

/// How to read an answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Where the records are (`response.body.items.item`, `data`, `$`);
    /// `None` finds them.
    pub path: Option<String>,
    /// What to do with arrays inside a record.
    pub arrays: Arrays,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Json,
    Xml,
}

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Json => "json",
            Format::Xml => "xml",
        }
    }
}

/// A document read into a tree, before records are looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    /// `None` when the bytes are neither JSON nor XML.
    pub format: Option<Format>,
    /// `None` when the bytes are not text this reader decodes.
    pub encoding: Option<Encoding>,
    /// The `encoding` of the XML declaration, as written.
    pub declared_encoding: Option<String>,
    /// XML namespace declarations: (prefix, URI), the default one with "".
    pub namespaces: Vec<(String, String)>,
    /// The tree: a JSON value, or `{root element name: element}` for XML.
    pub root: Option<Node>,
    /// The error of an answer that is plain text, such as
    /// `SERVICE_KEY_IS_NOT_REGISTERED_ERROR` or `Unauthorized`.
    pub text_error: Option<ApiError>,
    pub findings: Vec<Finding>,
}

/// Everything [`read`] found in one answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub format: Option<Format>,
    pub encoding: Option<Encoding>,
    pub declared_encoding: Option<String>,
    pub namespaces: Vec<(String, String)>,
    /// Where the records were found; `None` when there are none.
    pub record_path: Option<String>,
    /// Records found (a record may give several rows with [`Arrays::Explode`]).
    pub records: usize,
    /// Arrays reachable through object keys, with their lengths, for a
    /// caller who wants another list ([`Options::path`]).
    pub candidates: Vec<(String, usize)>,
    pub header: Header,
    pub api_error: Option<ApiError>,
    pub table: Table,
    /// Sorted: high first, then by line.
    pub findings: Vec<Finding>,
}

impl Report {
    /// True when there is no high finding: the answer was read and is data.
    pub fn ok(&self) -> bool {
        !self.findings.iter().any(|f| f.severity() == Severity::High)
    }

    /// The report as JSON object fields for a `--json` line (without the
    /// table rows): format, encoding, declared_encoding, record_path,
    /// records, rows, columns (name, kind, why), header, api_error,
    /// candidates, namespaces.
    pub fn to_json(&self) -> String {
        let opt = |s: Option<&str>| s.map_or(String::from("null"), json_str);
        let mut o = String::from("{");
        o.push_str(&format!("\"format\":{}", opt(self.format.map(Format::as_str))));
        o.push_str(&format!(",\"encoding\":{}", opt(self.encoding.map(Encoding::as_str))));
        o.push_str(&format!(",\"declared_encoding\":{}", opt(self.declared_encoding.as_deref())));
        o.push_str(&format!(",\"record_path\":{}", opt(self.record_path.as_deref())));
        o.push_str(&format!(",\"records\":{},\"rows\":{}", self.records, self.table.rows.len()));
        o.push_str(",\"columns\":[");
        for (i, c) in self.table.columns.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let kind = if c.kind == ColumnKind::Number { "number" } else { "text" };
            o.push_str(&format!(
                "{{\"name\":{},\"kind\":\"{kind}\",\"why\":{}}}",
                json_str(&c.name),
                opt(c.why.map(TextWhy::id))
            ));
        }
        let h = &self.header;
        o.push_str(&format!(
            "],\"header\":{{\"resultCode\":{},\"resultMsg\":{},\"totalCount\":{},\"pageNo\":{},\"numOfRows\":{}}}",
            opt(h.result_code.as_deref()),
            opt(h.result_msg.as_deref()),
            opt(h.total_count.as_deref()),
            opt(h.page_no.as_deref()),
            opt(h.num_of_rows.as_deref())
        ));
        match &self.api_error {
            Some(e) => o.push_str(&format!(
                ",\"api_error\":{{\"code\":{},\"message\":{},\"explain\":{}}}",
                json_str(&e.code),
                json_str(&e.message),
                json_str(e.explain)
            )),
            None => o.push_str(",\"api_error\":null"),
        }
        o.push_str(",\"candidates\":[");
        for (i, (p, n)) in self.candidates.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!("{{\"path\":{},\"length\":{n}}}", json_str(p)));
        }
        o.push_str("],\"namespaces\":[");
        for (i, (p, u)) in self.namespaces.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!("{{\"prefix\":{},\"uri\":{}}}", json_str(p), json_str(u)));
        }
        o.push_str("]}");
        o
    }
}

/// Reads bytes (UTF-8 with or without BOM, UTF-16) into a tree.
pub fn parse(bytes: &[u8]) -> Doc {
    let mut sink = Sink::default();
    let mut doc = parse_into(bytes, &mut sink);
    doc.findings = sink.finish();
    doc
}

/// [`parse`] for text the caller already decoded (from EUC-KR, say).
pub fn parse_str(text: &str) -> Doc {
    let mut sink = Sink::default();
    let mut doc = parse_text(text, Encoding::Text, &mut sink);
    doc.findings = sink.finish();
    doc
}

fn empty_doc() -> Doc {
    Doc {
        format: None,
        encoding: None,
        declared_encoding: None,
        namespaces: Vec::new(),
        root: None,
        text_error: None,
        findings: Vec::new(),
    }
}

fn parse_into(bytes: &[u8], sink: &mut Sink) -> Doc {
    let declared = decode::declared(bytes).map(String::from);
    match decode::decode(bytes) {
        decode::Decoded::NotUtf8 { line, cp949 } => {
            let message = match (&declared, cp949) {
                (Some(d), _) => format!(
                    "선언한 인코딩({d})으로 저장된 파일이라({line}번째 줄부터 UTF-8이 아님) 읽지 않았어요. UTF-8로 바꾸거나(hanenc 등), 요청할 때 UTF-8로 받아 주세요"
                ),
                (None, true) => format!(
                    "EUC-KR(CP949)로 저장된 파일 같아요({line}번째 줄부터 UTF-8이 아님). UTF-8로 바꾸거나(hanenc 등), 요청할 때 UTF-8로 받아 주세요"
                ),
                (None, false) => format!("{line}번째 줄부터 UTF-8이 아니에요. 글자 인코딩을 확인해 주세요"),
            };
            sink.add(Check::NotUtf8, line, message);
            Doc { declared_encoding: declared, ..empty_doc() }
        }
        decode::Decoded::Text { text, encoding, bad_units } => {
            if bad_units > 0 {
                sink.add(Check::BadUtf16, 0, format!("UTF-16으로 읽을 수 없는 부분 {bad_units}곳을 �로 바꿨어요"));
            }
            let text: Cow<'_, str> = text;
            parse_text(&text, encoding, sink)
        }
    }
}

fn parse_text(text: &str, encoding: Encoding, sink: &mut Sink) -> Doc {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut doc = Doc { encoding: Some(encoding), ..empty_doc() };
    let body = text.trim_start_matches([' ', '\t', '\n', '\r']);
    match body.as_bytes().first() {
        None => {
            sink.add(Check::Empty, 0, String::from("빈 파일이에요(내용 없음)"));
        }
        Some(b'<') => {
            doc.format = Some(Format::Xml);
            match xml::parse(text, sink) {
                Ok(x) => {
                    if let Some(d) = &x.declared {
                        declared_note(d, text, encoding, sink);
                    }
                    doc.declared_encoding = x.declared;
                    doc.namespaces = x.namespaces;
                    doc.root = Some(x.root);
                }
                Err(f) => {
                    doc.declared_encoding = decode::declared(text.as_bytes()).map(String::from);
                    if f.check == Check::HtmlPage {
                        doc.format = None;
                    }
                    sink.add(f.check, f.line, f.message);
                }
            }
        }
        Some(b'{' | b'[') => {
            doc.format = Some(Format::Json);
            match json::parse(text, sink) {
                Ok(n) => doc.root = Some(n),
                Err(f) => sink.add(f.check, f.line, f.message),
            }
        }
        Some(_) => match records::error_in_text(body) {
            Some(e) => {
                sink.add(Check::ApiError, 0, api_error_message(&e));
                doc.text_error = Some(e);
            }
            None => {
                let first: String = body.lines().next().unwrap_or("").chars().take(60).collect();
                sink.add(Check::NotJsonXml, 1, format!("JSON도 XML도 아니에요(첫 줄: {first})"));
            }
        },
    }
    doc
}

fn declared_note(d: &str, text: &str, encoding: Encoding, sink: &mut Sink) {
    let name: String = d.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    let utf16 = matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be);
    if name == "utf8" || (utf16 && name.starts_with("utf16")) {
        return;
    }
    let (read, as_read) = if utf16 { ("UTF-16", "UTF-16으로") } else { ("UTF-8", "UTF-8로") };
    if text.is_ascii() {
        sink.add(Check::DeclaredEncoding, 1, format!("인코딩 선언({d})과 달리 글자가 모두 ASCII라 그대로 읽었어요"));
    } else if decode::is_korean_legacy(d) || !utf16 {
        sink.add(
            Check::DeclaredEncoding,
            1,
            format!("인코딩 선언({d})과 달리 내용이 {read}이에요: {as_read} 읽었어요"),
        );
    }
}

fn api_error_message(e: &ApiError) -> String {
    let said = if e.message.is_empty() { String::new() } else { format!(" [{}]", e.message) };
    format!("API 오류 {}: {}{said}", e.code, e.explain)
}

/// Reads one answer and flattens its records.
pub fn read(bytes: &[u8], opts: &Options) -> Report {
    let mut sink = Sink::default();
    let doc = parse_into(bytes, &mut sink);
    report(doc, opts, sink)
}

/// [`read`] for text the caller already decoded (from EUC-KR, say).
pub fn read_str(text: &str, opts: &Options) -> Report {
    let mut sink = Sink::default();
    let doc = parse_text(text, Encoding::Text, &mut sink);
    report(doc, opts, sink)
}

fn report(doc: Doc, opts: &Options, mut sink: Sink) -> Report {
    let mut r = Report {
        format: doc.format,
        encoding: doc.encoding,
        declared_encoding: doc.declared_encoding,
        namespaces: doc.namespaces,
        record_path: None,
        records: 0,
        candidates: Vec::new(),
        header: Header::default(),
        api_error: doc.text_error,
        table: Table::new(),
        findings: Vec::new(),
    };
    if let Some(root) = &doc.root {
        let want = match opts.path.as_deref().map(Path::parse) {
            None => None,
            Some(Ok(p)) => Some(p),
            Some(Err(e)) => {
                sink.add(Check::PathNotFound, 0, format!("경로를 읽을 수 없어요: {e}"));
                None
            }
        };
        if sink.has(Check::PathNotFound) {
            r.findings = sink.finish();
            return r;
        }
        let found = records::locate(root, want.as_ref(), &mut sink);
        let bare = found.path.as_ref().and_then(|p| p.last_key()).unwrap_or("value").to_string();
        r.table = flat::flatten(&found.records, &opts.arrays, &bare, &mut sink);
        r.records = found.records.len();
        r.record_path = found.path.map(|p| p.to_string());
        r.candidates = found.candidates.into_iter().map(|(p, n)| (p.to_string(), n)).collect();
        r.header = found.header;
        r.api_error = found.api_error;
        if let Some(e) = &r.api_error {
            sink.add(Check::ApiError, 0, api_error_message(e));
        } else if let Some(total) = r.header.total() {
            if (r.records as u64) < total && r.records > 0 {
                sink.add(Check::PartialPage, 0, partial(r.records as u64, total, &r.header));
            }
        }
    }
    r.findings = sink.finish();
    r
}

fn partial(got: u64, total: u64, h: &Header) -> String {
    let page = match (&h.page_no, &h.num_of_rows) {
        (Some(p), Some(n)) => format!("(pageNo {}, numOfRows {})", p.trim(), n.trim()),
        _ => String::new(),
    };
    format!("전체 {total}건 중 {got}건만 들어 있어요{page}. 나머지 페이지도 받아 함께 넣으면 모두 모여요")
}

/// Several answers (the pages of one request, or several requests) as
/// one table: columns joined by name in the order they first appear.
#[derive(Clone, Debug, Default)]
pub struct Merged {
    pub table: Table,
    /// Records of every page together.
    pub records: usize,
    /// Each page's findings, with the page's index. When there is more
    /// than one page, [`Merged::finish`] judges [`Check::PartialPage`] for
    /// the pages of each list together instead, and says the same
    /// [`Check::OutsideList`] of several pages once.
    pub findings: Vec<(usize, Finding)>,
    pages: Vec<Added>,
    paths: Vec<String>,
}

/// A page in a [`Merged`].
#[derive(Clone, Debug)]
struct Added {
    /// Where its records are and the totalCount it gives. `None` for an
    /// error, no records or no totalCount.
    list: Option<(String, u64)>,
    page_no: Option<String>,
    records: usize,
    /// Its rows in the table.
    rows: Range<usize>,
}

impl Merged {
    pub fn new() -> Merged {
        Merged::default()
    }

    /// Adds one page below the others.
    pub fn add(&mut self, r: Report) {
        let page = self.pages.len();
        self.findings.extend(r.findings.into_iter().map(|f| (page, f)));
        if let Some(p) = &r.record_path {
            if !self.paths.contains(p) {
                self.paths.push(p.clone());
            }
        }
        let total = r.header.total().filter(|_| r.api_error.is_none() && r.records > 0);
        let start = self.table.rows.len();
        if self.table.columns.is_empty() && self.table.rows.is_empty() {
            self.table = r.table;
        } else {
            self.table.append_rows(r.table);
        }
        self.records += r.records;
        self.pages.push(Added {
            list: r.record_path.zip(total),
            page_no: r.header.page_no,
            records: r.records,
            rows: start..self.table.rows.len(),
        });
    }

    /// The table with its kinds worked out for every page together, and
    /// the findings about the pages together: a list with fewer records
    /// than its totalCount ([`Check::PartialPage`]) or with pages that
    /// overlap ([`Check::RepeatedPage`]), records found in different places
    /// ([`Check::DifferentPaths`]).
    pub fn finish(mut self) -> (Table, Vec<(usize, Finding)>, Vec<Finding>) {
        self.table.infer_kinds();
        let mut sink = Sink::default();
        if self.pages.len() > 1 {
            self.judge(&mut sink);
            self.outside_once(&mut sink);
        }
        if self.paths.len() > 1 {
            sink.add(Check::DifferentPaths, 0, format!("파일마다 목록 위치가 달라요: {}", self.paths.join(", ")));
        }
        (self.table, self.findings, sink.finish())
    }

    /// What is missing from the pages or in them twice, list by list. Pages
    /// belong to one list when their records are at the same path and they
    /// give the same totalCount; a page with all of its list is a request
    /// of its own.
    fn judge(&mut self, sink: &mut Sink) {
        let pages = &self.pages;
        let same_as = self.repeats();
        let fresh = |i: usize| pages[i].records > 0 && same_as[i].is_none();
        let holding = (0..pages.len()).filter(|&i| fresh(i)).count();
        let mut lists: BTreeMap<(&str, u64), Vec<usize>> = BTreeMap::new();
        for (i, p) in pages.iter().enumerate().filter(|&(i, _)| fresh(i)) {
            if let Some((path, total)) = &p.list {
                if (p.records as u64) < *total {
                    lists.entry((path, *total)).or_default().push(i);
                }
            }
        }
        let mut alone = Vec::new();
        for ((_, total), of) in lists {
            if of.len() == 1 && holding > 1 {
                // The other files hold other lists: the page's own finding says it, and names it.
                alone.push(of[0]);
                continue;
            }
            let of: Vec<&Added> = of.into_iter().map(|i| &pages[i]).collect();
            let got = of.iter().map(|p| p.records as u64).sum();
            if got < total {
                let files = of.len();
                sink.add(
                    Check::PartialPage,
                    0,
                    format!(
                        "전체 {total}건 중 {got}건만 모였어요(파일 {files}개). 빠진 페이지를 더 받아 함께 넣어 주세요"
                    ),
                );
            }
            if let Some(message) = overlap(&of, total, got) {
                sink.add(Check::RepeatedPage, 0, message);
            }
        }
        let twice = same_as.iter().enumerate().filter_map(|(i, first)| {
            let message = format!(
                "{}번째 파일과 내용이 똑같아요({}건). 같은 답을 두 번 넣었으면 하나를 빼 주세요",
                (*first)? + 1,
                pages[i].records
            );
            Some((i, Finding::new(Check::RepeatedPage, 0, message)))
        });
        self.findings.retain(|(i, f)| f.check != Check::PartialPage || alone.contains(i));
        self.findings.extend(twice);
        self.findings.sort_by(|(i, a), (j, b)| i.cmp(j).then_with(|| a.order(b)));
    }

    /// Pages of one request leave out the same values: that is said once.
    fn outside_once(&mut self, sink: &mut Sink) {
        let mut pages: BTreeMap<String, u32> = BTreeMap::new();
        for (_, f) in self.findings.iter().filter(|(_, f)| f.check == Check::OutsideList) {
            *pages.entry(f.message.clone()).or_default() += 1;
        }
        pages.retain(|_, n| *n > 1);
        self.findings.retain(|(_, f)| f.check != Check::OutsideList || !pages.contains_key(&f.message));
        for (message, n) in pages {
            sink.add(Check::OutsideList, 0, format!("파일 {n}개에서 {message}"));
        }
    }

    /// For each page whose cells are all those of an earlier page (the same
    /// answer saved twice), the first such page.
    fn repeats(&self) -> Vec<Option<usize>> {
        let cells = |i: usize| {
            let rows = &self.table.rows[self.pages[i].rows.clone()];
            rows.iter().flatten().map(|c| c.as_ref().map(|c| c.text.as_str()))
        };
        let mut order: Vec<usize> = (0..self.pages.len()).filter(|&i| !self.pages[i].rows.is_empty()).collect();
        order.sort_by(|&a, &b| cells(a).cmp(cells(b)).then(a.cmp(&b)));
        let mut same_as = alloc::vec![None; self.pages.len()];
        for w in order.windows(2) {
            if cells(w[0]).eq(cells(w[1])) {
                same_as[w[1]] = same_as[w[0]].or(Some(w[0]));
            }
        }
        same_as
    }
}

/// Whether the pages of a list of `total` records, `got` in all, overlap.
/// Each page of one request has its own pageNo, so a pageNo that comes k
/// times means k requests with equal totals (fine when each is whole) or
/// the same rows twice.
fn overlap(pages: &[&Added], total: u64, got: u64) -> Option<String> {
    let mut times: BTreeMap<&str, u64> = BTreeMap::new();
    for p in pages {
        *times.entry(p.page_no.as_deref().map_or("", records::trim_ws)).or_default() += 1;
    }
    let numbered = !times.contains_key("");
    let most = times.values().copied().max()?;
    let whole = if numbered {
        times.values().all(|&n| n == most) && total.checked_mul(most) == Some(got)
    } else {
        got % total == 0
    };
    if whole {
        None
    } else if numbered && most > 1 {
        let no = times.iter().find(|(_, n)| **n == most).map_or("", |(no, _)| no);
        Some(format!(
            "pageNo가 {no}인 파일이 {most}개인데 내용은 서로 달라요(전체 {total}건). 서로 다른 요청의 답이면 요청마다 빠진 페이지가 없는지, 같은 요청이면 행이 겹치지 않는지 확인해 주세요"
        ))
    } else if got > total {
        Some(format!(
            "전체 {total}건인데 {got}건이 모였어요(파일 {}개). 겹치는 페이지가 있거나 서로 다른 요청의 답이 섞였는지 확인해 주세요",
            pages.len()
        ))
    } else {
        None
    }
}

impl Table {
    /// Every cell of the table in reading order, for tests and callers
    /// who want to walk it: (row, column, cell).
    pub fn cells(&self) -> impl Iterator<Item = (usize, usize, &Cell)> {
        self.rows
            .iter()
            .enumerate()
            .flat_map(|(r, row)| row.iter().enumerate().filter_map(move |(c, x)| x.as_ref().map(|x| (r, c, x))))
    }
}
