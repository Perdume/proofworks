//! Korean addresses: road-name (도로명 + 건물번호) and lot-number (동·리 + 번지).
//!
//! The anchor is the building or lot number. From there the scanner looks
//! back one token for a road or 동·리 name, further back over administrative
//! units (시·도, 시·군·구, 읍·면), and forward over details (`101동 1001호`,
//! `3층`, `(역삼동)`).

use crate::chars::*;
use crate::context::{self, Ctx};
use crate::scan::Scanner;
use crate::{Confidence, Kind, Reason};

const SIDO: &[&str] = &[
    "서울특별시", "부산광역시", "대구광역시", "인천광역시", "광주광역시", "대전광역시", "울산광역시", "세종특별자치시",
    "경기도", "강원도", "강원특별자치도", "충청북도", "충청남도", "전라북도", "전북특별자치도", "전라남도", "경상북도",
    "경상남도", "제주특별자치도", "제주도", "서울시", "부산시", "대구시", "인천시", "광주시", "대전시", "울산시", "세종시",
    "서울", "부산", "대구", "인천", "광주", "대전", "울산", "세종", "경기", "강원", "충북", "충남", "전북", "전남", "경북",
    "경남", "제주",
];

/// Words that end in 시·군·구·읍·면 but are not places.
const ADMIN_STOP: &[&str] = &[
    "친구", "연구", "도구", "가구", "요구", "입구", "출구", "지구", "항구", "창구", "추구", "탐구", "야구", "농구", "배구",
    "축구", "문구", "기구", "식구", "공구", "완구", "용구", "도시", "다시", "당시", "역시", "혹시", "표시", "지시", "동시",
    "수시", "잠시", "개시", "무시", "게시", "제시", "감시", "일시", "임시", "즉시", "정시", "평시", "전시", "교시", "몇시",
    "장군", "대군", "아군", "적군", "해군", "공군", "육군", "국군", "라면", "측면", "정면", "이면", "표면", "화면", "반면",
    "전면", "방면", "국면", "체면", "내면", "외면", "단면", "지면", "장면", "냉면", "하면", "되면", "보면", "으면", "려면",
    "다면", "지면", "자면", "가면", "오면", "주면", "나면", "그러면", "이라면", "그렇다면",
];

/// Words that end in 로·길 but are not roads.
const ROAD_STOP: &[&str] = &[
    "서로", "그대로", "마음대로", "멋대로", "제멋대로", "생각대로", "말대로", "순서대로", "예정대로", "계획대로",
    "사실대로", "원래대로", "이대로", "저대로", "그런대로", "나름대로", "뜻대로", "법대로", "규정대로", "약속대로",
    "경로", "진로", "통로", "항로", "활로", "선로", "회로", "미로", "원로", "공로", "도로", "차로", "별로", "새로", "따로",
    "바로", "주로", "대로", "실로", "홀로", "날로", "절로", "저절로", "스스로", "함부로", "정말로", "진짜로", "실제로",
    "최대로", "최소로", "가는길", "오는길", "지름길", "출근길", "퇴근길", "귀갓길", "등굣길", "하굣길", "골목길", "산길",
    "꽃길", "눈길", "빗길", "밤길", "외길", "뒷길", "샛길", "옆길", "빙판길", "갈길", "먼길", "첫길", "가던길", "집으로",
];

const SEP: &[u8] = b" \t\r\n,()[]:;/\"'<>|";

fn token_start(b: &[u8], lo: usize, te: usize) -> usize {
    let mut j = te;
    while j > lo && !SEP.contains(&b[j - 1]) && te - j < 48 {
        j -= 1;
    }
    j
}

fn token_end(b: &[u8], hi: usize, ts: usize) -> usize {
    let mut j = ts;
    while j < hi && !SEP.contains(&b[j]) && j - ts < 48 {
        j += 1;
    }
    j
}

