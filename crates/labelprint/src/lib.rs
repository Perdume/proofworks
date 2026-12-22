//! 주소 라벨·봉투 인쇄 (labelprint): address labels and envelopes from an address list, in
//! the browser, without sending the list anywhere.
//!
//! - [`table`]: read the list (Excel .xlsx and old .xls, CSV or text in any Korean
//!   encoding, rows pasted from a spreadsheet).
//! - [`fields`]: find the postcode, address, name, organisation and title columns (by
//!   heading, else by the values), and make one record a row.
//! - [`region`] and [`check`]: postcodes (5 digits, the 시·도 their first two digits
//!   name), areas renamed or moved, the same person twice: notes that name the row.
//! - [`layout`]: A4 label sheets (8 to 65 cells, or a grid the person measured) and
//!   envelopes; every line placed in millimetres, its size fitted to the cell.
//! - [`html`]: the print-ready page (the same markup in the web page and from the CLI).
//!
//! [`run`] is the one entry point of the command line and the WebAssembly module: an
//! operation name, input bytes and JSON options in, JSON metadata and bytes out.
#![deny(unsafe_code)]

pub mod check;
pub mod fields;
pub mod hidden;
pub mod html;
pub mod jv;
pub mod layout;
pub mod region;
pub mod table;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use check::{Finding, Severity};
use fields::{Field, List, Mapping};
use jsonguard::Value;
use layout::{CodeAt, Layout, Options, Template};

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// Bytes produced (the printout), often empty.
    pub data: Vec<u8>,
}

fn error(message: &str) -> Output {
    Output { meta: format!("{{\"error\":{}}}", jv::string(message)), data: Vec::new() }
}

/// `[u32 LE: JSON length][JSON][bytes]`, what the WebAssembly operations return.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

/// Run operation `op` on `input` (the list file, or pasted text as UTF-8) with JSON
/// options `opts`:
///
/// | op | result |
/// |---|---|
/// | `version` | `{"labelprint": version}` |
/// | `templates` | the label sheets and envelopes, and every check |
/// | `read` | format, sheets, columns and the mapping found, records, notes |
/// | `layout` | pages and labels, notes; bytes: the printout's markup (with its style) |
/// | `document` | the same; bytes: a whole HTML file to print |
///
/// Options: `name` (file name), `sheet`, `header` (true/false: whether there is a heading
/// row; title rows above it are left out), `map` (`{"postcode": 0, "address": 1,
/// "address2": 2, "org": -1, "name": 3, "title": -1}`; absent: found from the headings and
/// values), `template` (`a4-8` … `a4-65`, `env-small`, `env-large`, `custom` with
/// `custom: {cols, rows, cell_w, cell_h, top, left, pitch_x, pitch_y}`),
/// `start`, `copies`, `honorific`, `postcode` (`top`, `bottom`, `none`), `sort` (`list`,
/// `postcode`), `skip_duplicates`, `offset_x`, `offset_y` (mm), `max_pt`, `guides`,
/// `sender`, `title`, `boxes` (layout: also every box and line in the metadata).
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match jv::parse(opts) {
        Ok(v) => v,
        Err(e) => return error(&e),
    };
    match op {
        "version" => Output { meta: format!("{{\"labelprint\":\"{}\"}}", env!("CARGO_PKG_VERSION")), data: Vec::new() },
        "templates" => Output { meta: templates_json(), data: Vec::new() },
        "read" => match read(input, &o) {
            Ok((t, list, fs)) => Output { meta: read_json(&t, &list, &fs), data: Vec::new() },
            Err(e) => error(&e),
        },
        "layout" | "document" => match read(input, &o) {
            Ok((_, list, mut fs)) => {
                let opt = match options(&o) {
                    Ok(x) => x,
                    Err(e) => return error(&e),
                };
                let l = layout::layout(&list.records, &opt, &mut fs);
                check::sort(&mut fs);
                let boxes = jv::bool_of(&o, "boxes", false);
                let title = {
                    let t = jv::str_of(&o, "title");
                    if t.trim().is_empty() { format!("주소 라벨 - {}", l.template.title) } else { t }
                };
                let mut meta = layout_json(&l, &fs, boxes);
                let data = if op == "layout" { html::fragment(&l) } else { html::document(&l, &title) };
                if op == "document" {
                    meta.pop();
                    meta.push_str(&format!(",\"filename\":{},\"mime\":\"text/html\"}}", jv::string(&file_name(&title))));
                }
                Output { meta, data: data.into_bytes() }
            }
            Err(e) => error(&e),
        },
        _ => error(&format!("unknown operation {op}")),
    }
}

