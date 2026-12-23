//! Korean postcodes and the 시·도 an address names.
//!
//! Since 2015-08-01 a Korean postcode (국가기초구역번호) has 5 digits and its first two
//! digits tell the 시·도: 서울 01-09, 경기 10-20, 인천 21-23, 강원 24-26, 충북 27-29, 세종 30,
//! 충남 31-33, 대전 34-35, 경북 36-40, 대구 41-43, 울산 44-45, 부산 46-49, 경남 50-53,
//! 전북 54-56, 전남 57-60, 광주 61-62, 제주 63 (research/labelprint/README.md has the
//! sources). The old 6-digit codes (`135-080`) were retired then.
//!
//! Areas renamed or moved that a list made a while ago may still spell the old way:
//! - 군위군 moved from 경상북도 to 대구광역시 on 2023-07-01; its postcodes changed from
//!   `39xxx` to `431xx`;
//! - 광주광역시 and 전라남도 became 전남광주통합특별시 on 2026-07-01;
//! - 인천 중구·동구·서구 became 제물포구·영종구·서해구·검단구 on 2026-07-01, and 영종 and
//!   검단 got new postcodes.

/// A first-level region (시·도).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Seoul,
    Busan,
    Daegu,
    Incheon,
    Gwangju,
    Daejeon,
    Ulsan,
    Sejong,
    Gyeonggi,
    Gangwon,
    Chungbuk,
    Chungnam,
    Jeonbuk,
    Jeonnam,
    Gyeongbuk,
    Gyeongnam,
    Jeju,
    /// 전남광주통합특별시 (from 2026-07-01): the former 광주광역시 and 전라남도.
    JeonnamGwangju,
}

impl Region {
    /// The short Korean name.
    pub fn name(self) -> &'static str {
        match self {
            Region::Seoul => "서울",
            Region::Busan => "부산",
            Region::Daegu => "대구",
            Region::Incheon => "인천",
            Region::Gwangju => "광주",
            Region::Daejeon => "대전",
            Region::Ulsan => "울산",
            Region::Sejong => "세종",
            Region::Gyeonggi => "경기",
            Region::Gangwon => "강원",
            Region::Chungbuk => "충북",
            Region::Chungnam => "충남",
            Region::Jeonbuk => "전북",
            Region::Jeonnam => "전남",
            Region::Gyeongbuk => "경북",
            Region::Gyeongnam => "경남",
            Region::Jeju => "제주",
            Region::JeonnamGwangju => "전남광주",
        }
    }

    /// Whether a postcode of region `code` fits an address in `self`.
    pub fn accepts(self, code: Region) -> bool {
        self == code || (self == Region::JeonnamGwangju && matches!(code, Region::Gwangju | Region::Jeonnam))
    }
}

/// First two digits of a postcode → its region (`None`: no postcode starts so).
pub fn region_of_prefix(two: u32) -> Option<Region> {
    Some(match two {
        1..=9 => Region::Seoul,
        10..=20 => Region::Gyeonggi,
        21..=23 => Region::Incheon,
        24..=26 => Region::Gangwon,
        27..=29 => Region::Chungbuk,
        30 => Region::Sejong,
        31..=33 => Region::Chungnam,
        34..=35 => Region::Daejeon,
        36..=40 => Region::Gyeongbuk,
        41..=43 => Region::Daegu,
        44..=45 => Region::Ulsan,
        46..=49 => Region::Busan,
        50..=53 => Region::Gyeongnam,
        54..=56 => Region::Jeonbuk,
        57..=60 => Region::Jeonnam,
        61..=62 => Region::Gwangju,
        63 => Region::Jeju,
        _ => return None,
    })
}

/// What a postcode cell holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Postcode {
    /// Nothing.
    Empty,
    /// A 5-digit postcode (as printed).
    Valid(String, Region),
    /// 5 digits no postcode starts with.
    Unknown(String),
    /// 4 digits: a Seoul postcode whose leading 0 a spreadsheet dropped (the 5-digit form).
    LostZero(String, Region),
    /// An old 6-digit postcode (`135-080`), as written.
    Old(String),
    /// Something else, as written.
    Bad(String),
}

