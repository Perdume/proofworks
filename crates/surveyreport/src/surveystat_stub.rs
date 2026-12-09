//! Stand-in for the `surveystat` engine (R10-05) until it is merged.
//!
//! The app is built against the contract in the surveystat brief: a table of
//! strings in, plain tables out.
//!
//! - [`infer`]: the question kind of a column (P30 `infer`: timestamp shape,
//!   `질문 [행]` grids, word scales, numbers and scale cues, checkbox rules,
//!   few distinct values), with a confidence and a reason in Korean;
//! - [`learn_choices`]: the options of a checkbox question learned from the
//!   answers (P30 `learn_opts`: a piece with an open bracket, or one that never
//!   ends an answer and is always followed by the same piece, joins the next),
//!   in the form's order (Google joins the chosen options in option order);
//! - [`split_check`]: longest-match split of one checkbox answer;
//! - [`frequency`], [`stats`], [`crosstab`], [`texts`]: counts, mean,
//!   standard deviation (n - 1, as pandas), median, cross tables by a group
//!   question, free answers without the "없음" kind;
//! - [`round_half_up`]: the fixed rounding of the report (0.5 goes up).
//!
//! It uses only `alloc` types and `BTreeMap`, so it moves to a `no_std`
//! crate unchanged. When surveystat is merged, `lib.rs` switches
//! `use crate::surveystat_stub as surveystat` to the crate and this file goes
//! away.
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// A survey table: the header row and the answer rows, cells as text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Column titles.
    pub header: Vec<String>,
    /// Answer rows (a short row has empty cells at the end).
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// Cell `c` of row `r` (empty when the row is short).
    pub fn cell(&self, r: usize, c: usize) -> &str {
        self.rows.get(r).and_then(|row| row.get(c)).map(String::as_str).unwrap_or("")
    }
    /// Column `c` as cells, one per row.
    pub fn column(&self, c: usize) -> Vec<&str> {
        (0..self.rows.len()).map(|r| self.cell(r, c)).collect()
    }
}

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
    pub const ALL: [Kind; 9] =
        [Kind::Single, Kind::Check, Kind::Likert, Kind::Scale, Kind::Grid, Kind::Number, Kind::Text, Kind::Date, Kind::Timestamp];
    /// Stable id.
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

// ------------------------------------------------------------------ shapes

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

/// Answers that mean "nothing to say" in a free-text question.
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

