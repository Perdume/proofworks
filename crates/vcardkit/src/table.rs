//! Contact tables (a spreadsheet's rows): which column holds what, from
//! Korean or English headings, and one row into a [`NewContact`].
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::date::{Birthday, parse_birthday};
use crate::write::{NewContact, PhoneKind};

/// What one column of a contact table holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Column {
    /// The whole name (이름, 성명). With a [`Column::Family`] column and no
    /// [`Column::Given`] one, the given name, except in rows where it repeats
    /// the family name (see [`contact_from_row`]).
    Name,
    /// 성.
    Family,
    /// Given name (English headings only: `given`, `first name`).
    Given,
    Phone(PhoneKind),
    Email,
    /// 회사·학교·소속.
    Org,
    /// 부서.
    Department,
    /// 직책.
    Title,
    Address,
    /// 메모·비고.
    Note,
    Birthday,
    /// 그룹·분류 (CATEGORIES).
    Groups,
    Url,
    Uid,
}

const EXACT: &[(&str, Column)] = &[
    ("이름", Column::Name),
    ("성명", Column::Name),
    ("성함", Column::Name),
    ("name", Column::Name),
    ("fullname", Column::Name),
    ("displayname", Column::Name),
    ("fn", Column::Name),
    ("성", Column::Family),
    ("family", Column::Family),
    ("familyname", Column::Family),
    ("lastname", Column::Family),
    ("surname", Column::Family),
    ("given", Column::Given),
    ("givenname", Column::Given),
    ("firstname", Column::Given),
    ("mobile", Column::Phone(PhoneKind::Cell)),
    ("cell", Column::Phone(PhoneKind::Cell)),
    ("cellphone", Column::Phone(PhoneKind::Cell)),
    ("mobilephone", Column::Phone(PhoneKind::Cell)),
    ("phone", Column::Phone(PhoneKind::Cell)),
    ("tel", Column::Phone(PhoneKind::Cell)),
    ("telephone", Column::Phone(PhoneKind::Cell)),
    ("home", Column::Phone(PhoneKind::Home)),
    ("homephone", Column::Phone(PhoneKind::Home)),
    ("work", Column::Phone(PhoneKind::Work)),
    ("workphone", Column::Phone(PhoneKind::Work)),
    ("officephone", Column::Phone(PhoneKind::Work)),
    ("fax", Column::Phone(PhoneKind::Fax)),
    ("email", Column::Email),
    ("e-mail", Column::Email),
    ("mail", Column::Email),
    ("org", Column::Org),
    ("organization", Column::Org),
    ("company", Column::Org),
    ("department", Column::Department),
    ("dept", Column::Department),
    ("학과", Column::Department),
    ("title", Column::Title),
    ("jobtitle", Column::Title),
    ("position", Column::Title),
    ("address", Column::Address),
    ("addr", Column::Address),
    ("note", Column::Note),
    ("notes", Column::Note),
    ("memo", Column::Note),
    ("기타", Column::Note),
    ("참고", Column::Note),
    ("birthday", Column::Birthday),
    ("bday", Column::Birthday),
    ("birthdate", Column::Birthday),
    ("dateofbirth", Column::Birthday),
    ("group", Column::Groups),
    ("groups", Column::Groups),
    ("category", Column::Groups),
    ("categories", Column::Groups),
    ("label", Column::Groups),
    ("labels", Column::Groups),
    ("구분", Column::Groups),
    ("url", Column::Url),
    ("website", Column::Url),
    ("homepage", Column::Url),
    ("web", Column::Url),
    ("uid", Column::Uid),
];