/// Split a token into chars (syllables or ASCII); returns whether every char
/// is a Hangul syllable or an ASCII digit, the count of leading syllables, and
/// the last char.
fn shape(t: &[u8]) -> Option<(usize, u32, usize)> {
    let mut i = 0;
    let mut lead = 0;
    let mut seen_digit = false;
    let mut last = 0;
    let mut n = 0;
    while i < t.len() {
        let (c, l) = decode(t, i);
        if is_hangul(c) {
            if !seen_digit {
                lead += 1;
            }
        } else if c < 0x80 && (c as u8).is_ascii_digit() {
            seen_digit = true;
        } else {
            return None;
        }
        last = c;
        n += 1;
        i += l;
    }
    Some((lead, last, n))
}

fn in_list(t: &[u8], l: &[&str]) -> bool {
    l.iter().any(|w| eq(t, w))
}

fn is_road(t: &[u8]) -> bool {
    let Some((lead, last, n)) = shape(t) else { return false };
    if last != '로' as u32 && last != '길' as u32 {
        return false;
    }
    if in_list(t, ROAD_STOP) || (t.ends_with("으로".as_bytes()) && lead == n) {
        return false;
    }
    // 테헤란로, 올림픽로35길, 중앙로1번길: at least two syllables before any digit
    let _ = n;
    lead >= 2
}

fn is_dong(t: &[u8]) -> bool {
    let Some((lead, last, n)) = shape(t) else { return false };
    (last == '동' as u32 || last == '리' as u32 || last == '가' as u32) && lead >= 1 && n >= 2 && n <= 7
}

fn is_admin(t: &[u8]) -> (bool, bool) {
    if in_list(t, SIDO) {
        return (true, true);
    }
    let Some((lead, last, n)) = shape(t) else { return (false, false) };
    if lead != n || !(2..=6).contains(&n) || in_list(t, ADMIN_STOP) {
        return (false, false);
    }
    let ok = matches!(char::from_u32(last), Some('시' | '군' | '구' | '읍' | '면'));
    (ok, false)
}

/// `101동`, `1001호`, `3층`, `101동1001호`, `지하1층`, `B1층`, `12번지`, `2호실`.
fn is_detail(t: &[u8]) -> bool {
    let mut i = 0;
    if t.starts_with("지하".as_bytes()) {
        i = 6;
    } else if t.first() == Some(&b'B') {
        i = 1;
    }
    let mut parts = 0;
    while i < t.len() {
        let s = i;
        while i < t.len() && t[i].is_ascii_digit() {
            i += 1;
        }
        if i == s || i - s > 5 {
            return false;
        }
        let rest = &t[i..];
        let unit = ["호실", "번지", "동", "호", "층"].iter().find(|u| rest.starts_with(u.as_bytes()));
        match unit {
            Some(u) => i += u.len(),
            None => return false,
        }
        parts += 1;
    }
    parts > 0
}

/// A building or complex name before a detail: Hangul, letters, digits.
fn is_name_like(t: &[u8]) -> bool {
    if t.is_empty() || t.len() > 45 || t[0].is_ascii_digit() {
        return false;
    }
    let mut i = 0;
    while i < t.len() {
        let (c, l) = decode(t, i);
        if !(is_hangul(c) || (c < 0x80 && (c as u8).is_ascii_alphanumeric())) {
            return false;
        }
        i += l;
    }
    true
}

