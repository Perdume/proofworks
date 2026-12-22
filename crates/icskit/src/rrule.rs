//! RRULE values (RFC 5545 §3.3.10): read and checked, not expanded.
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::time::{When, Zone, parse_when};

/// FREQ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Freq {
    Secondly,
    Minutely,
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Freq {
    fn from(s: &str) -> Option<Freq> {
        Some(match s {
            "SECONDLY" => Freq::Secondly,
            "MINUTELY" => Freq::Minutely,
            "HOURLY" => Freq::Hourly,
            "DAILY" => Freq::Daily,
            "WEEKLY" => Freq::Weekly,
            "MONTHLY" => Freq::Monthly,
            "YEARLY" => Freq::Yearly,
            _ => return None,
        })
    }

    /// The Korean word for one step: 매일, 매주, ...
    pub fn ko(self) -> &'static str {
        match self {
            Freq::Secondly => "매초",
            Freq::Minutely => "매분",
            Freq::Hourly => "매시간",
            Freq::Daily => "매일",
            Freq::Weekly => "매주",
            Freq::Monthly => "매월",
            Freq::Yearly => "매년",
        }
    }
}

/// A read recurrence rule. `parts` keeps every `KEY=VALUE` in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    pub until: Option<When>,
    pub parts: Vec<(String, String)>,
}

const DAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

fn int_list(v: &str, lo: i32, hi: i32, signed: bool) -> bool {
    v.split(',').all(|x| {
        let (neg, d) = match x.strip_prefix('-').or_else(|| x.strip_prefix('+')) {
            Some(d) => (x.starts_with('-'), d),
            None => (false, x),
        };
        if d.is_empty() || d.len() > 4 || !d.bytes().all(|b| b.is_ascii_digit()) || (neg && !signed) {
            return false;
        }
        let n: i32 = d.parse().unwrap_or(-1);
        n >= lo && n <= hi && !(signed && n == 0)
    })
}

/// The part that RFC 5545 §3.3.10 does not allow beside `freq` or without
/// another part, if there is one.
fn misplaced(freq: Freq, parts: &[(String, String)]) -> Option<&'static str> {
    let part = |key: &str| parts.iter().find(|(k, _)| k == key).map(|(_, v)| v);
    let yearly = freq == Freq::Yearly;
    if part("BYMONTHDAY").is_some() && freq == Freq::Weekly {
        return Some("BYMONTHDAY는 매주 반복(WEEKLY)에 쓸 수 없어요");
    }
    if part("BYYEARDAY").is_some() && matches!(freq, Freq::Daily | Freq::Weekly | Freq::Monthly) {
        return Some("BYYEARDAY는 매일·매주·매월 반복에 쓸 수 없어요");
    }
    if part("BYWEEKNO").is_some() && !yearly {
        return Some("BYWEEKNO는 매년 반복(YEARLY)에만 쓸 수 있어요");
    }
    let nth = part("BYDAY").is_some_and(|v| v.contains(|c: char| c.is_ascii_digit()));
    if nth && !(freq == Freq::Monthly || yearly && part("BYWEEKNO").is_none()) {
        return Some("BYDAY에 2MO처럼 몇째 요일을 쓰는 것은 매월 반복과 BYWEEKNO가 없는 매년 반복에서만 돼요");
    }
    if part("BYSETPOS").is_some() && !parts.iter().any(|(k, _)| k.starts_with("BY") && k != "BYSETPOS") {
        return Some("BYSETPOS는 BYDAY 같은 다른 항목과 함께 써야 해요");
    }
    None
}

