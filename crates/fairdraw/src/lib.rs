//! 공정한 추첨기 (fairdraw): draws nobody can rig and anyone can re-check, in the browser,
//! without sending the roster anywhere. The engine is [`drawproof`] (format and algorithm in
//! `crates/drawproof/SPEC.md`); this crate is the product around it:
//!
//! - [`table`]: read the roster from an Excel file, a CSV or text file in any Korean
//!   encoding, a pasted range or one entry per line, and choose the columns that make an
//!   entry (phone numbers cut to their last four digits by default).
//! - [`draft`]: the organizer's keep file (announcement, lists, secret) for the day of the
//!   draw.
//! - [`notice`]: the announcement notice and the result notice in plain Korean, and Korean
//!   words for every error, check and warning.
//!
//! [`run`] is the one entry point of the command line and the WebAssembly module: an
//! operation name, input bytes and JSON options in, JSON metadata and bytes out.
//!
//! | op | input | options | result |
//! |---|---|---|---|
//! | `read` | roster file or pasted text | `name`, `sheet`, `header`, `columns`, `phone` | columns, chosen columns, one entry a line, notes, the list's summary |
//! | `list` | list text | | count, fingerprint, repeated entries |
//! | `beacon` | public value as typed | `format` | its canonical form |
//! | `announce` | plan JSON | | the announcement, its notice, the keep file |
//! | `load` | keep file | | what it holds |
//! | `draw` | `{keep, beacon_value}` | | the draw, the result notice; bytes: the record |
//! | `verify` | record, or a notice with the record at its end | `published` | every check in plain Korean |
#![deny(unsafe_code)]

pub mod draft;
pub mod jv;
pub mod notice;
pub mod table;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use draft::Keep;
use drawproof::{Announcement, BeaconFormat, Draw, Error, Kind, Plan, Roster, Tier, commitment, hex};
use jsonguard::Value;

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// Bytes produced (a file to save), often empty.
    pub data: Vec<u8>,
}

fn error(message: &str) -> Output {
    let mut m = String::from("{\"error\":");
    jv::push(&mut m, message);
    m.push('}');
    Output { meta: m, data: Vec::new() }
}

/// An engine error in plain Korean (see [`notice::error`]).
pub fn korean_error(e: &Error) -> String {
    notice::error(e)
}

/// `[u32 LE: JSON length][JSON][bytes]`, what the WebAssembly operations return.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

/// Run operation `op` on `input` with JSON options `opts` (see the table above).
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let opts = match jv::parse(opts) {
        Ok(o) => o,
        Err(e) => return error(&e),
    };
    let r = match op {
        "read" => op_read(input, &opts),
        "list" => text(input, "명단").map(|t| Output { meta: list_json(&t, "roster"), data: Vec::new() }),
        "beacon" => text(input, "공개 값").and_then(|t| op_beacon(&t, &opts)),
        "announce" => json(input).and_then(|j| op_announce(&j)),
        "load" => text(input, "보관 파일").and_then(|t| op_load(&t)),
        "draw" => json(input).and_then(|j| op_draw(&j)),
        "verify" => text(input, "검증 기록").map(|t| op_verify(&t, &jv::str_of(&opts, "published"))),
        "version" => Ok(Output {
            meta: format!("{{\"fairdraw\":\"{}\",\"spec\":\"drawproof 1\"}}", env!("CARGO_PKG_VERSION")),
            data: Vec::new(),
        }),
        _ => Err(format!("모르는 작업: {op}")),
    };
    r.unwrap_or_else(|e| error(&e))
}

fn text(input: &[u8], what: &str) -> Result<String, String> {
    String::from_utf8(input.to_vec()).map_err(|_| format!("{what}: 글자를 읽을 수 없어요 (UTF-8이 아님)"))
}

fn json(input: &[u8]) -> Result<Value, String> {
    jv::parse(input)
}

