//! Question kinds and how a column's kind is guessed.
use crate::choices::{learn_choices, split_check};
use crate::math::round;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Question kinds (P30's eight and dates).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// Answer time (`2026. 3. 5 오후 2:07:33`).
    Timestamp,
    /// One choice (multiple choice, drop-down).
    Single,
    /// Several choices joined by `", "` (checkboxes).
    Check,
    /// A word scale (`매우 그렇다 … 전혀 그렇지 않다`).
    Likert,
    /// A number scale (1~5, 1~10).
    Scale,
    /// One row of a grid question (`질문 [행]`).
    Grid,
    /// A number.
    Number,
    /// Free text.
    Text,
    /// A date.
    Date,
}

impl Kind {
    /// Every kind, in menu order.
    pub const ALL: [Kind; 9] = [
        Kind::Single,
        Kind::Check,
        Kind::Likert,
        Kind::Scale,
        Kind::Grid,
        Kind::Number,
        Kind::Text,
        Kind::Date,
        Kind::Timestamp,
    ];

    /// Stable id (`single`, `check`, …).
    pub fn id(self) -> &'static str {
        match self {
            Kind::Timestamp => "timestamp",
            Kind::Single => "single",
            Kind::Check => "check",
            Kind::Likert => "likert",
            Kind::Scale => "scale",
            Kind::Grid => "grid",
            Kind::Number => "number",
            Kind::Text => "text",
            Kind::Date => "date",
        }
    }

    /// From an id.
    pub fn from_id(s: &str) -> Option<Kind> {
        Kind::ALL.iter().copied().find(|k| k.id() == s)
    }

    /// Korean name.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Timestamp => "응답 시각",
            Kind::Single => "객관식",
            Kind::Check => "체크박스",
            Kind::Likert => "말 척도",
            Kind::Scale => "숫자 척도",
            Kind::Grid => "그리드",
            Kind::Number => "숫자",
            Kind::Text => "자유 응답",
            Kind::Date => "날짜",
        }
    }

    /// Counted by option (a frequency table).
    pub fn counted(self) -> bool {
        matches!(self, Kind::Single | Kind::Check | Kind::Likert | Kind::Scale | Kind::Grid)
    }
}

/// How sure a guess is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    /// Check it.
    Low,
    /// Probably right.
    Medium,
    /// The shape leaves no doubt.
    High,
}

impl Confidence {
    /// `low`, `medium`, `high`.
    pub fn id(self) -> &'static str {
        match self {
            Confidence::Low => "low",
            Confidence::Medium => "medium",
            Confidence::High => "high",
        }
    }
}

/// A kind guessed for a column, how sure, and why (Korean, for the page).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guess {
    /// The kind.
    pub kind: Kind,
    /// How sure.
    pub confidence: Confidence,
    /// Why ("값이 모두 '매우 그렇다…전혀 그렇지 않다' 척도").
    pub reason: String,
}

/// Word scales, highest first. A column whose answers all belong to one of
/// them is a [`Kind::Likert`] question scored n…1.
pub const SCALES: &[&[&str]] = &[
    &["매우 그렇다", "그렇다", "보통이다", "그렇지 않다", "전혀 그렇지 않다"],
    &["매우 그렇다", "그렇다", "보통", "그렇지 않다", "전혀 그렇지 않다"],
    &["매우 그렇다", "대체로 그렇다", "보통이다", "대체로 그렇지 않다", "전혀 그렇지 않다"],
    &["매우 만족", "만족", "보통", "불만족", "매우 불만족"],
    &["매우 만족한다", "만족한다", "보통이다", "불만족한다", "매우 불만족한다"],
    &["매우 만족", "대체로 만족", "보통", "대체로 불만족", "매우 불만족"],
    &["매우 만족", "만족", "보통", "불만", "매우 불만"],
    &["매우 좋음", "좋음", "보통", "나쁨", "매우 나쁨"],
    &["매우 좋다", "좋다", "보통이다", "나쁘다", "매우 나쁘다"],
    &["매우 높다", "높다", "보통이다", "낮다", "매우 낮다"],
    &["매우 필요하다", "필요하다", "보통이다", "필요하지 않다", "전혀 필요하지 않다"],
    &["매우 중요하다", "중요하다", "보통이다", "중요하지 않다", "전혀 중요하지 않다"],
    &["매우 동의", "동의", "보통", "비동의", "매우 비동의"],
];

