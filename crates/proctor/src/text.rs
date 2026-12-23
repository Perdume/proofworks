//! Reading what people type in a timetable or a teacher list: dates (`2026-12-15`,
//! `12/15`, `12월 15일(월)`), periods (`1교시`, `1,2교시`, `2~3교시`), grades (`1학년`),
//! classes (`1-3`, `1학년 3반`, `103`), and days off (`12/15, 12/16 1교시`).

/// A calendar date as written: the year when it was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    /// Year, if written.
    pub year: Option<i32>,
    /// Month 1..=12.
    pub month: u32,
    /// Day 1..=31.
    pub day: u32,
}

fn digits(c: &[char], i: usize) -> (u32, usize) {
    let mut v: u32 = 0;
    let mut j = i;
    while j < c.len() && c[j].is_ascii_digit() && j - i < 6 {
        v = v * 10 + c[j].to_digit(10).unwrap_or(0);
        j += 1;
    }
    (v, j - i)
}

fn skip_spaces(c: &[char], mut i: usize) -> usize {
    while i < c.len() && c[i].is_whitespace() {
        i += 1;
    }
    i
}

/// Days in `month` (February has 29: the year may be unknown).
fn month_len(month: u32) -> u32 {
    match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A date starting at `c[i]`: `YYYY-MM-DD` (also `.` `/` and `YYYY. MM. DD.`), `MM/DD`,
/// `MM.DD`, `MM-DD`, `M월 D일`, `YYYY년 M월 D일`, with an optional weekday in brackets
/// after it. Returns the date and the index after it.
pub fn date_at(c: &[char], i: usize) -> Option<(Date, usize)> {
    let (a, na) = digits(c, i);
    if na == 0 || (i > 0 && c[i - 1].is_ascii_digit()) {
        return None;
    }
    let mut j = i + na;
    let sep = |k: usize| k < c.len() && matches!(c[k], '-' | '.' | '/');
    let valid = |m: u32, d: u32| (1..=12).contains(&m) && d >= 1 && d <= month_len(m);
    let mut out: Option<(Date, usize)> = None;
    if na == 4 && (sep(j) || (j < c.len() && c[j] == '년')) {
        // year first
        let korean = c[j] == '년';
        let mut k = skip_spaces(c, j + 1);
        let (m, nm) = digits(c, k);
        if nm == 0 || nm > 2 {
            return None;
        }
        k += nm;
        if korean {
            if k < c.len() && c[k] == '월' {
                k = skip_spaces(c, k + 1);
            } else {
                return None;
            }
        } else if sep(k) {
            k = skip_spaces(c, k + 1);
        } else {
            return None;
        }
        let (d, nd) = digits(c, k);
        if nd == 0 || nd > 2 || !valid(m, d) {
            return None;
        }
        k += nd;
        if k < c.len() && (c[k] == '일' || c[k] == '.') {
            k += 1;
        }
        out = Some((Date { year: Some(a as i32), month: m, day: d }, k));
    } else if na <= 2 {
        if sep(j) {
            let s = c[j];
            j += 1;
            let (d, nd) = digits(c, j);
            if nd == 0 || nd > 2 || !valid(a, d) {
                return None;
            }
            let k = j + nd;
            // "1.5" next to 교시 is not a date; "1-2교시" is a period range
            let after = skip_spaces(c, k);
            if after < c.len() && c[after] == '교' {
                return None;
            }
            if s == '-' && after < c.len() && c[after] == '반' {
                return None;
            }
            out = Some((Date { year: None, month: a, day: d }, k));
        } else if j < c.len() && c[j] == '월' {
            let k = skip_spaces(c, j + 1);
            let (d, nd) = digits(c, k);
            if nd == 0 || nd > 2 || !valid(a, d) {
                return None;
            }
            let mut k = k + nd;
            if k < c.len() && c[k] == '일' {
                k += 1;
            } else {
                return None;
            }
            out = Some((Date { year: None, month: a, day: d }, k));
        }
    }
    let (date, mut k) = out?;
    // optional weekday: (월) / (월요일) / 월요일
    let k2 = skip_spaces(c, k);
    if k2 < c.len() && (c[k2] == '(' || c[k2] == '（') {
        if let Some(close) = (k2 + 1..c.len().min(k2 + 6)).find(|&x| c[x] == ')' || c[x] == '）') {
            k = close + 1;
        }
    }
    Some((date, k))
}

/// The date in `s` (the whole cell), if it holds one.
pub fn parse_date(s: &str) -> Option<Date> {
    let c: Vec<char> = s.trim().chars().collect();
    let (d, k) = date_at(&c, 0)?;
    // `2026-12-15T00:00:00` from a spreadsheet date with a time
    let rest: String = c[k..].iter().collect();
    let rest = rest.trim();
    if rest.is_empty() || rest.starts_with('T') || rest.chars().all(|ch| ch.is_whitespace() || ch == '.' || ch == ':' || ch.is_ascii_digit()) {
        Some(d)
    } else {
        None
    }
}

/// Day of the week, 0 = Sunday.
pub fn weekday(y: i32, m: u32, d: u32) -> u32 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    ((y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + t[(m - 1) as usize] + d as i32).rem_euclid(7)) as u32
}