/// The column a heading names, in Korean or English: 이름·성명, 성,
/// 휴대폰·전화·연락처, 집전화, 직장전화, 팩스, 이메일, 회사·소속·학교, 부서,
/// 직책·직위, 주소, 메모·비고, 생일·생년월일, 그룹·분류, 홈페이지 (and
/// `name`, `mobile`, `email`, ...). Spaces and case do not matter; a heading
/// that only contains one of the Korean words (`보호자 휴대폰 번호`) counts.
/// 번호 alone usually numbers the rows, and 회사 우편번호 or 회사 내선번호 is
/// no number to dial: `None`.
///
/// ```
/// use vcardkit::{Column, PhoneKind, column_of};
/// assert_eq!(column_of("이름"), Some(Column::Name));
/// assert_eq!(column_of("보호자 휴대폰 번호"), Some(Column::Phone(PhoneKind::Cell)));
/// assert_eq!(column_of("직장 전화"), Some(Column::Phone(PhoneKind::Work)));
/// assert_eq!(column_of("E-Mail"), Some(Column::Email));
/// assert_eq!(column_of("번호"), None);
/// assert_eq!(column_of("좋아하는 음식"), None);
/// ```
pub fn column_of(heading: &str) -> Option<Column> {
    let h: String =
        heading.trim_start_matches('\u{feff}').chars().filter(|c| !c.is_whitespace() && *c != '_').collect();
    let h = h.to_lowercase();
    if let Some((_, c)) = EXACT.iter().find(|(k, _)| *k == h) {
        return Some(*c);
    }
    let has = |ws: &[&str]| ws.iter().any(|w| h.contains(w));
    if has(&["팩스"]) {
        return Some(Column::Phone(PhoneKind::Fax));
    }
    // A phone number when the word before 번호 says so.
    let dialled = ["집", "자택", "직장", "회사", "사무", "사무실", "대표", "직통", "연락"];
    let number = h.split_once("번호").is_some_and(|(before, _)| dialled.iter().any(|w| before.ends_with(w)));
    if number || has(&["전화", "연락처", "휴대", "핸드폰", "폰"]) {
        if has(&["휴대", "핸드폰"]) {
            return Some(Column::Phone(PhoneKind::Cell));
        }
        if has(&["집", "자택"]) {
            return Some(Column::Phone(PhoneKind::Home));
        }
        if has(&["직장", "회사", "사무"]) {
            return Some(Column::Phone(PhoneKind::Work));
        }
        if has(&["전화", "연락처", "폰"]) {
            return Some(Column::Phone(PhoneKind::Cell));
        }
    }
    if h.ends_with("번호") {
        return None;
    }
    let table: &[(&[&str], Column)] = &[
        (&["메일"], Column::Email),
        (&["생일", "생년"], Column::Birthday),
        (&["홈페이지", "웹사이트"], Column::Url),
        (&["주소"], Column::Address),
        (&["메모", "비고"], Column::Note),
        (&["그룹", "분류"], Column::Groups),
        (&["부서"], Column::Department),
        (&["직책", "직위", "직함", "직급"], Column::Title),
        (&["회사", "소속", "학교", "기관", "직장"], Column::Org),
        (&["이름", "성명"], Column::Name),
    ];
    table.iter().find(|(ws, _)| has(ws)).map(|(_, c)| *c)
}

/// `cell` without bracketed notes that have no digit in them
/// (`010-1234-5678(모)` is `010-1234-5678`).
fn drop_notes(cell: &str) -> String {
    let mut out = String::with_capacity(cell.len());
    let mut rest = cell;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')') else { break };
        let inner = &rest[open + 1..open + close];
        out.push_str(&rest[..open]);
        if inner.chars().any(|c| c.is_ascii_digit()) {
            out.push_str(&rest[open..=open + close]);
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

/// A five-digit Excel date serial (1900 date system, where 25569 is
/// 1970-01-01): what a date cell formatted as a number shows, 1927 to 2173.
fn excel_serial(v: &str) -> Option<Birthday> {
    if v.len() != 5 || !v.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: i64 = v.parse().ok()?;
    // Days since 1970-01-01 into a civil date (H. Hinnant's algorithm).
    let z = n - 25569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    Birthday::new(Some(u16::try_from(y).ok()?), u8::try_from(m).ok()?, u8::try_from(d).ok()?)
}

/// The given name in `name`, the 이름 cell of a row whose 성 cell is `family`,
/// when `name` is a whole name: it sets the family name apart (`김 진`,
/// `John Smith`), or starts with it and has `least` syllables or more
/// (`김민수`, `남궁민`). `None`: `name` is the given name.
fn given_in<'a>(name: &'a str, family: &str, least: usize) -> Option<&'a str> {
    let apart = |c: char| c.is_whitespace() || c == ',';
    let syllables = name.chars().take_while(|c| ('\u{ac00}'..='\u{d7a3}').contains(c)).count();
    let given = match name.strip_prefix(family) {
        Some(rest) if syllables >= least || rest.starts_with(apart) => rest,
        _ => name.strip_suffix(family).filter(|rest| rest.ends_with(char::is_whitespace))?,
    };
    Some(given.trim_matches(apart)).filter(|g| !g.is_empty())
}

fn is_none_word(s: &str) -> bool {
    matches!(s, "" | "-" | "--" | "없음" | "x" | "X" | "N/A" | "n/a")
}