fn squash(s: &str) -> String {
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
/// `2026. 3. 5 오후 2:07:33` and `3/5/2026 14:07:33`, ISO `2026-03-05 14:07:33`
/// (`T` too), Naver's `2026.03.05 14:07`, `2026년 3월 5일`, with an optional
/// `GMT+9`/`UTC` tail.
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
            pm = Some(v);
            t.replace_range(i..i + w.len(), " ");
        }
    }
    let t = t.trim().replace('t', " ");
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-' | '.' | '/' | ':' | '년' | '월' | '일')) {
        return None;
    }
    // numbers and the separator that follows each
    let mut nums: Vec<(u32, usize, String)> = Vec::new();
    let mut cur = String::new();
    let mut sep = String::new();
    for c in t.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            if !cur.is_empty() && !sep.is_empty() {
                let n: u32 = cur.parse().ok()?;
                nums.push((n, cur.len(), sep.trim().to_string()));
                cur.clear();
                sep.clear();
            }
            if cur.is_empty() && !sep.is_empty() {
                // separator before the first number: only spaces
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
    if !(1900..=2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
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

fn is_int(s: &str) -> bool {
    let t = s.trim();
    let t = t.strip_prefix('-').unwrap_or(t);
    !t.is_empty() && t.len() <= 15 && t.bytes().all(|b| b.is_ascii_digit())
}

/// A number answer (`12`, `3.5`, `-2`); no thousands separators.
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

fn scale_cue(title: &str) -> Option<u32> {
    let t = squash(title);
    for (cue, top) in [("1~10", 10), ("1-10", 10), ("0~10", 10), ("1~7", 7), ("1~5", 5), ("1-5", 5), ("5점", 5), ("10점", 10), ("7점", 7)]
    {
        if t.contains(cue) {
            return Some(top);
        }
    }
    (t.contains("척도") || t.contains("점수")).then_some(0)
}

/// Guess the kind of a column from its title and answers.
pub fn infer(title: &str, values: &[&str]) -> Guess {
    let v: Vec<&str> = values.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let g = |kind, confidence, reason: String| Guess { kind, confidence, reason };
    let t = squash(title).to_lowercase();
    if (t == "타임스탬프"
        || t == "timestamp"
        || t.contains("응답일시")
        || t.contains("제출일시")
        || t.contains("응답시간")
        || t.contains("제출시간"))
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
            let top = if top == 0 { if hi <= 5 { 5 } else { 10 } } else { top as i64 };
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
    if v.iter().any(|x| x.contains(", ")) {
        let mut toks: BTreeMap<&str, usize> = BTreeMap::new();
        let mut multi = 0;
        for x in &v {
            let parts: Vec<&str> = x.split(", ").collect();
            multi += usize::from(parts.len() > 1);
            for p in parts {
                *toks.entry(p).or_default() += 1;
            }
        }
        let total: usize = toks.values().sum();
        let common: usize = toks.values().filter(|&&c| c >= 3).sum();
        let share = multi as f64 / v.len() as f64;
        if toks.len() <= 20 && common as f64 / total as f64 > 0.95 && share > 0.2 {
            // a multiple-choice option with a comma ("앱(하이클래스, 클래스팅)") is not
            // a second choice: count the answers with two options once the options are learned
            let (opts, _) = learn_choices(&v);
            let several = v.iter().filter(|x| split_check(x, &opts).0.len() > 1).count();
            let share = several as f64 / v.len() as f64;
            if share > 0.2 {
                return g(Kind::Check, Confidence::High, format!("여러 개 고른 응답이 {}% (쉼표로 이어진 보기)", (share * 100.0).round()));
            }
        }
    }
    if !distinct.is_empty() && distinct.len() <= 12 && v.len() >= 3 * distinct.len() {
        let conf = if distinct.len() <= 8 { Confidence::High } else { Confidence::Medium };
        return g(Kind::Single, conf, format!("서로 다른 값 {}개, 응답 {}개", distinct.len(), v.len()));
    }
    if v.is_empty() {
        return g(Kind::Text, Confidence::Low, "응답이 없어요".into());
    }
    let conf = if distinct.len() * 2 >= v.len() { Confidence::High } else { Confidence::Medium };
    g(Kind::Text, conf, format!("서로 다른 값 {}개 (응답 {}개)", distinct.len(), v.len()))
}

// ------------------------------------------------------------------ choices

/// Compare strings with the numbers inside them as numbers (`2학년` < `10학년`).
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn chunks(s: &str) -> Vec<(bool, &str)> {
        let mut v = Vec::new();
        let mut start = 0;
        let mut digit = None;
        for (i, c) in s.char_indices() {
            let d = c.is_ascii_digit();
            if digit.is_some_and(|x| x != d) {
                v.push((digit.unwrap_or(false), &s[start..i]));
                start = i;
            }
            digit = Some(d);
        }
        if start < s.len() {
            v.push((digit.unwrap_or(false), &s[start..]));
        }
        v
    }
    let (x, y) = (chunks(a), chunks(b));
    for (p, q) in x.iter().zip(&y) {
        let o = match (p.0, q.0) {
            (true, true) => {
                let (pt, qt) = (p.1.trim_start_matches('0'), q.1.trim_start_matches('0'));
                pt.len().cmp(&qt.len()).then(pt.cmp(qt))
            }
            _ => p.1.cmp(q.1),
        };
        if o.is_ne() {
            return o;
        }
    }
    x.len().cmp(&y.len()).then(a.cmp(b))
}

/// Options of a checkbox question learned from its answers (P30 `learn_opts`),
/// in the form's order, and the learned options that joined pieces only
/// because one always followed the other (no bracket): those may be two
/// options always chosen together, so the page asks to check them.
pub fn learn_choices(values: &[&str]) -> (Vec<String>, Vec<String>) {
    let answers: Vec<Vec<&str>> = values.iter().map(|x| x.trim()).filter(|x| !x.is_empty()).map(|x| x.split(", ").collect()).collect();
    let mut follow: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
    let mut last: BTreeMap<&str, usize> = BTreeMap::new();
    for ts in &answers {
        *last.entry(ts[ts.len() - 1]).or_default() += 1;
        for w in ts.windows(2) {
            *follow.entry(w[0]).or_default().entry(w[1]).or_default() += 1;
        }
    }
    let open = |t: &str| t.matches(['(', '[', '{', '（']).count() > t.matches([')', ']', '}', '）']).count();
    let glued = |t: &str| last.get(t).copied().unwrap_or(0) == 0 && follow.get(t).is_some_and(|f| f.len() == 1);
    let mut opts: BTreeMap<String, bool> = BTreeMap::new(); // option -> joined by the follow rule only
    let mut seqs: Vec<Vec<String>> = Vec::new();
    for ts in &answers {
        let mut seq = Vec::new();
        let mut i = 0;
        while i < ts.len() {
            let mut o = ts[i].to_string();
            let mut by_follow = false;
            loop {
                let tail = o.rsplit(", ").next().unwrap_or("");
                if i + 1 >= ts.len() {
                    break;
                }
                if open(&o) {
                } else if glued(tail) {
                    by_follow = true;
                } else {
                    break;
                }
                i += 1;
                o.push_str(", ");
                o.push_str(ts[i]);
            }
            let e = opts.entry(o.clone()).or_insert(by_follow);
            *e = *e && by_follow;
            seq.push(o);
            i += 1;
        }
        seqs.push(seq);
    }
    // a piece only one respondent wrote is Google's typed "기타" answer, not an option
    let mut uses: BTreeMap<&str, usize> = BTreeMap::new();
    for s in &seqs {
        let mut seen: Vec<&str> = s.iter().map(String::as_str).collect();
        seen.sort_unstable();
        seen.dedup();
        for o in seen {
            *uses.entry(o).or_default() += 1;
        }
    }
    let keep = |o: &str| answers.len() < 20 || uses.get(o).copied().unwrap_or(0) >= 2;
    let list: Vec<String> = opts.keys().filter(|o| keep(o)).cloned().collect();
    let order = form_order(&list, &seqs);
    let unsure = order.iter().filter(|o| opts.get(*o).copied().unwrap_or(false)).cloned().collect();
    (order, unsure)
}

/// Order options as the form lists them: Google joins the chosen options in
/// option order, so "a before b" in one answer means a comes first. Kahn's
/// algorithm on the majority precedence; ties and cycles by natural order.
#[allow(clippy::needless_range_loop)] // a square matrix by index reads plainest
fn form_order(list: &[String], seqs: &[Vec<String>]) -> Vec<String> {
    let idx: BTreeMap<&str, usize> = list.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    let n = list.len();
    let mut before = vec![vec![0usize; n]; n];
    for s in seqs {
        let ids: Vec<usize> = s.iter().filter_map(|o| idx.get(o.as_str()).copied()).collect();
        for a in 0..ids.len() {
            for b in a + 1..ids.len() {
                before[ids[a]][ids[b]] += 1;
            }
        }
    }
    let mut indeg = vec![0usize; n];
    for a in 0..n {
        for b in 0..n {
            if before[a][b] > before[b][a] {
                indeg[b] += 1;
            }
        }
    }
    let mut done = vec![false; n];
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let free: Vec<usize> = (0..n).filter(|&i| !done[i] && indeg[i] == 0).collect();
        let pool: Vec<usize> = if free.is_empty() { (0..n).filter(|&i| !done[i]).collect() } else { free };
        let pick = pool.into_iter().min_by(|&a, &b| natural_cmp(&list[a], &list[b])).unwrap_or(0);
        done[pick] = true;
        for b in 0..n {
            if before[pick][b] > before[b][pick] && indeg[b] > 0 {
                indeg[b] -= 1;
            }
        }
        out.push(list[pick].clone());
    }
    out
}