/// Called at the start of every digit run.
pub(crate) fn address_at(s: &mut Scanner, i: usize) {
    let (b, lo, hi) = (s.b, s.lo, s.hi);
    if i < lo + 4 || b[i - 1] != b' ' {
        return;
    }
    let te = i - 1;
    let ts = token_start(b, lo, te);
    if ts == te {
        return;
    }
    let tok = &b[ts..te];
    let road = is_road(tok);
    let dong = !road && is_dong(tok);
    if !road && !dong {
        return;
    }
    // the number: 123 or 123-4
    let mut p = digit_run(b, hi, i);
    if p - i > 4 {
        return;
    }
    let d = dash_len(b, hi, p);
    if d > 0 && is_digit(b, hi, p + d) {
        let e = digit_run(b, hi, p + d);
        if e - (p + d) > 4 {
            return;
        }
        p = e;
    }
    let mut bunji = false;
    if dong && b[p..hi].starts_with("번지".as_bytes()) {
        p += 6;
        bunji = true;
    }
    // what follows the number must not continue a word ("회사로 2시")
    if p < hi && (is_word(b[p]) || hangul_at(b, hi, p) || (b[p] == b'.' && is_digit(b, hi, p + 1))) {
        return;
    }
    // administrative units before the road / 동
    let mut start = ts;
    let mut admin = 0;
    while start > lo + 1 && b[start - 1] == b' ' && admin < 5 {
        let ps = token_start(b, lo, start - 1);
        if ps == start - 1 {
            break;
        }
        let (ok, _) = is_admin(&b[ps..start - 1]);
        if !ok {
            break;
        }
        admin += 1;
        start = ps;
    }
    // details after the number
    let mut end = p;
    let mut k = 0;
    while k < 6 {
        let mut q = end;
        if q < hi && b[q] == b',' {
            q += 1;
        }
        if q < hi && b[q] == b' ' {
            q += 1;
        }
        if q >= hi {
            break;
        }
        if b[q] == b'(' {
            let lim = (q + 80).min(hi);
            match b[q..lim].iter().position(|&c| c == b')' || c == b'\n') {
                Some(r) if b[q + r] == b')' && r > 1 => {
                    end = q + r + 1;
                    k += 1;
                    continue;
                }
                _ => break,
            }
        }
        let te = token_end(b, hi, q);
        if te == q {
            break;
        }
        if is_detail(&b[q..te]) {
            end = te;
            k += 1;
            continue;
        }
        if is_name_like(&b[q..te]) && te < hi && b[te] == b' ' {
            let te2 = token_end(b, hi, te + 1);
            if te2 > te + 1 && is_detail(&b[te + 1..te2]) {
                end = te2;
                k += 2;
                continue;
            }
        }
        break;
    }
    let ctx = context::context(b, lo, start, s.hint, context::ADDRESS) == Ctx::Pos;
    let (conf, reason) = if road {
        let c = if admin > 0 {
            Confidence::High
        } else if ctx {
            Confidence::Medium
        } else {
            Confidence::Low
        };
        (c, Reason::AddressRoad)
    } else {
        let c = if admin > 0 && (bunji || ctx || admin > 1) {
            Confidence::High
        } else if admin > 0 || bunji || ctx {
            Confidence::Medium
        } else {
            Confidence::Low
        };
        (c, Reason::AddressJibun)
    };
    s.push(start, end, Kind::Address, conf, reason, i - start);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tokens() {
        assert!(is_road("테헤란로".as_bytes()));
        assert!(is_road("올림픽로35길".as_bytes()));
        assert!(is_road("중앙로1번길".as_bytes()));
        assert!(!is_road("서로".as_bytes()));
        assert!(!is_road("집으로".as_bytes()));
        assert!(is_dong("역삼동".as_bytes()));
        assert!(is_dong("종로1가".as_bytes()));
        assert!(is_detail("101동".as_bytes()) && is_detail("1001호".as_bytes()) && is_detail("101동1001호".as_bytes()));
        assert!(!is_detail("101".as_bytes()));
        assert!(is_admin("강남구".as_bytes()).0 && is_admin("서울특별시".as_bytes()).1 && !is_admin("친구".as_bytes()).0);
    }
}

/// For display-limit masking of a whole address cell: bytes of the leading
/// administrative units and road / 동 names, which stay visible.
pub(crate) fn keep_prefix(s: &str) -> usize {
    let b = s.as_bytes();
    let mut keep = 0;
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
        let e = token_end(b, b.len(), i);
        if e == i {
            break;
        }
        let t = &b[i..e];
        if is_admin(t).0 || is_road(t) || is_dong(t) {
            keep = e;
            i = e;
        } else {
            break;
        }
    }
    keep
}