impl Postcode {
    /// The text to print.
    pub fn print(&self) -> &str {
        match self {
            Postcode::Empty => "",
            Postcode::Valid(s, _) | Postcode::Unknown(s) | Postcode::LostZero(s, _) | Postcode::Old(s) | Postcode::Bad(s) => s,
        }
    }
}

/// Read a postcode cell.
pub fn postcode(cell: &str) -> Postcode {
    let t = cell.trim().trim_start_matches("우)").trim_start_matches('우').trim();
    let t = t.trim_matches(|c| matches!(c, '(' | ')' | '[' | ']' | '〒')).trim();
    if t.is_empty() {
        return Postcode::Empty;
    }
    let digits: String = t.chars().filter(char::is_ascii_digit).collect();
    let only = t.chars().all(|c| c.is_ascii_digit() || c == '-' || c == ' ');
    if only && digits.len() == 5 && t.chars().all(|c| c.is_ascii_digit()) {
        let two = digits[..2].parse().unwrap_or(0);
        return match region_of_prefix(two) {
            Some(r) => Postcode::Valid(digits, r),
            None => Postcode::Unknown(digits),
        };
    }
    if t.len() == 4 && t.chars().all(|c| c.is_ascii_digit()) {
        let five = format!("0{t}");
        let two = five[..2].parse().unwrap_or(0);
        if let Some(r) = region_of_prefix(two) {
            return Postcode::LostZero(five, r);
        }
        return Postcode::Bad(t.to_string());
    }
    if only && digits.len() == 6 && (t.len() == 6 || (t.len() == 7 && t.as_bytes()[3] == b'-')) {
        return Postcode::Old(t.to_string());
    }
    Postcode::Bad(t.to_string())
}

/// A postcode written at the start or the end of an address (`(06234) 서울…`, `06234 서울…`,
/// `[06234]`, `우)06234`, `… (06234)`): the code and the address without it.
pub fn split_postcode(address: &str) -> Option<(String, String)> {
    let a = address.trim();
    let starts = ["우)", "우 ", "(", "[", ""];
    for p in starts {
        if let Some(rest) = a.strip_prefix(p) {
            let rest = rest.trim_start();
            let n = rest.bytes().take_while(u8::is_ascii_digit).count();
            if n == 5 {
                let after = &rest[5..];
                let after = after.strip_prefix(')').or_else(|| after.strip_prefix(']')).unwrap_or(after);
                // `(06234)` must close, a bare code must be followed by a space
                if (p == "(" || p == "[") && after.len() == rest[5..].len() {
                    continue;
                }
                if p.is_empty() && !after.starts_with(' ') {
                    continue;
                }
                let tail = after.trim();
                if !tail.is_empty() {
                    return Some((rest[..5].to_string(), tail.to_string()));
                }
            }
        }
    }
    for (open, close) in [("(", ")"), ("[", "]")] {
        if let Some(body) = a.strip_suffix(close) {
            if let Some(k) = body.rfind(open) {
                let code = body[k + open.len()..].trim();
                if code.len() == 5 && code.bytes().all(|b| b.is_ascii_digit()) {
                    let head = body[..k].trim();
                    if !head.is_empty() {
                        return Some((code.to_string(), head.to_string()));
                    }
                }
            }
        }
    }
    None
}