/// Split one checkbox answer with an option list: the longest option that
/// starts here and ends at `", "` or the end; a piece no option matches goes
/// to the second list (Google's "기타" typed answer). Returns the indices of
/// the chosen options (each once, in answer order) and the other pieces.
pub fn split_check(value: &str, choices: &[String]) -> (Vec<usize>, Vec<String>) {
    let x = value.trim();
    let mut chosen = Vec::new();
    let mut other = Vec::new();
    let mut i = 0;
    while i < x.len() {
        let rest = &x[i..];
        let best = choices
            .iter()
            .enumerate()
            .filter(|(_, o)| !o.is_empty() && rest.starts_with(o.as_str()) && (rest.len() == o.len() || rest[o.len()..].starts_with(", ")))
            .max_by_key(|(_, o)| o.len());
        match best {
            Some((k, o)) => {
                if !chosen.contains(&k) {
                    chosen.push(k);
                }
                i += o.len();
            }
            None => {
                let end = rest.find(", ").unwrap_or(rest.len());
                let piece = rest[..end].trim();
                if !piece.is_empty() {
                    other.push(piece.to_string());
                }
                i += end;
            }
        }
        if x[i..].starts_with(", ") {
            i += 2;
        }
    }
    (chosen, other)
}

// ------------------------------------------------------------------ questions

