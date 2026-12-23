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
    /// The row number of the heading row, 0 without one.
    pub header_row: usize,
    pub columns: Vec<Column>,
    pub mapping: Mapping,
    pub records: Vec<Record>,
    /// Rows left out (no address), as (row, what it had).
    pub skipped: Vec<(usize, String)>,
    /// The headings of columns with a part of the address that is not printed (`동`, `호`).
    pub parts: Vec<String>,
    /// How many of `records` miss it.
    pub parts_missing: usize,
    /// Rows past the most a list may have ([`crate::table::MAX_ROWS`]).
    pub cut: usize,
    /// The rows of `records` that Excel does not show.
    pub hidden: Vec<usize>,
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && !matches!(c, '_' | '-' | '.' | '*' | ':' | '·' | '/' | ',')).collect::<String>().to_lowercase()
}

/// A heading without its notes in brackets (`(필수) 이름`, `주소(우편번호 포함)`).
fn bare(h: &str) -> String {
    let mut depth = 0;
    h.chars()
        .filter(|&c| {
            depth += usize::from(matches!(c, '(' | '[' | '（'));
            let outside = depth == 0;
            depth -= usize::from(!outside && matches!(c, ')' | ']' | '）'));
            outside
        })
        .collect()
}

/// The field a heading names, if any (`Some(None)`: a known column that is none of them,
/// such as a phone number). A Korean heading names what its last word says, the words before
/// it say whose or which: 배송지 연락처 is a phone number, 고객 코드 a code, 수신 동의 an answer.
fn heading_field(h: &str) -> Option<Option<Field>> {
    let name = squash(&bare(h));
    let ends = |ws: &[&str]| ws.iter().any(|w| name.ends_with(w));
    let is = |ws: &[&str]| ws.contains(&name.as_str());
    let mut s = squash(h);
    // a note, 주소(우편번호 포함), says nothing about the field; 배송지(우편번호) does
    if !name.is_empty() && (s.contains("포함") || s.contains("제외") || s.chars().count() > 20) {
        s = name.clone();
    }
    // 우편번호 및 주소: an address with its postcode
    if ends(&["주소", "address"]) {
        s = s.replace("우편번호", "").replace("postal", "");
    }
    if s.is_empty() || s.chars().count() > 20 {
        return None;
    }
    let has = |ws: &[&str]| ws.iter().any(|w| s.contains(w));
    // a title (학부모 주소록), a word and its value (담당자: 김민준), an address nobody knows
    let valued = bare(h).split_once([':', '：']).is_some_and(|(_, v)| !v.trim().is_empty());
    if valued || has(&["주소록", "불명", "미상", "없음"]) {
        return None;
    }
    if has(&["보내는", "보내시는", "발신인", "발송인", "발송자", "송하인"]) {
        return Some(None);
    }
    let field = if has(&["우편번호", "우편코드", "zip", "postcode", "postal"]) || is(&["우편"]) {
        Some(Field::Postcode)
    } else if has(&[
        "전화", "휴대", "핸드폰", "연락처", "phone", "mobile", "메일", "email", "팩스", "fax", "번호", "학번", "생년", "비고", "메모", "홈페이지", "사이트",
        "블로그", "인터넷", "url",
    ]) || name.starts_with("tel")
        || ends(&["tel"])
        || is(&["mailaddress", "웹주소", "ip주소", "ipaddress"])
    {
        None
    } else if has(&["나머지주소", "세부주소", "주소2", "address2", "addr2", "line2"])
        || is(&["상세", "동호", "층호"])
        || ends(&["호수"])
        || (has(&["상세"]) && has(&["주소", "배송지", "수령지"]) && !has(&["상세히", "상세하"]))
    {
        Some(Field::Address2)
    } else if has(&["주소", "배송지", "소재지", "수령지", "address", "addr"])
        || is(&["도로명", "지번"])
        || ends(&["받는곳", "받을곳", "받으실곳", "보낼곳", "보내실곳", "사는곳", "사시는곳"])
    {
        Some(Field::Address1)
    } else if has(&["직함", "직위", "직책", "호칭", "직급", "title", "position"]) {
        Some(Field::Title)
    } else if has(&[
        "회사", "소속", "기관", "학교", "부서", "단체", "상호", "업체", "거래처", "고객사", "회원사", "company", "organization", "org", "직장",
    ]) {
        Some(Field::Org)
    } else if has(&["이름", "성명", "성함", "name"]) || is(&["명단"]) {
        Some(Field::Name)
    } else if has(&["받는", "받을", "받으", "수신", "수령", "수취", "수하인", "고객", "회원", "학생", "보호자", "학부모", "담당자", "대표자"]) {
        person(&name).then_some(Field::Name)
    } else {
        return None;
    };
    // another's address, an answer, or a remark about the word before it
    let remark = field != Some(Field::Postcode)
        && ends(&[
            "코드", "구분", "관계", "등급", "유형", "종류", "분류", "상태", "방법", "일", "일자", "날짜", "일시", "시간", "확인", "변경", "사항", "지명",
            "code", "id",
        ]);
    let aside = remark || has(&["발송지", "발신지", "반송", "동의", "여부", "거부"]);
    Some(field.filter(|_| !aside))
}

