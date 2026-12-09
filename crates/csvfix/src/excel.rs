//! What Excel does to a CSV value when the file is opened by double-click (General format,
//! Korean or US regional settings): the model behind csvfix's diagnosis.
//!
//! Sources: Microsoft, "Keeping leading zeros and large numbers" (Excel stores 15 significant
//! digits; General shows 12 or more digits in scientific notation), "Display numbers in
//! scientific (exponential) notation", "Format numbers as text", and the long-standing date
//! recognition (m/d, m-d, yyyy-mm-dd, month names) behind the gene-name renaming of 2020.
//! `make verify-full` compares every prediction with what LibreOffice does on import and
//! lists where the two programs differ (research/csvfix/lo_compare.py).

/// What Excel does to one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Change {
    /// Kept as text, unchanged.
    None,
    /// A number that looks the same (`1,000`, `50%`, `TRUE`, `2026-12-09`, `10:30`): the type
    /// changes, the display does not.
    Typed,
    /// A leading zero disappears (`010…`, `06236`, `007`).
    LeadingZero,
    /// More than 15 significant digits: the rest become 0 for good (card and order numbers).
    DigitsLost,
    /// 12 to 15 digits: shown as `1.23457E+11`; saving back to CSV writes that.
    Exponent,
    /// A long decimal shown rounded (General shows about 11 characters).
    Rounded,
    /// Becomes a date (`1-2`, `3/4`, `2026-12`, `SEP1`, `2026/1/5`).
    Date,
    /// Becomes a time (`1:2`, `9:5:3`).
    Time,
    /// Read as a different-looking number (`1E5`→`1.00E+05`, `(123)`→`-123`, `+1`→`1`,
    /// `1.50`→`1.5`, `.5`→`0.5`, `123-`→`-123`).
    Number,
    /// Starts with `=` `+` `-` `@` and is not a number: run as a formula (`#NAME?` or a result).
    Formula,
    /// `true`/`false` in another case: shown as `TRUE`/`FALSE`.
    Bool,
    /// Longer than 32,767 characters: cut.
    TooLong,
}

impl Change {
    /// Every kind, in the order a report lists them (most harmful first).
    pub const ALL: [Change; 12] = [
        Change::DigitsLost,
        Change::LeadingZero,
        Change::Date,
        Change::Formula,
        Change::Exponent,
        Change::Number,
        Change::TooLong,
        Change::Time,
        Change::Rounded,
        Change::Bool,
        Change::Typed,
        Change::None,
    ];

    /// A short code for JSON and tests.
    pub fn code(self) -> &'static str {
        match self {
            Change::None => "none",
            Change::Typed => "typed",
            Change::LeadingZero => "leading-zero",
            Change::DigitsLost => "digits-lost",
            Change::Exponent => "exponent",
            Change::Rounded => "rounded",
            Change::Date => "date",
            Change::Time => "time",
            Change::Number => "number",
            Change::Formula => "formula",
            Change::Bool => "bool",
            Change::TooLong => "too-long",
        }
    }

    /// Whether the value people see (or keep after saving) changes.
    pub fn is_harmful(self) -> bool {
        !matches!(self, Change::None | Change::Typed)
    }

    /// One sentence for people, in Korean.
    pub fn describe_ko(self) -> &'static str {
        match self {
            Change::None => "그대로 보여요",
            Change::Typed => "보이는 모습은 같지만 글자가 아니라 숫자·날짜로 바뀌어요",
            Change::LeadingZero => "맨 앞의 0이 사라져요",
            Change::DigitsLost => "15자리가 넘어 16번째 자리부터 0으로 바뀌고, 원래 값은 되돌릴 수 없어요",
            Change::Exponent => "1.23E+11처럼 지수로 보이고, 그대로 CSV로 다시 저장하면 그 모양으로 저장돼요",
            Change::Rounded => "자릿수가 많아 반올림된 모습으로 보여요",
            Change::Date => "날짜로 바뀌어요",
            Change::Time => "시각으로 바뀌어요",
            Change::Number => "다른 모양의 숫자로 바뀌어요",
            Change::Formula => "수식으로 실행돼서 #NAME? 같은 오류나 계산 결과로 바뀌어요",
            Change::Bool => "TRUE/FALSE로 바뀌어요",
            Change::TooLong => "한 칸 한도(32,767자)를 넘어 잘려요",
        }
    }
}