/// What the user set for a column (all optional).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnOptions {
    /// Kind forced.
    pub kind: Option<Kind>,
    /// Option list (pasted from the form editor), in order.
    pub choices: Option<Vec<String>>,
    /// Scale labels, highest score first (`매우 그렇다 … 전혀 그렇지 않다` → n…1).
    pub scale: Option<Vec<String>>,
    /// Score the scale the other way (1…n).
    pub reverse: bool,
}

/// A column as a question: its kind, options in order and scores.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// Column index.
    pub column: usize,
    /// Title.
    pub title: String,
    /// Kind used.
    pub kind: Kind,
    /// What [`infer`] said.
    pub guess: Guess,
    /// The kind was set by the user.
    pub forced: bool,
    /// `질문 [행]` parts, for grids.
    pub grid: Option<(String, String)>,
    /// Options in order (counted kinds; a date question counts months).
    pub choices: Vec<String>,
    /// The options came from the user.
    pub given: bool,
    /// Learned checkbox options to check (joined by the follow rule only).
    pub unsure: Vec<String>,
    /// Score per option (scales); `None` for options without a score.
    pub scores: Vec<Option<f64>>,
}

impl Question {
    /// Has a mean (scales, numbers, scored grid rows).
    pub fn scored(&self) -> bool {
        self.kind == Kind::Number || self.scores.iter().any(Option::is_some)
    }
    /// Index of the option an answer is (squashed comparison for scales).
    pub fn choice_of(&self, v: &str) -> Option<usize> {
        let v = v.trim();
        if let Some(i) = self.choices.iter().position(|c| c == v) {
            return Some(i);
        }
        if matches!(self.kind, Kind::Likert | Kind::Grid | Kind::Scale) {
            let s = squash(v);
            return self.choices.iter().position(|c| squash(c) == s);
        }
        None
    }
    /// The score of an answer.
    pub fn score(&self, v: &str) -> Option<f64> {
        match self.kind {
            Kind::Number => number(v),
            _ => self.choice_of(v).and_then(|i| self.scores.get(i).copied().flatten()),
        }
    }
}

fn scored_labels(labels: Vec<String>, reverse: bool) -> (Vec<String>, Vec<Option<f64>>) {
    let n = labels.len();
    let scores = (0..n).map(|i| Some(if reverse { (i + 1) as f64 } else { (n - i) as f64 })).collect();
    (labels, scores)
}

fn distinct_sorted(vals: &[&str]) -> Vec<String> {
    let mut d: Vec<String> = vals.iter().map(|v| v.trim()).filter(|v| !v.is_empty()).map(str::to_string).collect();
    d.sort_by(|a, b| natural_cmp(a, b));
    d.dedup();
    d
}

fn ym(v: &str) -> Option<String> {
    parse_when(v).map(|((y, m, _), _)| format!("{y:04}-{m:02}"))
}

