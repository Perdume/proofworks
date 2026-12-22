//! Which column holds what: the postcode, the address (and its second part), the
//! organisation, the name and the title. A heading row names them in many ways
//! (`받는 분`, `수령인`, `도로명주소`, `상세주소` …); without one, the values tell.

use crate::table::Table;

/// What a label prints, in order of the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Postcode,
    Address1,
    Address2,
    Org,
    Name,
    Title,
}

impl Field {
    pub const ALL: [Field; 6] = [Field::Postcode, Field::Address1, Field::Address2, Field::Org, Field::Name, Field::Title];

    /// The key in JSON.
    pub fn key(self) -> &'static str {
        match self {
            Field::Postcode => "postcode",
            Field::Address1 => "address",
            Field::Address2 => "address2",
            Field::Org => "org",
            Field::Name => "name",
            Field::Title => "title",
        }
    }

    /// The Korean name shown on the page.
    pub fn label(self) -> &'static str {
        match self {
            Field::Postcode => "우편번호",
            Field::Address1 => "주소",
            Field::Address2 => "상세주소",
            Field::Org => "소속·회사",
            Field::Name => "받는 분",
            Field::Title => "직함",
        }
    }
}

/// The column of each field (`None`: not in the list).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mapping {
    pub cols: [Option<usize>; 6],
}

impl Mapping {
    pub fn get(&self, f: Field) -> Option<usize> {
        self.cols[f as usize]
    }
    pub fn set(&mut self, f: Field, c: Option<usize>) {
        self.cols[f as usize] = c;
    }
}

/// One person or place to print, from one row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    /// The row number the spreadsheet shows.
    pub row: usize,
    pub postcode: String,
    pub address1: String,
    pub address2: String,
    pub org: String,
    pub name: String,
    pub title: String,
}

/// A column, for the picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub index: usize,
    /// Heading text, or `n열` without a heading row.
    pub heading: String,
    /// A few values.
    pub samples: Vec<String>,
}

/// The list read: heading row or not, columns, the mapping used and the records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub header: bool,
    pub columns: Vec<Column>,
    pub mapping: Mapping,
    pub records: Vec<Record>,
    /// Rows left out (no address), as (row, what it had).
    pub skipped: Vec<(usize, String)>,
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && !matches!(c, '_' | '-' | '.' | '*' | ':' | '·')).collect::<String>().to_lowercase()
}

/// The field a heading names, if any (`Some(None)`: a known column that is none of them,
/// such as a phone number).
fn heading_field(h: &str) -> Option<Option<Field>> {
    let s = squash(h);
    if s.is_empty() || s.chars().count() > 20 {
        return None;
    }
    let has = |ws: &[&str]| ws.iter().any(|w| s.contains(w));
    let is = |ws: &[&str]| ws.iter().any(|w| s == *w);
    if has(&["우편", "zip", "postcode", "postal"]) {
        return Some(Some(Field::Postcode));
    }
    if has(&["상세주소", "나머지주소", "세부주소", "주소2", "상세", "address2", "addr2"]) || is(&["동호수"]) {
        return Some(Some(Field::Address2));
    }
    if has(&["주소", "배송지", "소재지", "수령지", "address", "addr"]) || is(&["도로명", "지번"]) {
        return Some(Some(Field::Address1));
    }
    if has(&["전화", "휴대", "핸드폰", "연락처", "phone", "mobile", "tel", "메일", "email", "e-mail", "번호", "학번", "생년", "비고", "메모"]) {
        return Some(None);
    }
    if has(&["직함", "직위", "직책", "호칭", "직급", "title", "position"]) {
        return Some(Some(Field::Title));
    }
    if has(&["회사", "소속", "기관", "학교", "부서", "단체", "상호", "업체", "거래처", "company", "organization", "org", "직장"]) {
        return Some(Some(Field::Org));
    }
    if has(&["이름", "성명", "성함", "받는", "수신", "수령", "수취", "고객", "회원", "학생", "보호자", "학부모", "담당자", "대표자", "name"])
        || is(&["받으실분", "명단"])
    {
        return Some(Some(Field::Name));
    }
    None
}

/// How surely a name heading names the addressee (lower is surer).
fn name_rank(h: &str) -> u8 {
    let s = squash(h);
    if ["받는", "수신", "수령", "수취", "받으실"].iter().any(|w| s.contains(w)) {
        0
    } else if ["보호자", "학부모"].iter().any(|w| s.contains(w)) {
        1
    } else if s.contains("학생") {
        3
    } else {
        2
    }
}

/// The cell looks like a postcode.
pub fn postcode_like(s: &str) -> bool {
    let t = s.trim();
    let d = t.bytes().filter(u8::is_ascii_digit).count();
    !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b == b'-') && (d == 5 || d == 6 || (d == 4 && t.len() == 4))
}

/// The cell looks like an address: it starts with a region, or has a road or 동·읍·면 word
/// and a number.
pub fn address_like(s: &str) -> bool {
    let t = s.trim();
    if t.chars().count() < 6 {
        return false;
    }
    if crate::region::address_region(t).is_some() {
        return true;
    }
    let digit = t.bytes().any(|b| b.is_ascii_digit());
    let word = t.split_whitespace().any(|w| {
        let w = w.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
        ["로", "길", "동", "읍", "면", "리", "구", "군", "시"].iter().any(|e| w.ends_with(e) && w.chars().count() >= 2)
    });
    digit && word
}

