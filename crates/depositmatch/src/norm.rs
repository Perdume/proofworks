//! Text as names are compared: Hangul composed, full-width ASCII folded, lower case, and only
//! Hangul syllables, ASCII letters and digits, and CJK ideographs kept.

use std::collections::HashSet;

/// Hangul syllable `가`..`힣`.
pub fn is_syllable(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

fn is_ideograph(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F)
}

/// Compose conjoining jamo (U+1100..U+11FF, as text pasted from a Mac may carry them) into
/// syllables; everything else passes through.
pub fn compose(s: &str) -> String {
    let mut out: Vec<char> = Vec::with_capacity(s.len());
    for c in s.chars() {
        let u = c as u32;
        if let Some(&last) = out.last() {
            let l = last as u32;
            // L + V -> LV
            if (0x1100..=0x1112).contains(&l) && (0x1161..=0x1175).contains(&u) {
                let syl = 0xAC00 + ((l - 0x1100) * 21 + (u - 0x1161)) * 28;
                *out.last_mut().unwrap() = char::from_u32(syl).unwrap_or(last);
                continue;
            }
            // LV + T -> LVT
            if is_syllable(last) && (l - 0xAC00) % 28 == 0 && (0x11A8..=0x11C2).contains(&u) {
                let syl = l + (u - 0x11A7);
                *out.last_mut().unwrap() = char::from_u32(syl).unwrap_or(last);
                continue;
            }
        }
        out.push(c);
    }
    out.into_iter().collect()
}

/// The comparison form of a text (see the module docs).
pub fn norm(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in compose(s).chars() {
        let c = match c as u32 {
            0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        };
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || is_syllable(c) || is_ideograph(c) {
            o.push(c);
        }
    }
    o
}

/// The three jamo indices (initial, medial, final) of a syllable.
pub fn jamo(c: char) -> Option<(u32, u32, u32)> {
    if !is_syllable(c) {
        return None;
    }
    let i = c as u32 - 0xAC00;
    Some((i / 588, (i % 588) / 28, i % 28))
}

/// Number of jamo positions that differ between two syllable strings of the same length
/// (`None` if a character is not a syllable or the lengths differ).
pub fn jamo_distance(a: &[char], b: &[char]) -> Option<usize> {
    if a.len() != b.len() {
        return None;
    }
    let mut d = 0;
    for (x, y) in a.iter().zip(b) {
        let (p, q) = (jamo(*x)?, jamo(*y)?);
        d += usize::from(p.0 != q.0) + usize::from(p.1 != q.1) + usize::from(p.2 != q.2);
    }
    Some(d)
}

/// Two-syllable surnames.
pub const DOUBLE_SURNAMES: [&str; 12] =
    ["남궁", "황보", "제갈", "선우", "독고", "사공", "서문", "동방", "어금", "망절", "장곡", "소봉"];

/// Surname and given name of a normalized Hangul name of 2 to 5 syllables.
pub fn split_name(name: &str) -> Option<(String, String)> {
    let cs: Vec<char> = name.chars().collect();
    if cs.len() < 2 || cs.len() > 5 || !cs.iter().all(|&c| is_syllable(c)) {
        return None;
    }
    let two: String = cs[..2].iter().collect();
    let k = if cs.len() >= 4 && DOUBLE_SURNAMES.contains(&two.as_str()) { 2 } else { 1 };
    Some((cs[..k].iter().collect(), cs[k..].iter().collect()))
}

/// The surname of a normalized Hangul name (two syllables for the double surnames).
pub fn surname(name: &str) -> Option<String> {
    let cs: Vec<char> = name.chars().collect();
    if cs.is_empty() || !is_syllable(cs[0]) {
        return None;
    }
    let two: String = cs.iter().take(2).collect();
    if cs.len() >= 3 && DOUBLE_SURNAMES.contains(&two.as_str()) {
        return Some(two);
    }
    Some(cs[0].to_string())
}

