//! The model and roster as JSON (the settings file the page saves and the CLI reads).
//!
//! Days are numbered from 1 in JSON (`"day": 5` is the fifth day), people from 0 (their
//! position in `people`). Codes are the shift codes and the off code (default `O`).

use std::fmt;

use super::{Cover, Model, Person, Pin, Request, Roster, Rule, Rules, Shift, SkillReq, month_days};
use crate::json::{self, Json, Obj};

/// Most days in one model.
pub const MAX_DAYS: usize = 62;
/// Most people.
pub const MAX_PEOPLE: usize = 150;
/// Most working shifts.
pub const MAX_SHIFTS: usize = 8;
/// Most days of the previous month carried over.
pub const MAX_PREV: usize = 14;

/// Why a model or roster could not be read (worded for people).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn err<T>(s: impl Into<String>) -> Result<T, ParseError> {
    Err(ParseError(s.into()))
}

fn num(j: &Json, key: &str) -> Option<usize> {
    j.get(key).and_then(Json::as_usize)
}

fn flag(j: &Json, key: &str) -> Option<bool> {
    j.get(key).and_then(Json::as_bool)
}

fn date(s: &str) -> Option<(i32, u32, u32)> {
    let mut it = s.split('-');
    let y: i32 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.parse().ok()?;
    if it.next().is_some() || !(1900..=2200).contains(&y) || !(1..=12).contains(&m) {
        return None;
    }
    if d < 1 || d as usize > month_days(y, m) {
        return None;
    }
    Some((y, m, d))
}

struct Codes<'a> {
    shifts: &'a [Shift],
    off: &'a str,
}

impl Codes<'_> {
    fn code(&self, s: &str) -> Option<usize> {
        let s = s.trim();
        if s == self.off {
            return Some(self.shifts.len());
        }
        self.shifts.iter().position(|x| x.code == s)
    }

    fn need(&self, j: Option<&Json>, what: &str) -> Result<usize, ParseError> {
        match j.and_then(Json::as_str) {
            Some(s) => match self.code(s) {
                Some(c) => Ok(c),
                None => err(format!("{what}: '{s}'은(는) 정해진 근무가 아니에요")),
            },
            None => err(format!("{what}: 근무 코드가 없어요")),
        }
    }
}

fn rule(j: Option<&Json>, d: Rule) -> Rule {
    let Some(j) = j else { return d };
    Rule {
        on: flag(j, "on").unwrap_or(d.on),
        hard: flag(j, "hard").unwrap_or(d.hard),
        weight: num(j, "weight").map_or(d.weight, |w| w.min(1_000_000) as u64),
    }
}