/// `월` for Monday.
pub fn weekday_name(w: u32) -> &'static str {
    ["일", "월", "화", "수", "목", "금", "토"][w as usize % 7]
}

/// The first whole number in `s` (`3교시` -> 3, `1학년` -> 1, `고2` -> 2).
pub fn first_number(s: &str) -> Option<u32> {
    let c: Vec<char> = s.chars().collect();
    let i = c.iter().position(|ch| ch.is_ascii_digit())?;
    let (v, n) = digits(&c, i);
    if n > 4 { None } else { Some(v) }
}

/// A class `(grade, class)` from `1-3`, `1-3반`, `1학년 3반`, `1/3`, `103`, `1103` (grade 1,
/// class 3 / class 103 is read as 1, 3; 4 digits as 2+2).
pub fn class_key(s: &str) -> Option<(u32, u32)> {
    let c: Vec<char> = s.trim().chars().collect();
    let nums: Vec<(u32, usize)> = {
        let mut v = Vec::new();
        let mut i = 0;
        while i < c.len() {
            if c[i].is_ascii_digit() {
                let (x, n) = digits(&c, i);
                v.push((x, n));
                i += n;
            } else {
                i += 1;
            }
        }
        v
    };
    match nums.as_slice() {
        [(g, _), (k, _)] if *g >= 1 && *g <= 12 && *k >= 1 && *k <= 99 => Some((*g, *k)),
        [(x, 3)] if *x >= 101 => Some((x / 100, x % 100)).filter(|(_, k)| *k >= 1),
        [(x, 4)] if *x >= 101 => Some((x / 100, x % 100)).filter(|(g, k)| *k >= 1 && *g <= 12),
        _ => None,
    }
}

/// A student's class from what a parent writes: a class as [`class_key`] reads it, or
/// `2학년 3반 15번`, or a 학번 of five digits (`20315`: grade 2, class 3, number 15).
pub fn child_class(s: &str) -> Option<(u32, u32)> {
    if let Some(k) = class_key(s) {
        return Some(k);
    }
    let c: Vec<char> = s.trim().chars().collect();
    let mut nums: Vec<(u32, usize)> = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_ascii_digit() {
            let (x, n) = digits(&c, i);
            nums.push((x, n));
            i += n;
        } else {
            i += 1;
        }
    }
    match nums.as_slice() {
        [(g, _), (k, _), (_, _)] if *g >= 1 && *g <= 12 && *k >= 1 && *k <= 99 => Some((*g, *k)),
        [(x, 5)] => Some((x / 10_000, x / 100 % 100)).filter(|(g, k)| *g >= 1 && *k >= 1),
        _ => None,
    }
}