/// A number as Excel's General-format parser reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Num {
    negative: bool,
    /// Digits before the point, as written (may have leading zeros, no separators).
    int: String,
    /// Digits after the point, as written.
    frac: String,
    exp: Option<i32>,
    percent: bool,
    thousands: bool,
    paren: bool,
    plus: bool,
    trailing_minus: bool,
    currency: bool,
    /// Text around the number was trimmed (spaces).
    trimmed: bool,
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn parse_num(s: &str) -> Option<Num> {
    let t = s.trim_matches(' ');
    let mut n = Num {
        negative: false,
        int: String::new(),
        frac: String::new(),
        exp: None,
        percent: false,
        thousands: false,
        paren: false,
        plus: false,
        trailing_minus: false,
        currency: false,
        trimmed: t.len() != s.len(),
    };
    let mut body = t;
    if let Some(b) = body.strip_prefix('(').and_then(|b| b.strip_suffix(')')) {
        n.paren = true;
        n.negative = true;
        body = b;
    }
    if let Some(b) = body.strip_prefix('-') {
        if n.paren {
            return None;
        }
        n.negative = true;
        body = b;
    } else if let Some(b) = body.strip_prefix('+') {
        n.plus = true;
        body = b;
    }
    for sym in ['₩', '￦', '$'] {
        if let Some(b) = body.strip_prefix(sym) {
            n.currency = true;
            body = b;
            break;
        }
    }
    if let Some(b) = body.strip_suffix('%') {
        n.percent = true;
        body = b;
    }
    if !n.negative && !n.paren {
        if let Some(b) = body.strip_suffix('-') {
            n.trailing_minus = true;
            n.negative = true;
            body = b;
        }
    }
    // exponent
    if let Some(i) = body.find(['e', 'E']) {
        let (m, e) = (&body[..i], &body[i + 1..]);
        let e = e.strip_prefix('+').unwrap_or(e);
        let (eneg, edig) = match e.strip_prefix('-') {
            Some(d) => (true, d),
            None => (false, e),
        };
        if !all_digits(edig) || edig.len() > 3 || n.percent {
            return None;
        }
        let v: i32 = edig.parse().ok()?;
        n.exp = Some(if eneg { -v } else { v });
        body = m;
    }
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    if let Some(f) = frac {
        if !f.is_empty() && !all_digits(f) {
            return None;
        }
        n.frac = String::from(f);
    }
    if int.contains(',') {
        // thousands separators: 1-3 digits, then groups of exactly 3
        let groups: Vec<&str> = int.split(',').collect();
        if groups[0].is_empty() || groups[0].len() > 3 || !groups.iter().all(|g| all_digits(g)) {
            return None;
        }
        if groups[1..].iter().any(|g| g.len() != 3) || n.exp.is_some() {
            return None;
        }
        n.thousands = true;
        n.int = groups.concat();
    } else {
        if !int.is_empty() && !all_digits(int) {
            return None;
        }
        n.int = String::from(int);
    }
    if n.int.is_empty() && n.frac.is_empty() {
        return None;
    }
    if n.exp.is_some() && n.int.is_empty() && frac.is_none() {
        return None;
    }
    Some(n)
}

fn significant_digits(n: &Num) -> usize {
    let all = alloc_concat(&n.int, &n.frac);
    let s = all.trim_start_matches('0');
    // trailing zeros cost no precision, in the integer part as in the fraction
    s.trim_end_matches('0').len().max(1)
}

fn alloc_concat(a: &str, b: &str) -> String {
    let mut s = String::with_capacity(a.len() + b.len());
    s.push_str(a);
    s.push_str(b);
    s
}

/// What General format shows for a plain decimal (no exponent input).
fn general_display(n: &Num) -> String {
    let int = n.int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    let frac = n.frac.trim_end_matches('0');
    let sig = significant_digits(n);
    let mut s = String::new();
    if n.negative {
        s.push('-');
    }
    if frac.is_empty() && int.len() >= 12 {
        // scientific with 6 significant digits, as General does
        let digits: String = int.chars().take(7).collect();
        let lead = &digits[..1];
        let mut rest: u64 = digits[1..].parse().unwrap_or(0);
        // round 6 to 5 decimals
        let round_up = rest % 10 >= 5;
        rest /= 10;
        let mut lead_v: u64 = lead.parse().unwrap_or(0);
        let mut exp = int.len() - 1;
        if round_up {
            rest += 1;
            if rest >= 100_000 {
                rest = 0;
                lead_v += 1;
                if lead_v == 10 {
                    lead_v = 1;
                    exp += 1;
                }
            }
        }
        let mut mant = format!("{lead_v}.{rest:05}");
        while mant.ends_with('0') {
            mant.pop();
        }
        if mant.ends_with('.') {
            mant.pop();
        }
        s.push_str(&format!("{mant}E+{exp:02}"));
        return s;
    }
    let _ = sig;
    s.push_str(int);
    if !frac.is_empty() {
        s.push('.');
        s.push_str(frac);
    }
    s
}