fn file_name(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '_' } else { c })
        .collect();
    let s = s.trim().trim_matches('.').to_string();
    let s: String = s.chars().take(80).collect();
    format!("{}.html", if s.is_empty() { "주소 라벨" } else { s.as_str() })
}

/// The columns the person chose (`map` in the options): a field given a column number
/// takes that column, -1 (or anything but a number) means none, a field left out is found
/// from the headings and values as usual.
fn chosen(o: &Value) -> Vec<(Field, Option<usize>)> {
    let Some(m @ Value::Object(_)) = jv::get(o, "map") else {
        return Vec::new();
    };
    Field::ALL
        .iter()
        .filter_map(|&f| {
            let v = jv::get(m, f.key())?;
            Some((f, jv::as_f64(v).filter(|x| *x >= 0.0 && *x < 10_000.0).map(|x| x as usize)))
        })
        .collect()
}

/// Read the list with the options: the table, the records and the notes.
pub fn read(input: &[u8], o: &Value) -> Result<(table::Table, List, Vec<Finding>), String> {
    let name = jv::str_of(o, "name");
    let sheet = jv::u32_of(o, "sheet").map(|n| n as usize);
    let mut t = table::open(input, &name, sheet)?;
    let header = match jv::get(o, "header") {
        Some(Value::Bool(b)) => Some(*b),
        _ => None,
    };
    if header != Some(false) {
        fields::skip_titles(&mut t);
    }
    let list = fields::list(&t, header, &chosen(o));
    let mut fs = check::check(&list);
    check::sort(&mut fs);
    Ok((t, list, fs))
}

/// The layout options from JSON.
pub fn options(o: &Value) -> Result<Options, String> {
    let mut opt = Options::default();
    let id = jv::str_of(o, "template");
    if id == "custom" {
        let c = jv::get(o, "custom").ok_or("custom 칸 크기가 없어요")?;
        let n = |k: &str| jv::f64_of(c, k).unwrap_or(-1.0);
        let u = |k: &str| jv::f64_of(c, k).filter(|x| *x >= 0.0 && *x <= 1000.0).map_or(0, |x| x as usize);
        opt.template = layout::custom(u("cols"), u("rows"), n("cell_w"), n("cell_h"), n("top"), n("left"), n("pitch_x"), n("pitch_y"))?;
    } else if !id.is_empty() {
        opt.template = layout::templates().into_iter().find(|t| t.id == id).ok_or_else(|| format!("모르는 용지예요: {id}"))?;
    }
    opt.start = jv::f64_of(o, "start").filter(|x| *x >= 0.0).map_or(0, |x| x.min(10_000.0) as usize);
    let cells = opt.template.cols * opt.template.rows;
    if !opt.template.envelope && opt.start >= cells {
        return Err(format!("이 라벨지는 한 장에 {cells}칸이에요. 시작 칸을 1부터 {cells} 사이로 넣어 주세요"));
    }
    opt.copies = jv::f64_of(o, "copies").filter(|x| *x >= 1.0).map_or(1, |x| x.min(100.0) as usize);
    if let Some(h) = jv::get(o, "honorific").and_then(jv::as_str) {
        opt.honorific = h.trim().chars().filter(|c| !c.is_control()).take(10).collect();
    }
    opt.code_at = match jv::str_of(o, "postcode").as_str() {
        "bottom" => CodeAt::Bottom,
        "none" => CodeAt::None,
        _ => CodeAt::Top,
    };
    opt.sort_postcode = jv::str_of(o, "sort") == "postcode";
    opt.skip_duplicates = jv::bool_of(o, "skip_duplicates", false);
    opt.offset_x = jv::f64_of(o, "offset_x").unwrap_or(0.0).clamp(-10.0, 10.0);
    opt.offset_y = jv::f64_of(o, "offset_y").unwrap_or(0.0).clamp(-10.0, 10.0);
    opt.max_pt = jv::f64_of(o, "max_pt").filter(|x| *x > 0.0).map(|x| x.min(layout::MAX_PT).max(layout::MIN_PT));
    opt.guides = jv::bool_of(o, "guides", false);
    opt.sender = jv::str_of(o, "sender").chars().filter(|c| *c == '\n' || !c.is_control()).take(500).collect();
    Ok(opt)
}

fn counts(fs: &[Finding]) -> String {
    let n = |s: Severity| fs.iter().filter(|f| f.severity == s).count();
    format!("{{\"high\":{},\"medium\":{},\"low\":{}}}", n(Severity::High), n(Severity::Medium), n(Severity::Low))
}

