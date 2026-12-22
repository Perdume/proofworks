//! The table: columns in the order they first appear, cells as written,
//! column kinds for a spreadsheet writer, and the TSV, CSV and JSON writers.
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Where a cell's text came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    /// A JSON string or XML text.
    Str,
    /// A JSON number, as written.
    Num,
    /// `true` or `false`.
    Bool,
    /// JSON `null` (its text is empty).
    Null,
}

/// One cell. A record that lacks a column has no cell there (`None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub kind: CellKind,
}

/// How a spreadsheet should store a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    /// Every value is a number a spreadsheet keeps exactly ([`number_text`]).
    Number,
    Text,
}

/// Why a column of numbers stays text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextWhy {
    /// A value starts with 0 (`00123`, `0500`): a number would drop it.
    LeadingZero,
    /// More than 15 significant digits, or beyond what a spreadsheet holds:
    /// a number would round it.
    LongNumber,
    /// Written as text, in a way a number would lose and no quantity is
    /// written: a month `2024.10`, a country `+82`, a list `140,144,145`.
    AsWritten,
    /// The column name says code, number, ID or date (`법정동코드`, `sggCd`,
    /// `stationId`, `baseDate`): an identifier, not a quantity.
    CodeLike,
    /// Numbers and other text in one column.
    Mixed,
}

impl TextWhy {
    pub fn id(self) -> &'static str {
        match self {
            TextWhy::LeadingZero => "leading-zero",
            TextWhy::LongNumber => "long-number",
            TextWhy::AsWritten => "as-written",
            TextWhy::CodeLike => "code-like",
            TextWhy::Mixed => "mixed",
        }
    }

    /// In Korean, for a person.
    pub fn about(self) -> &'static str {
        match self {
            TextWhy::LeadingZero => "앞자리 0이 있어 글자로 둠",
            TextWhy::LongNumber => "15자리를 넘는 숫자라 글자로 둠",
            TextWhy::AsWritten => "숫자로 바꾸면 적힌 모양이 달라져 글자로 둠",
            TextWhy::CodeLike => "코드·번호·날짜 열이라 글자로 둠",
            TextWhy::Mixed => "숫자와 글자가 섞여 있어 글자로 둠",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// The path below the record: `fcstValue`, `addr.road`, `photos[0].url`.
    pub name: String,
    pub kind: ColumnKind,
    /// Set when the values look like numbers but the column stays text.
    pub why: Option<TextWhy>,
}

/// Rows of cells under named columns. `rows[r][c]` is the cell of
/// `columns[c]`; every row is as long as `columns`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Option<Cell>>>,
}

impl Table {
    pub fn new() -> Table {
        Table::default()
    }