/// Build the questions of a table (one per column). Grid rows of the same
/// stem share one option list (the union of their answers) and scale.
pub fn questions(table: &Table, opts: &[ColumnOptions]) -> Vec<Question> {
    let none = ColumnOptions::default();
    let mut qs: Vec<Question> = Vec::new();
    for c in 0..table.header.len() {
        let o = opts.get(c).unwrap_or(&none);
        let vals = table.column(c);
        let guess = infer(&table.header[c], &vals);
        let kind = o.kind.unwrap_or(guess.kind);
        let filled: Vec<&str> = vals.iter().map(|v| v.trim()).filter(|v| !v.is_empty()).collect();
        let mut q = Question {
            column: c,
            title: table.header[c].trim().to_string(),
            kind,
            guess,
            forced: o.kind.is_some(),
            grid: grid_parts(&table.header[c]),
            choices: Vec::new(),
            given: false,
            unsure: Vec::new(),
            scores: Vec::new(),
        };
        if let Some(list) = o.scale.as_ref().filter(|l| !l.is_empty()) {
            let (c, s) = scored_labels(list.clone(), o.reverse);
            q.choices = c;
            q.scores = s;
            q.given = true;
        } else if let Some(list) = o.choices.as_ref().filter(|l| !l.is_empty()) {
            q.choices = list.clone();
            q.given = true;
        }
        if !q.given {
            match kind {
                Kind::Check => {
                    let (c, u) = learn_choices(&filled);
                    q.choices = c;
                    q.unsure = u;
                }
                Kind::Likert | Kind::Grid => {
                    if let Some(s) = scale_of(filled.iter().copied()) {
                        let (c, s) = scored_labels(SCALES[s].iter().map(|x| x.to_string()).collect(), o.reverse);
                        q.choices = c;
                        q.scores = s;
                    } else {
                        q.choices = distinct_sorted(&filled);
                    }
                }
                Kind::Scale => {
                    let nums: Vec<i64> = filled.iter().filter_map(|x| x.trim().parse().ok()).collect();
                    let lo = nums.iter().copied().min().unwrap_or(1).min(1);
                    let cue = scale_cue(&q.title).filter(|&t| t > 0).map(i64::from);
                    let hi = nums.iter().copied().max().unwrap_or(5);
                    let top = cue
                        .unwrap_or(if hi <= 5 {
                            5
                        } else if hi <= 7 {
                            7
                        } else {
                            10
                        })
                        .max(hi);
                    if top - lo <= 20 {
                        q.choices = (lo..=top).map(|n| n.to_string()).collect();
                        q.scores = (lo..=top).map(|n| Some(if o.reverse { (top + lo - n) as f64 } else { n as f64 })).collect();
                    } else {
                        q.choices = distinct_sorted(&filled);
                        q.scores = q.choices.iter().map(|c| number(c)).collect();
                    }
                }
                Kind::Single => q.choices = distinct_sorted(&filled),
                Kind::Date | Kind::Timestamp => {
                    let mut months: Vec<String> = filled.iter().filter_map(|v| ym(v)).collect();
                    months.sort();
                    months.dedup();
                    q.choices = months;
                }
                Kind::Number | Kind::Text => {}
            }
        } else if q.scores.is_empty() && matches!(kind, Kind::Likert | Kind::Grid) {
            // a pasted list for a scale is the scale, highest first
            let (c, s) = scored_labels(q.choices.clone(), o.reverse);
            q.choices = c;
            q.scores = s;
        } else if q.scores.is_empty() && kind == Kind::Scale {
            q.scores = q.choices.iter().map(|c| number(c)).collect();
        }
        qs.push(q);
    }
    // grid rows of one stem share the option list and scores
    let mut stems: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, q) in qs.iter().enumerate() {
        if q.kind == Kind::Grid {
            if let Some((stem, _)) = &q.grid {
                stems.entry(stem.clone()).or_default().push(i);
            }
        }
    }
    for members in stems.values().filter(|m| m.len() > 1) {
        if members.iter().any(|&i| qs[i].given) {
            let src = members.iter().copied().find(|&i| qs[i].given).unwrap_or(members[0]);
            let (c, s) = (qs[src].choices.clone(), qs[src].scores.clone());
            for &i in members {
                qs[i].choices = c.clone();
                qs[i].scores = s.clone();
            }
            continue;
        }
        let all: Vec<&str> = members.iter().flat_map(|&i| table.column(qs[i].column)).map(str::trim).filter(|v| !v.is_empty()).collect();
        let reverse = members.iter().any(|&i| opts.get(qs[i].column).is_some_and(|o| o.reverse));
        let (c, s) = match scale_of(all.iter().copied()) {
            Some(k) => scored_labels(SCALES[k].iter().map(|x| x.to_string()).collect(), reverse),
            None => {
                let c = distinct_sorted(&all);
                let s = if c.iter().all(|x| is_int(x)) { c.iter().map(|x| number(x)).collect() } else { vec![None; c.len()] };
                (c, s)
            }
        };
        for &i in members {
            qs[i].choices = c.clone();
            qs[i].scores = s.clone();
        }
    }
    qs
}

// ------------------------------------------------------------------ counting

