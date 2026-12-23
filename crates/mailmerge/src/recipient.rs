//! Who gets each message: phone numbers for texts, addresses for e-mail.
//!
//! A mobile number is written `010-1234-5678` whatever way the list has it (`01012345678`,
//! `010 1234 5678`, `+82 10-1234-5678`). A number Excel stored as a number has lost its
//! leading zero (`1012345678`): it is restored and pointed out. Landlines and service
//! numbers cannot get texts. An address must be a valid e-mail address (the HTML Standard's
//! definition, [`emailguard::html::is_valid_email`]) with a dot in its domain, and common
//! slips in the big Korean and world mail domains (`naver.con`, `gmial.com`, `hanmail.ent`)
//! are pointed out with the likely address.

/// What [`check_phone`] made of a cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phone {
    /// A mobile number, written `010-1234-5678`.
    Mobile(String),
    /// A mobile number whose leading 0 Excel dropped (`1012345678`), written with it.
    LostZero(String),
    /// A landline, internet phone or company number: no texts.
    NotMobile(String),
    /// Not a phone number.
    Bad,
    /// An empty cell.
    Empty,
}

impl Phone {
    /// The number to send to, if there is one.
    pub fn number(&self) -> Option<&str> {
        match self {
            Phone::Mobile(n) | Phone::LostZero(n) => Some(n),
            _ => None,
        }
    }
}

fn group(d: &str, cuts: &[usize]) -> String {
    let mut out = String::with_capacity(d.len() + cuts.len());
    let mut at = 0;
    for &c in cuts {
        out.push_str(&d[at..c]);
        out.push('-');
        at = c;
    }
    out.push_str(&d[at..]);
    out
}

/// Reads a phone number cell.
pub fn check_phone(cell: &str) -> Phone {
    let s = cell.trim();
    if s.is_empty() {
        return Phone::Empty;
    }
    if !s.chars().all(|c| c.is_ascii_digit() || " -.()+\u{2010}\u{2011}\u{2012}\u{2013}\u{2212}".contains(c)) {
        return Phone::Bad;
    }
    let mut d: String = s.chars().filter(char::is_ascii_digit).collect();
    if s.starts_with('+') || (d.starts_with("82") && d.len() >= 11 && !d.starts_with("820")) {
        match d.strip_prefix("82") {
            Some(rest) => d = format!("0{}", rest.trim_start_matches('0')),
            None => return Phone::Bad,
        }
    }
    let n = d.len();
    let b = d.as_bytes();
    if n == 11 && d.starts_with("010") {
        return Phone::Mobile(group(&d, &[3, 7]));
    }
    if (n == 10 || n == 11) && b[0] == b'0' && b[1] == b'1' && matches!(b[2], b'1' | b'6' | b'7' | b'8' | b'9') {
        return Phone::Mobile(group(&d, &[3, n - 4]));
    }
    if n == 10 && d.starts_with("10") {
        return Phone::LostZero(group(&format!("0{d}"), &[3, 7]));
    }
    // Seoul 02, area codes 031-064, internet 070, personal 050x, company 15xx/16xx/18xx
    if d.starts_with("02") && (n == 9 || n == 10) {
        return Phone::NotMobile(group(&d, &[2, n - 4]));
    }
    if b.first() == Some(&b'0') && (n == 10 || n == 11) && matches!(b[1], b'3'..=b'7') {
        return Phone::NotMobile(group(&d, &[3, n - 4]));
    }
    if n == 12 && d.starts_with("050") {
        return Phone::NotMobile(group(&d, &[4, 8]));
    }
    if n == 8 && matches!(&d[..2], "15" | "16" | "18") {
        return Phone::NotMobile(group(&d, &[4]));
    }
    Phone::Bad
}

/// What [`check_email`] made of a cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Email {
    /// A valid address (trimmed).
    Ok(String),
    /// Valid, but its domain looks like a slip of a common one: (address, likely address).
    Typo(String, String),
    /// Not an e-mail address.
    Bad,
    /// An empty cell.
    Empty,
}

impl Email {
    /// The address to send to, if there is one.
    pub fn address(&self) -> Option<&str> {
        match self {
            Email::Ok(a) | Email::Typo(a, _) => Some(a),
            _ => None,
        }
    }
}

