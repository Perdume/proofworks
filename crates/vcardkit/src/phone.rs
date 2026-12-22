//! Korean phone numbers: what people type (`010-1234-5678`, `01012345678`,
//! `+82 10-1234-5678`, `02)123-4567`, `1588-1234`) to one written form.
use alloc::format;
use alloc::string::String;

/// What kind of number a [`Phone`] is, from its first digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PhoneClass {
    /// 010, and the 011·016·017·018·019 numbers some people still keep.
    Mobile,
    /// 02 (Seoul).
    Seoul,
    /// 031–033, 041–044, 051–055, 061–064.
    Area,
    /// 070 (internet phones).
    Internet,
    /// 0502–0508 (personal numbers that forward to another phone).
    Personal,
    /// 080 (free calls).
    TollFree,
    /// 060.
    Premium,
    /// 15XX, 16XX and 18XX numbers of eight digits (no area code).
    Service,
    /// Three- or four-digit numbers such as 119, 114 or 1330.
    Short,
    /// A number with a country code other than +82.
    Foreign,
}

impl PhoneClass {
    pub fn as_str(self) -> &'static str {
        match self {
            PhoneClass::Mobile => "mobile",
            PhoneClass::Seoul => "seoul",
            PhoneClass::Area => "area",
            PhoneClass::Internet => "internet",
            PhoneClass::Personal => "personal",
            PhoneClass::TollFree => "toll-free",
            PhoneClass::Premium => "premium",
            PhoneClass::Service => "service",
            PhoneClass::Short => "short",
            PhoneClass::Foreign => "foreign",
        }
    }
}

/// How [`Phone::format`] writes a number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PhoneStyle {
    /// `010-1234-5678`, as dialled in Korea (the default).
    #[default]
    Domestic,
    /// `+82-10-1234-5678`, which also works from abroad (numbers that
    /// cannot be called from abroad, such as 1588-1234, stay domestic).
    International,
}

/// A phone number read by [`parse_phone`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Phone {
    pub class: PhoneClass,
    /// The digits as dialled in Korea (`01012345678`, `0212345678`,
    /// `15881234`); for [`PhoneClass::Foreign`], the country code and the
    /// number, without `+`.
    pub digits: String,
    /// Digits dialled after a pause (an extension), or empty.
    pub ext: String,
}

fn group(d: &str, sizes: &[usize]) -> String {
    let mut out = String::with_capacity(d.len() + 3);
    let mut at = 0;
    for s in sizes {
        if at + s >= d.len() {
            break;
        }
        out.push_str(&d[at..at + s]);
        out.push('-');
        at += s;
    }
    out.push_str(&d[at..]);
    out
}

impl Phone {
    /// `010-1234-5678`, `02-123-4567`, `0505-123-4567`, `1588-1234`, `119`,
    /// `+12025550123`; an extension follows a comma (a pause).
    pub fn domestic(&self) -> String {
        let d = self.digits.as_str();
        let n = d.len();
        let main = match self.class {
            PhoneClass::Seoul => group(d, if n == 9 { &[2, 3] } else { &[2, 4] }),
            PhoneClass::Personal => group(d, if n == 11 { &[4, 3] } else { &[4, 4] }),
            PhoneClass::Service => group(d, &[4]),
            PhoneClass::Short => String::from(d),
            PhoneClass::Foreign => format!("+{d}"),
            _ => group(d, if n == 10 { &[3, 3] } else { &[3, 4] }),
        };
        if self.ext.is_empty() { main } else { format!("{main},{}", self.ext) }
    }

    /// `+82-10-1234-5678`; numbers that cannot be called from abroad
    /// (15XX, short numbers) and foreign numbers as [`Phone::domestic`].
    pub fn international(&self) -> String {
        let dom = self.domestic();
        match self.class {
            PhoneClass::Service | PhoneClass::Short | PhoneClass::Foreign => dom,
            _ => format!("+82-{}", &dom[1..]),
        }
    }

    pub fn format(&self, style: PhoneStyle) -> String {
        match style {
            PhoneStyle::Domestic => self.domestic(),
            PhoneStyle::International => self.international(),
        }
    }
}