    /// The column named `name`.
    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.name == name)
    }

    pub fn get(&self, row: usize, col: usize) -> Option<&Cell> {
        self.rows.get(row)?.get(col)?.as_ref()
    }

    /// The cell as a number for a spreadsheet: `Some` only in a
    /// [`ColumnKind::Number`] column, normalized by [`number_text`]
    /// (`"    82,500"` is `82500`).
    pub fn number(&self, row: usize, col: usize) -> Option<String> {
        if self.columns.get(col)?.kind != ColumnKind::Number {
            return None;
        }
        number_text(&self.get(row, col)?.text)
    }

    /// Adds `other`'s rows below these (another page of the same answer):
    /// columns are joined by name, new ones go to the right, and kinds are
    /// worked out again.
    pub fn append(&mut self, other: Table) {
        self.append_rows(other);
        self.infer_kinds();
    }

    /// [`Table::append`] without working out the kinds again.
    pub(crate) fn append_rows(&mut self, other: Table) {
        let mut at: BTreeMap<String, usize> =
            self.columns.iter().enumerate().map(|(i, c)| (c.name.clone(), i)).collect();
        let mut map: Vec<usize> = Vec::with_capacity(other.columns.len());
        for c in &other.columns {
            let i = match at.get(&c.name) {
                Some(&i) => i,
                None => {
                    at.insert(c.name.clone(), self.columns.len());
                    self.columns.push(c.clone());
                    self.columns.len() - 1
                }
            };
            map.push(i);
        }
        let width = self.columns.len();
        for r in &mut self.rows {
            r.resize(width, None);
        }
        for r in other.rows {
            let mut row = alloc::vec![None; width];
            for (i, cell) in r.into_iter().enumerate() {
                if let Some(&c) = map.get(i) {
                    row[c] = cell;
                }
            }
            self.rows.push(row);
        }
    }

    /// Works out [`Column::kind`] and [`Column::why`] from the cells.
    pub fn infer_kinds(&mut self) {
        for (c, col) in self.columns.iter_mut().enumerate() {
            let (kind, why) =
                column_kind(&col.name, self.rows.iter().filter_map(|r| r.get(c).and_then(|x| x.as_ref())));
            col.kind = kind;
            col.why = why;
        }
    }

    /// Tab-separated, one line per row after the column names, LF line
    /// ends. A cell holding a tab, a line break or `"` is quoted as in CSV
    /// (Excel pastes and opens such files the same way).
    pub fn to_tsv(&self) -> String {
        self.delimited('\t', "\n", |_| false)
    }

    /// CSV for Excel: a UTF-8 byte order mark first (without it Excel reads
    /// Korean as garbage), CRLF line ends, cells with `,`, `"` or a line
    /// break quoted (RFC 4180), a `'` in front of names and cells that
    /// [`runs_as_formula`] tells.
    pub fn to_csv(&self) -> String {
        let mut s = String::from("\u{FEFF}");
        s.push_str(&self.delimited(',', "\r\n", runs_as_formula));
        s
    }

    fn delimited(&self, sep: char, eol: &str, guard: fn(&str) -> bool) -> String {
        let mut out = String::new();
        let mut line = |cells: &mut dyn Iterator<Item = &str>| {
            for (i, t) in cells.enumerate() {
                if i > 0 {
                    out.push(sep);
                }
                let mark = if guard(t) { "'" } else { "" };
                if t.contains([sep, '"', '\n', '\r']) {
                    out.push('"');
                    out.push_str(mark);
                    out.push_str(&t.replace('"', "\"\""));
                    out.push('"');
                } else {
                    out.push_str(mark);
                    out.push_str(t);
                }
            }
            out.push_str(eol);
        };
        line(&mut self.columns.iter().map(|c| c.name.as_str()));
        for r in &self.rows {
            line(&mut r.iter().map(|c| c.as_ref().map_or("", |c| c.text.as_str())));
        }
        out
    }

    /// `{"columns":[...],"kinds":[...],"why":[...],"rows":[[...]]}`: cells
    /// are strings as written, `null` for a missing cell or JSON null.
    pub fn to_json(&self) -> String {
        let mut o = String::from("{\"columns\":[");
        for (i, c) in self.columns.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&json_str(&c.name));
        }
        o.push_str("],\"kinds\":[");
        for (i, c) in self.columns.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(if c.kind == ColumnKind::Number { "\"number\"" } else { "\"text\"" });
        }
        o.push_str("],\"why\":[");
        for (i, c) in self.columns.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            match c.why {
                Some(w) => o.push_str(&json_str(w.id())),
                None => o.push_str("null"),
            }
        }
        o.push_str("],\"rows\":[");
        for (i, r) in self.rows.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push('[');
            for (j, c) in r.iter().enumerate() {
                if j > 0 {
                    o.push(',');
                }
                match c {
                    Some(c) if c.kind != CellKind::Null => o.push_str(&json_str(&c.text)),
                    _ => o.push_str("null"),
                }
            }
            o.push(']');
        }
        o.push_str("]}");
        o
    }
}

/// `s` as a JSON string literal: quotes, backslashes, control characters,
/// DEL, U+2028 and U+2029 escaped, so a line of JSON stays one line.
pub fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\u{2028}' => o.push_str("\\u2028"),
            '\u{2029}' => o.push_str("\\u2029"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                let n = c as usize;
                o.push_str("\\u00");
                o.push(HEX[n >> 4] as char);
                o.push(HEX[n & 15] as char);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The parts of a number written in text, if it is one.
struct Numeric<'a> {
    /// `-` or `+`.
    sign: Option<u8>,
    /// It has thousands separators.
    grouped: bool,
    int: String,
    frac: &'a str,
    exp: &'a str,
}