/// Counts of one question.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Freq {
    /// Respondents who answered.
    pub answered: usize,
    /// Respondents who left it empty.
    pub missing: usize,
    /// Count per option (checkbox: respondents who chose it).
    pub counts: Vec<usize>,
    /// Answers not in the option list, with counts (checkbox: pieces).
    pub other: Vec<(String, usize)>,
    /// Respondents with at least one answer outside the list.
    pub other_respondents: usize,
    /// Checkbox: chosen options in all (the denominator of "응답 기준").
    pub mentions: usize,
}

/// Count the answers of `q` (rows `rows`, or every row).
pub fn frequency(table: &Table, q: &Question, rows: Option<&[usize]>) -> Freq {
    let all: Vec<usize>;
    let rows = match rows {
        Some(r) => r,
        None => {
            all = (0..table.rows.len()).collect();
            &all
        }
    };
    let mut f = Freq { counts: vec![0; q.choices.len()], ..Freq::default() };
    let mut other: BTreeMap<String, usize> = BTreeMap::new();
    for &r in rows {
        let v = table.cell(r, q.column).trim();
        if v.is_empty() {
            f.missing += 1;
            continue;
        }
        f.answered += 1;
        match q.kind {
            Kind::Check => {
                let (chosen, rest) = split_check(v, &q.choices);
                for k in &chosen {
                    f.counts[*k] += 1;
                }
                f.mentions += chosen.len() + rest.len();
                f.other_respondents += usize::from(!rest.is_empty());
                for p in rest {
                    *other.entry(p).or_default() += 1;
                }
            }
            Kind::Date | Kind::Timestamp => match ym(v).and_then(|m| q.choices.iter().position(|c| *c == m)) {
                Some(k) => f.counts[k] += 1,
                None => {
                    f.other_respondents += 1;
                    *other.entry(v.to_string()).or_default() += 1;
                }
            },
            _ => match q.choice_of(v) {
                Some(k) => f.counts[k] += 1,
                None => {
                    f.other_respondents += 1;
                    *other.entry(v.to_string()).or_default() += 1;
                }
            },
        }
    }
    let mut o: Vec<(String, usize)> = other.into_iter().collect();
    o.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| natural_cmp(&a.0, &b.0)));
    f.other = o;
    f
}

/// Mean, standard deviation (n - 1), median, smallest and largest score.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    /// Scored answers.
    pub n: usize,
    /// Mean.
    pub mean: f64,
    /// Sample standard deviation (n - 1, as pandas `std`); `None` under 2 answers.
    pub sd: Option<f64>,
    /// Median (the mean of the middle two for an even count).
    pub median: f64,
    /// Smallest.
    pub min: f64,
    /// Largest.
    pub max: f64,
}

/// Statistics of the scores in `xs`.
pub fn describe(xs: &[f64]) -> Option<Stats> {
    if xs.is_empty() {
        return None;
    }
    let n = xs.len();
    let mean = xs.iter().sum::<f64>() / n as f64;
    let sd = (n >= 2).then(|| (xs.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1) as f64).sqrt());
    let mut s = xs.to_vec();
    s.sort_by(f64::total_cmp);
    let median = if n % 2 == 1 { s[n / 2] } else { (s[n / 2 - 1] + s[n / 2]) / 2.0 };
    Some(Stats { n, mean, sd, median, min: s[0], max: s[n - 1] })
}

/// Statistics of a scored question (rows `rows`, or every row).
pub fn stats(table: &Table, q: &Question, rows: Option<&[usize]>) -> Option<Stats> {
    if !q.scored() {
        return None;
    }
    let xs: Vec<f64> = match rows {
        Some(rs) => rs.iter().filter_map(|&r| q.score(table.cell(r, q.column))).collect(),
        None => (0..table.rows.len()).filter_map(|r| q.score(table.cell(r, q.column))).collect(),
    };
    describe(&xs)
}

/// Free answers: not empty and not a "nothing" answer ([`NOTHING`]), as
/// (row, text), in row order or longest first.
pub fn texts(table: &Table, q: &Question, longest_first: bool) -> Vec<(usize, String)> {
    let mut v: Vec<(usize, String)> = (0..table.rows.len())
        .map(|r| (r, table.cell(r, q.column).trim().to_string()))
        .filter(|(_, t)| !t.is_empty() && !NOTHING.contains(&t.to_lowercase().as_str()))
        .collect();
    if longest_first {
        v.sort_by(|a, b| b.1.chars().count().cmp(&a.1.chars().count()).then(a.0.cmp(&b.0)));
    }
    v
}

