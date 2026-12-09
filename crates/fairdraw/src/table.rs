//! Reading a roster from what organizers have: an Excel file (.xlsx), a CSV or text file in
//! any Korean encoding, a range pasted from a spreadsheet (tab-separated), or one entry per
//! line. A table gives columns; the organizer picks which ones make an entry
//! ("김민수", "101동 1203호", "김민수 5678"), and the result is plain text, one entry a line,
//! which is what the draw fixes by its hash.

use crate::jv;

/// The input as read, before columns are chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// `xlsx`, `csv`, `tsv` or `lines`.
    pub format: &'static str,
    /// Sheet names (xlsx) and the index read.
    pub sheets: Vec<String>,
    pub sheet: usize,
    /// Text encoding found (`utf-8`, `cp949`, `utf-16le`, `utf-16be`), empty for xlsx.
    pub encoding: &'static str,
    /// Rows of cells (the text Excel shows for each cell).
    pub rows: Vec<Vec<String>>,
}

/// Biggest input read (bytes).
pub const MAX_INPUT: usize = 64 << 20;

/// What a column holds, for choosing it and for the column picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub index: usize,
    /// Heading text (header row) or `n열`.
    pub heading: String,
    /// A few values, for the picker.
    pub samples: Vec<String>,
    /// Most values are phone numbers.
    pub phone: bool,
    /// Most values are e-mail addresses.
    pub email: bool,
    /// Most values are whole numbers.
    pub numeric: bool,
}

/// The roster made from a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub table: Table,
    /// The first row was taken as headings.
    pub header: bool,
    pub columns: Vec<Column>,
    /// Columns joined into each entry, in this order.
    pub chosen: Vec<usize>,
    /// Phone numbers in the chosen columns were cut to their last four digits.
    pub phone_last4: bool,
    /// One entry per line.
    pub text: String,
    /// Notes for the organizer, in plain Korean.
    pub notes: Vec<String>,
}

/// How to read: `name` (file name, for the CSV hint), `sheet`, `header`, `columns`, `phone`
/// (`last4` default, or `full`).
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub name: String,
    pub sheet: Option<usize>,
    pub header: Option<bool>,
    pub columns: Option<Vec<usize>>,
    pub phone_full: bool,
}

impl Options {
    /// From the page's JSON options.
    pub fn from_json(v: &jsonguard::Value) -> Options {
        Options {
            name: jv::str_of(v, "name"),
            sheet: jv::get(v, "sheet").and_then(jv::as_u32).map(|n| n as usize),
            header: match jv::get(v, "header") {
                Some(jsonguard::Value::Bool(b)) => Some(*b),
                _ => None,
            },
            columns: jv::get(v, "columns").and_then(|c| match c {
                jsonguard::Value::Array(a) => Some(a.iter().filter_map(jv::as_u32).map(|n| n as usize).collect()),
                _ => None,
            }),
            phone_full: jv::str_of(v, "phone") == "full",
        }
    }
}

/// Read a roster file (or pasted text as UTF-8 bytes).
pub fn read(bytes: &[u8], opt: &Options) -> Result<Read, String> {
    let table = open(bytes, opt)?;
    Ok(choose(table, opt))
}

/// Open the bytes as a table.
pub fn open(bytes: &[u8], opt: &Options) -> Result<Table, String> {
    if bytes.len() > MAX_INPUT {
        return Err(String::from("파일이 너무 커요 (64 MB까지 읽어요)"));
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err(String::from(
            "옛 엑셀 파일(.xls)은 읽지 못해요. 엑셀에서 '다른 이름으로 저장'으로 .xlsx를 만들거나, 명단 열을 복사해 붙여넣어 주세요",
        ));
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return open_xlsx(bytes, opt);
    }
    if bytes.starts_with(b"%PDF") || bytes.starts_with(&[0x89, b'P', b'N', b'G']) || bytes.starts_with(&[0xFF, 0xD8]) {
        return Err(String::from("명단 파일이 아니에요. 엑셀(.xlsx), CSV, 텍스트 파일을 넣어 주세요"));
    }
    let (text, encoding) = decode(bytes);
    let lines: Vec<&str> = drawproof::text::split_lines(&text).filter(|l| !l.trim().is_empty()).collect();
    if lines.iter().any(|l| l.contains('\t')) {
        let rows = lines.iter().map(|l| l.split('\t').map(|c| unquote(c.trim())).collect()).collect();
        return Ok(Table { format: "tsv", encoding, rows, ..Table::default() });
    }
    let lower = opt.name.to_ascii_lowercase();
    if lower.ends_with(".csv") {
        let doc = csvguard::parse(text.as_bytes());
        let rows = doc
            .rows()
            .into_iter()
            .map(|r| r.into_iter().map(|f| String::from_utf8_lossy(&f).trim().to_string()).collect::<Vec<_>>())
            .filter(|r: &Vec<String>| r.iter().any(|c| !c.is_empty()))
            .collect();
        return Ok(Table { format: "csv", encoding, rows, ..Table::default() });
    }
    Ok(Table { format: "lines", encoding, rows: lines.iter().map(|l| vec![l.to_string()]).collect(), ..Table::default() })
}

