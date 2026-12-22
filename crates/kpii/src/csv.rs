//! Tables: CSV/TSV text with a header row. The header names what a column
//! holds, which settles cases text alone cannot (a bare name, a whole address,
//! a phone number a spreadsheet stored without its leading 0).

use alloc::string::String;
use alloc::vec::Vec;

use crate::scan::{resolve, scan_region};
use crate::{Confidence, Finding, Kind, Options, Reason};

/// What a column header says the column holds.
pub fn header_kind(h: &str) -> Option<Kind> {
    let mut t = String::with_capacity(h.len());
    for c in h.chars() {
        if !c.is_whitespace() && c != '_' && c != '-' {
            t.extend(c.to_lowercase());
        }
    }
    let t = t.as_str();
    let has = |ws: &[&str]| ws.iter().any(|w| t.contains(w));
    if t.is_empty() {
        return None;
    }
    if has(&["외국인등록", "외국인번호"]) {
        return Some(Kind::Frn);
    }
    // `주민(외국인)등록번호`, `주민/사업자번호`
    let shared = || t.contains("번호") && t.split("주민").skip(1).any(|r| !r.starts_with(char::is_alphanumeric));
    if has(&["주민번호", "주민등록", "주민no", "rrn"]) || shared() {
        return Some(Kind::Rrn);
    }
    if has(&["이메일", "메일", "email"]) {
        return Some(Kind::Email);
    }
    if t == "ip" || has(&["ip주소", "ipaddress", "아이피", "접속ip"]) {
        return Some(Kind::Ip);
    }
    if has(&["전화", "연락처", "휴대", "핸드폰", "폰번호", "모바일", "phone", "mobile", "tel", "팩스", "fax"]) || t == "hp" {
        return Some(Kind::Phone);
    }
    if has(&["주소", "배송지", "거주지", "소재지", "수령지", "address", "addr"]) {
        return Some(Kind::Address);
    }
    if has(&["계좌", "account"]) {
        return Some(Kind::Account);
    }
    if has(&["카드번호", "cardno", "cardnumber"]) {
        return Some(Kind::Card);
    }
    if has(&["여권", "passport"]) {
        return Some(Kind::Passport);
    }
    if has(&["면허"]) {
        return Some(Kind::License);
    }
    if has(&["차량번호", "차번", "번호판"]) {
        return Some(Kind::Plate);
    }
    if has(&["사업자"]) {
        return Some(Kind::BizNo);
    }
    if has(&[
        "파일", "상품", "제품", "회사", "업체", "상호", "모델", "품목", "과목", "항목", "부서", "지점", "은행", "기관", "학교",
        "브랜드", "매장", "점포", "file", "product", "company", "item", "명칭",
    ]) {
        return None;
    }
    if has(&[
        "이름", "성명", "성함", "고객명", "수령인", "수령자", "수취인", "받는분", "받는사람", "보내는분", "보내는사람", "주문자",
        "구매자", "예금주", "신청자", "신청인", "작성자", "담당자", "대표자", "보호자", "환자명", "학생명", "직원명", "사원명",
        "회원명", "계약자", "name", "고객", "환자", "학생",
    ]) {
        return Some(Kind::Name);
    }
    None
}

/// The range without the white space (a no-break space too) and byte order mark around it.
fn trim(text: &str, s: usize, e: usize) -> (usize, usize) {
    let blank = |c: char| c.is_whitespace() || c == '\u{feff}';
    let t = text[s..e].trim_start_matches(blank);
    let s = e - t.len();
    (s, s + t.trim_end_matches(blank).len())
}

const EMPTY: &[&str] = &["-", "없음", "미상", "해당없음", "n/a", "na", "null", "none", "x", "."];

/// Scan the cell `text[lo..hi]` of a column whose header is `header`.
pub(crate) fn cell_region(text: &str, lo: usize, hi: usize, header: &str, opts: &Options, out: &mut Vec<Finding>) {
    let (lo, hi) = trim(text, lo, hi);
    if lo >= hi {
        return;
    }
    let mut v = scan_region(text, lo, hi, header, opts);
    let cell = &text[lo..hi];
    match header_kind(header) {
        Some(k @ (Kind::Name | Kind::Address))
            if opts.kinds.has(k) && !EMPTY.contains(&cell.to_ascii_lowercase().as_str()) && Confidence::High >= opts.min_confidence =>
        {
            let ok = match k {
                Kind::Name => cell.len() <= 60 && !cell.bytes().any(|c| c.is_ascii_digit() || c == b'@'),
                _ => cell.chars().filter(|c| c.is_alphabetic()).count() >= 2,
            };
            if ok {
                let detail = v
                    .iter()
                    .find(|f| f.kind == Kind::Address && f.detail > 0)
                    .map_or(0, |f| f.start - lo + f.detail);
                v.retain(|f| f.kind != k);
                v.push(Finding { start: lo, end: hi, kind: k, confidence: Confidence::High, reason: Reason::Header, detail });
                resolve(&mut v);
            }
        }
        _ => {}
    }
    out.extend(v);
}