/// Answers that mean "nothing to say" in a free-text question (compared
/// after [`is_nothing`]'s clean-up: case, spaces, trailing `.`, `!`, `~`).
pub const NOTHING: &[&str] = &[
    "없음",
    "없음.",
    "없습니다",
    "없습니다.",
    "없어요",
    "없다",
    "무",
    "x",
    "-",
    ".",
    "..",
    "...",
    "해당없음",
    "해당 없음",
    "n/a",
    "na",
    "none",
    "no",
    "특이사항 없음",
    "특별히 없음",
    "딱히 없음",
    "없음!",
];

/// A free answer that says nothing: empty, or one of [`NOTHING`] ignoring
/// case, spaces and trailing `.`, `!`, `~`.
pub fn is_nothing(s: &str) -> bool {
    let t: String = squash(s).to_lowercase();
    let t = t.trim_end_matches(['.', '!', '~']);
    if t.is_empty() {
        return true;
    }
    NOTHING.iter().any(|n| squash(n).trim_end_matches(['.', '!', '~']) == t)
}

pub(crate) fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The scale (index into [`SCALES`]) that holds every value, if one does.
pub fn scale_of<'a>(values: impl IntoIterator<Item = &'a str>) -> Option<usize> {
    let vals: Vec<String> = values.into_iter().map(squash).collect();
    if vals.is_empty() {
        return None;
    }
    SCALES.iter().position(|s| vals.iter().all(|v| s.iter().any(|l| squash(l) == *v)))
}

/// A parsed date and time: `(year, month, day)` and maybe `(hour, minute, second)`.
pub type When = ((i32, u32, u32), Option<(u32, u32, u32)>);

/// Read the date (and time) shapes of form exports: Google's
/// `2026. 3. 5 오후 2:07:33`, `2026/03/05 2:07:33 오후 GMT+9` and
/// `3/5/2026 14:07:33`, ISO `2026-03-05 14:07:33` (`T` too), Naver's
/// `2026.03.05 14:07`, `2026년 3월 5일`, with an optional `GMT+9`/`UTC` tail.
pub fn parse_when(s: &str) -> Option<When> {
    let mut t = s.trim().to_lowercase();
    for tail in ["gmt", "utc", "+09:00", "z"] {
        if let Some(i) = t.rfind(tail) {
            if i > 6 && t[i..].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | ':')) {
                t.truncate(i);
            }
        }
    }
    let mut pm = None;
    for (w, v) in [("오후", true), ("오전", false), ("pm", true), ("am", false)] {
        if let Some(i) = t.find(w) {
            if pm.is_some() {
                return None;
            }
            pm = Some(v);
            t.replace_range(i..i + w.len(), " ");
        }
    }
    let t = t.trim().replace('t', " ");
    if t.is_empty()
        || !t.chars().all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-' | '.' | '/' | ':' | '년' | '월' | '일'))
    {
        return None;
    }
    // numbers and the separator that follows each
    let mut nums: Vec<(u32, usize, String)> = Vec::new();
    let mut cur = String::new();
    let mut sep = String::new();
    for c in t.chars().chain(core::iter::once(' ')) {
        if c.is_ascii_digit() {
            if !cur.is_empty() && !sep.is_empty() {
                if cur.len() > 4 {
                    return None;
                }
                let n: u32 = cur.parse().ok()?;
                nums.push((n, cur.len(), sep.trim().to_string()));
                cur.clear();
                sep.clear();
            }
            if cur.is_empty() && !sep.is_empty() {
                if !sep.trim().is_empty() && nums.is_empty() {
                    return None;
                }
                sep.clear();
            }
            cur.push(c);
        } else {
            sep.push(c);
        }
    }
    if !cur.is_empty() {
        if cur.len() > 4 {
            return None;
        }
        nums.push((cur.parse().ok()?, cur.len(), sep.trim().to_string()));
    }
    if nums.len() < 3 || nums.len() > 6 {
        return None;
    }
    let (y, m, d) = if nums[0].1 == 4 {
        (nums[0].0 as i32, nums[1].0, nums[2].0)
    } else if nums[2].1 == 4 && nums[0].2 == "/" && nums[1].2 == "/" {
        (nums[2].0 as i32, nums[0].0, nums[1].0)
    } else {
        return None;
    };
    let date_sep_ok = |x: &str| matches!(x, "-" | "." | "/" | "년" | "월" | "일" | ".일" | "");
    if !date_sep_ok(&nums[0].2) || !date_sep_ok(&nums[1].2) {
        return None;
    }
    if !(1900..=2200).contains(&y) || !(1..=12).contains(&m) || !(1..=days_in(y, m)).contains(&d) {
        return None;
    }
    if nums.len() == 3 {
        return (pm.is_none() && matches!(nums[2].2.as_str(), "" | "." | "일" | "일.")).then_some(((y, m, d), None));
    }
    if nums.len() < 5 || !matches!(nums[2].2.as_str(), "" | "." | "일") || nums[3].2 != ":" {
        return None;
    }
    let mut h = nums[3].0;
    let mi = nums[4].0;
    let sec = if nums.len() == 6 {
        if nums[4].2 != ":" {
            return None;
        }
        nums[5].0
    } else {
        0
    };
    match pm {
        Some(p) => {
            if !(1..=12).contains(&h) {
                return None;
            }
            h = match (p, h) {
                (false, 12) => 0,
                (true, 12) => 12,
                (true, h) => h + 12,
                (false, h) => h,
            };
        }
        None if h > 23 => return None,
        None => {}
    }
    if mi > 59 || sec > 59 {
        return None;
    }
    Some(((y, m, d), Some((h, mi, sec))))
}

