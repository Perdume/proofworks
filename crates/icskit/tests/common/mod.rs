//! Shared by the icskit tests: a seeded generator of calendars and the
//! normalized event lines research/icskit/oracle.py prints.
#![allow(dead_code)]

use icskit::{Clock, Date, Event, NewCalendar, NewEvent, Report, Span, Time};

/// SplitMix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    pub fn chance(&mut self, per_mille: u64) -> bool {
        self.below(1000) < per_mille
    }

    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

/// Text that breaks careless writers: Hangul (3 octets), NFD jamo, emoji
/// (4 octets), every TEXT escape, line breaks, quotes, a colon.
pub const PIECES: &[&str] = &[
    "가", "한", "글", "똠", "뷁", "학부모 총회", "본관 3층", "회의", "\u{1112}\u{1161}\u{11ab}", "😀", "🎄", "é", "a", "Z",
    "0", " ", ",", ";", "\\", ":", "\"", "\n", "\r\n", "(", ")", "~", "·", "–", "∑", "👨\u{200d}👩\u{200d}👧",
];

pub fn text(rng: &mut Rng, max: u64) -> String {
    let n = 1 + rng.below(max);
    let s: String = (0..n).map(|_| *rng.pick(PIECES)).collect();
    let t = s.trim().to_string();
    if t.is_empty() { String::from("제목") } else { t }
}

pub fn date(rng: &mut Rng) -> Date {
    Date::from_days(Date::new(2026, 1, 1).unwrap().days() + rng.below(800) as i64).unwrap()
}

pub fn time(rng: &mut Rng) -> Time {
    Time::new(rng.below(23) as u8, *rng.pick(&[0u8, 15, 30, 45, 59]), 0).unwrap()
}

/// A random calendar; `i` keeps file names and UIDs apart.
pub fn calendar(rng: &mut Rng, i: usize) -> NewCalendar {
    let clock = match rng.below(4) {
        0 | 1 => Clock::seoul(),
        2 => Clock::Utc,
        _ => Clock::Floating,
    };
    let mut cal = NewCalendar::new(clock, (Date::new(2026, 12, 1).unwrap(), Time::new(0, 0, 0).unwrap()));
    if rng.chance(700) {
        cal.name = Some(text(rng, 10));
    }
    for j in 0..1 + rng.below(5) {
        let first = date(rng);
        let span = if rng.chance(400) {
            Span::Days { first, last: first.add_days(rng.below(6) as i64).unwrap() }
        } else {
            let t = time(rng);
            let end = if rng.chance(100) {
                None
            } else {
                let mins = *rng.pick(&[0i64, 30, 60, 90, 600, 1500]);
                let total = t.secs() / 60 + mins;
                let d = first.add_days(total / 1440).unwrap();
                Some((d, Time::new((total % 1440 / 60) as u8, (total % 60) as u8, 0).unwrap()))
            };
            Span::Timed { start: (first, t), end }
        };
        let mut ev = NewEvent::new(span, &text(rng, 60));
        if rng.chance(700) {
            ev.location = text(rng, 30);
        }
        if rng.chance(700) {
            ev.description = text(rng, 120);
        }
        if rng.chance(300) {
            ev.categories = (0..1 + rng.below(3)).map(|_| text(rng, 4).replace(['\n', '\r'], " ")).collect();
        }
        if rng.chance(400) {
            ev.alarms = (0..1 + rng.below(2)).map(|_| *rng.pick(&[0u32, 10, 30, 60, 1440, 2880 + 90])).collect();
        }
        if rng.chance(250) {
            let freq = *rng.pick(&["DAILY", "WEEKLY", "MONTHLY", "YEARLY"]);
            ev.rrule = Some(if rng.chance(500) {
                format!("FREQ={freq};COUNT={}", 1 + rng.below(10))
            } else {
                let until = first.add_days(30 + rng.below(300) as i64).unwrap();
                let u = match (&ev.span, &cal.clock) {
                    (Span::Days { .. }, _) => until.ics(),
                    (_, Clock::Floating) => format!("{}T235959", until.ics()),
                    _ => format!("{}T145959Z", until.ics()),
                };
                format!("FREQ={freq};INTERVAL={};UNTIL={u}", 1 + rng.below(3))
            });
        }
        if rng.chance(200) {
            ev.uid = Some(format!("ik-{i}-{j}@example.com"));
        }
        cal.events.push(ev);
    }
    cal
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\r', "\\r").replace('\n', "\\n")
}

fn when(w: Option<&icskit::When>) -> (String, String) {
    match w {
        None => (String::new(), String::new()),
        Some(w) => (w.iso(), w.tzid().unwrap_or("").to_string()),
    }
}

/// One line per event, the format of `oracle.py read`.
pub fn event_line(file: &str, e: &Event) -> String {
    let (s, stz) = when(e.start.as_ref());
    let (en, etz) = when(e.end.as_ref());
    let mut row = vec![
        file.to_string(),
        esc(e.uid.as_deref().unwrap_or("")),
        esc(e.summary.as_deref().unwrap_or("")),
        esc(e.location.as_deref().unwrap_or("")),
        esc(e.description.as_deref().unwrap_or("")),
        s,
        stz,
        en,
        etz,
        e.duration.map(|d| d.total_secs().to_string()).unwrap_or_default(),
        e.rrule_canonical.clone().unwrap_or_default(),
    ];
    row.extend(e.categories.iter().map(|c| esc(c)));
    row.join("\t")
}

pub fn report_lines(file: &str, r: &Report) -> Vec<String> {
    r.events().map(|e| event_line(file, e)).collect()
}

/// The crate's test data directory.
pub fn data(rel: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

/// Files with extension `ext` in `dir`, sorted by name.
pub fn files_in(dir: &std::path::Path, ext: &str) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == ext)).collect())
        .unwrap_or_default();
    v.sort();
    v
}
