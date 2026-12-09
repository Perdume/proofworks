//! Reading Korean region text: 시군구 → 시도 → 권역.
//!
//! The table is the official 법정동코드 list (`region_table.rs`, SPEC.md).
//! The 시군구 level is the unit of a 시, 군 or 자치구: an 일반구 of a 시
//! (수원시 장안구) is folded into the 시, so every row says its region at
//! the same grain. Abolished names and codes found in older data map to the
//! unit that took them over (강원도 → 강원특별자치도, 전라북도 →
//! 전북특별자치도, 광주광역시 and 전라남도 → 전남광주통합특별시, 인천 남구
//! → 미추홀구, 경북 군위군 → 대구 군위군, ...). The two 인천 구 split on
//! 2026-07-01 (중구, 서구) are placed by their 동 when the text names one,
//! otherwise kept as the old unit ("인천 중구(옛)").
use crate::region_table::{GU, OLD, SPLIT, UNITS};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Current 시도 code → (short name, 권역).
const SIDO_INFO: &[(u8, &str, &str)] = &[
    (11, "서울", "수도권"),
    (12, "전남광주", "호남권"),
    (26, "부산", "영남권"),
    (27, "대구", "영남권"),
    (28, "인천", "수도권"),
    (30, "대전", "충청권"),
    (31, "울산", "영남권"),
    (36, "세종", "충청권"),
    (41, "경기", "수도권"),
    (43, "충북", "충청권"),
    (44, "충남", "충청권"),
    (47, "경북", "영남권"),
    (48, "경남", "영남권"),
    (50, "제주", "제주권"),
    (51, "강원", "강원권"),
    (52, "전북", "호남권"),
];

/// Every spelling of a 시도 (current or abolished) → current code.
const SIDO_NAMES: &[(&str, u8)] = &[
    ("서울", 11),
    ("서울시", 11),
    ("서울특별시", 11),
    ("부산", 26),
    ("부산시", 26),
    ("부산광역시", 26),
    ("대구", 27),
    ("대구시", 27),
    ("대구광역시", 27),
    ("인천", 28),
    ("인천시", 28),
    ("인천광역시", 28),
    ("광주", 12),
    ("광주광역시", 12),
    ("대전", 30),
    ("대전시", 30),
    ("대전광역시", 30),
    ("울산", 31),
    ("울산시", 31),
    ("울산광역시", 31),
    ("세종", 36),
    ("세종시", 36),
    ("세종특별자치시", 36),
    ("경기", 41),
    ("경기도", 41),
    ("강원", 51),
    ("강원도", 51),
    ("강원특별자치도", 51),
    ("충북", 43),
    ("충청북도", 43),
    ("충남", 44),
    ("충청남도", 44),
    ("전북", 52),
    ("전라북도", 52),
    ("전북특별자치도", 52),
    ("전남", 12),
    ("전라남도", 12),
    ("전남광주", 12),
    ("전남광주특별시", 12),
    ("전남광주통합특별시", 12),
    ("경북", 47),
    ("경상북도", 47),
    ("경남", 48),
    ("경상남도", 48),
    ("제주", 50),
    ("제주도", 50),
    ("제주특별자치도", 50),
];

/// Where a value lies: the current 시도 and, when known, the 시군구 unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub sido: u8,
    pub unit: Option<UnitRef>,
}

/// A 시군구 unit: a current one (code), or an old one that was split and
/// whose 동 is unknown (old code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnitRef {
    Cur(u32),
    Old(u32),
}

pub(crate) fn sido_short(code: u8) -> &'static str {
    SIDO_INFO.iter().find(|s| s.0 == code).map_or("?", |s| s.1)
}

pub(crate) fn sido_area(code: u8) -> &'static str {
    SIDO_INFO.iter().find(|s| s.0 == code).map_or("?", |s| s.2)
}

fn sido_of(word: &str) -> Option<u8> {
    SIDO_NAMES.iter().find(|(n, _)| *n == word).map(|s| s.1)
}

fn unit_name(code: u32) -> Option<&'static str> {
    UNITS.iter().find(|u| u.0 == code).map(|u| u.1)
}

/// The label of a unit at the 시군구 level: "서울 종로구", "세종",
/// "인천 중구(옛)".
pub(crate) fn unit_label(u: UnitRef) -> String {
    match u {
        UnitRef::Cur(36110) => String::from("세종"),
        UnitRef::Cur(c) => format!(
            "{} {}",
            sido_short((c / 1000) as u8),
            unit_name(c).unwrap_or("?")
        ),
        UnitRef::Old(c) => {
            let name = OLD.iter().find(|o| o.0 == c).map_or("?", |o| o.1);
            let last = name.rsplit(' ').next().unwrap_or(name);
            format!("{} {}(옛)", sido_short((c / 1000) as u8), last)
        }
    }
}