fn numeric(s: &str) -> Option<Numeric<'_>> {
    let t = s.trim_matches(|c: char| c == ' ' || c == '\t' || c == '\n' || c == '\r');
    let sign = t.bytes().next().filter(|b| matches!(b, b'-' | b'+'));
    let t = if sign.is_some() { &t[1..] } else { t };
    let end = t.find(['.', 'e', 'E']).unwrap_or(t.len());
    let (int_part, rest) = t.split_at(end);
    if int_part.is_empty() {
        return None;
    }
    let grouped = int_part.contains(',');
    let int = if grouped {
        // Thousands separators: 1-3 digits, then groups of exactly 3.
        let groups: Vec<&str> = int_part.split(',').collect();
        let first = groups[0];
        if first.is_empty() || first.len() > 3 || !first.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if !groups[1..].iter().all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        groups.concat()
    } else if int_part.bytes().all(|b| b.is_ascii_digit()) {
        int_part.to_string()
    } else {
        return None;
    };
    let (frac, rest) = match rest.strip_prefix('.') {
        Some(r) => {
            let e = r.find(['e', 'E']).unwrap_or(r.len());
            let f = &r[..e];
            if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (f, &r[e..])
        }
        None => ("", rest),
    };
    let exp = match rest.strip_prefix(['e', 'E']) {
        Some(e) => {
            let d = e.strip_prefix(['+', '-']).unwrap_or(e);
            if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            e
        }
        None if rest.is_empty() => "",
        None => return None,
    };
    Some(Numeric { sign, grouped, int, frac, exp })
}

/// The number written in `s`, normalized for a spreadsheet: surrounding
/// white space and thousands separators dropped, a `+` sign dropped
/// (`"    82,500"` is `82500`, `"+3"` is `3`, `"1.50"` stays `1.50`).
/// `None` when `s` is not a plain decimal number (`"-"`, `"1.2.3"`,
/// `"12%"`, `NaN`).
pub fn number_text(s: &str) -> Option<String> {
    let n = numeric(s)?;
    let mut o = String::with_capacity(s.len());
    if n.sign == Some(b'-') {
        o.push('-');
    }
    o.push_str(&n.int);
    if !n.frac.is_empty() {
        o.push('.');
        o.push_str(n.frac);
    }
    if !n.exp.is_empty() {
        o.push('e');
        o.push_str(n.exp);
    }
    Some(o)
}

/// Does Excel run `text` as a formula when it opens a CSV that holds it? It
/// does with `=…`, and with `+…`, `-…` and `@…` that are no number (`+82-10`,
/// `@SUM(1,1)`; not `-3`, `+82`, `-₩500`, `-5%`). A tab or a carriage return
/// in front counts too: a program that drops it runs what follows.
pub fn runs_as_formula(text: &str) -> bool {
    match text.as_bytes() {
        [b'=' | b'\t' | b'\r', ..] | [b'@', _, ..] => true,
        [b'+' | b'-', _, ..] => !excel_reads_number(&text[1..]),
        _ => false,
    }
}

/// Is `s`, the text after a sign, a number to Excel? It knows more of them
/// than [`numeric`]: `.5`, `3.`, `₩500`, `5%`.
fn excel_reads_number(s: &str) -> bool {
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let s = s.trim_end_matches(' ');
    let s = s.strip_prefix(['₩', '￦', '$']).unwrap_or(s);
    let (s, exp) = match s.strip_suffix('%') {
        Some(s) => (s, None),
        None => s.split_once(['e', 'E']).map_or((s, None), |(m, e)| (m, Some(e))),
    };
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let int_ok = match int.split_once(',') {
        None => digits(int),
        Some((first, rest)) => {
            exp.is_none()
                && (1..4).contains(&first.len())
                && digits(first)
                && rest.split(',').all(|g| g.len() == 3 && digits(g))
        }
    };
    let exp_ok = exp.is_none_or(|e| {
        let d = e.strip_prefix(['+', '-']).unwrap_or(e);
        (1..4).contains(&d.len()) && digits(d)
    });
    int_ok && exp_ok && digits(frac) && !(int.is_empty() && frac.is_empty())
}

/// Does the column name say identifier (code, number, ID, date, version)
/// rather than quantity? Looks at the last part of the name (`body.sggCd` →
/// `sggCd`), without `@` and `[n]`.
pub fn code_like(name: &str) -> bool {
    let last = name.rsplit('.').next().unwrap_or(name);
    let last = last.split('[').next().unwrap_or(last).trim_start_matches('@');
    let s: String = last.chars().map(|c| c.to_ascii_lowercase()).collect();
    const ENDS: &[&str] =
        &["cd", "code", "id", "no", "seq", "dong", "tel", "phone", "fax", "zip", "date", "dt", "ymd", "ym"];
    const STARTS: &[&str] = &["tel", "zip", "phone"];
    const HAS: &[&str] = &[
        "code",
        "jibun",
        "bonbun",
        "bubun",
        "regno",
        "bizno",
        "serial",
        "ymd",
        "postno",
        "zipno",
        "version",
        "코드",
        "번호",
        "우편",
        "전화",
        "팩스",
        "휴대",
        "법정동",
        "지번",
        "본번",
        "부번",
        "사업자",
        "주민",
        "계좌",
        "카드",
        "일자",
        "날짜",
        "연월",
        "년월",
        "버전",
        "아이디",
    ];
    ENDS.iter().any(|e| s.ends_with(e)) || STARTS.iter().any(|e| s.starts_with(e)) || HAS.iter().any(|e| s.contains(e))
}