/// Slips seen in the domains of Korean lists, with the domain meant.
const TYPOS: &[(&str, &[&str])] = &[
    (
        "naver.com",
        &[
            "naver.con",
            "naver.co",
            "naver.cm",
            "naver.cpm",
            "nave.com",
            "navr.com",
            "naber.com",
            "navar.com",
            "naver.om",
            "naer.com",
            "naevr.com",
        ],
    ),
    (
        "gmail.com",
        &[
            "gmail.con",
            "gmail.co",
            "gmail.cm",
            "gmail.cpm",
            "gmial.com",
            "gmai.com",
            "gamil.com",
            "gmaill.com",
            "gnail.com",
            "gmail.om",
            "gmal.com",
        ],
    ),
    (
        "hanmail.net",
        &[
            "hanmail.ne",
            "hanmail.nte",
            "hanmail.met",
            "hanmail.ent",
            "hanmail.nt",
            "hanmial.net",
            "hanmai.net",
            "hanmil.net",
            "hamail.net",
            "hanmail.con",
        ],
    ),
    ("daum.net", &["daum.ne", "daum.nte", "daum.met", "daum.ent", "duam.net", "daum.nt"]),
    ("nate.com", &["nate.con", "nate.co", "nate.cm", "nat.com", "naet.com"]),
    ("kakao.com", &["kakao.con", "kakao.co", "kakoa.com", "kakao.cm"]),
    ("hotmail.com", &["hotmail.con", "hotmail.co", "hotmial.com", "hotmai.com"]),
    ("outlook.com", &["outlook.con", "outlook.co", "outlok.com"]),
    ("icloud.com", &["icloud.con", "icloud.co", "iclod.com", "icoud.com"]),
    ("yahoo.com", &["yahoo.con", "yaho.com", "yahooo.com"]),
];

/// Reads an e-mail address cell.
pub fn check_email(cell: &str) -> Email {
    let s = cell.trim();
    if s.is_empty() {
        return Email::Empty;
    }
    let s = s.strip_prefix("mailto:").unwrap_or(s);
    if !emailguard::html::is_valid_email(s) {
        return Email::Bad;
    }
    let Some((local, domain)) = s.rsplit_once('@') else { return Email::Bad };
    if !domain.contains('.') || domain.ends_with('.') {
        return Email::Bad;
    }
    let lower = domain.to_ascii_lowercase();
    for (right, slips) in TYPOS {
        if slips.contains(&lower.as_str()) {
            return Email::Typo(String::from(s), format!("{local}@{right}"));
        }
    }
    Email::Ok(String::from(s))
}

/// Header words of a phone number column.
const PHONE_WORDS: &[&str] =
    &["휴대폰", "핸드폰", "휴대전화", "전화", "연락처", "핸폰", "폰번호", "phone", "mobile", "cell", "tel", "hp"];
/// Header words of an e-mail column.
const EMAIL_WORDS: &[&str] = &["이메일", "메일", "전자우편", "email", "e-mail", "mail"];

fn header_key(h: &str) -> String {
    h.chars().filter(|c| !c.is_whitespace() && *c != '_').flat_map(char::to_lowercase).collect()
}

/// Whom a cell reaches: the mobile number, or for `email` the address.
fn target(cell: &str, email: bool) -> Option<String> {
    if email { check_email(cell).address().map(String::from) } else { check_phone(cell).number().map(String::from) }
}

/// What the header and the cells of a column say about it.
struct Column {
    at: usize,
    /// The header names a phone number (for `email`, an address).
    named: bool,
    /// Cells with a value, those a message can go to, and those that are at least a phone
    /// number (landlines).
    filled: usize,
    good: usize,
    numbers: usize,
}

fn survey(columns: &[String], rows: &[Vec<String>], email: bool) -> Vec<Column> {
    let words = if email { EMAIL_WORDS } else { PHONE_WORDS };
    let one = |(at, h): (usize, &String)| {
        let k = header_key(h);
        let named = words.iter().any(|w| k.contains(w)) && !(email && k.contains("전화"));
        let mut c = Column { at, named, filled: 0, good: 0, numbers: 0 };
        for v in rows.iter().filter_map(|r| r.get(at)).filter(|v| !v.trim().is_empty()) {
            c.filled += 1;
            c.good += usize::from(target(v, email).is_some());
            c.numbers += usize::from(!email && check_phone(v) != Phone::Bad);
        }
        c
    };
    columns.iter().enumerate().map(one).collect()
}

/// Most of a column: six in ten of its values.
fn most(n: usize, filled: usize) -> bool {
    n > 0 && n * 10 >= filled * 6
}

