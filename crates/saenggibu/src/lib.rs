//! 생기부 점검기 (saenggibu): NEIS bytes and the 기재요령's 기재 금지 사항 for
//! 학교생활기록부 sentences, offline.
//!
//! Teachers check two things before a 생기부 sentence goes into NEIS: that it
//! fits the area's byte limit, and that it says nothing the 「학교생활기록부
//! 기재요령」 forbids (공인어학시험, 교외상, 논문, 대학명, 부모 직업, …).
//! Pasting student records into an online checker is itself a privacy
//! problem, so everything here runs on the teacher's computer.
//!
//! Operations, shared by the command line and the WebAssembly module of the
//! offline web app ([`run`]), take bytes and a JSON options object and return
//! a JSON metadata object and bytes:
//!
//! - `info`: the rule sets (school year × level), their areas and limits,
//!   the categories and the byte rule;
//! - `check`: one text → bytes, limit, findings, where to cut;
//! - `batch`: an `.xlsx` or CSV (one student per row, one area per column) →
//!   per-student results, and the `.xlsx` report (problem cells coloured,
//!   reasons in cell notes and a column beside each area).
//!
//! Engines (see [`engine`]): `neiscount` (bytes, limits, 기재 금지 사항),
//! `xlsxread` (cells as Excel shows them), `ooxml` and `zipkit` for the
//! report, `hanenc` and `csvguard` for CSV files.
#![deny(unsafe_code)]

pub mod engine;
pub mod json;
pub mod report;
pub mod table;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use engine::{ByteRules, Count, Found, Level, Limit, RuleSet, Trim};
use json::{Json, push_str};
use std::fmt::Write as _;

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// The bytes produced (the report), possibly empty.
    pub data: Vec<u8>,
}

fn error(code: &str, message: &str) -> Output {
    let mut m = String::from("{\"ok\":false,\"error\":");
    push_str(&mut m, code);
    m.push_str(",\"message\":");
    push_str(&mut m, message);
    m.push('}');
    Output { meta: m, data: Vec::new() }
}

/// `[u32 LE: JSON length][JSON][bytes]`, the WebAssembly result buffer.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

/// Run an operation by name (`info`, `check`, `batch`).
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|e| e.to_string()).and_then(json::parse) {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match op {
        "info" => op_info(),
        "check" => op_check(input, &o),
        "batch" => op_batch(input, &o),
        _ => error("op", "unknown operation"),
    }
}

// ------------------------------------------------------------------ settings

/// The rule set and byte rules an operation runs under.
#[derive(Clone, Debug)]
pub struct Settings {
    /// Rule set (year × level), with the school's own names added.
    pub rules: RuleSet,
    /// Byte rules (line break bytes).
    pub bytes: ByteRules,
}

/// Settings from options `{year, level, newline, school}`. Defaults: 고등학교,
/// the newest year of the level, line break 1 byte. `school`: the school's
/// own names (name, short name, festival), comma-separated, so that 고등학교
/// rule 4 (재학 학교를 알 수 있는 내용) finds them.
pub fn settings(o: &Json) -> Result<Settings, (String, String)> {
    let bad = |c: &str, m: &str| (c.to_string(), m.to_string());
    let level = match o.get("level").and_then(Json::as_str) {
        None => Level::High,
        Some(s) => Level::parse(s).ok_or_else(|| bad("level", "학교급은 elementary, middle, high 중 하나예요."))?,
    };
    let year = match o.get("year").and_then(Json::as_usize) {
        Some(y) => u16::try_from(y).map_err(|_| bad("ruleset", "학년도가 이상해요."))?,
        None => engine::latest_year(level).ok_or_else(|| bad("ruleset", &format!("{} 규칙이 아직 없어요.", level.korean())))?,
    };
    let school: Vec<String> = o
        .get("school")
        .and_then(Json::as_str)
        .map(|n| n.split([',', '\n']).map(str::trim).filter(|s| !s.is_empty()).take(20).map(str::to_string).collect())
        .unwrap_or_default();
    let rules = cached_rules(year, level, &school)
        .ok_or_else(|| bad("ruleset", &format!("{year}학년도 {} 규칙이 아직 없어요.", level.korean())))?;
    let bytes = match o.get("newline").and_then(Json::as_usize) {
        None | Some(1) => ByteRules::OFFICIAL,
        Some(2) => ByteRules::NEWLINE_2,
        Some(_) => return Err(bad("newline", "줄바꿈은 1바이트나 2바이트예요.")),
    };
    Ok(Settings { rules, bytes })
}