/// Canonical class name `1-3`.
pub fn class_name(k: (u32, u32)) -> String {
    format!("{}-{}", k.0, k.1)
}

/// A period list starting at `c[i]`: `1`, `1,2`, `1-3`, `2~3`, `1·2` followed by `교시`.
fn periods_at(c: &[char], i: usize) -> Option<(Vec<u32>, usize)> {
    let mut out = Vec::new();
    let mut j = i;
    let mut last: Option<u32> = None;
    let mut range = false;
    loop {
        j = skip_spaces(c, j);
        let (v, n) = digits(c, j);
        if n == 0 || n > 2 {
            return None;
        }
        j += n;
        if range {
            let a = last.unwrap_or(v);
            for p in a.min(v)..=a.max(v) {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
            range = false;
        } else if !out.contains(&v) {
            out.push(v);
        }
        last = Some(v);
        let k = skip_spaces(c, j);
        if k < c.len() && c[k] == '교' {
            let end = if k + 1 < c.len() && c[k + 1] == '시' { k + 2 } else { k + 1 };
            return Some((out, end));
        }
        if k < c.len() && matches!(c[k], ',' | '·' | '/') {
            j = k + 1;
        } else if k < c.len() && matches!(c[k], '-' | '~' | '∼' | '〜') {
            j = k + 1;
            range = true;
        } else {
            return None;
        }
    }
}

/// One entry of a teacher's days off: a date (or a day label), the periods (all when
/// `None`), and the text it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OffEntry {
    /// The date, `None` for every exam day.
    pub date: Option<Date>,
    /// A day written as a label that is not a date (matched to a day label as typed).
    pub label: Option<String>,
    /// Periods, `None` for the whole day.
    pub periods: Option<Vec<u32>>,
    /// The words it came from.
    pub text: String,
}

/// Read a days-off cell: `12/15`, `12/15 1교시`, `12/15 1,2교시, 12/16`, `1교시` (every
/// day), `12/15~12/16`, and day labels in `labels` (for timetables without dates).
pub fn parse_offs(s: &str, labels: &[String]) -> (Vec<OffEntry>, Vec<String>) {
    let c: Vec<char> = s.chars().collect();
    let mut out: Vec<OffEntry> = Vec::new();
    let mut unread = Vec::new();
    let mut i = 0;
    let mut cur: Option<usize> = None; // the entry periods attach to
    let mut junk = String::new();
    let flush = |junk: &mut String, unread: &mut Vec<String>| {
        let t = junk.trim_matches(|ch: char| ch.is_whitespace() || ",;·/".contains(ch)).trim().to_string();
        if !t.is_empty() && !["및", "와", "과", "종일", "전일", "하루", "전체"].contains(&t.as_str()) {
            unread.push(t);
        }
        junk.clear();
    };
    while i < c.len() {
        if let Some((d, k)) = date_at(&c, i) {
            flush(&mut junk, &mut unread);
            // a range of days: 12/15~12/17
            let r = skip_spaces(&c, k);
            if r < c.len() && matches!(c[r], '~' | '∼' | '〜') {
                let r2 = skip_spaces(&c, r + 1);
                if let Some((e, k2)) = date_at(&c, r2) {
                    let text: String = c[i..k2].iter().collect();
                    let mut x = d;
                    let mut guard = 0;
                    loop {
                        out.push(OffEntry { date: Some(x), label: None, periods: None, text: text.trim().to_string() });
                        if (x.month, x.day) == (e.month, e.day) || guard > 40 {
                            break;
                        }
                        guard += 1;
                        x = if x.day < month_len(x.month) { Date { day: x.day + 1, ..x } } else { Date { month: x.month % 12 + 1, day: 1, ..x } };
                    }
                    cur = None;
                    i = k2;
                    continue;
                }
            }
            let text: String = c[i..k].iter().collect();
            out.push(OffEntry { date: Some(d), label: None, periods: None, text: text.trim().to_string() });
            cur = Some(out.len() - 1);
            i = k;
            continue;
        }
        if c[i].is_ascii_digit() && (i == 0 || !c[i - 1].is_ascii_digit()) {
            if let Some((ps, k)) = periods_at(&c, i) {
                flush(&mut junk, &mut unread);
                let text: String = c[i..k].iter().collect();
                match cur {
                    Some(e) if out[e].periods.is_none() => {
                        out[e].periods = Some(ps);
                        out[e].text = format!("{} {}", out[e].text, text.trim());
                    }
                    Some(e) => {
                        // "12/15 1교시 3교시": another period list for the same day
                        let mut n = out[e].clone();
                        n.periods = Some(ps);
                        n.text = format!("{} {}", n.text.split(' ').next().unwrap_or(""), text.trim());
                        out.push(n);
                    }
                    None => out.push(OffEntry { date: None, label: None, periods: Some(ps), text: text.trim().to_string() }),
                }
                i = k;
                continue;
            }
        }
        // a day label as typed in the timetable (e.g. "1일차")
        if let Some(l) = labels.iter().filter(|l| !l.is_empty()).find(|l| {
            let lc: Vec<char> = l.chars().collect();
            c.len() >= i + lc.len() && c[i..i + lc.len()] == lc[..]
        }) {
            flush(&mut junk, &mut unread);
            out.push(OffEntry { date: None, label: Some(l.clone()), periods: None, text: l.clone() });
            cur = Some(out.len() - 1);
            i += l.chars().count();
            continue;
        }
        if matches!(c[i], ',' | ';' | '\n') {
            flush(&mut junk, &mut unread);
            cur = None;
        } else {
            junk.push(c[i]);
        }
        i += 1;
    }
    flush(&mut junk, &mut unread);
    (out, unread)
}