/// A file name from a title: no path or reserved characters, at most 60 characters.
pub fn file_stem(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { ' ' } else { c })
        .collect();
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s: String = s.chars().take(60).collect();
    let s = s.trim_matches(|c: char| c == '.' || c == ' ').to_string();
    if s.is_empty() { String::from("추첨") } else { s }
}

fn op_read(input: &[u8], opts: &Value) -> Result<Output, String> {
    let o = table::Options::from_json(opts);
    let r = table::read(input, &o)?;
    let mut m = table::to_json(&r);
    m.pop();
    m.push_str(",\"list\":");
    m.push_str(&list_json(&r.text, "roster"));
    m.push('}');
    Ok(Output { meta: m, data: Vec::new() })
}

/// A list's summary: count, fingerprint (full and short), repeated entries (with their
/// 1-based numbers), or an error in Korean.
pub fn list_json(text: &str, what: &'static str) -> String {
    match Roster::parse_as(what, text) {
        Ok(r) => list_summary(&r),
        Err(e) => {
            let mut m = String::from("{\"error\":");
            jv::push(&mut m, &notice::error(&e));
            m.push('}');
            m
        }
    }
}

fn list_summary(r: &Roster) -> String {
    let h = r.sha256();
    let mut m = format!("{{\"count\":{},\"sha256\":\"{}\",\"short\":", r.len(), hex(&h));
    jv::push(&mut m, &notice::short(&h));
    m.push_str(",\"duplicates\":[");
    for (i, g) in r.duplicates().iter().take(50).enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str("{\"entry\":");
        jv::push(&mut m, &r.entries()[g[0] as usize - 1]);
        m.push_str(&format!(",\"numbers\":[{}]}}", g.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")));
    }
    m.push_str(&format!("],\"duplicate_groups\":{}}}", r.duplicates().len()));
    m
}

fn op_beacon(value: &str, opts: &Value) -> Result<Output, String> {
    let f = BeaconFormat::from_name(&jv::str_of(opts, "format")).unwrap_or(BeaconFormat::Numbers);
    let c = drawproof::canonical_beacon(f, value).map_err(|e| notice::error(&e))?;
    let count = if f == BeaconFormat::Numbers { c.split(' ').count() } else { 0 };
    let mut m = String::from("{\"canonical\":");
    jv::push(&mut m, &c);
    m.push_str(&format!(",\"numbers\":{count}}}"));
    Ok(Output { meta: m, data: Vec::new() })
}

/// The plan JSON: `{title, notes: [..], kind: {name, count | groups | tiers: [{size,
/// label}]}, beacon_format, beacon, roster, slots, secret}`.
pub fn plan_from_json(j: &Value) -> Result<(Plan, String, Option<String>, String), String> {
    let kind_v = jv::get(j, "kind").ok_or("추첨 방법(kind)이 없어요")?;
    let num = |k: &str, what: &str| -> Result<u32, String> {
        jv::get(kind_v, k).and_then(jv::as_u32).ok_or(format!("{what}을(를) 숫자로 적어 주세요"))
    };
    let kind = match jv::str_of(kind_v, "name").as_str() {
        "pick" => Kind::Pick(num("count", "당첨 인원")?),
        "order" => Kind::Order,
        "groups" => Kind::Groups(num("groups", "조 수")?),
        "tiers" => {
            let mut t = Vec::new();
            for x in jv::arr_of(kind_v, "tiers") {
                let size = jv::get(x, "size").and_then(jv::as_u32).ok_or("등수별 인원을 숫자로 적어 주세요")?;
                t.push(Tier { size, label: jv::str_of(x, "label") });
            }
            Kind::Tiers(t)
        }
        "assign" => Kind::Assign,
        other => return Err(format!("모르는 추첨 방법: {other}")),
    };
    let beacon_format = match jv::str_of(j, "beacon_format").as_str() {
        "" | "none" => BeaconFormat::None,
        "numbers" => BeaconFormat::Numbers,
        "text" => BeaconFormat::Text,
        other => return Err(format!("모르는 공개 값 형식: {other}")),
    };
    let notes: Vec<String> = jv::arr_of(j, "notes")
        .iter()
        .filter_map(jv::as_str)
        .filter(|n| !n.trim().is_empty())
        .collect();
    let plan = Plan { title: jv::str_of(j, "title"), notes, kind, beacon_format, beacon: jv::str_of(j, "beacon") };
    let slots = jv::get(j, "slots").and_then(jv::as_str).filter(|s| !s.trim().is_empty());
    Ok((plan, jv::str_of(j, "roster"), slots, jv::str_of(j, "secret")))
}

/// Make the announcement and the keep file from a plan.
pub fn announce(j: &Value) -> Result<Keep, String> {
    let (plan, roster_text, slots_text, secret) = plan_from_json(j)?;
    if plan.title.trim().is_empty() {
        return Err(String::from("추첨 이름을 적어 주세요"));
    }
    let roster = Roster::parse(&roster_text).map_err(|e| notice::error(&e))?;
    let slots = match (&plan.kind, slots_text) {
        (Kind::Assign, Some(s)) => Some(Roster::parse_as("slots", &s).map_err(|e| notice::error(&e))?),
        (Kind::Assign, None) => return Err(String::from("자리 배정에는 자리 목록이 필요해요")),
        _ => None,
    };
    let c = commitment(&secret).map_err(|e| notice::error(&e))?;
    let secret = secret.trim().to_string();
    let announcement = Announcement::new(&plan, &roster, slots.as_ref(), c).map_err(|e| notice::error(&e))?;
    Ok(Keep { announcement, roster, slots, secret })
}

fn announcement_meta(m: &mut String, a: &Announcement) {
    m.push_str("\"announcement\":");
    m.push_str(&drawproof::json::announcement(a));
    m.push_str(",\"short\":");
    jv::push(m, &notice::short(&a.sha256()));
    m.push_str(",\"roster_short\":");
    jv::push(m, &notice::short(&a.roster_sha256));
    m.push_str(",\"kind_line\":");
    jv::push(m, &notice::kind_line(a));
    m.push_str(",\"beacon_line\":");
    jv::push(m, &notice::beacon_line(a));
    m.push_str(",\"file_stem\":");
    jv::push(m, &file_stem(&a.title));
}

fn op_announce(j: &Value) -> Result<Output, String> {
    let k = announce(j)?;
    let a = &k.announcement;
    let mut m = String::from("{");
    announcement_meta(&mut m, a);
    m.push_str(",\"notice\":");
    jv::push(&mut m, &notice::announcement(a));
    m.push_str(",\"keep\":");
    jv::push(&mut m, &k.text());
    m.push_str(",\"roster_text\":");
    jv::push(&mut m, &k.roster.canonical());
    m.push_str(",\"slots_text\":");
    match &k.slots {
        Some(s) => jv::push(&mut m, &s.canonical()),
        None => m.push_str("null"),
    }
    m.push_str(",\"list\":");
    m.push_str(&list_summary(&k.roster));
    m.push('}');
    Ok(Output { meta: m, data: Vec::new() })
}

fn op_load(t: &str) -> Result<Output, String> {
    let k = Keep::parse(t)?;
    let mut m = String::from("{");
    announcement_meta(&mut m, &k.announcement);
    m.push_str(",\"keep\":");
    jv::push(&mut m, &k.text());
    m.push_str(",\"notice\":");
    jv::push(&mut m, &notice::announcement(&k.announcement));
    m.push('}');
    Ok(Output { meta: m, data: Vec::new() })
}

/// Run the draw of a keep file with the public value as typed.
pub fn draw(keep: &str, beacon_value: &str) -> Result<Draw, String> {
    let k = Keep::parse(keep)?;
    let v = if beacon_value.trim().is_empty() { None } else { Some(beacon_value) };
    Draw::new(&k.announcement, &k.roster, k.slots.as_ref(), &k.secret, v).map_err(|e| notice::error(&e))
}

fn op_draw(j: &Value) -> Result<Output, String> {
    let d = draw(&jv::str_of(j, "keep"), &jv::str_of(j, "beacon_value"))?;
    let mut m = String::from("{\"draw\":");
    m.push_str(&drawproof::json::draw(&d));
    m.push_str(",\"short\":");
    jv::push(&mut m, &notice::short(&d.announcement.sha256()));
    m.push_str(",\"kind_line\":");
    jv::push(&mut m, &notice::kind_line(&d.announcement));
    m.push_str(",\"result_lines\":");
    m.push_str(&jv::strings(&notice::result_lines(&d)));
    m.push_str(",\"notice\":");
    jv::push(&mut m, &notice::result(&d));
    m.push_str(",\"file_stem\":");
    jv::push(&mut m, &file_stem(&d.announcement.title));
    m.push('}');
    Ok(Output { meta: m, data: d.record().into_bytes() })
}

/// The record inside pasted text: the text itself, or (a result notice, a message with
/// words before it) everything from the line `drawproof record 1` on. The flag says
/// whether text before the record was left out.
pub fn extract_record(text: &str) -> (String, bool) {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    if t.trim_start().starts_with("drawproof record 1") {
        return (t.to_string(), false);
    }
    let mut pos = 0usize;
    for line in t.split_inclusive('\n') {
        if line.trim() == "drawproof record 1" {
            return (t[pos..].to_string(), true);
        }
        pos += line.len();
    }
    (t.to_string(), false)
}

/// Verify a record (or a notice ending with one), against the published fingerprint when
/// one is given. Every check comes with Korean words.
pub fn op_verify(text: &str, published: &str) -> Output {
    let (record, extracted) = extract_record(text);
    let published = published.trim();
    let v = if published.is_empty() {
        drawproof::verify(&record)
    } else {
        drawproof::verify_published(&record, published)
    };
    let mut m = format!("{{\"ok\":{},\"extracted\":{},\"published_checked\":{},\"checks\":[", v.ok, extracted, !published.is_empty());
    for (i, c) in v.checks.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        let (label, meaning) = notice::check_label(c.id);
        m.push_str(&format!("{{\"id\":\"{}\",\"ok\":{},\"label\":", c.id, c.ok));
        jv::push(&mut m, label);
        m.push_str(",\"text\":");
        jv::push(&mut m, if c.ok { meaning } else { notice::check_failed(c.id) });
        m.push_str(",\"detail\":");
        jv::push(&mut m, &c.detail);
        m.push('}');
    }
    m.push_str("],\"warnings\":[");
    for (i, w) in v.warnings.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str(&format!("{{\"code\":\"{}\",\"text\":", w.code));
        jv::push(&mut m, notice::warning(w.code));
        m.push_str(",\"detail\":");
        jv::push(&mut m, &w.detail);
        m.push('}');
    }
    m.push(']');
    match &v.draw {
        Some(d) => {
            let a = &d.announcement;
            m.push_str(",\"title\":");
            jv::push(&mut m, &a.title);
            m.push_str(",\"short\":");
            jv::push(&mut m, &notice::short(&a.sha256()));
            m.push_str(",\"fingerprint\":");
            jv::push(&mut m, &hex(&a.sha256()));
            m.push_str(",\"kind_line\":");
            jv::push(&mut m, &notice::kind_line(a));
            m.push_str(",\"beacon_line\":");
            jv::push(&mut m, &notice::beacon_line(a));
            m.push_str(",\"beacon\":");
            jv::push(&mut m, a.beacon.as_deref().unwrap_or(""));
            m.push_str(",\"beacon_value\":");
            match &d.beacon_value {
                Some(b) => jv::push(&mut m, b),
                None => m.push_str("null"),
            }
            m.push_str(",\"notes\":");
            m.push_str(&jv::strings(&a.notes));
            m.push_str(",\"result_lines\":");
            m.push_str(&jv::strings(&notice::result_lines(d)));
        }
        None => m.push_str(",\"title\":null,\"result_lines\":[]"),
    }
    m.push('}');
    Output { meta: m, data: Vec::new() }
}