/// Reads a model. Every member but `start`, `shifts` and `people` has a default.
pub fn model_from_json(src: &str) -> Result<Model, ParseError> {
    let Some(j) = json::parse(src) else {
        return err("설정 파일을 읽을 수 없어요(JSON 형식이 아니에요)");
    };
    if !matches!(j, Json::Object(_)) {
        return err("설정 파일을 읽을 수 없어요(객체가 아니에요)");
    }
    let start = match j.get("start").and_then(Json::as_str).and_then(date) {
        Some(s) => s,
        None => return err("시작 날짜(start)가 없거나 잘못됐어요(예: 2027-01-01)"),
    };
    let days = num(&j, "days").unwrap_or_else(|| month_days(start.0, start.1));
    if days == 0 || days > MAX_DAYS {
        return err(format!("날짜 수는 1~{MAX_DAYS}일이어야 해요"));
    }

    let mut shifts: Vec<Shift> = Vec::new();
    for s in j.get("shifts").and_then(Json::as_array).unwrap_or(&[]) {
        let code = s.get("code").and_then(Json::as_str).unwrap_or("").trim().to_string();
        if code.is_empty() || code.chars().count() > 4 {
            return err("근무 코드는 1~4글자여야 해요");
        }
        if shifts.iter().any(|x| x.code == code) {
            return err(format!("근무 코드 '{code}'가 두 번 있어요"));
        }
        let name = s.get("name").and_then(Json::as_str).unwrap_or(&code).to_string();
        shifts.push(Shift { code, name, night: flag(s, "night").unwrap_or(false) });
    }
    if shifts.is_empty() || shifts.len() > MAX_SHIFTS {
        return err(format!("근무 종류는 1~{MAX_SHIFTS}개여야 해요"));
    }
    let off = j.get("off");
    let off_code = off.and_then(|o| o.get("code")).and_then(Json::as_str).unwrap_or("O").trim().to_string();
    let off_name = off.and_then(|o| o.get("name")).and_then(Json::as_str).unwrap_or("휴무").to_string();
    if off_code.is_empty() || shifts.iter().any(|x| x.code == off_code) {
        return err("휴무 코드가 비었거나 근무 코드와 같아요");
    }
    let codes = Codes { shifts: &shifts, off: &off_code };

    let mut grades: Vec<String> = j
        .get("grades")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(Json::as_str)
        .map(String::from)
        .collect();
    if grades.is_empty() {
        grades.push(String::from("일반"));
    }
    if grades.len() > 10 {
        return err("등급은 10개까지예요");
    }
    let grade_of = |g: Option<&Json>| -> Option<usize> {
        match g {
            None => Some(0),
            Some(Json::String(s)) => grades.iter().position(|x| x == s),
            Some(v) => v.as_usize().filter(|&i| i < grades.len()),
        }
    };

    let mut people = Vec::new();
    for (i, p) in j.get("people").and_then(Json::as_array).unwrap_or(&[]).iter().enumerate() {
        let name = p.get("name").and_then(Json::as_str).unwrap_or("").trim().to_string();
        let name = if name.is_empty() { format!("{}번", i + 1) } else { name };
        let Some(grade) = grade_of(p.get("grade")) else { return err(format!("{name}: 등급이 잘못됐어요")) };
        let mut cannot = Vec::new();
        for c in p.get("cannot").and_then(Json::as_array).unwrap_or(&[]) {
            let c = codes.need(Some(c), &name)?;
            if c == shifts.len() {
                return err(format!("{name}: 휴무는 '불가 근무'가 될 수 없어요"));
            }
            if !cannot.contains(&c) {
                cannot.push(c);
            }
        }
        cannot.sort_unstable();
        let mut prev = Vec::new();
        for c in p.get("prev").and_then(Json::as_array).unwrap_or(&[]) {
            prev.push(codes.need(Some(c), &format!("{name} 지난달"))?);
        }
        if prev.len() > MAX_PREV {
            prev.drain(..prev.len() - MAX_PREV);
        }
        people.push(Person {
            name,
            grade,
            cannot,
            prev,
            off_min: num(p, "off_min").map(|v| v.min(days)),
            off_max: num(p, "off_max").map(|v| v.min(days)),
            night_max: num(p, "night_max").map(|v| v.min(days)),
        });
    }
    if people.is_empty() || people.len() > MAX_PEOPLE {
        return err(format!("사람은 1~{MAX_PEOPLE}명이어야 해요"));
    }

    let mut holidays = Vec::new();
    for h in j.get("holidays").and_then(Json::as_array).unwrap_or(&[]) {
        match h.as_usize() {
            Some(d) if (1..=days).contains(&d) => {
                if !holidays.contains(&(d - 1)) {
                    holidays.push(d - 1);
                }
            }
            _ => return err("공휴일 날짜가 기간 밖이에요"),
        }
    }
    holidays.sort_unstable();

    let mut model = Model {
        start,
        days,
        holidays,
        shifts: shifts.clone(),
        off_code: off_code.clone(),
        off_name,
        grades: grades.clone(),
        people,
        cover: Vec::new(),
        skill: Vec::new(),
        requests: Vec::new(),
        pins: Vec::new(),
        rules: Rules::default(),
    };

    // Cover: per shift, weekday and weekend/holiday numbers, then per-day overrides.
    let cov = j.get("cover");
    let mut base = Vec::new();
    for s in &shifts {
        let c = cov.and_then(|c| c.get(&s.code));
        let min = c.and_then(|c| num(c, "min")).unwrap_or(0);
        let max = c.and_then(|c| num(c, "max"));
        let wmin = c.and_then(|c| num(c, "weekend_min")).unwrap_or(min);
        let wmax = c.and_then(|c| num(c, "weekend_max")).or(max);
        base.push((Cover { min, max }, Cover { min: wmin, max: wmax }));
    }
    for d in 0..days {
        let we = model.is_weekend(d) || model.is_holiday(d);
        model.cover.push(base.iter().map(|&(wd, wk)| if we { wk } else { wd }).collect());
    }
    for o in j.get("cover_days").and_then(Json::as_array).unwrap_or(&[]) {
        let d = match num(o, "day") {
            Some(d) if (1..=days).contains(&d) => d - 1,
            _ => return err("날짜별 인원의 날짜가 기간 밖이에요"),
        };
        let s = codes.need(o.get("shift"), "날짜별 인원")?;
        if s == shifts.len() {
            return err("날짜별 인원은 근무에만 정할 수 있어요");
        }
        let c = &mut model.cover[d][s];
        if let Some(m) = num(o, "min") {
            c.min = m;
        }
        if o.get("max").is_some() {
            c.max = num(o, "max");
        }
    }
    for row in &mut model.cover {
        for c in row.iter_mut() {
            c.min = c.min.min(MAX_PEOPLE);
            if let Some(m) = c.max {
                c.max = Some(m.min(MAX_PEOPLE));
            }
        }
    }

    for k in j.get("skill").and_then(Json::as_array).unwrap_or(&[]) {
        let s = codes.need(k.get("shift"), "경력자 인원")?;
        if s == shifts.len() {
            return err("경력자 인원은 근무에만 정할 수 있어요");
        }
        let Some(g) = grade_of(k.get("grade")) else { return err("경력자 인원의 등급이 잘못됐어요") };
        model.skill.push(SkillReq { shift: s, grade: g, min: num(k, "min").unwrap_or(1).min(MAX_PEOPLE) });
    }

    let who = |o: &Json, what: &str| -> Result<usize, ParseError> {
        match num(o, "who") {
            Some(w) if w < model.people.len() => Ok(w),
            _ => err(format!("{what}: 사람 번호가 잘못됐어요")),
        }
    };
    let day = |o: &Json, what: &str| -> Result<usize, ParseError> {
        match num(o, "day") {
            Some(d) if (1..=days).contains(&d) => Ok(d - 1),
            _ => err(format!("{what}: 날짜가 기간 밖이에요")),
        }
    };
    let mut requests = Vec::new();
    for r in j.get("requests").and_then(Json::as_array).unwrap_or(&[]) {
        let req = Request {
            who: who(r, "요청")?,
            day: day(r, "요청")?,
            code: codes.need(r.get("code"), "요청")?,
            hard: flag(r, "hard").unwrap_or(false),
        };
        // one request per cell: the last one wins
        requests.retain(|x: &Request| !(x.who == req.who && x.day == req.day));
        requests.push(req);
    }
    let mut pins = Vec::new();
    for r in j.get("pins").and_then(Json::as_array).unwrap_or(&[]) {
        let pin = Pin {
            who: who(r, "고정 칸")?, day: day(r, "고정 칸")?, code: codes.need(r.get("code"), "고정 칸")?
        };
        pins.retain(|x: &Pin| !(x.who == pin.who && x.day == pin.day));
        pins.push(pin);
    }
    model.requests = requests;
    model.pins = pins;

    let r = j.get("rules");
    let g = |k: &str| r.and_then(|r| r.get(k));
    let d = Rules::default();
    let mut rules = Rules {
        cover_min: rule(g("cover_min"), d.cover_min),
        cover_max: rule(g("cover_max"), d.cover_max),
        skill: rule(g("skill"), d.skill),
        forbid: rule(g("forbid"), d.forbid),
        patterns: Vec::new(),
        night_row: rule(g("night_row"), d.night_row),
        night_row_max: g("night_row").and_then(|x| num(x, "max")).unwrap_or(d.night_row_max).min(MAX_DAYS),
        off_after_night: rule(g("off_after_night"), d.off_after_night),
        off_after_night_days: g("off_after_night")
            .and_then(|x| num(x, "days"))
            .unwrap_or(d.off_after_night_days)
            .min(7),
        work_row: rule(g("work_row"), d.work_row),
        work_row_max: g("work_row").and_then(|x| num(x, "max")).unwrap_or(d.work_row_max).min(MAX_DAYS),
        off_count: rule(g("off_count"), d.off_count),
        off_min: g("off_count").and_then(|x| num(x, "min")).unwrap_or(d.off_min).min(days),
        off_max: g("off_count").and_then(|x| num(x, "max")).unwrap_or(d.off_max).min(days),
        night_count: rule(g("night_count"), d.night_count),
        night_max: g("night_count").and_then(|x| num(x, "max")).unwrap_or(d.night_max).min(days),
        requests: rule(g("requests"), d.requests),
        fair_nights: rule(g("fair_nights"), d.fair_nights),
        fair_weekends: rule(g("fair_weekends"), d.fair_weekends),
        fair_holidays: rule(g("fair_holidays"), d.fair_holidays),
    };
    // Requests are hard or soft one by one; the rule only carries the soft weight.
    rules.requests.hard = false;
    // Fairness is always soft.
    for f in [&mut rules.fair_nights, &mut rules.fair_weekends, &mut rules.fair_holidays] {
        f.hard = false;
    }
    let pats = g("forbid").and_then(|x| x.get("patterns")).and_then(Json::as_array);
    for p in pats.unwrap_or(&[]) {
        let Some(s) = p.as_str() else { return err("금지 순서는 'N-D'처럼 적어요") };
        let mut pat = Vec::new();
        for part in s.split(['-', '>', ',', ' ']).filter(|x| !x.trim().is_empty()) {
            match codes.code(part) {
                Some(c) => pat.push(c),
                None => return err(format!("금지 순서 '{s}': '{part}'은(는) 정해진 근무가 아니에요")),
            }
        }
        if pat.len() < 2 || pat.len() > 5 {
            return err(format!("금지 순서 '{s}'는 2~5개 근무로 적어요"));
        }
        if !rules.patterns.contains(&pat) {
            rules.patterns.push(pat);
        }
    }
    if rules.patterns.len() > 32 {
        return err("금지 순서는 32개까지예요");
    }
    if rules.night_row_max == 0 {
        rules.night_row_max = 1;
    }
    if rules.work_row_max == 0 {
        rules.work_row_max = 1;
    }
    model.rules = rules;
    if let Err(e) = super::engine::to_engine(&model, None).model.validate() {
        return err(format!("설정을 규칙으로 바꿀 수 없어요: {e}"));
    }
    Ok(model)
}