/// One table row into a contact: `cols[i]` says what `cells[i]` holds
/// (from [`column_of`]; `None` columns are skipped). A cell may hold several
/// numbers, addresses or groups separated by `,` `/` `;` or a line break;
/// `\n` written out in a note is a line break; a birthday may also be an
/// Excel date serial (`33008` is 1990-05-15). `Err` lists every problem of
/// the row, in Korean: a birthday that cannot be read and what
/// [`crate::problems`] finds (no name, a number or an email address that is
/// not one), so a row that gives `Ok` is one [`crate::write`] writes.
///
/// Next to a 성 cell, 이름 is the given name (유 and 유진: 유유진). It is the
/// whole name when it has three syllables or more and starts with 성 (김 and
/// 김민수, 남궁 and 남궁민), or when a space sets 성 apart (김 and `김 진`).
///
/// ```
/// use vcardkit::{Column, PhoneKind, contact_from_row, column_of};
/// let head = ["이름", "휴대폰", "그룹", "생일"];
/// let cols: Vec<Option<Column>> = head.iter().map(|h| column_of(h)).collect();
/// let c = contact_from_row(&cols, &["홍길동", "010-1234-5678(모)", "학부모, 1반", "1990.5.15"]).unwrap();
/// assert_eq!(c.phones, vec![(PhoneKind::Cell, String::from("010-1234-5678"))]);
/// assert_eq!(c.groups, vec!["학부모", "1반"]);
/// let errs = contact_from_row(&cols, &["홍길동", "010-123", "", "5월 32일"]).unwrap_err();
/// assert_eq!(errs.len(), 2);
///
/// let cols = [Some(Column::Family), Some(Column::Name)];
/// let c = contact_from_row(&cols, &["유", "유진"]).unwrap();
/// assert_eq!((c.family.as_deref(), c.given.as_deref()), (Some("유"), Some("유진")));
/// ```
pub fn contact_from_row(cols: &[Option<Column>], cells: &[&str]) -> Result<NewContact, Vec<String>> {
    let mut c = NewContact::default();
    let mut errs = Vec::new();
    let mut name: Option<String> = None;
    let mut notes: Vec<String> = Vec::new();
    let cell_of = |i: usize| cells.get(i).map_or("", |s| s.trim());
    let set = |slot: &mut String, v: &str| {
        if slot.is_empty() {
            *slot = v.to_string();
        }
    };
    for (i, col) in cols.iter().enumerate() {
        let Some(col) = col else { continue };
        let v = cell_of(i);
        if v.is_empty() {
            continue;
        }
        let pieces = |v: &str| -> Vec<String> {
            v.split([',', '/', ';', '\n']).map(str::trim).filter(|p| !is_none_word(p)).map(String::from).collect()
        };
        match col {
            Column::Name => {
                if name.is_none() {
                    name = Some(v.to_string());
                }
            }
            Column::Family => c.family = Some(v.to_string()),
            Column::Given => c.given = Some(v.to_string()),
            Column::Phone(kind) => {
                for p in pieces(&drop_notes(v)) {
                    c.phones.push((*kind, p));
                }
            }
            Column::Email => {
                for e in v.split([',', ';', ' ', '\n']).map(str::trim).filter(|e| !is_none_word(e)) {
                    c.emails.push(e.to_string());
                }
            }
            Column::Org => set(&mut c.org, v),
            Column::Department => set(&mut c.department, v),
            Column::Title => set(&mut c.title, v),
            Column::Address => set(&mut c.address, v),
            Column::Url => set(&mut c.url, v),
            Column::Uid => c.uid = Some(v.to_string()),
            Column::Note => notes.push(v.replace("\\n", "\n")),
            Column::Birthday => match parse_birthday(v).or_else(|| excel_serial(v)) {
                Some(b) => c.birthday = Some(b),
                None => errs.push(format!("생일을 읽을 수 없어요(값: {v}). 1990-05-15처럼 적어 주세요")),
            },
            Column::Groups => {
                for g in pieces(v) {
                    if !c.groups.contains(&g) {
                        c.groups.push(g);
                    }
                }
            }
        }
    }
    c.note = notes.join("\n");
    // Next to a given-name column, 이름 is the whole name, 김진 too. Without
    // one, 유 and 유진 are 유유진: given names of two syllables are far more
    // common than those of one.
    let whole = cols.contains(&Some(Column::Given));
    match (name, &c.family, &c.given) {
        (Some(n), Some(f), None) => match given_in(&n, f, if whole { 2 } else { 3 }) {
            Some(g) => {
                c.given = Some(g.to_string());
                c.name = n;
            }
            None if whole => c.name = n,
            None => c.given = Some(n),
        },
        (Some(n), _, _) => c.name = n,
        (None, _, _) => {}
    }
    // Name, numbers and addresses first, as a table has them.
    let mut all = crate::write::problems(&c);
    all.extend(errs);
    if all.is_empty() { Ok(c) } else { Err(all) }
}