/// Notes as a JSON array.
pub fn findings_json(fs: &[Finding]) -> String {
    let mut o = String::from("[");
    for (i, f) in fs.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"rule\":{},\"severity\":\"{}\",\"message\":{},\"row\":{}}}",
            jv::string(&f.rule()),
            f.severity.name(),
            jv::string(&f.message),
            f.row
        ));
    }
    o.push(']');
    o
}

fn record_json(r: &fields::Record) -> String {
    format!(
        "{{\"row\":{},\"postcode\":{},\"address\":{},\"address2\":{},\"org\":{},\"name\":{},\"title\":{}}}",
        r.row,
        jv::string(&check::printed_postcode(&r.postcode)),
        jv::string(&r.address1),
        jv::string(&r.address2),
        jv::string(&r.org),
        jv::string(&r.name),
        jv::string(&r.title)
    )
}

fn map_json(m: &Mapping) -> String {
    let parts: Vec<String> =
        Field::ALL.iter().map(|f| format!("\"{}\":{}", f.key(), m.get(*f).map_or(String::from("-1"), |c| c.to_string()))).collect();
    format!("{{{}}}", parts.join(","))
}

fn read_json(t: &table::Table, list: &List, fs: &[Finding]) -> String {
    let mut o = format!(
        "{{\"format\":\"{}\",\"encoding\":\"{}\",\"sheets\":{},\"sheet\":{},\"header\":{},\"header_row\":{},\"columns\":[",
        t.format,
        t.encoding,
        jv::strings(&t.sheets),
        t.sheet,
        list.header,
        list.header_row
    );
    for (i, c) in list.columns.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!("{{\"index\":{},\"heading\":{},\"samples\":{}}}", c.index, jv::string(&c.heading), jv::strings(&c.samples)));
    }
    o.push_str(&format!("],\"map\":{},\"records\":{},\"skipped\":{},\"preview\":[", map_json(&list.mapping), list.records.len(), list.skipped.len()));
    for (i, r) in list.records.iter().take(8).enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&record_json(r));
    }
    o.push_str(&format!("],\"findings\":{},\"counts\":{}}}", findings_json(fs), counts(fs)));
    o
}

fn template_json(t: &Template) -> String {
    format!(
        "{{\"id\":{},\"title\":{},\"envelope\":{},\"page_w\":{},\"page_h\":{},\"cols\":{},\"rows\":{},\"cell_w\":{},\"cell_h\":{},\"top\":{},\"left\":{},\"pitch_x\":{},\"pitch_y\":{}}}",
        jv::string(&t.id),
        jv::string(&t.title),
        t.envelope,
        layout::num(t.page_w),
        layout::num(t.page_h),
        t.cols,
        t.rows,
        layout::num(t.cell_w),
        layout::num(t.cell_h),
        layout::num(t.top),
        layout::num(t.left),
        layout::num(t.pitch_x),
        layout::num(t.pitch_y)
    )
}

fn templates_json() -> String {
    let ts: Vec<String> = layout::templates().iter().map(template_json).collect();
    let cs: Vec<String> = check::CHECKS
        .iter()
        .map(|(id, s, about)| format!("{{\"rule\":\"labelprint/{id}\",\"severity\":\"{}\",\"about\":{}}}", s.name(), jv::string(about)))
        .collect();
    format!("{{\"templates\":[{}],\"default\":\"{}\",\"checks\":[{}]}}", ts.join(","), layout::DEFAULT, cs.join(","))
}

fn layout_json(l: &Layout, fs: &[Finding], boxes: bool) -> String {
    let mut o = format!(
        "{{\"template\":{},\"pages\":{},\"labels\":{},\"printed\":{},\"findings\":{},\"counts\":{}",
        template_json(&l.template),
        l.pages,
        l.labels,
        l.printed,
        findings_json(fs),
        counts(fs)
    );
    if boxes {
        o.push_str(",\"boxes\":[");
        for (i, b) in l.blocks.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"page\":{},\"row\":{},\"x\":{},\"y\":{},\"w\":{},\"h\":{},\"overflow\":{},\"lines\":[",
                b.page,
                b.row,
                layout::num(b.x + l.offset_x),
                layout::num(b.y + l.offset_y),
                layout::num(b.w),
                layout::num(b.h),
                b.overflow
            ));
            for (j, ln) in b.lines.iter().enumerate() {
                if j > 0 {
                    o.push(',');
                }
                o.push_str(&format!(
                    "{{\"text\":{},\"x\":{},\"y\":{},\"pt\":{},\"bold\":{}}}",
                    jv::string(&ln.text),
                    layout::num(ln.x),
                    layout::num(ln.y),
                    layout::num(ln.pt),
                    ln.bold
                ));
            }
            o.push_str("]}");
        }
        o.push(']');
    }
    o.push('}');
    o
}
