//! Generalization hierarchies: level 0 is the value read (and normalized),
//! the last level is `*` for everyone.
use crate::region;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// A generalization hierarchy. Level 0 is the value itself (normalized), the
/// last level is `*` for everyone.
#[derive(Clone, Debug, PartialEq)]
pub enum Hierarchy {
    /// 그대로 → `*` (sex, marital status).
    Keep,
    /// 그대로 → 5세 → 10세 → 20세 → `*`; `top` folds older ages into "N세 이상"
    /// from level 1 up.
    Age {
        /// Last band ("90세 이상"), if any.
        top: Option<u32>,
    },
    /// The same levels as [`Hierarchy::Age`], with bands counted from `start`
    /// (ages below it are one band, "N세 미만"): `start: 1` gives 1-5, 6-10, ...
    AgeBands {
        /// First age of the first band.
        start: u32,
        /// Last band ("90세 이상"), if any.
        top: Option<u32>,
    },
    /// 일 → 월 → 분기 → 연 → `*`.
    Date,
    /// 시군구 → 시도 → 권역 → `*`.
    Region,
    /// 5자리 → 4자리 → 3자리 → `*`.
    Postcode,
    /// 한국표준직업분류 code → 대분류 → `*`.
    Occupation,
    /// User mapping tables, level i → level i+1, then `*`.
    Custom(Vec<Vec<(String, String)>>),
    /// 그대로 → last n characters as `*` → `*`.
    Mask(usize),
}

const AGE: &[&str] = &["그대로", "5세", "10세", "20세", "*"];
const DATE: &[&str] = &["일", "월", "분기", "연", "*"];
const REGION: &[&str] = &["시군구", "시도", "권역", "*"];
const POST: &[&str] = &["5자리", "4자리", "3자리", "*"];
const OCC: &[&str] = &["세분류", "대분류", "*"];
const KEEP: &[&str] = &["그대로", "*"];
const MASK: &[&str] = &["그대로", "뒤 가림", "*"];

/// 한국표준직업분류 대분류 (7th and 8th revisions).
const MAJOR: &[(char, &str)] = &[
    ('1', "관리자"),
    ('2', "전문가 및 관련 종사자"),
    ('3', "사무 종사자"),
    ('4', "서비스 종사자"),
    ('5', "판매 종사자"),
    ('6', "농림어업 숙련 종사자"),
    ('7', "기능원 및 관련 기능 종사자"),
    ('8', "장치·기계 조작 및 조립 종사자"),
    ('9', "단순노무 종사자"),
    ('A', "군인"),
];

impl Hierarchy {
    /// Number of levels, counting level 0 and `*`.
    pub fn levels(&self) -> usize {
        match self {
            Hierarchy::Keep => 2,
            Hierarchy::Age { .. } | Hierarchy::AgeBands { .. } | Hierarchy::Date => 5,
            Hierarchy::Region | Hierarchy::Postcode => 4,
            Hierarchy::Occupation | Hierarchy::Mask(_) => 3,
            Hierarchy::Custom(m) => m.len() + 2,
        }
    }

    /// Short Korean name of level `i` ("그대로", "5세", "시도", ...).
    pub fn level_name(&self, i: usize) -> String {
        let t: &[&str] = match self {
            Hierarchy::Keep => KEEP,
            Hierarchy::Age { .. } | Hierarchy::AgeBands { .. } => AGE,
            Hierarchy::Date => DATE,
            Hierarchy::Region => REGION,
            Hierarchy::Postcode => POST,
            Hierarchy::Occupation => OCC,
            Hierarchy::Mask(_) => MASK,
            Hierarchy::Custom(m) => {
                return if i == 0 {
                    "그대로".into()
                } else if i > m.len() {
                    "*".into()
                } else {
                    format!("{i}단계")
                };
            }
        };
        t.get(i).copied().unwrap_or("*").to_string()
    }