/// The column that holds the recipients. Among the columns that hold any, the first one
/// named for them, passing over one that is mostly something else (landlines, a consent) if
/// there is another; then an unnamed one that mostly holds them. When no column holds any:
/// the first one with such a name, or one that is mostly landlines. `None` when no column
/// looks like it.
pub fn guess_column(columns: &[String], rows: &[Vec<String>], email: bool) -> Option<usize> {
    let cols = survey(columns, rows, email);
    // `max_by_key` gives the last of equals, so the columns are taken from the right
    let holding = cols.iter().rev().filter(|c| c.good > 0 && c.named || most(c.good, c.filled));
    let best = holding.max_by_key(|c| if c.named { (1 + usize::from(c.good * 2 >= c.filled), 0) } else { (0, c.good) });
    best.or_else(|| cols.iter().find(|c| c.named))
        .or_else(|| cols.iter().rev().filter(|c| most(c.numbers, c.filled)).max_by_key(|c| c.numbers))
        .map(|c| c.at)
}

/// The columns besides `chosen` that may have been meant: named for the recipients and
/// holding any, or holding one for at least half of the rows. Not one that reaches the
/// same people.
pub fn other_columns(columns: &[String], rows: &[Vec<String>], email: bool, chosen: usize) -> Vec<usize> {
    let to = |r: &Vec<String>, c: usize| r.get(c).and_then(|v| target(v, email));
    survey(columns, rows, email)
        .iter()
        .filter(|c| c.at != chosen && c.good > 0 && (c.named || c.good * 2 >= rows.len() && most(c.good, c.filled)))
        .filter(|c| rows.iter().any(|r| to(r, c.at) != to(r, chosen)))
        .map(|c| c.at)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones() {
        for s in [
            "010-1234-5678",
            "01012345678",
            "010 1234 5678",
            "010.1234.5678",
            "+82 10-1234-5678",
            "+821012345678",
            "(010)1234-5678",
        ] {
            assert_eq!(check_phone(s), Phone::Mobile(String::from("010-1234-5678")), "{s}");
        }
        assert_eq!(check_phone("1012345678"), Phone::LostZero(String::from("010-1234-5678")));
        assert_eq!(check_phone("011-123-4567"), Phone::Mobile(String::from("011-123-4567")));
        assert_eq!(check_phone("02-123-4567"), Phone::NotMobile(String::from("02-123-4567")));
        assert_eq!(check_phone("031-1234-5678"), Phone::NotMobile(String::from("031-1234-5678")));
        assert_eq!(check_phone("070-1234-5678"), Phone::NotMobile(String::from("070-1234-5678")));
        assert_eq!(check_phone("1588-1234"), Phone::NotMobile(String::from("1588-1234")));
        assert_eq!(check_phone("010-1234-567"), Phone::Bad);
        assert_eq!(check_phone("김민수"), Phone::Bad);
        assert_eq!(check_phone("  "), Phone::Empty);
    }

    #[test]
    fn emails() {
        assert_eq!(check_email(" a.b@naver.com "), Email::Ok(String::from("a.b@naver.com")));
        assert_eq!(
            check_email("kim@naver.con"),
            Email::Typo(String::from("kim@naver.con"), String::from("kim@naver.com"))
        );
        assert_eq!(check_email("kim@gmial.com").address(), Some("kim@gmial.com"));
        assert_eq!(check_email("kim@localhost"), Email::Bad);
        assert_eq!(check_email("kim naver.com"), Email::Bad);
        assert_eq!(check_email("kim@@naver.com"), Email::Bad);
        assert_eq!(check_email(""), Email::Empty);
    }

    #[test]
    fn columns() {
        let cols: Vec<String> = ["이름", "학부모 휴대폰", "메일 주소"].iter().map(|s| s.to_string()).collect();
        assert_eq!(guess_column(&cols, &[], false), Some(1));
        assert_eq!(guess_column(&cols, &[], true), Some(2));
        let cols: Vec<String> = ["이름", "번호"].iter().map(|s| s.to_string()).collect();
        let rows = vec![
            vec![String::from("가"), String::from("010-1111-2222")],
            vec![String::from("나"), String::from("01033334444")],
        ];
        assert_eq!(guess_column(&cols, &rows, false), Some(1));
        assert_eq!(guess_column(&cols, &rows, true), None);
    }
}