/// A 5-digit 시군구 code (current, 일반구, or abolished).
fn by_code5(c: u32, dong8: Option<u32>) -> Option<UnitRef> {
    if UNITS.iter().any(|u| u.0 == c) {
        return Some(UnitRef::Cur(c));
    }
    if let Some(g) = GU.iter().find(|g| g.0 == c) {
        return Some(UnitRef::Cur(g.1));
    }
    let o = OLD.iter().find(|o| o.0 == c)?;
    if o.2 != 0 {
        return Some(UnitRef::Cur(o.2));
    }
    if let Some(d) = dong8 {
        if let Some(s) = SPLIT.iter().find(|s| s.0 == d) {
            return Some(UnitRef::Cur(s.2));
        }
    }
    Some(UnitRef::Old(c))
}

fn place(u: UnitRef) -> Place {
    let c = match u {
        UnitRef::Cur(c) => c,
        UnitRef::Old(c) => c,
    };
    Place {
        sido: (c / 1000) as u8,
        unit: Some(u),
    }
}

/// The unit named `name` inside current 시도 `sido`: a 시, 군 or 구, an
/// 일반구 written alone ("장안구") or glued to its 시 ("수원시장안구"), or
/// an abolished name. `rest` are the words after it (for a split unit's 동).
fn unit_in(sido: u8, name: &str, rest: &[&str]) -> Option<UnitRef> {
    if sido == 36 {
        return Some(UnitRef::Cur(36110));
    }
    let lo = sido as u32 * 1000;
    let inside = |c: u32| c >= lo && c < lo + 1000;
    if let Some(u) = UNITS.iter().find(|u| inside(u.0) && u.1 == name) {
        return Some(UnitRef::Cur(u.0));
    }
    // an 일반구, glued to its 시 or alone (when no other 시 of the 시도 has it)
    let mut alone: Option<u32> = None;
    let mut twice = false;
    for g in GU.iter().filter(|g| inside(g.0)) {
        let city = unit_name(g.1).unwrap_or("");
        if name.len() == city.len() + g.2.len() && name.starts_with(city) && name.ends_with(g.2) {
            return Some(UnitRef::Cur(g.1));
        }
        if g.2 == name {
            twice |= alone.is_some_and(|p| p != g.1);
            alone = Some(g.1);
        }
    }
    if let (Some(p), false) = (alone, twice) {
        return Some(UnitRef::Cur(p));
    }
    // abolished units written with an old or a current 시도 name
    for o in OLD {
        let mut w = o.1.split(' ');
        let (Some(osido), Some(oname)) = (w.next(), w.next()) else {
            continue;
        };
        let same_sido = sido_of(osido) == Some(sido) || (o.2 != 0 && inside(o.2));
        if !same_sido || oname != name {
            continue;
        }
        if o.2 != 0 {
            return Some(UnitRef::Cur(o.2));
        }
        // a split unit: look for one of its 동 among the following words
        for word in rest {
            let d = clean(word);
            for cand in [String::from(d), dong_base(d)] {
                if let Some(s) = SPLIT.iter().find(|s| s.0 / 1000 == o.0 && s.1 == cand) {
                    return Some(UnitRef::Cur(s.2));
                }
            }
        }
        return Some(UnitRef::Old(o.0));
    }
    None
}

/// "청라1동" → "청라동" (an 행정동 number dropped to reach the 법정동 name).
fn dong_base(w: &str) -> String {
    let t = w.trim_end_matches('동');
    if t.len() == w.len() {
        return String::new();
    }
    let s = t.trim_end_matches(|c: char| c.is_ascii_digit());
    if s.len() == t.len() || s.is_empty() {
        return String::new();
    }
    format!("{s}동")
}

fn clean(w: &str) -> &str {
    w.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ',' | '.' | '·'))
}

/// Units whose name (a 시, 군, 구, 일반구 or abolished name) is `name` alone,
/// across the country. One unit: that unit; none or several: `None`.
fn bare(name: &str) -> Option<UnitRef> {
    let mut found: Option<UnitRef> = None;
    let mut add = |u: UnitRef| -> bool {
        match found {
            None => {
                found = Some(u);
                true
            }
            Some(f) => f == u,
        }
    };
    for u in UNITS {
        if u.1 == name && !add(UnitRef::Cur(u.0)) {
            return None;
        }
    }
    for g in GU {
        let city = unit_name(g.1).unwrap_or("");
        let glued =
            name.len() == city.len() + g.2.len() && name.starts_with(city) && name.ends_with(g.2);
        if (g.2 == name || glued) && !add(UnitRef::Cur(g.1)) {
            return None;
        }
    }
    for o in OLD {
        let last = o.1.rsplit(' ').next().unwrap_or("");
        if last == name {
            let u = if o.2 != 0 {
                UnitRef::Cur(o.2)
            } else {
                UnitRef::Old(o.0)
            };
            if !add(u) {
                return None;
            }
        }
    }
    found
}