/// A cross table: the options of a group question down, a target across.
#[derive(Clone, Debug, PartialEq)]
pub struct Cross {
    /// Group labels (the group question's options in order).
    pub groups: Vec<String>,
    /// Rows of each group (respondents who gave that group answer).
    pub members: Vec<Vec<usize>>,
    /// Counts per group: respondents of the group who answered the target.
    pub base: Vec<usize>,
    /// Count per group and target option (checkbox: chose it).
    pub counts: Vec<Vec<usize>>,
    /// Mean score per group (scored targets).
    pub means: Vec<Option<Stats>>,
}

/// Cross `target` by `group`. Respondents whose group answer is empty or
/// outside its option list are left out (pandas `crosstab` drops them too).
pub fn crosstab(table: &Table, group: &Question, target: &Question) -> Cross {
    let mut members = vec![Vec::new(); group.choices.len()];
    for r in 0..table.rows.len() {
        let v = table.cell(r, group.column);
        let k = match group.kind {
            Kind::Date | Kind::Timestamp => ym(v).and_then(|m| group.choices.iter().position(|c| *c == m)),
            Kind::Check => None,
            _ => group.choice_of(v),
        };
        if let Some(k) = k {
            members[k].push(r);
        }
    }
    let mut base = Vec::new();
    let mut counts = Vec::new();
    let mut means = Vec::new();
    for m in &members {
        let f = frequency(table, target, Some(m));
        base.push(f.answered);
        counts.push(f.counts);
        means.push(stats(table, target, Some(m)));
    }
    Cross { groups: group.choices.clone(), members, base, counts, means }
}

// ------------------------------------------------------------------ numbers

/// `x` with `digits` decimals, half up (away from zero): 2.25 → 2.3, 3.845 → 3.85.
/// Rounds the shortest decimal that reads back as `x`, so values stored a
/// hair under the half (3.845 is 3.84499… in binary) still go up.
pub fn round_half_up(x: f64, digits: usize) -> String {
    if !x.is_finite() {
        return "-".into();
    }
    let neg = x < 0.0;
    let s = format!("{}", x.abs());
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), f.to_string()),
        None => (s.clone(), String::new()),
    };
    let mut digits_v: Vec<u8> = int.bytes().chain(frac.bytes().chain(std::iter::repeat(b'0')).take(digits)).map(|b| b - b'0').collect();
    let up = frac.as_bytes().get(digits).is_some_and(|&b| b >= b'5');
    if up {
        let mut i = digits_v.len();
        loop {
            if i == 0 {
                digits_v.insert(0, 1);
                break;
            }
            i -= 1;
            if digits_v[i] == 9 {
                digits_v[i] = 0;
            } else {
                digits_v[i] += 1;
                break;
            }
        }
    }
    let il = digits_v.len() - digits;
    let mut out = String::new();
    let body: String = digits_v.iter().map(|d| (b'0' + d) as char).collect();
    if neg && body.bytes().any(|b| b != b'0') {
        out.push('-');
    }
    out.push_str(&body[..il]);
    if digits > 0 {
        out.push('.');
        out.push_str(&body[il..]);
    }
    out
}

/// A share as a percentage with one decimal, half up (`0.0` when `d` is 0).
pub fn pct(n: usize, d: usize) -> String {
    if d == 0 { "0.0".into() } else { round_half_up(n as f64 * 100.0 / d as f64, 1) }
}