/// Scan one table cell under `header`. Offsets are relative to `cell`.
pub fn scan_cell(cell: &str, header: &str, opts: &Options) -> Vec<Finding> {
    let mut v = Vec::new();
    cell_region(cell, 0, cell.len(), header, opts, &mut v);
    v
}

/// The shape of a table read by [`scan_csv`].
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct CsvLayout {
    /// `,`, `\t` or `;`.
    pub delimiter: u8,
    /// The first row's cells.
    pub header: Vec<String>,
    /// [`header_kind`] of each header cell.
    pub kinds: Vec<Option<Kind>>,
    /// Number of rows, header included.
    pub rows: usize,
}

/// One cell of a table: row and column from 0, and the byte range of its
/// content (inside the quotes if quoted).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CsvCell {
    /// Row, from 0 (the header).
    pub row: usize,
    /// Column, from 0.
    pub col: usize,
    /// Content start.
    pub start: usize,
    /// Content end.
    pub end: usize,
}

fn delimiter(b: &[u8]) -> u8 {
    let mut q = false;
    let mut counts = [0usize; 3];
    for &c in b {
        match c {
            b'"' => q = !q,
            b'\n' if !q => break,
            b',' if !q => counts[0] += 1,
            b'\t' if !q => counts[1] += 1,
            b';' if !q => counts[2] += 1,
            _ => {}
        }
    }
    let m = (0..3).max_by_key(|&i| (counts[i], 3 - i)).unwrap_or(0);
    [b',', b'\t', b';'][m]
}

/// Split a CSV/TSV text into cells (RFC 4180 quoting). A cell whose quotes do not enclose
/// all of it (`"홍길동" 과장`, a quote that is never closed) is taken as it stands.
pub fn cells(text: &str) -> (u8, Vec<CsvCell>) {
    let b = text.as_bytes();
    let d = delimiter(b);
    let mut v = Vec::new();
    let (mut row, mut col) = (0, 0);
    let mut i = if b.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 };
    if i >= b.len() {
        return (d, v);
    }
    loop {
        let end = |mut j: usize| {
            while j < b.len() && b[j] != d && b[j] != b'\n' {
                j += 1;
            }
            j
        };
        let mut from = i;
        let mut quoted = None;
        if i < b.len() && b[i] == b'"' {
            let mut j = i + 1;
            while j < b.len() {
                if b[j] == b'"' {
                    if j + 1 < b.len() && b[j + 1] == b'"' {
                        j += 2;
                        continue;
                    }
                    break;
                }
                j += 1;
            }
            if j < b.len() {
                from = j + 1;
                quoted = Some((i + 1, j));
            }
        }
        let j = end(from);
        let (s, e) = match quoted.filter(|_| b[from..j].iter().all(|c| matches!(c, b' ' | b'\t' | b'\r'))) {
            Some(q) => q,
            None if j > i && b[j - 1] == b'\r' => (i, j - 1),
            None => (i, j),
        };
        i = j;
        v.push(CsvCell { row, col, start: s, end: e });
        if i >= b.len() {
            break;
        }
        if b[i] == d {
            col += 1;
            i += 1;
        } else {
            row += 1;
            col = 0;
            i += 1;
            if i >= b.len() {
                break;
            }
        }
    }
    (d, v)
}

fn unquote(s: &str) -> String {
    s.replace("\"\"", "\"")
}

/// Scan a CSV/TSV text: the first row is the header; each cell is scanned
/// with its column header as context. Offsets are into `text`.
pub fn scan_csv(text: &str, opts: &Options) -> (CsvLayout, Vec<Finding>) {
    let (d, cs) = cells(text);
    let header: Vec<String> = cs.iter().take_while(|c| c.row == 0).map(|c| unquote(&text[c.start..c.end])).collect();
    let kinds = header.iter().map(|h| header_kind(h)).collect();
    let mut out = Vec::new();
    for c in &cs {
        let h = if c.row == 0 { "" } else { header.get(c.col).map_or("", |s| s.as_str()) };
        cell_region(text, c.start, c.end, h, opts, &mut out);
    }
    let rows = cs.last().map_or(0, |c| c.row + 1);
    (CsvLayout { delimiter: d, header, kinds, rows }, out)
}