/// The cell looks like a Korean name (2 to 5 syllables, maybe one space).
pub fn name_like(s: &str) -> bool {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let n = t.chars().count();
    (2..=5).contains(&n) && t.chars().all(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
}

fn share(rows: &[(usize, Vec<String>)], col: usize, test: fn(&str) -> bool) -> f32 {
    let vals: Vec<&str> = rows.iter().filter_map(|(_, r)| r.get(col)).map(|s| s.as_str()).filter(|s| !s.is_empty()).collect();
    if vals.is_empty() {
        return 0.0;
    }
    vals.iter().filter(|v| test(v)).count() as f32 / vals.len() as f32
}

/// Find the heading row and the mapping. `header`: forced on or off (`None`: decide).
pub fn detect(table: &Table, header: Option<bool>) -> (bool, Mapping) {
    let first = table.rows.first().map(|(_, r)| r.as_slice()).unwrap_or(&[]);
    let named: Vec<Option<Option<Field>>> = first.iter().map(|c| heading_field(c)).collect();
    let looks_heading = named.iter().filter(|f| f.is_some()).count() >= 1
        && !first.iter().any(|c| postcode_like(c) || address_like(c));
    let header = header.unwrap_or(looks_heading);
    let mut m = Mapping::default();
    if header {
        for (i, f) in named.iter().enumerate() {
            if let Some(Some(f)) = f {
                let better = match m.get(*f) {
                    None => true,
                    // the person a letter goes to: 받는 분 before 보호자 before 학생
                    Some(j) => *f == Field::Name && name_rank(&first[i]) < name_rank(&first[j]),
                };
                if better {
                    m.set(*f, Some(i));
                }
            }
        }
    }
    // fill what the headings did not name from the values
    let body: &[(usize, Vec<String>)] = if header && !table.rows.is_empty() { &table.rows[1..] } else { &table.rows };
    let width = table.rows.iter().map(|(_, r)| r.len()).max().unwrap_or(0);
    let taken = |m: &Mapping, c: usize| m.cols.contains(&Some(c)) || (header && matches!(named.get(c), Some(Some(None))));
    let best = |m: &mut Mapping, f: Field, test: fn(&str) -> bool, min: f32| {
        if m.get(f).is_some() {
            return;
        }
        let mut pick: Option<(usize, f32)> = None;
        for c in 0..width {
            if taken(m, c) {
                continue;
            }
            let s = share(body, c, test);
            if s >= min && pick.is_none_or(|(_, b)| s > b) {
                pick = Some((c, s));
            }
        }
        if let Some((c, _)) = pick {
            m.set(f, Some(c));
        }
    };
    best(&mut m, Field::Postcode, postcode_like, 0.6);
    best(&mut m, Field::Address1, address_like, 0.5);
    best(&mut m, Field::Name, name_like, 0.6);
    (header, m)
}

/// Columns for the picker: heading (or `n열`) and up to three values.
pub fn columns(table: &Table, header: bool) -> Vec<Column> {
    let width = table.rows.iter().map(|(_, r)| r.len()).max().unwrap_or(0);
    let body: &[(usize, Vec<String>)] = if header && !table.rows.is_empty() { &table.rows[1..] } else { &table.rows };
    (0..width)
        .map(|c| {
            let heading = if header { table.rows[0].1.get(c).cloned().unwrap_or_default() } else { String::new() };
            let heading = if heading.is_empty() { format!("{}열", c + 1) } else { heading };
            let samples =
                body.iter().filter_map(|(_, r)| r.get(c)).filter(|s| !s.is_empty()).take(3).map(|s| clip(s, 40)).collect();
            Column { index: c, heading, samples }
        })
        .collect()
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n).collect::<String>() + "…" }
}

/// Collapse runs of spaces (keep line breaks a cell holds).
pub fn tidy(s: &str) -> String {
    s.split('\n').map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Records of the rows under the heading. A row without an address is left out (and
/// listed in `skipped`); a postcode written inside the address moves to the postcode.
pub fn records(table: &Table, header: bool, m: &Mapping) -> (Vec<Record>, Vec<(usize, String)>) {
    let body: &[(usize, Vec<String>)] = if header && !table.rows.is_empty() { &table.rows[1..] } else { &table.rows };
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for (n, row) in body {
        let get = |f: Field| m.get(f).and_then(|c| row.get(c)).map(|s| tidy(s)).unwrap_or_default();
        let mut r = Record {
            row: *n,
            postcode: get(Field::Postcode),
            address1: get(Field::Address1),
            address2: get(Field::Address2),
            org: get(Field::Org),
            name: get(Field::Name),
            title: get(Field::Title),
        };
        if r.postcode.is_empty() {
            if let Some((code, rest)) = crate::region::split_postcode(&r.address1) {
                r.postcode = code;
                r.address1 = rest;
            }
        }
        if r.address1.is_empty() && !r.address2.is_empty() {
            r.address1 = core::mem::take(&mut r.address2);
        }
        if r.address1.is_empty() {
            let had = [&r.name, &r.org, &r.postcode].iter().find(|s| !s.is_empty()).map(|s| s.to_string()).unwrap_or_default();
            if !had.is_empty() {
                skipped.push((*n, had));
            }
            continue;
        }
        out.push(r);
    }
    (out, skipped)
}

/// Read the list with the columns the person chose (`(field, column or none)`; fields not
/// named are detected). A column the person gives to one field leaves any other field it
/// was detected for, unless they named that field too.
pub fn list(table: &Table, header: Option<bool>, chosen: &[(Field, Option<usize>)]) -> List {
    let (header, mut mapping) = detect(table, header);
    for &(f, c) in chosen {
        if c.is_some() {
            for g in Field::ALL {
                if g != f && mapping.get(g) == c && !chosen.iter().any(|(h, _)| *h == g) {
                    mapping.set(g, None);
                }
            }
        }
        mapping.set(f, c);
    }
    let columns = columns(table, header);
    let (records, skipped) = records(table, header, &mapping);
    List { header, columns, mapping, records, skipped }
}