/// Reads a region value. `None` when not even the 시도 can be told.
pub(crate) fn parse(v: &str) -> Option<Place> {
    let t = v.trim();
    if t.is_empty() {
        return None;
    }
    // codes: 시군구 (5 digits) or 법정동/행정동 (10 digits)
    if t.bytes().all(|b| b.is_ascii_digit()) {
        let n: u64 = t.parse().ok()?;
        return match t.len() {
            5 => by_code5(n as u32, None).map(place),
            10 => by_code5((n / 100_000) as u32, Some((n / 100) as u32)).map(place),
            _ => None,
        };
    }
    // "종로구(서울)", "종로구 (서울특별시)", "북구(광주)"
    if let (Some(a), Some(b)) = (t.find('('), t.rfind(')')) {
        if a < b && b + 1 == t.len() {
            if let Some(s) = sido_of(t[a + 1..b].trim()) {
                let name = t[..a].trim();
                if !name.contains(' ') {
                    return Some(match unit_in(s, name, &[]) {
                        Some(u) => place(u),
                        None => Place {
                            sido: s,
                            unit: None,
                        },
                    });
                }
            }
        }
    }
    let mut words: Vec<&str> = t.split_whitespace().collect();
    // a postcode in front: "(03154) 서울특별시 ...", "03154 서울 ..."
    if words.len() > 1 {
        let w0 = clean(words[0]);
        if (5..=7).contains(&w0.len()) && w0.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            words.remove(0);
        }
    }
    let first = clean(words[0]);
    // "광주시" is 경기 광주시, and in everyday writing 광주광역시 as well: the
    // word after it decides (a 자치구 of 광주, or a 읍·면, which only 경기
    // 광주시 has); without one it is left unread
    if first == "광주시" {
        let next = words.get(1).map(|w| clean(w)).unwrap_or("");
        if let Some(u @ UnitRef::Cur(c)) = unit_in(12, next, words.get(2..).unwrap_or(&[])) {
            if unit_name(c).is_some_and(|n| n.ends_with('구')) {
                return Some(place(u));
            }
        }
        if next.ends_with('읍') || next.ends_with('면') {
            return unit_in(41, first, &[]).map(place);
        }
        return None;
    }
    if let Some(s) = sido_of(first) {
        let unit = match words.get(1) {
            Some(w) => unit_in(s, clean(w), &words[2..]),
            None => (s == 36).then_some(UnitRef::Cur(36110)),
        };
        return Some(match unit {
            Some(u) => place(u),
            None => Place {
                sido: s,
                unit: None,
            },
        });
    }
    if let Some(u) = bare(first) {
        // "종로구 청운동", "수원시 장안구": the first word alone names the unit,
        // unless it is a split old unit and a 동 follows (handled by unit_in)
        if let UnitRef::Old(c) = u {
            if let Some(again) = unit_in((c / 1000) as u8, first, &words[1..]) {
                return Some(place(again));
            }
        }
        return Some(place(u));
    }
    // "서울특별시종로구", "경기수원시": a 시도 name glued to the unit
    for (name, s) in SIDO_NAMES {
        if let Some(rest) = first.strip_prefix(name) {
            if rest.is_empty() {
                continue;
            }
            if let Some(u) = unit_in(*s, rest, &words[1..]) {
                return Some(place(u));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab(v: &str) -> Option<String> {
        parse(v).and_then(|p| p.unit).map(unit_label)
    }

    #[test]
    fn sido_table() {
        // every current 시도 of the official list has a short name and a 권역
        let codes: alloc::vec::Vec<u8> = crate::region_table::SIDO.iter().map(|s| s.0).collect();
        let mine: alloc::vec::Vec<u8> = SIDO_INFO.iter().map(|s| s.0).collect();
        assert_eq!(codes, mine);
        for (code, full) in crate::region_table::SIDO {
            assert_eq!(sido_of(full), Some(*code), "{full}");
        }
        for u in UNITS {
            assert!(
                SIDO_INFO.iter().any(|s| s.0 as u32 == u.0 / 1000),
                "{}",
                u.0
            );
        }
    }

    #[test]
    fn spellings() {
        for v in [
            "서울 종로구",
            "서울특별시 종로구",
            "종로구(서울)",
            "종로구 (서울특별시)",
            "서울특별시 종로구 세종대로 209",
            "11110",
            "1111010100",
            "종로구",
            "서울특별시종로구",
        ] {
            assert_eq!(lab(v).as_deref(), Some("서울 종로구"), "{v}");
        }
        assert_eq!(
            lab("경기도 수원시 장안구 정자로 1").as_deref(),
            Some("경기 수원시")
        );
        assert_eq!(lab("경기도 수원시장안구").as_deref(), Some("경기 수원시"));
        assert_eq!(lab("장안구").as_deref(), Some("경기 수원시"));
        assert_eq!(lab("강원도 춘천시").as_deref(), Some("강원 춘천시"));
        assert_eq!(lab("4211010100").as_deref(), Some("강원 춘천시"));
        assert_eq!(lab("광주광역시 북구").as_deref(), Some("전남광주 북구"));
        assert_eq!(lab("전라남도 목포시").as_deref(), Some("전남광주 목포시"));
        assert_eq!(lab("경상북도 군위군").as_deref(), Some("대구 군위군"));
        assert_eq!(lab("인천 남구").as_deref(), Some("인천 미추홀구"));
        assert_eq!(
            lab("인천광역시 서구 청라대로 1 (청라동)").as_deref(),
            Some("인천 서해구")
        );
        assert_eq!(
            lab("인천광역시 서구 마전동").as_deref(),
            Some("인천 검단구")
        );
        assert_eq!(
            lab("인천광역시 서구 청라1동").as_deref(),
            Some("인천 서해구")
        );
        assert_eq!(lab("인천광역시 서구").as_deref(), Some("인천 서구(옛)"));
        assert_eq!(lab("인천 중구 운서동").as_deref(), Some("인천 영종구"));
        assert_eq!(lab("인천 동구").as_deref(), Some("인천 제물포구"));
        assert_eq!(
            lab("세종특별자치시 한누리대로 2130").as_deref(),
            Some("세종")
        );
        assert_eq!(lab("세종시").as_deref(), Some("세종"));
        assert_eq!(lab("경기 광주시 오포읍").as_deref(), Some("경기 광주시"));
        // 광주시: 경기 광주시 or 광주광역시, by the word after it
        assert_eq!(lab("광주시 북구 3번길 2").as_deref(), Some("전남광주 북구"));
        assert_eq!(
            lab("광주시 광산구 첨단중앙로 1").as_deref(),
            Some("전남광주 광산구")
        );
        assert_eq!(lab("광주시 오포읍 신현리").as_deref(), Some("경기 광주시"));
        assert_eq!(lab("광주시 퇴촌면").as_deref(), Some("경기 광주시"));
        assert_eq!(parse("광주시"), None);
        assert_eq!(parse("광주시 경안로 1"), None);
        assert_eq!(lab("광주시(경기)").as_deref(), Some("경기 광주시"));
        assert_eq!(lab("경기광주시").as_deref(), Some("경기 광주시"));
        // an 일반구 with its 시도 only
        assert_eq!(lab("장안구(경기)").as_deref(), Some("경기 수원시"));
        assert_eq!(
            lab("경기도 장안구 정자로 1").as_deref(),
            Some("경기 수원시")
        );
        assert_eq!(lab("북구(경북)").as_deref(), Some("경북 포항시"));
        assert_eq!(
            lab("덕진구 (전북특별자치도)").as_deref(),
            Some("전북 전주시")
        );
        assert_eq!(
            lab("(03154) 서울특별시 종로구 세종대로 209").as_deref(),
            Some("서울 종로구")
        );
        // ambiguous alone, or 시도 only
        assert_eq!(lab("중구"), None);
        assert_eq!(lab("고성군"), None);
        assert_eq!(parse("서울").map(|p| (p.sido, p.unit)), Some((11, None)));
        assert_eq!(
            parse("부산 어딘가구").map(|p| (p.sido, p.unit)),
            Some((26, None))
        );
        assert_eq!(parse("어딘가"), None);
        assert_eq!(
            parse("강원도 고성군").map(|p| p.unit),
            Some(Some(UnitRef::Cur(51820)))
        );
        assert_eq!(
            parse("경남 고성군").map(|p| p.unit),
            Some(Some(UnitRef::Cur(48820)))
        );
        assert_eq!(
            parse("광주 북구").map(|p| sido_area(p.sido)),
            Some("호남권")
        );
    }
}