fn days_in(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

pub(crate) fn is_int(s: &str) -> bool {
    let t = s.trim();
    let t = t.strip_prefix('-').unwrap_or(t);
    !t.is_empty() && t.len() <= 15 && t.bytes().all(|b| b.is_ascii_digit())
}

/// A number answer (`12`, `3.5`, `-2`); no thousands separators, no units.
pub fn number(s: &str) -> Option<f64> {
    let t = s.trim();
    let body = t.strip_prefix('-').unwrap_or(t);
    let ok = !body.is_empty()
        && body.len() <= 20
        && body.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && body.bytes().filter(|&b| b == b'.').count() <= 1
        && body.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && body.bytes().last().is_some_and(|b| b.is_ascii_digit());
    if ok { t.parse().ok() } else { None }
}

/// `질문 [행]` → (`질문`, `행`).
pub fn grid_parts(title: &str) -> Option<(String, String)> {
    let t = title.trim_end();
    let body = t.strip_suffix(']')?;
    let open = body.rfind('[')?;
    let stem = body[..open].trim_end();
    let row = body[open + 1..].trim();
    (!stem.is_empty() && !row.is_empty() && !row.contains('[')).then(|| (stem.to_string(), row.to_string()))
}

/// The top of a number scale named in a title (`1~5` → 5, `10점` → 10),
/// `Some(0)` for a bare `척도`/`점수`.
pub(crate) fn scale_cue(title: &str) -> Option<u32> {
    let t = squash(title);
    for (cue, top) in [
        ("1~10", 10),
        ("1-10", 10),
        ("0~10", 10),
        ("0-10", 10),
        ("1~7", 7),
        ("1-7", 7),
        ("1~5", 5),
        ("1-5", 5),
        ("5점", 5),
        ("10점", 10),
        ("7점", 7),
    ] {
        if t.contains(cue) {
            return Some(top);
        }
    }
    (t.contains("척도") || t.contains("점수")).then_some(0)
}

fn pct0(part: usize, whole: usize) -> i64 {
    if whole == 0 { 0 } else { round(part as f64 * 100.0 / whole as f64) as i64 }
}

/// Guess the kind of a column from its title and answers.
///
/// The rules (P30 `infer`, in order): the timestamp title or shape; a
/// `[행]` grid title; a word scale; integers (a number scale when the title
/// names one: `1~5`, `척도`, `점수`), other numbers; dates; checkboxes; one
/// choice; free text. Checkboxes: `", "` inside, at most 20 pieces, more
/// than 95 % of pieces repeated at least 3 times, and more than 20 % of the
/// answers with two options or more once options with commas are learned
/// ([`learn_choices`]). One choice: at most 12 distinct answers and at least
/// three answers for each. Two more catch Google's typed `기타` answer,
/// with a medium confidence: checkbox answers whose rare pieces only come
/// last, and one-choice answers whose repeated values cover 75 %.
pub fn infer(title: &str, values: &[&str]) -> Guess {
    let v: Vec<&str> = values.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let g = |kind, confidence, reason: String| Guess { kind, confidence, reason };
    let t = squash(title).to_lowercase();
    if (t == "타임스탬프"
        || t == "timestamp"
        || t.contains("응답일시")
        || t.contains("제출일시")
        || t.contains("응답시간")
        || t.contains("제출시간")
        || t.contains("응답시각")
        || t.contains("제출시각"))
        && v.iter().all(|x| parse_when(x).is_some())
    {
        return g(Kind::Timestamp, Confidence::High, format!("제목 '{}'과 날짜·시각 모양의 값", title.trim()));
    }
    if !v.is_empty() && v.iter().all(|x| parse_when(x).is_some_and(|w| w.1.is_some())) {
        return g(Kind::Timestamp, Confidence::High, format!("값이 모두 날짜·시각 (예: {})", v[0]));
    }
    let mut distinct: BTreeMap<&str, usize> = BTreeMap::new();
    for x in &v {
        *distinct.entry(x).or_default() += 1;
    }
    if let Some((_, row)) = grid_parts(title) {
        let words = scale_of(distinct.keys().copied()).is_some();
        let digits = distinct.keys().all(|x| is_int(x));
        if !v.is_empty() && (words || digits || distinct.len() <= 12) {
            let conf = if words || digits { Confidence::High } else { Confidence::Medium };
            return g(Kind::Grid, conf, format!("제목 끝의 [{row}]: 표(그리드) 문항의 한 줄"));
        }
    }
    if let Some(s) = scale_of(distinct.keys().copied()) {
        let sc = SCALES[s];
        return g(Kind::Likert, Confidence::High, format!("값이 모두 '{}…{}' 척도", sc[0], sc[sc.len() - 1]));
    }
    if !v.is_empty() && v.iter().all(|x| is_int(x)) {
        let nums: Vec<i64> = v.iter().filter_map(|x| x.trim().parse().ok()).collect();
        let (lo, hi) = (nums.iter().copied().min().unwrap_or(0), nums.iter().copied().max().unwrap_or(0));
        if let Some(top) = scale_cue(title) {
            let top = if top == 0 { if hi <= 5 { 5 } else { 10 } } else { i64::from(top) };
            if lo >= 0 && hi <= top {
                return g(Kind::Scale, Confidence::High, format!("값이 {lo}~{hi} 숫자이고 제목에 척도 단서"));
            }
        }
        return g(Kind::Number, Confidence::Medium, format!("값이 모두 정수 ({lo}~{hi})"));
    }
    if !v.is_empty() && v.iter().all(|x| number(x).is_some()) {
        return g(Kind::Number, Confidence::Medium, "값이 모두 숫자".into());
    }
    if !v.is_empty() && v.iter().all(|x| parse_when(x).is_some()) {
        return g(Kind::Date, Confidence::High, format!("값이 모두 날짜 (예: {})", v[0]));
    }
    if let Some(guess) = checkbox(&v) {
        return guess;
    }
    if !distinct.is_empty() && distinct.len() <= 12 && v.len() >= 3 * distinct.len() {
        let conf = if distinct.len() <= 8 { Confidence::High } else { Confidence::Medium };
        return g(Kind::Single, conf, format!("서로 다른 값 {}개, 응답 {}개", distinct.len(), v.len()));
    }
    // one choice with Google's typed "기타": the repeated values are few and
    // cover nearly every answer; the rest were each typed once
    let repeated: Vec<usize> = distinct.values().copied().filter(|&c| c >= 2).collect();
    let covered: usize = repeated.iter().sum();
    if v.len() >= 20
        && (2..=12).contains(&repeated.len())
        && covered * 100 >= v.len() * 75
        && v.len() >= 3 * repeated.len()
    {
        return g(
            Kind::Single,
            Confidence::Medium,
            format!(
                "되풀이되는 값 {}개가 응답의 {}%, 나머지 {}개는 한 번씩(기타 직접 입력으로 봄)",
                repeated.len(),
                pct0(covered, v.len()),
                v.len() - covered
            ),
        );
    }
    if v.is_empty() {
        return g(Kind::Text, Confidence::Low, "응답이 없어요".into());
    }
    let conf = if distinct.len() * 2 >= v.len() { Confidence::High } else { Confidence::Medium };
    g(Kind::Text, conf, format!("서로 다른 값 {}개 (응답 {}개)", distinct.len(), v.len()))
}

/// The checkbox rules of [`infer`].
fn checkbox(v: &[&str]) -> Option<Guess> {
    if !v.iter().any(|x| x.contains(", ")) {
        return None;
    }
    let mut toks: BTreeMap<&str, usize> = BTreeMap::new();
    for x in v {
        for p in x.split(", ") {
            *toks.entry(p).or_default() += 1;
        }
    }
    let total: usize = toks.values().sum();
    let common: usize = toks.values().filter(|&&c| c >= 3).sum();
    let raw_multi = v.iter().filter(|x| x.contains(", ")).count();
    // P30: few pieces, nearly all repeated, many answers with two or more
    let p30 = toks.len() <= 20 && common * 100 > total * 95 && raw_multi * 5 > v.len();
    // Google's typed "기타" comes after the options: the rare pieces of an
    // answer form its tail, the repeated pieces are few
    let rare = |p: &str| toks.get(p).copied().unwrap_or(0) < 3;
    let mut tails = 0;
    let mut tail_ok = true;
    for x in v {
        let parts: Vec<&str> = x.split(", ").collect();
        match parts.iter().position(|p| rare(p)) {
            None => {}
            Some(i) => {
                tails += 1;
                tail_ok &= parts[i..].iter().all(|p| rare(p));
            }
        }
    }
    let repeated = toks.values().filter(|&&c| c >= 3).count();
    let typed = !p30 && tail_ok && (2..=20).contains(&repeated) && tails * 100 <= v.len() * 30 && v.len() >= 20;
    if !p30 && !typed {
        return None;
    }
    // an option with a comma ("앱(하이클래스, 클래스팅)") is not a second
    // choice: count the answers with two options once options are learned
    let (opts, _) = learn_choices(v);
    let several = v.iter().filter(|x| split_check(x, &opts).0.len() > 1).count();
    if several * 5 <= v.len() {
        return None;
    }
    let share = pct0(several, v.len());
    Some(if p30 {
        Guess {
            kind: Kind::Check,
            confidence: Confidence::High,
            reason: format!("여러 개 고른 응답이 {share}% (쉼표로 이어진 보기 {}개)", opts.len()),
        }
    } else {
        Guess {
            kind: Kind::Check,
            confidence: Confidence::Medium,
            reason: format!(
                "여러 개 고른 응답이 {share}% (보기 {}개), 목록 밖 응답 {tails}개는 맨 끝에만 있어 기타 직접 입력으로 봄",
                opts.len()
            ),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_shapes() {
        assert_eq!(parse_when("2026. 3. 5 오후 2:07:33"), Some(((2026, 3, 5), Some((14, 7, 33)))));
        assert_eq!(parse_when("2026. 3. 5. 오전 12:00:01"), Some(((2026, 3, 5), Some((0, 0, 1)))));
        assert_eq!(parse_when("2026/03/05 2:07:33 PM GMT+9"), Some(((2026, 3, 5), Some((14, 7, 33)))));
        assert_eq!(parse_when("2026/03/05 2:07:33 오후 GMT+9"), Some(((2026, 3, 5), Some((14, 7, 33)))));
        assert_eq!(parse_when("3/5/2026 14:07:33"), Some(((2026, 3, 5), Some((14, 7, 33)))));
        assert_eq!(parse_when("2026-03-05T14:07"), Some(((2026, 3, 5), Some((14, 7, 0)))));
        assert_eq!(parse_when("2026.03.05"), Some(((2026, 3, 5), None)));
        assert_eq!(parse_when("2026.03.05 14:07"), Some(((2026, 3, 5), Some((14, 7, 0)))));
        assert_eq!(parse_when("2026년 3월 5일"), Some(((2026, 3, 5), None)));
        for bad in [
            "",
            "12",
            "1, 2, 3",
            "2026. 13. 5",
            "2026. 2. 30",
            "오후",
            "3.5",
            "2026-03-05 25:00",
            "매우 그렇다",
            "1/2/3",
            "2026. 3. 5 오후 오전 2:07",
            "99999999999. 3. 5",
        ] {
            assert_eq!(parse_when(bad), None, "{bad}");
        }
    }

    #[test]
    fn nothing_answers() {
        for s in ["없음", " 없 음 ", "없음.", "없습니다!", "N/A", "...", "-", "딱히없음~"] {
            assert!(is_nothing(s), "{s}");
        }
        for s in ["없음에 가까움", "좋아요", "무료"] {
            assert!(!is_nothing(s), "{s}");
        }
    }
}