/// Text in UTF-8 (with or without BOM), UTF-16 or CP949, detected.
pub fn decode(bytes: &[u8]) -> (String, &'static str) {
    if let Ok(s) = core::str::from_utf8(bytes) {
        if !bytes.contains(&0) {
            return (s.strip_prefix('\u{feff}').unwrap_or(s).to_string(), "utf-8");
        }
    }
    let d = hanenc::detect(bytes);
    let name = match d.encoding {
        hanenc::Encoding::Cp949 => "cp949",
        hanenc::Encoding::Utf16Le => "utf-16le",
        hanenc::Encoding::Utf16Be => "utf-16be",
        _ => "utf-8",
    };
    let t = hanenc::decode_as(bytes, d.encoding).text;
    (t.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(t), name)
}

fn unquote(s: &str) -> String {
    match s.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
        Some(inner) => inner.replace("\"\"", "\""),
        None => s.to_string(),
    }
}

fn open_xlsx(bytes: &[u8], opt: &Options) -> Result<Table, String> {
    let bad = |why: &str| format!("엑셀 파일을 열지 못했어요 ({why}). 손상되었거나 암호가 걸린 파일일 수 있어요");
    let lim = zipkit::read::Limits { max_entries: 10_000, max_central_dir: 16 << 20 };
    let ar = zipkit::read::Archive::open_with(bytes, &lim).map_err(|e| bad(&e.to_string()))?;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for e in &ar.entries {
        let name = String::from_utf8_lossy(&e.name).trim_start_matches('/').to_string();
        let wanted = name == "xl/workbook.xml"
            || name == "xl/_rels/workbook.xml.rels"
            || name == "xl/sharedStrings.xml"
            || name == "xl/styles.xml"
            || (name.starts_with("xl/worksheets/") && name.ends_with(".xml"));
        if !wanted || e.is_dir() {
            continue;
        }
        let data = ar.extract(bytes, e, 256 << 20).map_err(|e| bad(&e.to_string()))?;
        total += data.len();
        if total > 512 << 20 {
            return Err(String::from("엑셀 파일이 너무 커요 (풀면 512 MB 넘음)"));
        }
        parts.push((name, data));
    }
    let get = |n: &str| parts.iter().find(|(p, _)| p == n).map(|(_, d)| d.as_slice());
    let wb = xlsxread::Workbook::open(&get).map_err(|e| bad(&e.to_string()))?;
    let infos = wb.sheets();
    if infos.is_empty() {
        return Err(String::from("엑셀 파일에 시트가 없어요"));
    }
    let sheets: Vec<String> = infos.iter().map(|s| s.name.clone()).collect();
    let grid = |i: usize| -> Result<Vec<Vec<String>>, String> {
        let t = wb.read(i).map_err(|e| bad(&e.to_string()))?;
        Ok(t.rows
            .into_iter()
            .map(|r| r.into_iter().map(|c| c.display.trim().to_string()).collect::<Vec<_>>())
            .filter(|r| r.iter().any(|c| !c.is_empty()))
            .collect())
    };
    let (sheet, rows) = match opt.sheet {
        Some(i) if i < infos.len() => (i, grid(i)?),
        _ => {
            // the first visible sheet with something in it
            let mut found = None;
            for (i, s) in infos.iter().enumerate() {
                if s.state != xlsxread::SheetState::Visible {
                    continue;
                }
                let g = grid(i)?;
                if !g.is_empty() {
                    found = Some((i, g));
                    break;
                }
            }
            found.ok_or("엑셀 파일에 내용이 있는 시트가 없어요")?
        }
    };
    Ok(Table { format: "xlsx", sheets, sheet, encoding: "", rows })
}