    /// The value at level `level`, or `None` when the value cannot be read
    /// at that level (it is then kept as it is and reported). A blank cell
    /// stays blank below `*`.
    pub fn generalize(&self, v: &str, level: usize) -> Option<String> {
        let top = self.levels() - 1;
        if level >= top {
            return Some("*".into());
        }
        let v = v.trim();
        if v.is_empty() {
            return Some(String::new());
        }
        match self {
            Hierarchy::Keep => Some(v.to_string()),
            Hierarchy::Age { top: cap } => age_band(parse_age(v)?, level, 0, *cap),
            Hierarchy::AgeBands { start, top: cap } => age_band(parse_age(v)?, level, *start, *cap),
            Hierarchy::Date => {
                let (y, m, d) = parse_date(v)?;
                Some(match level {
                    0 => format!("{y:04}-{m:02}-{d:02}"),
                    1 => format!("{y:04}-{m:02}"),
                    2 => format!("{y:04} {}분기", (m - 1) / 3 + 1),
                    _ => format!("{y:04}"),
                })
            }
            Hierarchy::Region => {
                let p = region::parse(v)?;
                match level {
                    0 => p.unit.map(region::unit_label),
                    1 => Some(region::sido_short(p.sido).to_string()),
                    _ => Some(region::sido_area(p.sido).to_string()),
                }
            }
            Hierarchy::Postcode => {
                let p = parse_postcode(v)?;
                Some(format!("{}{}", &p[..5 - level], "*".repeat(level)))
            }
            Hierarchy::Occupation => {
                // a code first: "2311", "2311 간호사", "A01" (군인)
                let code: String = v
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                let first = code.chars().next()?.to_ascii_uppercase();
                if code.len() > 5 || !code[1..].bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let major = MAJOR.iter().find(|(c, _)| *c == first)?;
                Some(if level == 0 {
                    code.to_ascii_uppercase()
                } else {
                    format!("{} {}", major.0, major.1)
                })
            }
            Hierarchy::Custom(maps) => {
                let mut cur = v.to_string();
                for m in maps.iter().take(level) {
                    cur = m
                        .iter()
                        .find(|(a, _)| a.trim() == cur)
                        .map(|(_, b)| b.trim().to_string())?;
                }
                Some(cur)
            }
            Hierarchy::Mask(n) => {
                if level == 0 {
                    return Some(v.to_string());
                }
                let cs: Vec<char> = v.chars().collect();
                let keep = cs.len().saturating_sub(*n);
                Some(cs[..keep].iter().collect::<String>() + &"*".repeat(cs.len() - keep))
            }
        }
    }

    /// The grouping key at `level`: the generalized value, or for a value
    /// that cannot be read there the value at the highest lower level that
    /// can, else the trimmed text. The flag is false for such a fallback.
    pub(crate) fn key(&self, v: &str, level: usize) -> (String, bool) {
        if let Some(g) = self.generalize(v, level) {
            return (g, true);
        }
        for lv in (0..level).rev() {
            if let Some(g) = self.generalize(v, lv) {
                return (g, false);
            }
        }
        (v.trim().to_string(), false)
    }
}

fn age_band(a: u32, level: usize, start: u32, cap: Option<u32>) -> Option<String> {
    if level == 0 {
        return Some(a.to_string());
    }
    if let Some(c) = cap {
        if a >= c {
            return Some(format!("{c}세 이상"));
        }
    }
    if a < start {
        return Some(format!("{start}세 미만"));
    }
    let w = [1, 5, 10, 20][level];
    let lo = start + (a - start) / w * w;
    let hi = match cap {
        Some(c) => (lo + w - 1).min(c - 1),
        None => lo + w - 1,
    };
    Some(format!("{lo}-{hi}"))
}

/// An age in years: "34", "34세", "만 34세", "34살", "34.0"; 0 to 130.
pub fn parse_age(v: &str) -> Option<u32> {
    let t = v
        .trim()
        .trim_start_matches('만')
        .trim()
        .trim_end_matches('세')
        .trim_end_matches('살')
        .trim();
    let t = t.strip_suffix(".0").unwrap_or(t);
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) || t.len() > 3 {
        return None;
    }
    let a: u32 = t.parse().ok()?;
    (a <= 130).then_some(a)
}

fn days_in(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        _ => 28,
    }
}

/// A date from `YYYY-MM-DD`, `YYYY.M.D`, `YYYY. M. D.`, `YYYY/M/D`,
/// `YYYYMMDD`, `YYYY년 M월 D일` (a time after it is ignored), or an Excel
/// serial day number (1900 system, 1 = 1900-01-01, up to 9999-12-31).
pub fn parse_date(v: &str) -> Option<(i32, u32, u32)> {
    let t = v.trim();
    let t = t.split('T').next().unwrap_or(t);
    let t = match t.find(' ') {
        // "2024-03-05 10:00" → drop the time; "2024. 3. 5." keeps its spaces
        Some(i) if t[i..].contains(':') => &t[..i],
        _ => t,
    };
    if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) {
        if t.len() == 8 {
            let (y, m, d) = (
                t[..4].parse().ok()?,
                t[4..6].parse().ok()?,
                t[6..].parse().ok()?,
            );
            return valid(y, m, d);
        }
        // Excel serial: 1900 system, 60 is the phantom 1900-02-29
        if t.len() > 7 {
            return None;
        }
        let n: i64 = t.parse().ok()?;
        if !(1..=2_958_465).contains(&n) || n == 60 {
            return None;
        }
        return Some(civil(if n < 60 { n - 1 } else { n - 2 } - 25_567));
    }
    let nums: Vec<&str> = t
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .collect();
    if nums.len() != 3 || nums[0].len() != 4 || nums[1].len() > 2 || nums[2].len() > 2 {
        return None;
    }
    if !t
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | '/' | ' ' | '년' | '월' | '일'))
    {
        return None;
    }
    valid(
        nums[0].parse().ok()?,
        nums[1].parse().ok()?,
        nums[2].parse().ok()?,
    )
}