fn is_separator(c: char) -> bool {
    matches!(
        c,
        ' ' | '-' | '.' | '(' | ')' | '/' | '\t' | '\u{a0}' | '\u{2010}'
            ..='\u{2015}' | '\u{2212}' | '\u{3000}' | '\u{ff08}' | '\u{ff09}' | '\u{ff0d}'
    )
}

pub(crate) fn digit(c: char) -> Option<char> {
    match c {
        '0'..='9' => Some(c),
        '\u{ff10}'..='\u{ff19}' => char::from_u32(c as u32 - 0xff10 + u32::from(b'0')),
        _ => None,
    }
}

/// Reads a phone number as people write it in Korea. Separators (spaces,
/// hyphens, dots, brackets, full-width digits and hyphens) are dropped, `+82`
/// or `0082` (and `+82 (0)10`) become the domestic `010`, and an extension
/// after `,` `;` `p` `w` `x` `#`, `ext` or `내선` (`;ext=12` in a `tel:` link)
/// is kept. Special numbers may have an area code (`02-120`). `Err` says in
/// Korean why the value is not a number a phone can call.
///
/// ```
/// use vcardkit::{PhoneClass, parse_phone};
/// for s in ["010-1234-5678", "01012345678", "+82 10-1234-5678", "+82 (0)10 1234 5678", "010.1234.5678"] {
///     assert_eq!(parse_phone(s).unwrap().domestic(), "010-1234-5678");
/// }
/// assert_eq!(parse_phone("02)123-4567").unwrap().domestic(), "02-123-4567");
/// assert_eq!(parse_phone("031-123-4567 내선 12").unwrap().domestic(), "031-123-4567,12");
/// assert_eq!(parse_phone("1588-1234").unwrap().class, PhoneClass::Service);
/// assert_eq!(parse_phone("010-1234-5678").unwrap().international(), "+82-10-1234-5678");
/// assert!(parse_phone("123-4567").is_err()); // no area code
/// assert!(parse_phone("모름").is_err());
/// ```
pub fn parse_phone(s: &str) -> Result<Phone, &'static str> {
    let mut t = s.trim();
    if t.len() >= 4 && t.as_bytes()[..4].eq_ignore_ascii_case(b"tel:") {
        t = &t[4..];
    }
    let mut main = String::new();
    let mut ext = String::new();
    let mut plus = false;
    let mut in_ext = false;
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        if let Some(d) = digit(c) {
            if main.len() + ext.len() >= 24 {
                return Err("숫자가 너무 많아요");
            }
            if in_ext { ext.push(d) } else { main.push(d) }
        } else if (c == '+' || c == '\u{ff0b}') && main.is_empty() && !plus && !in_ext {
            plus = true;
        } else if is_separator(c) {
        } else if matches!(c, ',' | ';' | 'p' | 'P' | 'w' | 'W' | 'x' | 'X' | '#') && !main.is_empty() {
            in_ext = true;
        } else if matches!(c, 'e' | 'E') && !main.is_empty() {
            let x = it.next();
            let tt = it.next();
            if !matches!((x, tt), (Some('x' | 'X'), Some('t' | 'T'))) {
                return Err("숫자가 아닌 글자가 있어요");
            }
            in_ext = true;
        } else if c == '내' && !main.is_empty() && it.peek() == Some(&'선') {
            it.next();
            in_ext = true;
        } else if (c == '번' || matches!(c, '=' | ':') && ext.is_empty()) && in_ext {
        } else {
            return Err("숫자가 아닌 글자가 있어요");
        }
    }
    if main.is_empty() {
        return Err(if t.is_empty() { "비어 있어요" } else { "숫자가 없어요" });
    }
    if in_ext && ext.is_empty() {
        return Err("내선 번호가 비어 있어요");
    }
    let mk = |class, digits: String| Ok(Phone { class, digits, ext: ext.clone() });
    if plus || main.starts_with("0082") {
        let rest = if plus { main.as_str() } else { &main[2..] };
        if let Some(nsn) = rest.strip_prefix("82") {
            let nsn = nsn.strip_prefix('0').unwrap_or(nsn);
            if nsn.is_empty() {
                return Err("국가번호(+82) 뒤에 번호가 없어요");
            }
            let (class, d) = domestic(&format!("0{nsn}"))?;
            return mk(class, d);
        }
        if rest.starts_with('0') {
            return Err("국가번호는 0으로 시작하지 않아요");
        }
        if !(7..=15).contains(&rest.len()) {
            return Err("국가번호를 넣어 7~15자리여야 해요");
        }
        return mk(PhoneClass::Foreign, String::from(rest));
    }
    if main.starts_with("00") {
        return Err("국제전화 접두사(00X)로 시작해요. '+국가번호' 형식으로 적어 주세요");
    }
    if main.starts_with('0') {
        let (class, d) = domestic(&main)?;
        return mk(class, d);
    }
    if main.starts_with("82") && (10..=12).contains(&main.len()) {
        if let Ok((class, d)) = domestic(&format!("0{}", &main[2..])) {
            return mk(class, d);
        }
    }
    // Eight digits may also lack an area code.
    if main.len() > 8 && domestic(&format!("0{main}")).is_ok() {
        return Err("맨 앞의 0이 빠졌어요(엑셀은 숫자 칸의 앞 0을 지워요)");
    }
    if main.starts_with('1') {
        return match main.len() {
            8 if matches!(&main[..2], "15" | "16" | "18") => mk(PhoneClass::Service, main),
            3 | 4 => mk(PhoneClass::Short, main),
            7 | 8 => Err("지역번호(02, 031 등)가 없어요"),
            _ => Err("1로 시작하는 번호는 1588-1234처럼 8자리이거나 119처럼 짧아야 해요"),
        };
    }
    if (7..=8).contains(&main.len()) {
        return Err("지역번호(02, 031 등)가 없어요");
    }
    Err("자리 수가 맞지 않아요")
}