/// Words that name a column (a heading row holds some of them, and no digits).
const HEADINGS: &[&str] = &[
    "이름", "성명", "성함", "명단", "참가자", "신청자", "응모자", "당첨자", "세대", "동호수", "동", "호", "호수", "번호", "학번",
    "사번", "순번", "연번", "반", "팀", "조", "부서", "소속", "학과", "학년", "연락처", "전화", "전화번호", "휴대폰",
    "핸드폰", "휴대전화", "이메일", "메일", "주소", "비고", "닉네임", "아이디", "name", "no", "id", "email", "phone",
    "team",
];
/// Headings of the column that names the entry, best first.
const NAME_HEADINGS: &[&str] = &["이름", "성명", "성함", "참가자", "신청자", "응모자", "닉네임", "세대", "동호수", "name"];
/// One-character units that a bare number in their column is read with: `101` under `동`
/// becomes `101동`.
const UNITS: &[&str] = &["동", "호", "반", "번", "조", "층", "학년"];

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase()
}

fn heading_like(cell: &str) -> bool {
    let s = squash(cell);
    !s.is_empty() && !s.bytes().any(|b| b.is_ascii_digit()) && HEADINGS.iter().any(|h| s == *h || (h.chars().count() >= 2 && s.contains(h)))
}

/// A Korean mobile or landline number: 9 to 11 digits starting with 0, maybe with dashes,
/// dots or spaces.
pub fn is_phone(s: &str) -> bool {
    let digits: String = s.chars().filter(char::is_ascii_digit).collect();
    let rest_ok = s.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | ' ' | '(' | ')' | '+'));
    rest_ok && digits.starts_with('0') && (9..=11).contains(&digits.len())
        || (s.starts_with("+82") && rest_ok && (10..=13).contains(&digits.len()))
}

/// Phone numbers among the words of `v` (when `cut`, each becomes its last four digits), and
/// how many there were.
pub fn mask_phones(v: &str, cut: bool) -> (String, usize) {
    if !v.split_whitespace().any(is_phone) {
        return (v.to_string(), 0);
    }
    let mut n = 0;
    let words: Vec<String> = v
        .split_whitespace()
        .map(|w| {
            if is_phone(w) {
                n += 1;
                if cut {
                    let d: String = w.chars().filter(char::is_ascii_digit).collect();
                    return d[d.len() - 4..].to_string();
                }
            }
            w.to_string()
        })
        .collect();
    (words.join(" "), n)
}