/// (year, level, school names) → compiled rule set.
type RuleCache = Vec<((u16, Level, Vec<String>), RuleSet)>;

thread_local! {
    /// Compiled rule sets: reading a rules file and building its matcher takes
    /// milliseconds, and the page checks on every keystroke.
    static RULES: std::cell::RefCell<RuleCache> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The rule set of a year and level with the school's own names added
/// (중학교·초등학교 have no school-name rule: nothing is added), compiled once.
fn cached_rules(year: u16, level: Level, school: &[String]) -> Option<RuleSet> {
    let key = (year, level, school.to_vec());
    if let Some(r) = RULES.with(|c| c.borrow().iter().find(|(k, _)| *k == key).map(|(_, r)| r.clone())) {
        return Some(r);
    }
    let mut rules = engine::ruleset(year, level)?;
    if !school.is_empty() {
        let names: Vec<&str> = school.iter().map(String::as_str).collect();
        let _ = rules.add_terms("school-own", &names);
    }
    RULES.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= 16 {
            c.remove(0);
        }
        c.push((key, rules.clone()));
    });
    Some(rules)
}

fn settings_json(m: &mut String, s: &Settings) {
    let _ = write!(m, "\"year\":{},\"level\":\"{}\",\"ruleset\":", s.rules.year, s.rules.level.as_str());
    push_str(m, &s.rules.title);
    m.push_str(",\"level_name\":");
    push_str(m, s.rules.level.korean());
    let _ = write!(m, ",\"newline\":{},\"engine\":\"{}\"", s.bytes.newline, engine::NEISCOUNT);
}

// ------------------------------------------------------------------ info

fn op_info() -> Output {
    let mut m = String::from("{\"ok\":true,\"engine\":\"");
    m.push_str(engine::NEISCOUNT);
    let _ = write!(m, "\",\"newline_default\":{},\"byte_rule\":", ByteRules::OFFICIAL.newline);
    push_str(&mut m, "한글 1자 3바이트, 영문·숫자 1자 1바이트, 엔터(Enter) 1바이트");
    m.push_str(",\"rulesets\":[");
    for (i, (y, l)) in engine::rulesets().into_iter().enumerate() {
        let Some(rs) = engine::ruleset(y, l) else { continue };
        if i > 0 {
            m.push(',');
        }
        let _ = write!(m, "{{\"year\":{},\"level\":\"{}\",\"level_name\":", rs.year, rs.level.as_str());
        push_str(&mut m, rs.level.korean());
        m.push_str(",\"title\":");
        push_str(&mut m, &rs.title);
        m.push_str(",\"byte_source\":");
        push_str(&mut m, &engine::byte_source(&rs));
        m.push_str(",\"areas\":[");
        for (j, a) in engine::prose_limits(&rs).into_iter().enumerate() {
            if j > 0 {
                m.push(',');
            }
            m.push_str("{\"id\":");
            push_str(&mut m, &a.area);
            m.push_str(",\"name\":");
            push_str(&mut m, &engine::area_name(a));
            m.push_str(",\"short\":");
            push_str(&mut m, engine::short(&a.area));
            match a.chars {
                Some(c) => {
                    let _ = write!(m, ",\"chars\":{c},\"bytes\":{}", c as usize * 3);
                }
                None => m.push_str(",\"chars\":null,\"bytes\":null"),
            }
            m.push_str(",\"per\":");
            push_str(&mut m, &a.per);
            m.push_str(",\"note\":");
            push_str(&mut m, &a.note);
            m.push_str(",\"source\":");
            push_str(&mut m, &engine::limit_source(&rs, a));
            m.push('}');
        }
        m.push_str("],\"categories\":[");
        for (j, (id, label)) in rs.categories().into_iter().enumerate() {
            if j > 0 {
                m.push(',');
            }
            let rule = rs.rules.iter().find(|r| r.category == id);
            m.push_str("{\"id\":");
            push_str(&mut m, id);
            m.push_str(",\"name\":");
            push_str(&mut m, label);
            m.push_str(",\"rule\":");
            push_str(&mut m, rule.map_or("", |r| r.message.as_str()));
            m.push_str(",\"source\":");
            push_str(&mut m, rule.map_or("", |r| r.source.as_str()));
            m.push('}');
        }
        let has_school = rs.rules.iter().any(|r| r.id == "school-own");
        let _ = write!(m, "],\"school_names\":{has_school}}}");
    }
    m.push_str("]}");
    Output { meta: m, data: Vec::new() }
}