/// A subject as compared: no spaces, Roman numerals as digits, lower case.
pub fn subject_key(s: &str) -> String {
    let k: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '·' && *c != '(' && *c != ')')
        .map(|c| match c {
            'Ⅰ' | 'ⅰ' => '1',
            'Ⅱ' | 'ⅱ' => '2',
            'Ⅲ' | 'ⅲ' => '3',
            c => c.to_ascii_lowercase(),
        })
        .collect();
    // Latin I, II, III after a Korean name: 수학 II -> 수학2
    for (roman, digit) in [("iii", "3"), ("ii", "2"), ("i", "1")] {
        if let Some(stem) = k.strip_suffix(roman) {
            if stem.chars().last().is_some_and(|c| !c.is_ascii()) {
                return format!("{stem}{digit}");
            }
        }
    }
    k
}

/// Does a teacher of `teaches` (as typed in the teacher list) set the exam `exam`? Equal, or
/// the exam's name starts with the teacher's subject (`수학` sets `수학1` and `수학Ⅱ`).
pub fn same_subject(teaches: &str, exam: &str) -> bool {
    let a = subject_key(teaches);
    let b = subject_key(exam);
    !a.is_empty() && !b.is_empty() && (a == b || b.starts_with(&a))
}

/// The exams of one timetable cell: electives sat in the same period are listed as
/// `물리학Ⅰ, 화학Ⅰ` (or with `/`, `;` or line breaks). Unlike [`split_list`] a `·` stays,
/// since it belongs to names like `기술·가정`.
pub fn split_exams(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in s.split([',', '/', ';', '、', '，', '\n']) {
        let x = x.trim();
        if !x.is_empty() && !out.iter().any(|y| y == x) {
            out.push(x.to_string());
        }
    }
    out
}