fn codes_json(m: &Model, cs: &[usize]) -> String {
    json::array(cs.iter().map(|&c| json::string(m.code_name(c))))
}

fn rule_obj(r: &Rule) -> Obj {
    Obj::new().bool("on", r.on).bool("hard", r.hard).num("weight", r.weight as usize)
}

/// Writes a model back as JSON (cover as per-day overrides, so it reads back the same).
pub fn model_to_json(m: &Model) -> String {
    let (y, mo, d) = m.start;
    let shifts = json::array(
        m.shifts.iter().map(|s| Obj::new().str("code", &s.code).str("name", &s.name).bool("night", s.night).end()),
    );
    let people = json::array(m.people.iter().map(|p| {
        let mut o = Obj::new()
            .str("name", &p.name)
            .num("grade", p.grade)
            .raw("cannot", &codes_json(m, &p.cannot))
            .raw("prev", &codes_json(m, &p.prev));
        if let Some(v) = p.off_min {
            o = o.num("off_min", v);
        }
        if let Some(v) = p.off_max {
            o = o.num("off_max", v);
        }
        if let Some(v) = p.night_max {
            o = o.num("night_max", v);
        }
        o.end()
    }));
    let mut cover_days = Vec::new();
    for d in 0..m.days {
        for s in 0..m.shifts.len() {
            let c = m.cover[d][s];
            let mut o = Obj::new().num("day", d + 1).str("shift", &m.shifts[s].code).num("min", c.min);
            o = match c.max {
                Some(x) => o.num("max", x),
                None => o.raw("max", "null"),
            };
            cover_days.push(o.end());
        }
    }
    let r = &m.rules;
    let pats = json::array(
        r.patterns.iter().map(|p| json::string(&p.iter().map(|&c| m.code_name(c)).collect::<Vec<_>>().join("-"))),
    );
    let rules = Obj::new()
        .raw("cover_min", &rule_obj(&r.cover_min).end())
        .raw("cover_max", &rule_obj(&r.cover_max).end())
        .raw("skill", &rule_obj(&r.skill).end())
        .raw("forbid", &rule_obj(&r.forbid).raw("patterns", &pats).end())
        .raw("night_row", &rule_obj(&r.night_row).num("max", r.night_row_max).end())
        .raw("off_after_night", &rule_obj(&r.off_after_night).num("days", r.off_after_night_days).end())
        .raw("work_row", &rule_obj(&r.work_row).num("max", r.work_row_max).end())
        .raw("off_count", &rule_obj(&r.off_count).num("min", r.off_min).num("max", r.off_max).end())
        .raw("night_count", &rule_obj(&r.night_count).num("max", r.night_max).end())
        .raw("requests", &rule_obj(&r.requests).end())
        .raw("fair_nights", &rule_obj(&r.fair_nights).end())
        .raw("fair_weekends", &rule_obj(&r.fair_weekends).end())
        .raw("fair_holidays", &rule_obj(&r.fair_holidays).end())
        .end();
    Obj::new()
        .str("start", &format!("{y:04}-{mo:02}-{d:02}"))
        .num("days", m.days)
        .raw("holidays", &json::array(m.holidays.iter().map(|h| (h + 1).to_string())))
        .raw("shifts", &shifts)
        .raw("off", &Obj::new().str("code", &m.off_code).str("name", &m.off_name).end())
        .raw("grades", &json::array(m.grades.iter().map(|g| json::string(g))))
        .raw("people", &people)
        .raw("cover_days", &json::array(cover_days))
        .raw(
            "skill",
            &json::array(m.skill.iter().map(|k| {
                Obj::new().str("shift", &m.shifts[k.shift].code).num("grade", k.grade).num("min", k.min).end()
            })),
        )
        .raw(
            "requests",
            &json::array(m.requests.iter().map(|q| {
                Obj::new()
                    .num("who", q.who)
                    .num("day", q.day + 1)
                    .str("code", m.code_name(q.code))
                    .bool("hard", q.hard)
                    .end()
            })),
        )
        .raw(
            "pins",
            &json::array(
                m.pins
                    .iter()
                    .map(|q| Obj::new().num("who", q.who).num("day", q.day + 1).str("code", m.code_name(q.code)).end()),
            ),
        )
        .raw("rules", &rules)
        .end()
}

