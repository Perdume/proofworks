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
    spaced(s).0.into_iter().collect()
}

/// The comparison form of a text, and whether something was left out (a blank, a bracket)
/// before each of its characters and after the last.
pub fn spaced(s: &str) -> (Vec<char>, Vec<bool>) {
    let (mut t, mut gaps) = (Vec::with_capacity(s.len()), Vec::with_capacity(s.len() + 1));
    let mut gap = false;
    for c in compose(s).chars() {
        let c = match c as u32 {
            0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        };
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || is_syllable(c) || is_ideograph(c) {
            t.push(c);
            gaps.push(std::mem::take(&mut gap));
        } else {
            gap = true;
        }
    }
    gaps.push(gap);
    (t, gaps)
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
    "환급",
    "반환",
    "취소",
    "정정",
    "착오",
    "정산",
    "추가",
    "나머지",
    "일부",
    "전액",
];

/// Whether a run of Hangul syllables can be cut into glue words, roster names and a person's own
/// values (`준회원`, `해님반`).
pub fn glue_ok(run: &[char], names: &HashSet<String>, own: &[String]) -> bool {
    made_of(run, |w| GLUE.contains(&w) || names.contains(w) || own.iter().any(|x| x == w))
}

/// Whether a text can be cut into such words.
fn made_of(run: &[char], word: impl Fn(&str) -> bool) -> bool {
    let n = run.len();
    let mut ok = vec![false; n + 1];
    ok[0] = true;
    for i in 0..n {
        if !ok[i] {
            continue;
        }
        for j in i + 1..=n.min(i + 12) {
            let w: String = run[i..j].iter().collect();
            if word(&w) {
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

/// Words of a bank's own labels: how the money came (`타행이체`, `스마트폰뱅킹`, `CD공동`), which
/// bank or payment service it came through (`농협`, `토스`), what it is (`결산이자`). They name no
/// one, alone, joined, or next to a glue word.
const LABELS: &[&str] = &[
    "현금",
    "atm",
    "cd",
    "cms",
    "이자",
    "결산",
    "예금",
    "타행",
    "당행",
    "자동",
    "계좌",
    "가상계좌",
    "인터넷",
    "인뱅",
    "모바일",
    "스마트",
    "스마트폰",
    "폰뱅킹",
    "텔레뱅킹",
    "펌뱅킹",
    "오픈",
    "뱅킹",
    "뱅크",
    "창구",
    "무통장",
    "대체",
    "지로",
    "공동",
    "전자금융",
    "입금자",
    "미상",
    "불명",
    "급여",
    "카드",
    "체크카드",
    "신용카드",
    "은행",
    "저축",
    "농협",
    "축협",
    "수협",
    "신협",
    "우체국",
    "새마을금고",
    "케이뱅크",
    "토스",
    "카카오",
    "네이버",
    "페이",
    "페이코",
    "kb",
    "nh",
    "ibk",
    "sc",
];

/// Banks whose short names are people's or places' too: `하나은행` and `하나이체` are labels,
/// `하나맘` is not.
const BANKS: &[&str] = &[
    "국민", "신한", "우리", "하나", "기업", "산업", "제일", "씨티", "외환", "대구", "부산", "경남", "광주", "전북",
    "제주",
];

/// Whether a text without its digits is empty or made of bank labels and glue words.
fn only_labels(t: &[char]) -> bool {
    made_of(t, |w| GLUE.contains(&w) || LABELS.contains(&w))
        || made_of(t, |w| BANKS.contains(&w) || LABELS.contains(&w))
}

/// Whether a deposit's text names no one (a bank label, glue words only, or fewer than two
/// letters once digits are gone): a decision never teaches it as a depositor name.
pub fn generic(text: &str) -> bool {
    let t: Vec<char> = norm(text).chars().filter(|c| !c.is_ascii_digit()).collect();
    t.len() < 2 || only_labels(&t)
}

/// Words for money that was taken back or given back.
pub const UNDONE: [&str; 5] = ["취소", "환불", "환급", "불능", "착오"];
/// The same, but people's names begin so too (정정민, 반송희): only alone or beside labels.
const UNDONE_ALONE: [&str; 3] = ["정정", "반송", "반환"];

/// Whether a text speaks of money taken back or given back: `입금취소`, `김민수 환불`, `착오송금 반환`.
pub fn undone(text: &str) -> bool {
    let labels = |x: &str| only_labels(&norm(x).chars().filter(|c| !c.is_ascii_digit()).collect::<Vec<char>>());
    let alone = |x: &str| UNDONE_ALONE.iter().any(|w| x.split_once(w).is_some_and(|(a, b)| labels(a) && labels(b)));
    let whole: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    UNDONE.iter().any(|w| whole.contains(w)) || text.split(|c: char| !c.is_alphanumeric()).any(alone)
}

/// What belongs to the number before it: a month, a grade, a count, an amount.
const UNITS: [&str; 23] = [
    "개월", "학년", "학기", "분기", "월", "달", "년", "일", "주", "회", "차", "번", "명", "인", "반", "조", "호", "동",
    "층", "기", "만", "천", "원",
];
/// Words that only begin like one.
const NOT_UNITS: [&str; 13] =
    ["회비", "회원", "회식비", "원비", "원생", "일부", "주문", "인터넷", "인뱅", "반환", "동생", "기부", "조의금"];

/// The length of the unit a text after a digit begins with (`월회비` 1, `학년` 2, `회비` 0).
pub fn unit(after: &[char]) -> usize {
    let begins = |w: &str| w.chars().enumerate().all(|(i, c)| after.get(i) == Some(&c));
    if NOT_UNITS.iter().any(|w| begins(w)) {
        return 0;
    }
    UNITS.iter().find(|w| begins(w)).map_or(0, |w| w.chars().count())
}

/// Units after a number that make it a date, a count of payments or an amount.
const WHEN: [&str; 10] = ["년도", "년", "개월", "월", "일", "분기", "학기", "차", "만원", "원"];

/// Whether a roster's value says nothing about its person: labels and glue words, alone or with
/// a month or an amount (`어머니`, `현금`, `3월 회비`). `101호`, `3반` and `1234` do.
pub fn says_nothing(value: &str) -> bool {
    let t: Vec<char> = norm(value).chars().collect();
    let (mut rest, mut i) = (Vec::new(), 0);
    while i < t.len() {
        if !t[i].is_ascii_digit() {
            rest.push(t[i]);
            i += 1;
            continue;
        }
        while i < t.len() && t[i].is_ascii_digit() {
            i += 1;
        }
        let after: String = t[i..].iter().take(2).collect();
        let Some(unit) = WHEN.iter().find(|w| after.starts_with(**w)) else { return false };
        i += unit.chars().count();
    }
    (t.len() < 2 && !t.is_empty()) || only_labels(&rest)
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
        assert_eq!(
            spaced("김민수 2(3월) "),
            ("김민수23월".chars().collect(), vec![false, false, false, true, true, false, true])
        );
        let unit = |s: &str| unit(&s.chars().collect::<Vec<char>>());
        assert_eq!(["월회비", "학년", "회", "회비", "원비", ""].map(unit), [1, 2, 1, 0, 0, 0]);
        let names = HashSet::from([String::from("이영희")]);
        assert!(glue_ok(&['회', '비'], &names, &[]));
        assert!(glue_ok(&['이', '영', '희', '맘'], &names, &[]));
        assert!(!glue_ok(&['진'], &names, &[]));
        assert!(glue_ok(&['진', '회', '비'], &names, &["진".into()]));
        assert!(!glue_ok(&['일'], &names, &[]));
        assert!(generic("현금입금") && generic("ATM 12") && generic("3월 회비") && generic("이"));
        assert!(!generic("하은맘") && !generic("홍길동"));
        assert!(generic("하나은행 스마트폰뱅킹") && generic("CD공동") && generic("KB국민은행"));
        assert!(!generic("하나맘") && !generic("홍길동 카카오뱅크"));
        assert!(["어머니", "3월 회비", "2026년 3월", "계좌이체", "30,000원", "모"].iter().all(|t| says_nothing(t)));
        assert!(["입금취소", "환불김민수", "김민수 취 소", "착오송금 반환", "입금정정"].iter().all(|t| undone(t)));
        assert!(["정정민", "반송희 회비", "김반환", "회비"].iter().all(|t| !undone(t)));
        assert!(["101호", "3반", "3학년", "1234", "하은맘", "A1"].iter().all(|t| !says_nothing(t)));
    }
}