fn valid(y: i32, m: u32, d: u32) -> Option<(i32, u32, u32)> {
    ((1000..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days_in(y, m))
        .then_some((y, m, d))
}

/// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

/// A 5-digit postcode; 4 digits are taken as one whose leading 0 a
/// spreadsheet dropped (01000-09999).
fn parse_postcode(v: &str) -> Option<String> {
    let t = v.trim();
    if !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match t.len() {
        5 => Some(t.to_string()),
        4 => Some(format!("0{t}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hierarchies() {
        let a = Hierarchy::Age { top: Some(90) };
        assert_eq!(a.generalize("34", 0).as_deref(), Some("34"));
        assert_eq!(a.generalize("34세", 1).as_deref(), Some("30-34"));
        assert_eq!(a.generalize("만 34세", 2).as_deref(), Some("30-39"));
        assert_eq!(a.generalize("34", 3).as_deref(), Some("20-39"));
        assert_eq!(a.generalize("95", 2).as_deref(), Some("90세 이상"));
        assert_eq!(a.generalize("85", 3).as_deref(), Some("80-89"));
        assert_eq!(a.generalize("abc", 1), None);
        assert_eq!(a.generalize("-3", 0), None);
        assert_eq!(a.generalize("abc", 4).as_deref(), Some("*"));
        let b = Hierarchy::AgeBands {
            start: 1,
            top: None,
        };
        assert_eq!(b.generalize("5", 1).as_deref(), Some("1-5"));
        assert_eq!(b.generalize("6", 1).as_deref(), Some("6-10"));
        assert_eq!(b.generalize("0", 2).as_deref(), Some("1세 미만"));
        let d = Hierarchy::Date;
        for v in [
            "2024-03-05",
            "2024.3.5",
            "2024. 3. 5.",
            "2024/03/05",
            "20240305",
            "2024년 3월 5일",
            "45356",
            "2024-03-05 10:30",
            "2024-03-05T10:30:00",
        ] {
            assert_eq!(d.generalize(v, 0).as_deref(), Some("2024-03-05"), "{v}");
        }
        assert_eq!(d.generalize("2024-03-05", 2).as_deref(), Some("2024 1분기"));
        assert_eq!(d.generalize("2024-02-30", 0), None);
        assert_eq!(d.generalize("1", 0).as_deref(), Some("1900-01-01"));
        assert_eq!(d.generalize("61", 0).as_deref(), Some("1900-03-01"));
        let r = Hierarchy::Region;
        assert_eq!(
            r.generalize("서울특별시 종로구 세종대로 209", 0).as_deref(),
            Some("서울 종로구")
        );
        assert_eq!(
            r.generalize("강원특별자치도 춘천시", 2).as_deref(),
            Some("강원권")
        );
        assert_eq!(r.generalize("서울", 0), None);
        assert_eq!(r.generalize("서울", 1).as_deref(), Some("서울"));
        assert_eq!(r.key("서울특별시", 0), ("서울특별시".into(), false));
        assert_eq!(r.generalize("중구", 1), None);
        assert_eq!(r.generalize("1111010100", 1).as_deref(), Some("서울"));
        let p = Hierarchy::Postcode;
        assert_eq!(p.generalize("3121", 1).as_deref(), Some("0312*"));
        assert_eq!(p.generalize("03121", 2).as_deref(), Some("031**"));
        assert_eq!(
            Hierarchy::Occupation.generalize("2311", 1).as_deref(),
            Some("2 전문가 및 관련 종사자")
        );
        assert_eq!(
            Hierarchy::Occupation.generalize("a01", 0).as_deref(),
            Some("A01")
        );
        let m = Hierarchy::Mask(3);
        assert_eq!(m.generalize("2024123", 0).as_deref(), Some("2024123"));
        assert_eq!(m.generalize("2024123", 1).as_deref(), Some("2024***"));
        assert_eq!(m.generalize("2024123", 2).as_deref(), Some("*"));
        let c = Hierarchy::Custom(alloc::vec![
            alloc::vec![
                ("내과".into(), "의료".into()),
                ("외과".into(), "의료".into())
            ],
            alloc::vec![("의료".into(), "보건".into())],
        ]);
        assert_eq!(c.levels(), 4);
        assert_eq!(c.generalize("외과", 2).as_deref(), Some("보건"));
        assert_eq!(c.generalize("치과", 1), None);
        assert_eq!(c.key("치과", 2), ("치과".into(), false));
        assert_eq!(c.level_name(1), "1단계");
        assert_eq!(Hierarchy::Keep.generalize("  ", 0).as_deref(), Some(""));
    }
}