fn is_month(word: &str) -> bool {
    const M: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    const FULL: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let w = word.to_ascii_lowercase();
    M.contains(&w.as_str()) || FULL.contains(&w.as_str()) || w == "sept"
}

fn days_in(month: u32, year: Option<u32>) -> u32 {
    match month {
        2 => match year {
            Some(y) if !(y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)) => 28,
            _ => 29,
        },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn split_num(s: &str, sep: char) -> Option<Vec<u32>> {
    let parts: Vec<&str> = s.split(sep).collect();
    if parts.iter().any(|p| !all_digits(p) || p.len() > 4) {
        return None;
    }
    parts.iter().map(|p| p.parse().ok()).collect()
}

/// Whether Excel reads `s` as a date or time, and whether the display stays the same.
fn date_time(s: &str) -> Option<Change> {
    let t = s.trim_matches(' ');
    if t.is_empty() || t.len() > 40 {
        return None;
    }
    let (date_part, time_part) = match t.split_once(' ') {
        Some((d, tm)) if tm.contains(':') => (d, Some(tm.trim())),
        _ => (t, None),
    };
    // time only
    if time_part.is_none() && t.contains(':') {
        return time(t).map(|same| if same { Change::Typed } else { Change::Time });
    }
    let date = numeric_date(date_part).or_else(|| month_name_date(date_part))?;
    match time_part {
        None => Some(if date { Change::Typed } else { Change::Date }),
        Some(tm) => time(tm).map(|_| Change::Date),
    }
}

/// Some(display unchanged) if `t` is a time Excel recognises.
fn time(t: &str) -> Option<bool> {
    let lower = t.to_ascii_lowercase();
    let (clock, ampm) = match lower.strip_suffix("am").or_else(|| lower.strip_suffix("pm")) {
        Some(c) => (String::from(c.trim_end()), true),
        None => (String::from(t), false),
    };
    let parts: Vec<&str> = clock.split(':').collect();
    // hours past 23 are elapsed time (`25:00` shows as `25:00:00`), up to four digits
    if !(2..=3).contains(&parts.len())
        || parts.iter().any(|p| !all_digits(p))
        || parts[0].len() > 4
        || parts[1..].iter().any(|p| p.len() > 2)
    {
        return None;
    }
    let h: u32 = parts[0].parse().ok()?;
    let m: u32 = parts[1].parse().ok()?;
    let sec: u32 = parts.get(2).map_or(Some(0), |p| p.parse().ok())?;
    if m > 59 || sec > 59 || h > 9999 || (ampm && (h == 0 || h > 12)) {
        return None;
    }
    if h > 23 {
        return Some(false);
    }
    // Excel shows h:mm (or h:mm:ss); "10:30" stays, "1:2" and "09:05" do not
    let same = !ampm && parts[1].len() == 2 && parts.get(2).is_none_or(|p| p.len() == 2) && !parts[0].starts_with('0');
    Some(same)
}

/// Some(display unchanged) for dates made of numbers.
fn numeric_date(d: &str) -> Option<bool> {
    for sep in ['-', '/'] {
        if !d.contains(sep) {
            continue;
        }
        let v = split_num(d, sep)?;
        let lens: Vec<usize> = d.split(sep).map(str::len).collect();
        return match *v.as_slice() {
            // yyyy-mm-dd
            [y, m, day]
                if lens[0] == 4 && (1..=12).contains(&m) && day >= 1 && day <= days_in(m, Some(y)) && y >= 1900 =>
            {
                Some(sep == '-' && lens[1] == 2 && lens[2] == 2)
            }
            // m-d-yyyy / m/d/yy (US order)
            [m, day, y]
                if lens[2] >= 2 && lens[0] <= 2 && (1..=12).contains(&m) && day >= 1 && day <= days_in(m, Some(y)) =>
            {
                Some(false)
            }
            // yyyy-mm
            [y, m] if lens[0] == 4 && y >= 1900 && (1..=12).contains(&m) && lens[1] <= 2 => Some(false),
            // mm-yyyy
            [m, y] if lens[1] == 4 && y >= 1900 && (1..=12).contains(&m) && lens[0] <= 2 => Some(false),
            // m-d
            [m, day]
                if lens[0] <= 2 && lens[1] <= 2 && (1..=12).contains(&m) && day >= 1 && day <= days_in(m, None) =>
            {
                Some(false)
            }
            _ => None,
        };
    }
    None
}

/// Dates with an English month name: `SEP1`, `Sep-1`, `1-Sep`, `March 1`, `Sep 2026`.
fn month_name_date(d: &str) -> Option<bool> {
    let lower = d.to_ascii_lowercase();
    let letters_end = lower.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(lower.len());
    let (word, rest) = lower.split_at(letters_end);
    if !word.is_empty() && is_month(word) {
        let rest = rest.trim_start_matches(['-', ' ', '/']);
        if all_digits(rest) && rest.len() <= 4 {
            let v: u32 = rest.parse().ok()?;
            if (rest.len() <= 2 && (1..=31).contains(&v)) || (rest.len() == 4 && v >= 1900) {
                return Some(false);
            }
        }
        return None;
    }
    let digits_end = lower.find(|c: char| !c.is_ascii_digit()).unwrap_or(lower.len());
    let (num, rest) = lower.split_at(digits_end);
    if !num.is_empty() && num.len() <= 2 {
        let rest = rest.trim_start_matches(['-', ' ', '/']);
        let v: u32 = num.parse().ok()?;
        if is_month(rest) && (1..=31).contains(&v) {
            return Some(false);
        }
    }
    None
}

/// What Excel does to `s` when it opens a CSV holding it, and roughly what it then shows.
pub fn reading(s: &str) -> (Change, Option<String>) {
    if s.chars().map(char::len_utf16).sum::<usize>() > 32_767 {
        return (Change::TooLong, None);
    }
    if s.is_empty() {
        return (Change::None, None);
    }
    let lower = s.to_ascii_lowercase();
    if lower == "true" || lower == "false" {
        let up = lower.to_ascii_uppercase();
        return if s == up { (Change::Typed, None) } else { (Change::Bool, Some(up)) };
    }
    if let Some(n) = parse_num(s) {
        return number(s, &n);
    }
    if let Some(c) = date_time(s) {
        let shown = match c {
            Change::Date => Some(String::from("(날짜)")),
            Change::Time => Some(String::from("(시각)")),
            _ => None,
        };
        return (c, shown);
    }
    if s.starts_with('=') {
        return (Change::Formula, Some(String::from("(수식 결과 또는 #NAME?)")));
    }
    if (s.starts_with('+') || s.starts_with('-') || s.starts_with('@')) && s.len() > 1 {
        return (Change::Formula, Some(String::from("#NAME?")));
    }
    (Change::None, None)
}

fn number(s: &str, n: &Num) -> (Change, Option<String>) {
    let sig = significant_digits(n);
    let int_digits = n.int.trim_start_matches('0').len();
    if sig > 15 && n.exp.is_none() {
        // stored with 15 significant digits
        let mut digits: Vec<u8> = alloc_concat(&n.int, &n.frac).into_bytes();
        let first = digits.iter().position(|&d| d != b'0').unwrap_or(0);
        for d in digits.iter_mut().skip(first + 15) {
            *d = b'0';
        }
        let kept = String::from_utf8(digits).unwrap_or_default();
        let shown =
            Num { int: String::from(&kept[..n.int.len()]), frac: String::from(&kept[n.int.len()..]), ..n.clone() };
        return (Change::DigitsLost, Some(general_display(&shown)));
    }
    if n.int.len() > 1 && n.int.starts_with('0') && !n.percent && n.exp.is_none() {
        return (Change::LeadingZero, Some(general_display(n)));
    }
    if n.exp.is_some() {
        return (Change::Number, Some(String::from("(지수 표기 숫자)")));
    }
    let display = general_display(n);
    if n.frac.is_empty() && int_digits >= 12 {
        return (Change::Exponent, Some(display));
    }
    if int_digits + n.frac.len() > 10 && !n.frac.is_empty() && display.len() > 11 {
        return (Change::Rounded, None);
    }
    if n.thousands || n.percent || n.currency {
        if n.paren || n.trailing_minus || n.plus || n.trimmed || n.frac.ends_with('0') || n.int.is_empty() {
            return (Change::Number, None);
        }
        return (Change::Typed, None);
    }
    if display == s {
        return (Change::Typed, None);
    }
    (Change::Number, Some(display))
}