/// Reads a roster `{"rows": [["D","O",...], ...]}` (one row per person, one code per day).
pub fn roster_from_json(m: &Model, src: &str) -> Result<Roster, ParseError> {
    let Some(j) = json::parse(src) else { return err("근무표를 읽을 수 없어요") };
    let rows = j.get("rows").and_then(Json::as_array).unwrap_or(&[]);
    if rows.len() != m.people.len() {
        return err(format!("근무표의 줄 수({})가 사람 수({})와 달라요", rows.len(), m.people.len()));
    }
    let codes = Codes { shifts: &m.shifts, off: &m.off_code };
    let mut cells = Vec::new();
    for (p, row) in rows.iter().enumerate() {
        let row = row.as_array().unwrap_or(&[]);
        if row.len() != m.days {
            return err(format!("{}: 근무표의 칸 수({})가 날짜 수({})와 달라요", m.people[p].name, row.len(), m.days));
        }
        let mut r = Vec::new();
        for c in row {
            r.push(codes.need(Some(c), &m.people[p].name)?);
        }
        cells.push(r);
    }
    Ok(Roster { cells })
}

/// Writes a roster as `{"rows": [...]}`.
pub fn roster_to_json(m: &Model, r: &Roster) -> String {
    Obj::new().raw("rows", &json::array(r.cells.iter().map(|row| codes_json(m, row)))).end()
}