// ------------------------------------------------------------------ check

/// UTF-16 offset of byte offset `b` (the page indexes JavaScript strings).
pub fn u16_at(text: &str, b: usize) -> usize {
    text[..b].encode_utf16().count()
}

/// One text checked in one area.
#[derive(Clone, Debug)]
pub struct Checked {
    /// Size.
    pub count: Count,
    /// Limit in bytes (`None`: the area has no limit, or is not in the table).
    pub limit: Option<usize>,
    /// Findings that apply in this area.
    pub findings: Vec<Found>,
    /// Where to cut, when over the limit.
    pub trim: Option<Trim>,
}

impl Checked {
    /// Over the limit.
    pub fn over(&self) -> bool {
        self.limit.is_some_and(|l| self.count.bytes > l)
    }
    /// Bytes over the limit (0 when within).
    pub fn over_by(&self) -> usize {
        self.limit.map_or(0, |l| self.count.bytes.saturating_sub(l))
    }
}

/// Check a text in an area.
pub fn check_text(text: &str, s: &Settings, area: &str) -> Checked {
    let count = engine::count(text, &s.bytes);
    let limit = s.rules.limit(area).and_then(Limit::bytes);
    let findings = engine::check_area(text, &s.rules, area);
    let trim = limit.filter(|l| count.bytes > *l).map(|l| engine::trim_to(text, l, &s.bytes));
    Checked { count, limit, findings, trim }
}

fn findings_json(m: &mut String, text: &str, fs: &[Found]) {
    m.push('[');
    for (i, f) in fs.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        let _ = write!(m, "{{\"start\":{},\"end\":{},\"text\":", u16_at(text, f.span.start), u16_at(text, f.span.end));
        push_str(m, &text[f.span.clone()]);
        m.push_str(",\"category\":");
        push_str(m, &f.category);
        m.push_str(",\"category_name\":");
        push_str(m, &f.label);
        m.push_str(",\"rule_id\":");
        push_str(m, &f.rule_id);
        m.push_str(",\"message\":");
        push_str(m, &f.message);
        m.push_str(",\"source\":");
        push_str(m, &f.source);
        m.push('}');
    }
    m.push(']');
}

fn checked_json(m: &mut String, text: &str, c: &Checked) {
    let _ = write!(
        m,
        "\"bytes\":{},\"chars\":{},\"lines\":{},\"unspecified\":{},\"limit\":",
        c.count.bytes, c.count.chars, c.count.lines, c.count.unspecified
    );
    match c.limit {
        Some(l) => {
            let _ = write!(m, "{l},\"limit_chars\":{}", l / 3);
        }
        None => m.push_str("null,\"limit_chars\":null"),
    }
    let _ = write!(m, ",\"over\":{},\"over_by\":{},\"findings\":", c.over(), c.over_by());
    findings_json(m, text, &c.findings);
    m.push_str(",\"trim\":");
    match c.trim {
        None => m.push_str("null"),
        Some(t) => {
            let _ = write!(
                m,
                "{{\"cut\":{},\"boundary\":\"{}\",\"kept\":{},\"kept_chars\":{}}}",
                u16_at(text, t.cut),
                t.boundary.as_str(),
                t.kept,
                text[..t.cut].chars().count()
            );
        }
    }
}

fn op_check(input: &[u8], o: &Json) -> Output {
    let s = match settings(o) {
        Ok(s) => s,
        Err((c, msg)) => return error(&c, &msg),
    };
    let text = match std::str::from_utf8(input) {
        Ok(t) => t,
        Err(_) => return error("input", "글이 UTF-8이 아니에요."),
    };
    let area_id = o.get("area").and_then(Json::as_str).unwrap_or("subject_note");
    let Some(area) = s.rules.limit(area_id) else {
        return error("area", &format!("{}학년도 {}에는 '{area_id}' 영역이 없어요.", s.rules.year, s.rules.level.korean()));
    };
    let c = check_text(text, &s, &area.area);
    let mut m = String::from("{\"ok\":true,");
    settings_json(&mut m, &s);
    m.push_str(",\"area\":");
    push_str(&mut m, &area.area);
    m.push_str(",\"area_name\":");
    push_str(&mut m, &engine::area_name(area));
    m.push_str(",\"limit_source\":");
    push_str(&mut m, &engine::limit_source(&s.rules, area));
    m.push(',');
    checked_json(&mut m, text, &c);
    m.push('}');
    Output { meta: m, data: Vec::new() }
}