fn is_email(s: &str) -> bool {
    let t = s.trim();
    match t.split_once('@') {
        Some((a, b)) => !a.is_empty() && b.contains('.') && !t.contains(' '),
        None => false,
    }
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Pick the header row and the columns, and make the entries.
pub fn choose(table: Table, opt: &Options) -> Read {
    let width = table.rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut notes = Vec::new();
    let header = match opt.header {
        Some(h) => h && table.rows.len() > 1,
        None => {
            table.format != "lines"
                && table.rows.len() > 1
                && table.rows[0].iter().any(|c| heading_like(c))
                && table.rows[0].iter().all(|c| c.is_empty() || !c.bytes().any(|b| b.is_ascii_digit()))
        }
    };
    let body: &[Vec<String>] = if header { &table.rows[1..] } else { &table.rows[..] };
    fn cell(r: &[String], i: usize) -> &str {
        r.get(i).map(String::as_str).unwrap_or("")
    }
    let columns: Vec<Column> = (0..width)
        .map(|i| {
            let vals: Vec<&str> = body.iter().map(|r| cell(r, i)).filter(|v| !v.is_empty()).collect();
            let share = |f: &dyn Fn(&str) -> bool| !vals.is_empty() && vals.iter().filter(|v| f(v)).count() * 2 > vals.len();
            Column {
                index: i,
                heading: if header && !cell(&table.rows[0], i).is_empty() {
                    cell(&table.rows[0], i).to_string()
                } else {
                    format!("{}열", i + 1)
                },
                samples: vals.iter().take(3).map(|s| s.to_string()).collect(),
                phone: share(&|v| is_phone(v)),
                email: share(&|v| is_email(v)),
                numeric: share(&is_number),
            }
        })
        .collect();
    let mut chosen: Vec<usize> = match &opt.columns {
        Some(c) => c.iter().copied().filter(|&i| i < width).collect(),
        None => Vec::new(),
    };
    if chosen.is_empty() {
        chosen = default_columns(&columns, header);
    }
    if width > 1 && table.format != "lines" {
        let names: Vec<&str> = chosen.iter().map(|&i| columns[i].heading.as_str()).collect();
        notes.push(format!("명단 칸 {}개 중 '{}'을(를) 썼어요. 다른 칸을 고를 수 있어요", width, names.join(" + ")));
    }
    let mut phones = 0usize;
    let mut lines = Vec::new();
    for r in body {
        let mut parts = Vec::new();
        for &i in &chosen {
            let v = cell(r, i).trim();
            if v.is_empty() {
                continue;
            }
            let h = squash(if header { cell(&table.rows[0], i) } else { "" });
            let v = if is_number(v) && UNITS.contains(&h.as_str()) {
                format!("{v}{h}")
            } else {
                let (m, n) = mask_phones(v, !opt.phone_full);
                phones += n;
                m
            };
            parts.push(v);
        }
        if !parts.is_empty() {
            lines.push(parts.join(" "));
        }
    }
    let phone_last4 = phones > 0 && !opt.phone_full;
    if phones > 0 {
        notes.push(String::from(if phone_last4 {
            "전화번호는 뒤 4자리만 남겼어요. 명단은 추첨 전에 공개되니까요"
        } else {
            "전화번호가 그대로 들어 있어요. 명단은 추첨 전에 공개되니 뒤 4자리만 남기는 것이 좋아요"
        }));
    }
    if chosen.iter().any(|&i| columns[i].email) {
        notes.push(String::from("고른 칸에 이메일 주소가 있어요. 명단은 추첨 전에 공개되니 이름이나 번호 칸을 쓰는 것이 좋아요"));
    }
    // a pasted list whose first line is just a heading ("이름")
    if table.format == "lines" && !lines.is_empty() && opt.header != Some(false) {
        let first = squash(&lines[0]);
        if lines.len() > 1 && !first.bytes().any(|b| b.is_ascii_digit()) && HEADINGS.contains(&first.as_str()) {
            notes.push(format!("첫 줄 '{}'은(는) 제목으로 보고 뺐어요", lines[0]));
            lines.remove(0);
        }
    }
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    Read { table, header, columns, chosen, phone_last4, text, notes }
}

fn default_columns(columns: &[Column], header: bool) -> Vec<usize> {
    if columns.is_empty() {
        return Vec::new();
    }
    if header {
        for want in NAME_HEADINGS {
            if let Some(c) = columns.iter().find(|c| squash(&c.heading).contains(want)) {
                return vec![c.index];
            }
        }
        // 동 and 호 in separate columns: both, as "101동 1203호"
        let dong = columns.iter().find(|c| squash(&c.heading) == "동");
        let ho = columns.iter().find(|c| matches!(squash(&c.heading).as_str(), "호" | "호수"));
        if let (Some(d), Some(h)) = (dong, ho) {
            return vec![d.index, h.index];
        }
    }
    // the first column that is not numbers, phones or e-mail
    columns
        .iter()
        .find(|c| !c.numeric && !c.phone && !c.email && !c.samples.is_empty())
        .or_else(|| columns.iter().find(|c| !c.samples.is_empty()))
        .map_or_else(|| vec![0], |c| vec![c.index])
}

/// The page's JSON for a read: the table's shape, the columns, the chosen ones, the text.
pub fn to_json(r: &Read) -> String {
    let mut o = String::from("{\"format\":");
    jv::push(&mut o, r.table.format);
    o.push_str(",\"encoding\":");
    jv::push(&mut o, r.table.encoding);
    o.push_str(",\"sheets\":");
    o.push_str(&jv::strings(&r.table.sheets));
    o.push_str(&format!(",\"sheet\":{},\"rows\":{},\"header\":{},\"columns\":[", r.table.sheet, r.table.rows.len(), r.header));
    for (i, c) in r.columns.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!("{{\"index\":{},\"heading\":", c.index));
        jv::push(&mut o, &c.heading);
        o.push_str(",\"samples\":");
        o.push_str(&jv::strings(&c.samples));
        o.push_str(&format!(",\"phone\":{},\"email\":{},\"numeric\":{}}}", c.phone, c.email, c.numeric));
    }
    o.push_str("],\"chosen\":[");
    o.push_str(&r.chosen.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","));
    o.push_str(&format!("],\"phone_last4\":{},\"text\":", r.phone_last4));
    jv::push(&mut o, &r.text);
    o.push_str(",\"notes\":");
    o.push_str(&jv::strings(&r.notes));
    o.push('}');
    o
}