/// How the values of a column are written, for what a number would lose.
struct Written {
    plus: bool,
    minus: bool,
    /// `9,401` and `9401`.
    grouped: bool,
    ungrouped: bool,
    /// Every value is text and a month, `2024.08`; one of them is `2024.10`.
    months: bool,
    october: bool,
}

impl Written {
    fn add(&mut self, n: &Numeric<'_>, quoted: bool) {
        self.plus |= n.sign == Some(b'+');
        self.minus |= n.sign == Some(b'-');
        self.grouped |= n.grouped;
        self.ungrouped |= quoted && !n.grouped && n.int.len() > 3;
        let year = n.int.len() == 4 && (n.int.starts_with("19") || n.int.starts_with("20"));
        let month = n.frac.len() < 3 && n.frac.parse().is_ok_and(|m: u8| (1..=12).contains(&m));
        self.months &= quoted && year && month && !n.grouped && n.sign.is_none() && n.exp.is_empty();
        self.october |= n.frac == "10";
    }

    /// Is it a way no quantity is written? One with `+` has `-` elsewhere,
    /// and one with thousands separators has them everywhere.
    fn lost(&self) -> bool {
        (self.plus && !self.minus) || (self.grouped && self.ungrouped) || (self.months && self.october)
    }
}

/// The kind of a column named `name` holding `cells`. Empty cells, `-`
/// and nulls say nothing.
pub fn column_kind<'a>(name: &str, cells: impl Iterator<Item = &'a Cell>) -> (ColumnKind, Option<TextWhy>) {
    let (mut num, mut text, mut zero, mut long) = (false, false, false, false);
    let mut written =
        Written { plus: false, minus: false, grouped: false, ungrouped: false, months: true, october: false };
    for c in cells {
        let t = c.text.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r'));
        if c.kind == CellKind::Null || t.is_empty() || t == "-" {
            continue;
        }
        if c.kind == CellKind::Bool {
            text = true;
            continue;
        }
        let quoted = c.kind == CellKind::Str;
        // No program writes a number as text `1E5`: they write `1E+5` or `1.0E5`.
        let bare_exp = |n: &Numeric<'_>| n.frac.is_empty() && n.exp.starts_with(|c: char| c.is_ascii_digit());
        match numeric(t).filter(|n| !(quoted && bare_exp(n))) {
            Some(n) => {
                num = true;
                written.add(&n, quoted);
                if n.int.len() > 1 && n.int.starts_with('0') {
                    zero = true;
                }
                if significant(&n) > 15 || exp_too_big(n.exp) {
                    long = true;
                }
            }
            None => text = true,
        }
    }
    if !num {
        (ColumnKind::Text, None)
    } else if text {
        (ColumnKind::Text, Some(TextWhy::Mixed))
    } else if zero {
        (ColumnKind::Text, Some(TextWhy::LeadingZero))
    } else if long {
        (ColumnKind::Text, Some(TextWhy::LongNumber))
    } else if written.lost() {
        (ColumnKind::Text, Some(TextWhy::AsWritten))
    } else if code_like(name) {
        (ColumnKind::Text, Some(TextWhy::CodeLike))
    } else {
        (ColumnKind::Number, None)
    }
}

/// Significant digits: from the first non-zero digit to the last digit.
fn significant(n: &Numeric<'_>) -> usize {
    let int = n.int.trim_start_matches('0');
    if int.is_empty() { n.frac.trim_start_matches('0').len() } else { int.len() + n.frac.len() }
}

/// An exponent past what a spreadsheet's 64-bit float holds (about 1e308).
fn exp_too_big(exp: &str) -> bool {
    let d = exp.trim_start_matches(['+', '-']).trim_start_matches('0');
    d.len() > 3 || d.parse::<u32>().is_ok_and(|v| v > 300)
}
