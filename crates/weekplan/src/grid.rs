//! The week's grid: days with their periods, and the text people write for times
//! (`월1`, `화`, `수5~7`, `목 오후`, `1교시`).

/// A school day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    /// Name ("월").
    pub name: String,
    /// How many periods it has.
    pub periods: usize,
}

/// The week's days and periods. A slot is one period of one day, numbered through the week.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    /// The days in order.
    pub days: Vec<Day>,
    /// Lunch comes after this period (0 = no lunch break in the grid).
    pub lunch: usize,
    first: Vec<usize>,
    of: Vec<(usize, usize)>,
}

impl Grid {
    /// A grid of these days, lunch after period `lunch`.
    pub fn new(days: Vec<Day>, lunch: usize) -> Grid {
        let mut first = Vec::with_capacity(days.len());
        let mut of = Vec::new();
        for (d, day) in days.iter().enumerate() {
            first.push(of.len());
            of.extend((0..day.periods).map(|p| (d, p)));
        }
        Grid { days, lunch, first, of }
    }

    /// Number of slots in the week.
    pub fn len(&self) -> usize {
        self.of.len()
    }

    /// A week without any period.
    pub fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    /// The day of a slot.
    pub fn day(&self, s: usize) -> usize {
        self.of[s].0
    }

    /// The period of a slot, from 0.
    pub fn period(&self, s: usize) -> usize {
        self.of[s].1
    }

    /// The slot of a day and a period (from 0), when the day has it.
    pub fn slot(&self, day: usize, period: usize) -> Option<usize> {
        (day < self.days.len() && period < self.days[day].periods).then(|| self.first[day] + period)
    }

    /// The slots of a day.
    pub fn slots(&self, day: usize) -> core::ops::Range<usize> {
        self.first[day]..self.first[day] + self.days[day].periods
    }

    /// Is slot `s + 1` right after slot `s`, with no lunch or night between?
    pub fn joined(&self, s: usize) -> bool {
        s + 1 < self.len() && self.day(s) == self.day(s + 1) && (self.lunch == 0 || self.period(s) + 1 != self.lunch)
    }

    /// "월3".
    pub fn name(&self, s: usize) -> String {
        format!("{}{}", self.days[self.day(s)].name, self.period(s) + 1)
    }

    /// Slots in words, whole days and runs joined: "월, 화1~3, 수5".
    pub fn text(&self, slots: &[usize]) -> String {
        let mut on = vec![false; self.len()];
        for &s in slots {
            on[s] = true;
        }
        let mut out: Vec<String> = Vec::new();
        for d in 0..self.days.len() {
            let r = self.slots(d);
            if r.is_empty() {
                continue;
            }
            if r.clone().all(|s| on[s]) {
                out.push(self.days[d].name.clone());
                continue;
            }
            let mut s = r.start;
            while s < r.end {
                if !on[s] {
                    s += 1;
                    continue;
                }
                let a = s;
                while s < r.end && on[s] {
                    s += 1;
                }
                let (p, q) = (self.period(a) + 1, self.period(s - 1) + 1);
                out.push(if p == q {
                    format!("{}{p}", self.days[d].name)
                } else {
                    format!("{}{p}~{q}", self.days[d].name)
                });
            }
        }
        out.join(", ")
    }