/// Whether `d` is what follows an area code in 02-120 (Seoul's call centre) or
/// 031-1330 (tourist information): 1XX or 13XX.
fn special(d: &str) -> bool {
    d.len() == 3 && d.starts_with('1') || d.len() == 4 && d.starts_with("13")
}

/// A domestic number (starting with 0) checked against its prefix.
fn domestic(d: &str) -> Result<(PhoneClass, String), &'static str> {
    let n = d.len();
    let b = d.as_bytes();
    let class = if let Some(rest) = d.strip_prefix("02") {
        if !(9..=10).contains(&n) && !special(rest) {
            return Err("02 번호는 9~10자리여야 해요");
        }
        PhoneClass::Seoul
    } else if n < 3 {
        return Err("자리 수가 모자라요");
    } else {
        match &d[..3] {
            "010" => {
                if n != 11 {
                    return Err("010 휴대폰 번호는 11자리여야 해요");
                }
                PhoneClass::Mobile
            }
            "011" | "016" | "017" | "018" | "019" => {
                if !(10..=11).contains(&n) {
                    return Err("휴대폰 번호는 10~11자리여야 해요");
                }
                PhoneClass::Mobile
            }
            "031" | "032" | "033" | "041" | "042" | "043" | "044" | "051" | "052" | "053" | "054" | "055" | "061"
            | "062" | "063" | "064" => {
                if !(10..=11).contains(&n) && !special(&d[3..]) {
                    return Err("지역번호가 있는 번호는 10~11자리여야 해요");
                }
                PhoneClass::Area
            }
            "070" | "080" | "060" => {
                if !(10..=11).contains(&n) {
                    return Err("070·080·060 번호는 10~11자리여야 해요");
                }
                match b[1] {
                    b'7' => PhoneClass::Internet,
                    b'8' => PhoneClass::TollFree,
                    _ => PhoneClass::Premium,
                }
            }
            "050" if n > 3 && (b'2'..=b'8').contains(&b[3]) => {
                if !(11..=12).contains(&n) {
                    return Err("050X 번호는 11~12자리여야 해요");
                }
                PhoneClass::Personal
            }
            _ => return Err("없는 지역번호예요"),
        }
    };
    Ok((class, String::from(d)))
}