const NAMES: &[(&str, Region)] = &[
    ("서울특별시", Region::Seoul),
    ("서울시", Region::Seoul),
    ("서울", Region::Seoul),
    ("부산광역시", Region::Busan),
    ("부산시", Region::Busan),
    ("부산", Region::Busan),
    ("대구광역시", Region::Daegu),
    ("대구시", Region::Daegu),
    ("대구", Region::Daegu),
    ("인천광역시", Region::Incheon),
    ("인천시", Region::Incheon),
    ("인천", Region::Incheon),
    ("광주광역시", Region::Gwangju),
    ("대전광역시", Region::Daejeon),
    ("대전시", Region::Daejeon),
    ("대전", Region::Daejeon),
    ("울산광역시", Region::Ulsan),
    ("울산시", Region::Ulsan),
    ("울산", Region::Ulsan),
    ("세종특별자치시", Region::Sejong),
    ("세종시", Region::Sejong),
    ("세종", Region::Sejong),
    ("경기도", Region::Gyeonggi),
    ("경기", Region::Gyeonggi),
    ("강원특별자치도", Region::Gangwon),
    ("강원도", Region::Gangwon),
    ("강원", Region::Gangwon),
    ("충청북도", Region::Chungbuk),
    ("충북", Region::Chungbuk),
    ("충청남도", Region::Chungnam),
    ("충남", Region::Chungnam),
    ("전북특별자치도", Region::Jeonbuk),
    ("전라북도", Region::Jeonbuk),
    ("전북", Region::Jeonbuk),
    ("전라남도", Region::Jeonnam),
    ("전남", Region::Jeonnam),
    ("경상북도", Region::Gyeongbuk),
    ("경북", Region::Gyeongbuk),
    ("경상남도", Region::Gyeongnam),
    ("경남", Region::Gyeongnam),
    ("제주특별자치도", Region::Jeju),
    ("제주도", Region::Jeju),
    ("제주", Region::Jeju),
    ("제주시", Region::Jeju),
    ("서귀포시", Region::Jeju),
    ("전남광주통합특별시", Region::JeonnamGwangju),
    ("광주특별시", Region::JeonnamGwangju),
];

/// 광주광역시's districts: `광주 북구` is 광주광역시, `광주시 오포읍` is 경기도 광주시.
const GWANGJU_GU: &[&str] = &["동구", "서구", "남구", "북구", "광산구"];

/// The region an address starts with, and the words after it.
pub fn address_region(address: &str) -> Option<(Region, Vec<&str>)> {
    let mut words = address.split_whitespace();
    let first = words.next()?;
    let first = first.trim_matches(|c: char| matches!(c, ',' | '(' | ')' | '[' | ']'));
    let rest: Vec<&str> = words.collect();
    if first == "광주" || first == "광주시" {
        let next = rest.first().copied().unwrap_or("");
        if GWANGJU_GU.contains(&next) {
            return Some((Region::Gwangju, rest));
        }
        if first == "광주시" && (next.ends_with('읍') || next.ends_with('면') || next.ends_with('동')) {
            return Some((Region::Gyeonggi, rest));
        }
        return None;
    }
    NAMES.iter().find(|(n, _)| *n == first).map(|&(_, r)| (r, rest))
}

/// A renamed or moved area an address still spells the old way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// 경상북도 군위군 (대구광역시 since 2023-07-01).
    GunwiMoved,
    /// 대구 군위군 with a `39xxx` postcode (its postcodes are `431xx` since 2023-07-01).
    GunwiOldCode,
    /// 광주광역시 or 전라남도 (전남광주통합특별시 since 2026-07-01).
    JeonnamGwangju,
    /// 인천 중구·동구·서구 (제물포구·영종구·서해구·검단구 since 2026-07-01).
    IncheonGu,
    /// The same in 영종 or 검단, which got new postcodes.
    IncheonNewCode,
}

/// Area changes that apply to an address (and its postcode).
pub fn changes(address: &str, code: &Postcode) -> Vec<Change> {
    let mut out = Vec::new();
    let Some((region, rest)) = address_region(address) else { return out };
    let second = rest.first().copied().unwrap_or("");
    match region {
        Region::Gyeongbuk if second.starts_with("군위") => out.push(Change::GunwiMoved),
        Region::Daegu if second.starts_with("군위") => {
            if let Postcode::Valid(c, _) = code {
                if c.starts_with("39") {
                    out.push(Change::GunwiOldCode);
                }
            }
        }
        Region::Gwangju | Region::Jeonnam => out.push(Change::JeonnamGwangju),
        Region::Incheon if matches!(second, "중구" | "동구" | "서구") => {
            if address.contains("영종") || address.contains("검단") {
                out.push(Change::IncheonNewCode);
            } else {
                out.push(Change::IncheonGu);
            }
        }
        _ => {}
    }
    out
}