    /// Read times as people write them, separated by commas, slashes, spaces or line breaks:
    /// `월` (the whole day), `월3`, `월3교시`, `월 3`, `월1~3`, `월1,2` (a bare number belongs
    /// to the day before it), `월 오전`, `화오후`, `1교시` or `매일 7교시` (every day),
    /// `월수금` (several days). Returns the slots in order, each once.
    pub fn parse(&self, text: &str) -> Result<Vec<usize>, String> {
        let mut on = vec![false; self.len()];
        let c: Vec<char> = text.chars().collect();
        let mut i = 0;
        // Days the next number belongs to, and whether they have had one yet: a day with no
        // number after it is the whole day.
        let mut days: Vec<usize> = Vec::new();
        let mut open = false;
        let mark = |on: &mut Vec<bool>, days: &[usize], a: usize, b: usize| {
            for &d in days {
                for p in a..=b {
                    if let Some(s) = p.checked_sub(1).and_then(|p| self.slot(d, p)) {
                        on[s] = true;
                    }
                }
            }
        };
        let longest = self.days.iter().map(|d| d.periods).max().unwrap_or(0);
        while i < c.len() {
            let rest: String = c[i..].iter().collect();
            if c[i].is_whitespace() || matches!(c[i], ',' | '/' | '·' | ';' | '、' | '(' | ')' | '.') {
                i += 1;
                continue;
            }
            if let Some(w) = ["매일", "날마다"].iter().find(|w| rest.starts_with(**w)) {
                if open {
                    mark(&mut on, &days, 1, longest);
                }
                days = (0..self.days.len()).collect();
                open = true;
                i += w.chars().count();
                continue;
            }
            // The longest day name that fits here ("월요일" is "월").
            let found = (0..self.days.len())
                .filter(|&d| !self.days[d].name.is_empty() && rest.starts_with(&self.days[d].name))
                .max_by_key(|&d| self.days[d].name.len());
            if let Some(d) = found {
                // Days written together ("월수금") take the same numbers.
                let after_day = i > 0 && open && self.days.iter().any(|x| text_ends(&c[..i], &x.name));
                if !after_day {
                    if open {
                        mark(&mut on, &days, 1, longest);
                    }
                    days.clear();
                }
                days.push(d);
                open = true;
                i += self.days[d].name.chars().count();
                if rest[self.days[d].name.len()..].starts_with("요일") {
                    i += 2;
                }
                continue;
            }
            let half = |a: &str| rest.starts_with(a);
            if half("오전") || half("오후") {
                let mid = if self.lunch == 0 { longest.div_ceil(2) } else { self.lunch };
                let (a, b) = if half("오전") { (1, mid) } else { (mid + 1, longest) };
                if days.is_empty() {
                    days = (0..self.days.len()).collect();
                }
                mark(&mut on, &days, a, b);
                open = false;
                i += 2;
                continue;
            }
            if c[i].is_ascii_digit() {
                let num = |i: &mut usize| {
                    let mut n = 0usize;
                    while *i < c.len() && c[*i].is_ascii_digit() {
                        n = (n * 10 + c[*i] as usize - '0' as usize).min(999);
                        *i += 1;
                    }
                    n
                };
                let a = num(&mut i);
                let mut b = a;
                let mut k = i;
                while k < c.len() && c[k].is_whitespace() {
                    k += 1;
                }
                if k < c.len() && matches!(c[k], '~' | '-' | '–' | '∼' | '～') {
                    k += 1;
                    while k < c.len() && c[k].is_whitespace() {
                        k += 1;
                    }
                    if k < c.len() && c[k].is_ascii_digit() {
                        i = k;
                        b = num(&mut i);
                    }
                }
                if c[i..].starts_with(&['교', '시']) {
                    i += 2;
                }
                if days.is_empty() {
                    days = (0..self.days.len()).collect();
                }
                if a == 0 || b < a || a > longest || b > longest {
                    return Err(format!("'{}'에서 {a}~{b}교시는 없는 교시예요 (하루 {longest}교시까지)", text.trim()));
                }
                for &d in &days {
                    if days.len() == 1 && a > self.days[d].periods {
                        return Err(format!(
                            "'{}': {}요일은 {}교시까지예요",
                            text.trim(),
                            self.days[d].name,
                            self.days[d].periods
                        ));
                    }
                }
                mark(&mut on, &days, a, b);
                open = false;
                continue;
            }
            return Err(format!(
                "'{}'을(를) 시간으로 읽지 못했어요. 월, 화1, 수5~7, 1교시처럼 적어 주세요",
                text.trim()
            ));
        }
        if open {
            mark(&mut on, &days, 1, longest);
        }
        Ok((0..self.len()).filter(|&s| on[s]).collect())
    }
}

/// Does the text so far end in this day's name (with or without 요일)?
fn text_ends(so_far: &[char], name: &str) -> bool {
    let s: String = so_far.iter().collect();
    s.ends_with(name) || s.strip_suffix("요일").is_some_and(|t| t.ends_with(name))
}

/// 월~금 with these many periods.
pub fn weekdays(periods: &[usize]) -> Vec<Day> {
    ["월", "화", "수", "목", "금", "토"]
        .iter()
        .zip(periods)
        .map(|(n, &periods)| Day { name: (*n).into(), periods })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Grid {
        Grid::new(weekdays(&[7, 7, 6, 6, 6]), 4)
    }

    #[test]
    fn numbers() {
        let g = grid();
        assert_eq!(g.len(), 32);
        assert_eq!(g.name(0), "월1");
        assert_eq!(g.name(31), "금6");
        assert_eq!(g.slot(2, 6), None);
        assert_eq!(g.slot(2, 5).map(|s| g.name(s)), Some("수6".into()));
        assert!(g.joined(0));
        assert!(!g.joined(3), "lunch");
        assert!(!g.joined(6), "night");
    }

    #[test]
    fn reads_what_people_write() {
        let g = grid();
        let t = |s: &str| g.text(&g.parse(s).unwrap());
        assert_eq!(t("월"), "월");
        assert_eq!(t("월요일"), "월");
        assert_eq!(t("월1, 화"), "월1, 화");
        assert_eq!(t("월1,2 화 3교시"), "월1~2, 화3");
        assert_eq!(t("수5~7"), "수5~6");
        assert_eq!(t("월 오전, 금오후"), "월1~4, 금5~6");
        assert_eq!(t("1교시"), "월1, 화1, 수1, 목1, 금1");
        assert_eq!(t("매일 7교시"), "월7, 화7");
        assert_eq!(t("월수금"), "월, 수, 금");
        assert_eq!(t("월수 1"), "월1, 수1");
        assert_eq!(t("월, 수 1"), "월, 수1");
        assert_eq!(t("월·화·수요일"), "월, 화, 수");
        assert_eq!(t(""), "");
        assert!(g.parse("수7").is_err());
        assert!(g.parse("월8").is_err());
        assert!(g.parse("아무 때나").is_err());
        assert!(g.parse("월3~1").is_err());
    }
}