/// Reads and checks an RRULE value. The reason is in Korean.
///
/// ```
/// let r = icskit::parse_rrule("FREQ=WEEKLY;COUNT=10;BYDAY=MO,WE").unwrap();
/// assert_eq!((r.freq, r.count, r.interval), (icskit::Freq::Weekly, Some(10), 1));
/// assert!(icskit::parse_rrule("FREQ=WEEKLY;COUNT=3;UNTIL=20260301").is_err());
/// ```
pub fn parse_rrule(s: &str) -> Result<Rule, String> {
    let mut freq = None;
    let mut interval = 1u32;
    let mut count = None;
    let mut until = None;
    let mut parts: Vec<(String, String)> = Vec::new();
    let mut keys = BTreeSet::new();
    let s = s.trim();
    if s.contains(char::is_control) {
        return Err(String::from("반복 규칙(RRULE)에 줄바꿈이나 탭 같은 제어 문자가 있어요"));
    }
    for item in s.split(';') {
        if item.is_empty() {
            continue;
        }
        let Some((k, v)) = item.split_once('=') else {
            return Err(format!("반복 규칙의 '{item}'에 =가 없어요"));
        };
        let k = k.trim().to_ascii_uppercase();
        let v = v.trim();
        if !keys.insert(k.clone()) {
            return Err(format!("반복 규칙에 {k}가 두 번 있어요"));
        }
        let up = v.to_ascii_uppercase();
        let ok = match k.as_str() {
            "FREQ" => {
                freq = Freq::from(&up);
                freq.is_some()
            }
            "INTERVAL" => match v.parse::<u32>() {
                Ok(n) if n >= 1 && v.bytes().all(|b| b.is_ascii_digit()) => {
                    interval = n;
                    true
                }
                _ => false,
            },
            "COUNT" => match v.parse::<u32>() {
                Ok(n) if n >= 1 && v.bytes().all(|b| b.is_ascii_digit()) => {
                    count = Some(n);
                    true
                }
                _ => false,
            },
            "UNTIL" => match parse_when(v, None, None) {
                Ok(w) => {
                    until = Some(w);
                    true
                }
                Err(_) => false,
            },
            "BYSECOND" => int_list(v, 0, 60, false),
            "BYMINUTE" => int_list(v, 0, 59, false),
            "BYHOUR" => int_list(v, 0, 23, false),
            "BYMONTHDAY" => int_list(v, 1, 31, true),
            "BYYEARDAY" => int_list(v, 1, 366, true),
            "BYWEEKNO" => int_list(v, 1, 53, true),
            "BYMONTH" => int_list(v, 1, 12, false),
            "BYSETPOS" => int_list(v, 1, 366, true),
            "WKST" => DAYS.contains(&up.as_str()),
            "BYDAY" => up.split(',').all(|d| {
                let Some(day) = d.len().checked_sub(2).and_then(|at| d.get(at..)) else { return false };
                if !DAYS.contains(&day) {
                    return false;
                }
                let n = &d[..d.len() - 2];
                n.is_empty() || int_list(n, 1, 53, true)
            }),
            _ if k.starts_with("X-") => true,
            _ => return Err(format!("반복 규칙에 모르는 항목 {k}가 있어요")),
        };
        if !ok {
            return Err(format!("반복 규칙의 {k}={v} 값이 틀렸어요"));
        }
        parts.push((k, v.to_string()));
    }
    let Some(freq) = freq else {
        return Err(String::from("반복 규칙에 FREQ(매일·매주 같은 반복 단위)가 없어요"));
    };
    if count.is_some() && until.is_some() {
        return Err(String::from("반복 규칙에 COUNT와 UNTIL을 같이 쓸 수 없어요"));
    }
    if let Some(why) = misplaced(freq, &parts) {
        return Err(format!("반복 규칙의 {why}"));
    }
    Ok(Rule { freq, interval, count, until, parts })
}

impl Rule {
    /// The rule as a value to write: `FREQ` first (RFC 5545 §3.3.10), then the
    /// other parts in their order, without spaces between them.
    pub fn ics(&self) -> String {
        let (freq, rest): (Vec<_>, Vec<_>) = self.parts.iter().partition(|(k, _)| k == "FREQ");
        let part = |(k, v): &(String, String)| {
            if k.starts_with("X-") { format!("{k}={v}") } else { format!("{k}={}", v.to_ascii_uppercase()) }
        };
        freq.into_iter().chain(rest).map(part).collect::<Vec<_>>().join(";")
    }

    /// The parts sorted by key, joined as `KEY=VALUE;...`: a form two
    /// readers of the same rule agree on whatever order it was written in.
    ///
    /// Numbers lose leading zeros and a `+` (`COUNT=05` is `COUNT=5`,
    /// `BYMONTHDAY=+3` is `BYMONTHDAY=3`); `BYDAY` and `UNTIL` stay as written.
    pub fn canonical(&self) -> String {
        let mut p: Vec<String> = self
            .parts
            .iter()
            .map(|(k, v)| {
                let v = v.to_ascii_uppercase();
                let numeric = matches!(k.as_str(), "INTERVAL" | "COUNT") || (k.starts_with("BY") && k != "BYDAY");
                if numeric {
                    let items: Vec<String> = v
                        .split(',')
                        .map(|x| match x.trim_start_matches('+').parse::<i64>() {
                            Ok(n) => n.to_string(),
                            Err(_) => x.to_string(),
                        })
                        .collect();
                    format!("{k}={}", items.join(","))
                } else {
                    format!("{k}={v}")
                }
            })
            .collect();
        p.sort();
        p.join(";")
    }

    /// Whether `UNTIL` fits `DTSTART` (RFC 5545 §3.3.10): a DATE start needs
    /// a DATE `UNTIL`; a floating start a floating (or DATE) one; a UTC or
    /// zoned start a UTC one. `Err` gives the reason in Korean.
    pub fn check_until(&self, start: &When) -> Result<(), &'static str> {
        let Some(u) = &self.until else { return Ok(()) };
        match (start.is_date(), u.is_date()) {
            (true, false) => return Err("하루 종일 일정의 반복 끝(UNTIL)에 시각이 붙어 있어요"),
            (false, true) => return Err("시각이 있는 일정의 반복 끝(UNTIL)이 날짜만 있어요"),
            _ => {}
        }
        if !start.is_date() {
            match (&start.zone, &u.zone) {
                (Zone::Floating, Zone::Utc) => return Err("시간대 없는 일정의 반복 끝(UNTIL)이 UTC예요"),
                (Zone::Utc | Zone::Tzid(_), Zone::Floating) => {
                    return Err("시간대가 있는 일정의 반복 끝(UNTIL)은 Z가 붙은 UTC여야 해요");
                }
                _ => {}
            }
        }
        Ok(())
    }
}