// ------------------------------------------------------------------ batch

fn op_batch(input: &[u8], o: &Json) -> Output {
    let s = match settings(o) {
        Ok(s) => s,
        Err((c, msg)) => return error(&c, &msg),
    };
    let book = match table::read_book(input) {
        Ok(b) => b,
        Err(p) => return error(p.code, &p.message),
    };
    let sheet_ix = match o.get("sheet").and_then(Json::as_usize) {
        Some(i) if i < book.sheets.len() => i,
        Some(_) => return error("sheet", "그런 시트가 없어요."),
        None => table::best_sheet(&book, &s.rules),
    };
    let sheet = &book.sheets[sheet_ix];
    let mut layout = table::guess_layout(&sheet.grid, &s.rules);
    if let Some(h) = o.get("header").and_then(Json::as_usize) {
        if h >= 1 && h <= sheet.grid.len() {
            layout = table::layout_at(&sheet.grid, &s.rules, h - 1);
        }
    }
    if let Some(cols) = o.get("columns").and_then(Json::as_arr) {
        // explicit choice: [{col, area|null}, ...]
        for c in cols {
            let Some(col) = c.get("col").and_then(Json::as_usize) else { continue };
            let area = c.get("area").and_then(Json::as_str).filter(|a| s.rules.limit(a).is_some());
            if let Some(lc) = layout.columns.iter_mut().find(|x| x.col == col) {
                lc.area = area.map(str::to_string);
                lc.guessed = if area.is_some() { "chosen" } else { "" };
            }
        }
    }
    let res = table::check_sheet(sheet, &layout, &s);
    let want_report = o.get("report").and_then(Json::as_bool).unwrap_or(true);
    let data = if want_report { report::write(&book, sheet_ix, &layout, &res, &s) } else { Vec::new() };

    let mut m = String::from("{\"ok\":true,");
    settings_json(&mut m, &s);
    let _ = write!(m, ",\"kind\":\"{}\",\"encoding\":", book.kind.id());
    match book.encoding {
        Some(e) => push_str(&mut m, e),
        None => m.push_str("null"),
    }
    m.push_str(",\"sheets\":[");
    for (i, sh) in book.sheets.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str("{\"name\":");
        push_str(&mut m, &sh.name);
        let _ = write!(m, ",\"hidden\":{},\"rows\":{}}}", sh.hidden, sh.grid.len());
    }
    let _ = write!(m, "],\"sheet\":{sheet_ix},\"header\":{},\"columns\":[", layout.header + 1);
    for (i, c) in layout.columns.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        let _ = write!(m, "{{\"col\":{},\"letter\":\"{}\",\"name\":", c.col, ooxml::col_name(c.col));
        push_str(&mut m, &c.name);
        m.push_str(",\"area\":");
        match &c.area {
            Some(a) => push_str(&mut m, a),
            None => m.push_str("null"),
        }
        let _ = write!(m, ",\"guessed\":\"{}\",\"label\":{},\"filled\":{}}}", c.guessed, c.label, c.filled);
    }
    m.push_str("],\"rows\":[");
    for (i, r) in res.rows.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        let _ = write!(m, "{{\"row\":{},\"label\":", r.row + 1);
        push_str(&mut m, &r.label);
        m.push_str(",\"cells\":[");
        for (j, c) in r.cells.iter().enumerate() {
            if j > 0 {
                m.push(',');
            }
            let _ = write!(m, "{{\"col\":{},\"area\":", c.col);
            push_str(&mut m, &c.area);
            m.push_str(",\"text\":");
            push_str(&mut m, &c.text);
            m.push(',');
            checked_json(&mut m, &c.text, &c.checked);
            m.push('}');
        }
        m.push_str("]}");
    }
    let t = res.totals();
    let _ = write!(
        m,
        "],\"summary\":{{\"students\":{},\"cells\":{},\"over\":{},\"flagged\":{},\"findings\":{},\"clean\":{}}}",
        t.students, t.cells, t.over, t.flagged, t.findings, t.clean
    );
    let _ = write!(m, ",\"report_bytes\":{}}}", data.len());
    Output { meta: m, data }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(op: &str, input: &[u8], opts: &str) -> Json {
        let o = run(op, input, opts.as_bytes());
        json::parse(&o.meta).unwrap()
    }

    #[test]
    fn check_op() {
        let m = meta("check", "TOEIC 점수가 높음.\n발표를 잘함.".as_bytes(), r#"{"area":"subject_note","year":2026}"#);
        assert_eq!(m.get("ok").unwrap().as_bool(), Some(true));
        assert_eq!(m.get("bytes").unwrap().as_usize(), Some(5 + 1 + 9 + 1 + 6 + 1 + 1 + 9 + 1 + 6 + 1));
        assert_eq!(m.get("limit").unwrap().as_usize(), Some(1500));
        assert_eq!(m.get("limit_source").unwrap().as_str(), Some("2026 기재요령(고) p.208"));
        let f = &m.get("findings").unwrap().as_arr().unwrap()[0];
        assert_eq!(f.get("start").unwrap().as_usize(), Some(0));
        assert_eq!(f.get("end").unwrap().as_usize(), Some(5));
        assert_eq!(f.get("category").unwrap().as_str(), Some("lang-test"));
        assert!(f.get("source").unwrap().as_str().unwrap().starts_with("2026 기재요령 p."));
        let m2 = meta("check", "가\n나".as_bytes(), r#"{"newline":2}"#);
        assert_eq!(m2.get("bytes").unwrap().as_usize(), Some(8));
        let e = meta("check", b"x", r#"{"area":"nope"}"#);
        assert_eq!(e.get("error").unwrap().as_str(), Some("area"));
        let e = meta("check", b"x", r#"{"newline":3}"#);
        assert_eq!(e.get("error").unwrap().as_str(), Some("newline"));
        let e = meta("check", b"x", r#"{"year":1999}"#);
        assert_eq!(e.get("error").unwrap().as_str(), Some("ruleset"));
    }

    #[test]
    fn award_area_allows_school_contest() {
        let t = "교내 과학탐구대회 금상".as_bytes();
        let award = meta("check", t, r#"{"area":"award_name"}"#);
        assert!(award.get("findings").unwrap().as_arr().unwrap().is_empty());
        let subject = meta("check", t, r#"{"area":"subject_note"}"#);
        assert!(!subject.get("findings").unwrap().as_arr().unwrap().is_empty());
        // 경시대회 is a school contest, not a 시(市) 대회 (neiscount PR #274)
        let t = "교내 수학경시대회 금상".as_bytes();
        let award = meta("check", t, r#"{"area":"award_name"}"#);
        assert!(award.get("findings").unwrap().as_arr().unwrap().is_empty(), "{award:?}");
    }

    #[test]
    fn school_names() {
        let t = "가람제에서 공연을 기획함.".as_bytes();
        let without = meta("check", t, r#"{"area":"subject_note"}"#);
        assert!(without.get("findings").unwrap().as_arr().unwrap().is_empty());
        let with = meta("check", t, r#"{"area":"subject_note","school":"가람고, 가람제"}"#);
        assert_eq!(with.get("findings").unwrap().as_arr().unwrap()[0].get("text").unwrap().as_str(), Some("가람제"));
    }

    #[test]
    fn over_and_trim() {
        let long = "학생은 성실함. ".repeat(50);
        let m = meta("check", long.as_bytes(), r#"{"area":"behavior","year":2026}"#);
        assert_eq!(m.get("limit").unwrap().as_usize(), Some(900));
        assert_eq!(m.get("over").unwrap().as_bool(), Some(true));
        let t = m.get("trim").unwrap();
        assert_eq!(t.get("boundary").unwrap().as_str(), Some("sentence"));
        let cut = t.get("cut").unwrap().as_usize().unwrap();
        let kept: String = long.encode_utf16().take(cut).map(|u| char::from_u32(u as u32).unwrap()).collect();
        assert!(kept.ends_with('.'));
        assert!(engine::count(&kept, &ByteRules::OFFICIAL).bytes <= 900);
    }

    #[test]
    fn info_op() {
        let m = meta("info", b"", "");
        let sets = m.get("rulesets").unwrap().as_arr().unwrap();
        assert_eq!(sets[0].get("year").unwrap().as_usize(), Some(2026));
        assert!(sets.iter().any(|s| s.get("year").unwrap().as_usize() == Some(2024)));
        for s in sets {
            assert!(!s.get("areas").unwrap().as_arr().unwrap().is_empty());
        }
    }
}