/// Words that may stand right next to a name in a deposit's text without making the match
/// doubtful: who sent it (엄마, 맘, 아빠, 부, 모, 님), what it is for (회비, 월분, 수강료) and
/// how (이체, 입금). Digits and punctuation never glue, so `3월` and `(회비)` need no entry.
/// One-syllable words that often end a given name (일, 주, 기, 용, 형, 반, 월 ...) are left
/// out on purpose: `이수` glued to `일` may be someone called 이수일.
pub const GLUE: &[&str] = &[
    "회비",
    "월회비",
    "연회비",
    "정기회비",
    "모임비",
    "모임",
    "회식비",
    "식비",
    "간식비",
    "경조사비",
    "찬조",
    "찬조금",
    "후원",
    "후원금",
    "축의금",
    "조의금",
    "부의금",
    "기부",
    "기부금",
    "수강료",
    "교육비",
    "원비",
    "학원비",
    "참가비",
    "등록비",
    "등록금",
    "재료비",
    "교재비",
    "급식비",
    "체험비",
    "견학비",
    "여행비",
    "숙박비",
    "버스비",
    "대금",
    "물품대",
    "물품대금",
    "주문",
    "결제",
    "납부",
    "입금",
    "송금",
    "이체",
    "완납",
    "선납",
    "잔금",
    "계약금",
    "보증금",
    "월분",
    "개월",
    "개월분",
    "달분",
    "학년",
    "년도",
    "엄마",
    "맘",
    "아빠",
    "어머니",
    "어머님",
    "아버지",
    "아버님",
    "부",
    "모",
    "부모",
    "부모님",
    "학부모",
    "보호자",
    "할머니",
    "할아버지",
    "이모",
    "고모",
    "삼촌",
    "누나",
    "언니",
    "오빠",
    "동생",
    "님",
    "씨",
    "께",
    "님께",
    "학생",
    "원생",
    "회원",
    "선생님",
    "쌤",
    "대표",
    "사장",
    "사장님",
    "외",
    "몫",
    "및",
    "랑",
    "하고",
    "의",
    "와",
    "과",
    "외에",
    "포함",
    "환불",
    "정산",
    "추가",
    "나머지",
    "일부",
    "전액",
];

/// Whether a run of Hangul syllables can be cut into glue words and roster names.
pub fn glue_ok(run: &[char], names: &HashSet<String>) -> bool {
    if run.is_empty() {
        return true;
    }
    let n = run.len();
    let mut ok = vec![false; n + 1];
    ok[0] = true;
    for i in 0..n {
        if !ok[i] {
            continue;
        }
        for j in i + 1..=n.min(i + 12) {
            let w: String = run[i..j].iter().collect();
            if GLUE.contains(&w.as_str()) || names.contains(&w) {
                ok[j] = true;
            }
        }
    }
    ok[n]
}

/// `30,000원`.
pub fn won(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            o.push(',');
        }
        o.push(c);
    }
    format!("{}{o}원", if n < 0 { "-" } else { "" })
}

/// Deposit texts that name no one: bank labels such as `현금입금`, `ATM`, `이자`, `타행이체`.
const GENERIC: &[&str] = &[
    "현금",
    "현금입금",
    "atm",
    "atm입금",
    "cd",
    "cd입금",
    "이자",
    "결산이자",
    "예금이자",
    "타행",
    "타행이체",
    "당행",
    "당행이체",
    "자동이체",
    "계좌이체",
    "인터넷",
    "인터넷뱅킹",
    "인뱅",
    "모바일",
    "모바일뱅킹",
    "스마트뱅킹",
    "폰뱅킹",
    "텔레뱅킹",
    "창구",
    "창구입금",
    "무통장",
    "무통장입금",
    "대체",
    "펌뱅킹",
    "오픈뱅킹",
    "입금자",
    "미상",
    "불명",
    "급여",
    "가상계좌",
    "체크카드",
    "카드",
];

/// Whether a deposit's text names no one (a bank label, glue words only, or fewer than two
/// letters once digits are gone): a decision never teaches it as a depositor name.
pub fn generic(text: &str) -> bool {
    let t: Vec<char> = norm(text).chars().filter(|c| !c.is_ascii_digit()).collect();
    let s: String = t.iter().collect();
    t.len() < 2 || GENERIC.contains(&s.as_str()) || glue_ok(&t, &HashSet::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basics() {
        assert_eq!(norm("김철수(회비) 3월"), "김철수회비3월");
        assert_eq!(norm("ＡＢＣ　김"), "abc김");
        assert_eq!(norm("\u{1100}\u{1175}\u{11B7}\u{110E}\u{1165}\u{11AF}\u{1109}\u{116E}"), "김철수");
        assert_eq!(split_name("남궁민수"), Some(("남궁".into(), "민수".into())));
        assert_eq!(split_name("남궁민"), Some(("남".into(), "궁민".into())));
        assert_eq!(surname("남궁민"), Some("남궁".into()));
        assert_eq!(jamo_distance(&['김', '철', '수'], &['김', '철', '슈']), Some(1));
        assert_eq!(won(1234567), "1,234,567원");
        let names = HashSet::from([String::from("이영희")]);
        assert!(glue_ok(&['회', '비'], &names));
        assert!(glue_ok(&['이', '영', '희', '맘'], &names));
        assert!(!glue_ok(&['진'], &names));
        assert!(!glue_ok(&['일'], &names));
        assert!(generic("현금입금") && generic("ATM 12") && generic("3월 회비") && generic("이"));
        assert!(!generic("하은맘") && !generic("홍길동"));
    }
}