/// Split a list cell: `국어, 문학` / `국어/문학` / `국어·문학`.
pub fn split_list(s: &str) -> Vec<String> {
    s.split([',', '/', '·', ';', '、', '，'])
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

/// `09:00`, `9:00`, `0900`, `9시` -> minutes after midnight.
pub fn time_of(s: &str) -> Option<u32> {
    let c: Vec<char> = s.trim().chars().collect();
    let (h, nh) = digits(&c, 0);
    if nh == 0 {
        return None;
    }
    if nh == 4 && c.len() == 4 {
        let (hh, mm) = (h / 100, h % 100);
        return (hh < 24 && mm < 60).then_some(hh * 60 + mm);
    }
    if nh > 2 || h > 23 {
        return None;
    }
    let mut j = nh;
    if j < c.len() && (c[j] == ':' || c[j] == '시' || c[j] == '.') {
        j = skip_spaces(&c, j + 1);
        let (m, nm) = digits(&c, j);
        if nm == 0 {
            return Some(h * 60);
        }
        return (m < 60).then_some(h * 60 + m);
    }
    (j == c.len()).then_some(h * 60)
}

/// `HH:MM`.
pub fn hhmm(m: u32) -> String {
    format!("{:02}:{:02}", m / 60 % 24, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Option<(Option<i32>, u32, u32)> {
        parse_date(s).map(|x| (x.year, x.month, x.day))
    }

    #[test]
    fn dates() {
        assert_eq!(d("2026-12-15"), Some((Some(2026), 12, 15)));
        assert_eq!(d("2026. 12. 15."), Some((Some(2026), 12, 15)));
        assert_eq!(d("2026년 12월 15일"), Some((Some(2026), 12, 15)));
        assert_eq!(d("12/15(화)"), Some((None, 12, 15)));
        assert_eq!(d("12월 15일 (화)"), Some((None, 12, 15)));
        assert_eq!(d("12.15"), Some((None, 12, 15)));
        assert_eq!(d("2026-12-15T00:00:00"), Some((Some(2026), 12, 15)));
        assert_eq!(d("13/15"), None);
        assert_eq!(d("2/30"), None);
        assert_eq!(d("1일차"), None);
        assert_eq!(weekday(2026, 12, 15), 2);
        assert_eq!(weekday(2024, 2, 29), 4);
    }

    #[test]
    fn classes_and_numbers() {
        assert_eq!(class_key("1-3"), Some((1, 3)));
        assert_eq!(class_key("1학년 3반"), Some((1, 3)));
        assert_eq!(class_key("103"), Some((1, 3)));
        assert_eq!(class_key("2-10반"), Some((2, 10)));
        assert_eq!(class_key("1210"), Some((12, 10)));
        assert_eq!(class_key("담임 없음"), None);
        assert_eq!(first_number("3교시"), Some(3));
        assert_eq!(first_number("고2"), Some(2));
        assert_eq!(time_of("09:10"), Some(550));
        assert_eq!(time_of("9시 10분"), Some(550));
        assert_eq!(time_of("0910"), Some(550));
        assert!(same_subject("수학", "수학Ⅰ") && same_subject("수학 I", "수학1") && !same_subject("수학", "과학"));
    }

    #[test]
    fn offs() {
        let (v, bad) = parse_offs("12/15, 12/16 1,2교시; 3교시 출장", &[]);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].date.map(|x| x.day), Some(15));
        assert_eq!(v[0].periods, None);
        assert_eq!(v[1].periods, Some(vec![1, 2]));
        assert_eq!(v[2].date, None);
        assert_eq!(v[2].periods, Some(vec![3]));
        assert_eq!(bad, vec!["출장".to_string()]);
        let (v, _) = parse_offs("12/15~12/17", &[]);
        assert_eq!(v.len(), 3);
        let (v, _) = parse_offs("12/15 2-3교시", &[]);
        assert_eq!(v[0].periods, Some(vec![2, 3]));
        let (v, bad) = parse_offs("1일차 2교시", &["1일차".to_string()]);
        assert_eq!(v[0].label.as_deref(), Some("1일차"));
        assert_eq!(v[0].periods, Some(vec![2]));
        assert!(bad.is_empty());
    }
}