/// A score as written in the report: whole numbers bare, else two decimals.
pub fn score_text(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        let mut s = String::new();
        let _ = write!(s, "{}", x as i64);
        s
    } else {
        round_half_up(x, 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn when_shapes() {
        assert_eq!(parse_when("2026. 3. 5 오후 2:07:33"), Some(((2026, 3, 5), Some((14, 7, 33)))));
        assert_eq!(parse_when("2026. 3. 5. 오전 12:00:01"), Some(((2026, 3, 5), Some((0, 0, 1)))));
        assert_eq!(parse_when("2026/03/05 2:07:33 PM GMT+9"), Some(((2026, 3, 5), Some((14, 7, 33)))));
        assert_eq!(parse_when("3/5/2026 14:07:33"), Some(((2026, 3, 5), Some((14, 7, 33)))));
        assert_eq!(parse_when("2026-03-05T14:07"), Some(((2026, 3, 5), Some((14, 7, 0)))));
        assert_eq!(parse_when("2026.03.05"), Some(((2026, 3, 5), None)));
        assert_eq!(parse_when("2026년 3월 5일"), Some(((2026, 3, 5), None)));
        for bad in ["", "12", "1, 2, 3", "2026. 13. 5", "오후", "3.5", "2026-03-05 25:00", "매우 그렇다", "1/2/3"] {
            assert_eq!(parse_when(bad), None, "{bad}");
        }
    }

    #[test]
    fn rounding_is_half_up() {
        assert_eq!(round_half_up(2.25, 1), "2.3");
        assert_eq!(round_half_up(2.35, 1), "2.4");
        assert_eq!(round_half_up(3.845, 2), "3.85");
        assert_eq!(round_half_up(0.125, 2), "0.13");
        assert_eq!(round_half_up(9.995, 2), "10.00");
        assert_eq!(round_half_up(-1.25, 1), "-1.3");
        assert_eq!(round_half_up(-0.04, 1), "0.0");
        assert_eq!(round_half_up(1e-7, 2), "0.00");
        assert_eq!(pct(1, 8), "12.5");
        assert_eq!(pct(1, 16), "6.3");
        assert_eq!(pct(1, 3), "33.3");
        assert_eq!(pct(2, 3), "66.7");
        assert_eq!(pct(0, 0), "0.0");
    }

    #[test]
    fn checkbox_learning() {
        let vals = [
            "독서, 기타(학원, 과외 등)",
            "운동, 코딩",
            "독서, 운동, 코딩",
            "기타(학원, 과외 등)",
            "독서",
            "상담, 진로 지도, 동아리",
            "급식, 상담, 진로 지도",
            "상담, 진로 지도",
            "급식",
            "운동",
        ];
        let (opts, unsure) = learn_choices(&vals);
        assert!(opts.contains(&"기타(학원, 과외 등)".to_string()), "{opts:?}");
        assert!(opts.contains(&"상담, 진로 지도".to_string()), "{opts:?}");
        assert_eq!(unsure, s(&["상담, 진로 지도"]));
        assert!(opts.iter().position(|o| o == "독서") < opts.iter().position(|o| o == "운동"));
        let (k, rest) = split_check("독서, 기타(학원, 과외 등)", &opts);
        assert_eq!(k.len(), 2);
        assert!(rest.is_empty());
        let (k, rest) = split_check("독서, 피아노, 운동", &s(&["독서", "운동"]));
        assert_eq!((k, rest), (vec![0, 1], s(&["피아노"])));
    }

    #[test]
    fn kinds() {
        let lik = ["매우 그렇다", "그렇다", "보통이다", "", "그렇다"];
        assert_eq!(infer("만족한다", &lik).kind, Kind::Likert);
        assert_eq!(infer("영역별 만족도 [수업]", &lik).kind, Kind::Grid);
        assert_eq!(infer("추천 의향(1~5)", &["1", "5", "3"]).kind, Kind::Scale);
        assert_eq!(infer("독서 시간", &["1", "15", "3"]).kind, Kind::Number);
        assert_eq!(infer("타임스탬프", &["2026. 3. 5 오후 2:07:33"]).kind, Kind::Timestamp);
        let single: Vec<&str> = ["1학년", "2학년", "3학년"].iter().cycle().take(30).copied().collect();
        assert_eq!(infer("학년", &single).kind, Kind::Single);
        assert_eq!(infer("하고 싶은 말", &["좋아요", "급식이 맛있어요", "시설이 낡았어요"]).kind, Kind::Text);
        assert_eq!(natural_cmp("2학년", "10학년"), std::cmp::Ordering::Less);
    }

    #[test]
    fn stats_match_pandas_conventions() {
        let st = describe(&[1.0, 2.0, 3.0, 4.0]).unwrap();
        assert_eq!(st.mean, 2.5);
        assert_eq!(st.median, 2.5);
        assert!((st.sd.unwrap() - 1.2909944487358056).abs() < 1e-12);
        assert_eq!(describe(&[3.0]).unwrap().sd, None);
    }
}