/// Whether a heading ends in the person (받는 분, 학생명, 보호자 2) and not in something of
/// theirs (수령 수량, 회원 등급, 학부모 서명).
fn person(name: &str) -> bool {
    let n = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let n = n.strip_suffix(['명', '님']).unwrap_or(n);
    ["받는", "수신", "수령", "수취"].contains(&n)
        || [
            "는분", "을분", "실분", "는사람", "을사람", "실사람", "는이", "수신인", "수신자", "수신처", "수령인", "수령자", "수령처", "수취인", "수취자",
            "수취처", "수하인", "대상자", "고객", "회원", "학생", "보호자", "학부모", "담당자", "대표자",
        ]
        .iter()
        .any(|w| n.ends_with(w))
}

/// The heading says whose the column is: the addressee's.
fn addressee(h: &str) -> bool {
    let s = squash(h);
    ["받는", "수신", "수령", "수취", "받으실", "수하인"].iter().any(|w| s.contains(w))
}

/// How surely a name heading names the addressee (lower is surer).
fn name_rank(h: &str) -> u8 {
    let s = squash(h);
    if addressee(h) {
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

/// The cell looks like what follows a road address: `101동 202호`, `3층 민원실` (not `1호차`).
pub fn detail_like(s: &str) -> bool {
    let mut digit = false;
    let mut cs = s.chars().peekable();
    while let Some(c) = cs.next() {
        if digit && matches!(c, '동' | '호' | '층') && !cs.peek().is_some_and(|n| ('\u{AC00}'..='\u{D7A3}').contains(n)) {
            return true;
        }
        digit = c.is_ascii_digit();
    }
    false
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

fn filled(row: &[String]) -> usize {
    row.iter().filter(|c| !c.is_empty()).count()
}

/// What a row names as the heading row: whether the address or the postcode is among it, and
/// how many columns. (false, 0): it is none, since it holds an address or a postcode, or is
/// one title over a list of several columns (`wide`).
fn headings(row: &[String], wide: bool) -> (bool, usize) {
    let named: Vec<Option<Field>> = row.iter().filter_map(|c| heading_field(c)).collect();
    let place = named.iter().any(|f| matches!(f, Some(Field::Address1 | Field::Postcode)));
    // four digits are a year as often as a postcode
    let listed = row.iter().any(|c| address_like(&bare(c)) || (postcode_like(c) && c.len() > 4));
    if listed || (wide && filled(row) < 2 && !place) { (false, 0) } else { (place, named.len()) }
}

/// Whether the list has several columns.
fn wide(table: &Table) -> bool {
    table.rows.iter().any(|(_, r)| filled(r) > 1)
}

/// The columns of somebody else, when the row above the headings says whose they are:
/// `보내는 분` over 이름 and 주소, then `받는 분` over 이름 and 주소 once more.
fn others(above: &[String], headings: &[String]) -> Vec<usize> {
    let theirs = |w: &str| {
        let w = squash(&bare(w));
        let w = w.strip_suffix("정보").unwrap_or(&w);
        ["배송", "배송지"].contains(&w) || (addressee(w) && person(w))
    };
    // a cell stands over its column and those after it up to the next one
    let mut over = "";
    let whose: Vec<&str> = (0..headings.len())
        .map(|c| {
            over = above.get(c).filter(|w| !w.is_empty()).map_or(over, |w| w);
            over
        })
        .collect();
    let found = (0..headings.len()).any(|c| theirs(whose[c]) && heading_field(&headings[c]) == Some(Some(Field::Address1)));
    (0..headings.len()).filter(|&c| found && !whose[c].is_empty() && !theirs(whose[c])).collect()
}

/// Drop what stands above the headings: a title, a date, whose list it is. The heading row
/// is the one of the top rows that names the address or the postcode, then the most columns,
/// with no row of the list above it.
pub fn skip_titles(table: &mut Table) {
    const TOP: usize = 20;
    let wide = wide(table);
    let top = &table.rows[..table.rows.len().min(TOP)];
    let mut best = (0, (false, 0));
    for (i, (_, row)) in top.iter().enumerate() {
        let names = headings(row, wide);
        // a title may start with a region (서울특별시 중구 한빛초등학교), the list has it in its column
        let address = row.iter().position(|c| heading_field(c) == Some(Some(Field::Address1)));
        let listed = |r: &[String]| match address {
            Some(c) => r.get(c).is_some_and(|a| address_like(a)),
            None => filled(r) > 1 && r.iter().any(|a| address_like(a)),
        };
        if names > best.1 && !top[..i].iter().any(|(_, r)| listed(r)) {
            best = (i, names);
        }
    }
    if best.0 > 0 {
        table.others = others(&table.rows[best.0 - 1].1, &table.rows[best.0].1);
    }
    table.rows.drain(..best.0);
}

/// Find the heading row and the mapping. `header`: forced on or off (`None`: decide).
pub fn detect(table: &Table, header: Option<bool>) -> (bool, Mapping) {
    let first = table.rows.first().map(|(_, r)| r.as_slice()).unwrap_or(&[]);
    let field = |(i, c): (usize, &String)| if table.others.contains(&i) { Some(None) } else { heading_field(c) };
    let named: Vec<Option<Option<Field>>> = first.iter().enumerate().map(field).collect();
    let header = header.unwrap_or_else(|| headings(first, wide(table)).1 > 0);
    let mut m = Mapping::default();
    if header {
        // the addressee's: 받는 분 before 보호자 before 학생, 수령인 주소 before 주문자 주소
        let rank = |f: Field, i: usize| if f == Field::Name { name_rank(&first[i]) } else { u8::from(!addressee(&first[i])) };
        for (i, f) in named.iter().enumerate() {
            if let Some(Some(f)) = *f {
                if m.get(f).is_none_or(|j| rank(f, i) < rank(f, j)) {
                    m.set(f, Some(i));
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
    // 주소 merged over 우편번호, 주소 and 상세주소 stands over the first of them: a column whose
    // values are no addresses gives way to one whose values are
    let told = m.get(Field::Address1).filter(|&c| share(body, c, address_like) < 0.5);
    if told.is_some() {
        m.set(Field::Address1, None);
    }
    best(&mut m, Field::Postcode, postcode_like, 0.6);
    best(&mut m, Field::Address1, address_like, 0.5);
    if m.get(Field::Address1).is_none() && told.is_some_and(|c| !m.cols.contains(&Some(c))) {
        m.set(Field::Address1, told);
    }
    // 101동 202호 in the next column, under the same merged 주소 or a heading nobody foresaw
    if let (None, Some(c)) = (m.get(Field::Address2), m.get(Field::Address1).map(|c| c + 1)) {
        let other = header && matches!(named.get(c), Some(Some(Some(f))) if *f != Field::Address1);
        if !other && !taken(&m, c) && share(body, c, detail_like) >= 0.5 {
            m.set(Field::Address2, Some(c));
        }
    }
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

/// Whether the address of `r` lacks `value`, a part of it in a column of its own (`part`): the
/// number of a flat, or anything as long as the address has no region or no number.
fn lacks(r: &Record, part: &str, value: &str) -> bool {
    const PLACE: [&str; 14] =
        ["시도", "시군구", "시군", "구군", "시", "군", "구", "읍면동", "읍면", "도로", "건물번호", "건물본번", "지번", "번지"];
    let flat = ["동", "호", "층"].contains(&part);
    if !flat && !PLACE.contains(&part) {
        return false;
    }
    let address = format!("{} {}", r.address1, r.address2);
    let numbers = |s: &str| -> Vec<String> { s.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).map(String::from).collect() };
    let has = numbers(&address);
    if flat {
        return numbers(value).iter().any(|n| !has.contains(n));
    }
    let whole = crate::region::address_region(&address).is_some() && !has.is_empty();
    !whole && !address.contains(value)
}

/// The headings of columns with a part of the address that is printed nowhere, and how many
/// records miss it.
fn parts(table: &Table, m: &Mapping, records: &[Record]) -> (Vec<String>, usize) {
    let headings = table.rows.first().map_or(&[][..], |r| &r.1);
    let unused: Vec<(usize, String)> = (0..headings.len())
        .filter(|c| !m.cols.contains(&Some(*c)) && !table.others.contains(c))
        .map(|c| (c, squash(&bare(&headings[c])).trim_end_matches('명').to_string()))
        .collect();
    let mut left = vec![false; headings.len()];
    let mut missing = 0;
    for r in records {
        let Ok(i) = table.rows.binary_search_by_key(&r.row, |t| t.0) else { continue };
        let row = &table.rows[i].1;
        let gone: Vec<usize> = unused.iter().filter(|(c, part)| row.get(*c).is_some_and(|v| lacks(r, part, v))).map(|u| u.0).collect();
        missing += usize::from(!gone.is_empty());
        gone.into_iter().for_each(|c| left[c] = true);
    }
    (headings.iter().zip(left).filter(|h| h.1).map(|h| h.0.clone()).collect(), missing)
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
    let header_row = table.rows.first().filter(|_| header).map_or(0, |r| r.0);
    let columns = columns(table, header);
    let (records, skipped) = records(table, header, &mapping);
    let (parts, parts_missing) = if header { parts(table, &mapping, &records) } else { Default::default() };
    let hidden = records.iter().map(|r| r.row).filter(|n| table.hidden.binary_search(n).is_ok()).collect();
    List { header, header_row, columns, mapping, records, skipped, parts, parts_missing, cut: table.cut, hidden }
}
