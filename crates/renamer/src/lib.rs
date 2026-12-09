//! 파일 이름 일괄 정리 (renamer): rename a folder of files by rule lines, an
//! Excel old → new table, or a class roster template such as
//! `{학번}_{이름}_{과제}`, and see first what changes, what clashes, which
//! files match no one on the roster and who handed nothing in.
//!
//! The product around five engines of this workspace: [`fname`] makes the plan
//! (rules, names valid for the target, collisions kept apart, a step order
//! that never lands on a name in use, the undo), [`xlsxread`] and [`hanenc`]
//! read the table and the roster ([`table`]), [`jpegmeta`] says when a photo
//! was taken, and [`zipkit`] gives CRC-32 and the reader the tests check every
//! archive with ([`zipplan`] writes the records).
//!
//! Operations shared by the command line and the WebAssembly module of the
//! offline web app ([`run`]; each takes bytes and a JSON options object and
//! returns a JSON metadata object and bytes, `[u32 LE: JSON length][JSON][bytes]`
//! across the WebAssembly boundary, see `wasm`):
//!
//! - `plan`: a plan request (fname's JSON, see `fname::api`) → `{"plan": <the
//!   plan exactly as fname::api::plan_json gives it>, "view": <marks, counts,
//!   missing people, see [`view`]>}`, and the undo list CSV as bytes;
//! - `undo`: an undo list CSV (or a plan JSON) → the plan that puts the names
//!   back, and whether the folder's names allow it;
//! - `table`: an `.xlsx`, CSV or TSV (or pasted cells) → rows, and the roster
//!   or the old → new pairs read from them;
//! - `taken`: the first bytes of a photo → when it was taken (EXIF);
//! - `crc`: CRC-32 of a file fed in chunks;
//! - `zip`: the ZIP records around the renamed copies.
#![deny(unsafe_code)]

pub mod table;
pub mod view;
#[cfg(target_arch = "wasm32")]
pub mod wasm;
pub mod zipplan;

use std::collections::BTreeMap;
use std::sync::Mutex;

use fname::api;
use fname::json::{self, Value, int, obj, s};
use fname::{DateTime, Os, Plan};

/// An operation's result: metadata (a JSON object) and the bytes it produced.
#[derive(Debug)]
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// Bytes produced (the undo list CSV for `plan`, ZIP records for `zip`).
    pub data: Vec<u8>,
}

fn error(code: &str, message: &str) -> Output {
    Output { meta: json::to_string(&obj([("error", s(code)), ("message", s(message))])), data: Vec::new() }
}

fn meta(v: Value) -> Output {
    Output { meta: json::to_string(&v), data: Vec::new() }
}

/// `[u32 LE: JSON length][JSON][bytes]`.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

/// CRC-32 in progress for the `crc` operation, by the caller's id.
static CRCS: Mutex<BTreeMap<u64, (zipkit::crc32::Crc32, u64)>> = Mutex::new(BTreeMap::new());

fn get_str<'a>(o: &'a Value, k: &str) -> Option<&'a str> {
    match o.get(k) {
        Some(Value::Str(t)) => Some(t),
        _ => None,
    }
}

fn get_int(o: &Value, k: &str) -> Option<i64> {
    match o.get(k) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    }
}

fn strings(o: &Value, k: &str) -> Vec<String> {
    match o.get(k) {
        Some(Value::Arr(a)) => a.iter().filter_map(|x| if let Value::Str(t) = x { Some(t.clone()) } else { None }).collect(),
        _ => Vec::new(),
    }
}

/// Run operation `op` on `input` with JSON `opts`.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|e| e.to_string()).and_then(|t| {
        if t.trim().is_empty() { Ok(Value::Obj(Vec::new())) } else { json::parse(t).map_err(|e| format!("{e}")) }
    }) {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match op {
        "plan" => match std::str::from_utf8(input) {
            Ok(t) => match plan(t) {
                Ok((m, csv)) => Output { meta: m, data: csv.into_bytes() },
                Err(e) => error("plan", &e),
            },
            Err(_) => error("plan", "the request is not UTF-8"),
        },
        "undo" => match undo(input, &o) {
            Ok(v) => meta(v),
            Err(e) => error("undo", &e),
        },
        "table" => match table_op(input, &o) {
            Ok(v) => meta(v),
            Err(e) => error("table", &e),
        },
        "taken" => meta(taken(input)),
        "crc" => {
            let id = get_int(&o, "id").unwrap_or(0) as u64;
            let last = matches!(o.get("final"), Some(Value::Bool(true)));
            let mut m = CRCS.lock().unwrap_or_else(|e| e.into_inner());
            let e = m.entry(id).or_insert_with(|| (zipkit::crc32::Crc32::new(), 0));
            e.0.update(input);
            e.1 += input.len() as u64;
            if last {
                let (c, n) = m.remove(&id).unwrap_or_default();
                meta(obj([("crc32", int(c.finalize())), ("size", int(n))]))
            } else {
                meta(obj([]))
            }
        }
        "zip" => match zip(&o, input) {
            Ok((m, d)) => Output { meta: json::to_string(&m), data: d },
            Err(e) => error("zip", &e),
        },
        _ => error("op", &format!("unknown operation: {op}")),
    }
}

/// The `plan` operation: `(meta JSON, undo list CSV)`. The `plan` member of the metadata is
/// byte for byte `fname::api::plan_json(request)`.
pub fn plan(request: &str) -> Result<(String, String), String> {
    let v = json::parse(request).map_err(|e| format!("{e}"))?;
    let (files, rules, target) = api::request_from_value(&v)?;
    let p = fname::plan(&files, &rules, target);
    let pj = json::to_string(&api::plan_value(&p));
    let vj = json::to_string(&view::view(&p, rules.roster.as_ref()));
    Ok((format!("{{\"plan\":{pj},\"view\":{vj}}}"), p.to_csv()))
}

/// Can `undo` run in a folder that holds `names`? The names the undo starts from must all be
/// there, and the steps must run (no name in the way) on a model of that folder, where two
/// names are the same file when `fname::key` for `fs` says so (`Os::All`: case and
/// normalization ignored, as on Windows and macOS).
pub fn undo_check(u: &Plan, names: &[String], fs: Os) -> Value {
    let start: Vec<String> = u.files.iter().map(|r| r.from.clone()).collect();
    let key = |n: &str| fname::key(n, fs);
    let have: std::collections::BTreeSet<String> = names.iter().map(|n| key(n)).collect();
    let absent: Vec<Value> =
        u.files.iter().filter(|r| r.changed() && !have.contains(&key(&r.from))).map(|r| s(&r.from)).collect();
    let starting: std::collections::BTreeSet<String> = start.iter().map(|n| key(n)).collect();
    let others: Vec<String> = names.iter().filter(|n| !starting.contains(&key(n))).cloned().collect();
    let sim = if absent.is_empty() {
        match fname::simulate(&start, &others, &u.steps, fs) {
            Ok(_) => Value::Null,
            Err(e) => s(&format!("{}번째 단계: {}", e.step + 1, e.message)),
        }
    } else {
        Value::Null
    };
    let ready = absent.is_empty() && sim == Value::Null;
    obj([("ready", Value::Bool(ready)), ("absent", Value::Arr(absent)), ("blocked", sim)])
}

fn undo(input: &[u8], o: &Value) -> Result<Value, String> {
    let target = Os::parse(get_str(o, "target").unwrap_or("all")).ok_or("unknown target")?;
    let (text, _) = table::decode(input);
    let t = text.trim_start();
    let forward = if t.starts_with('{') {
        api::plan_from_value(&json::parse(t).map_err(|e| format!("{e}"))?)?
    } else {
        Plan::from_csv(&text, target)?
    };
    if forward.steps.is_empty() {
        return Err("되돌릴 줄이 없어요 (이름 바꾼 목록 .csv를 넣어 주세요)".into());
    }
    let u = forward.undo();
    let mut out = vec![("plan".to_string(), api::plan_value(&u))];
    if let Some(Value::Arr(_)) = o.get("names") {
        // a plan for Linux may keep names apart by case alone; any other folder ignores case
        let fs = if target == Os::Linux { Os::Linux } else { Os::All };
        out.push(("check".into(), undo_check(&u, &strings(o, "names"), fs)));
    }
    Ok(Value::Obj(out))
}

fn rows_value(rows: &[Vec<String>], limit: usize) -> Value {
    Value::Arr(rows.iter().take(limit).map(|r| Value::Arr(r.iter().map(|c| s(c)).collect())).collect())
}

fn table_op(input: &[u8], o: &Value) -> Result<Value, String> {
    let t = table::read(input)?;
    let mut out: Vec<(String, Value)> = vec![
        ("format".into(), s(t.format)),
        ("sheet".into(), s(&t.sheet)),
        ("encoding".into(), s(&t.encoding)),
        ("rows_total".into(), int(t.rows.len())),
        ("rows".into(), rows_value(&t.rows, get_int(o, "preview").unwrap_or(8).clamp(0, 100_000) as usize)),
        ("warnings".into(), Value::Arr(t.warnings.iter().map(|w| s(w)).collect())),
    ];
    match get_str(o, "as") {
        Some("roster") => {
            let table::RosterTable { roster: r, header, renamed } = table::roster(&t.rows);
            if r.people.is_empty() {
                return Err("명단에서 사람을 찾지 못했어요 (학번·이름 열이 있는 표를 넣어 주세요)".into());
            }
            let mut cols: Vec<String> = Vec::new();
            for p in &r.people {
                for (k, _) in &p.fields {
                    if !cols.contains(k) {
                        cols.push(k.clone());
                    }
                }
            }
            out.push(("header_row".into(), header.map_or(Value::Null, int)));
            out.push((
                "renamed".into(),
                Value::Arr(renamed.iter().map(|(a, b)| obj([("column", s(a)), ("field", s(b))])).collect()),
            ));
            out.push(("fields".into(), Value::Arr(cols.iter().map(|c| s(c)).collect())));
            out.push((
                "people".into(),
                Value::Arr(
                    r.people
                        .iter()
                        .map(|p| {
                            obj([
                                ("id", s(&p.id)),
                                ("name", s(&p.name)),
                                ("aliases", Value::Arr(p.aliases.iter().map(|a| s(a)).collect())),
                                (
                                    "fields",
                                    Value::Obj(p.fields.iter().map(|(k, v)| (k.clone(), s(v))).collect()),
                                ),
                            ])
                        })
                        .collect(),
                ),
            ));
        }
        Some("map") => {
            let p = table::pairs(&t.rows, &strings(o, "names"));
            if p.pairs.is_empty() {
                return Err("대응표에서 '옛 이름 → 새 이름' 줄을 찾지 못했어요 (두 열이 필요해요)".into());
            }
            out.push(("header".into(), Value::Bool(p.header)));
            out.push((
                "pairs".into(),
                Value::Arr(p.pairs.iter().map(|(a, b)| Value::Arr(vec![s(a), s(b)])).collect()),
            ));
            out.push((
                "widened".into(),
                Value::Arr(
                    p.widened
                        .iter()
                        .map(|(r, w, f)| obj([("row", int(*r)), ("written", s(w)), ("file", s(f))]))
                        .collect(),
                ),
            ));
            out.push((
                "skipped".into(),
                Value::Arr(p.skipped.iter().map(|(r, w)| obj([("row", int(*r)), ("reason", s(w))])).collect()),
            ));
        }
        Some("rows") | None => {}
        Some(other) => return Err(format!("unknown 'as': {other} (roster, map or rows)")),
    }
    Ok(Value::Obj(out))
}

/// When a photo was taken, from its first bytes (the first 256 KB are plenty for a JPEG):
/// `{"format", "taken": "YYYY:MM:DD HH:MM:SS" or null}`.
pub fn taken(head: &[u8]) -> Value {
    match jpegmeta::inspect_prefix(head) {
        Ok(info) => {
            let t = info.taken.map_or(Value::Null, |t| {
                s(&format!("{:04}:{:02}:{:02} {:02}:{:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second))
            });
            obj([("format", s(&format!("{:?}", info.format).to_lowercase())), ("taken", t)])
        }
        Err(_) => obj([("format", Value::Null), ("taken", Value::Null)]),
    }
}

/// One renamed copy for the `zip` operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    /// Name inside the archive.
    pub name: String,
    /// Size in bytes.
    pub size: u64,
    /// CRC-32.
    pub crc: u32,
    /// Modified time, local wall clock.
    pub local: Option<DateTime>,
    /// The same moment as Unix seconds.
    pub unix: Option<i64>,
}

/// The ZIP records around `copies`: one local header each (the caller puts the file's bytes
/// after it), then the central directory and end records. Returns `(header lengths, records)`.
pub fn zip_records(copies: &[Copy]) -> Result<(Vec<usize>, Vec<u8>), String> {
    let mut z = zipplan::ZipPlan::new();
    let mut lens = Vec::with_capacity(copies.len());
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for c in copies {
        if !seen.insert(c.name.clone()) {
            return Err(format!("two copies named {}", c.name));
        }
        let h = z
            .add(&zipplan::Member { name: c.name.clone(), size: c.size, crc: c.crc, local: c.local, unix: c.unix })
            .map_err(String::from)?;
        lens.push(h.len());
        out.extend(h);
    }
    out.extend(z.finish());
    Ok((lens, out))
}

fn zip(o: &Value, _input: &[u8]) -> Result<(Value, Vec<u8>), String> {
    let Some(Value::Arr(ms)) = o.get("members") else { return Err("'members' is missing".into()) };
    let mut copies = Vec::with_capacity(ms.len());
    for m in ms {
        copies.push(Copy {
            name: get_str(m, "name").ok_or("every member needs a 'name'")?.to_string(),
            size: get_int(m, "size").ok_or("every member needs a 'size'")?.max(0) as u64,
            crc: get_int(m, "crc32").ok_or("every member needs a 'crc32'")? as u32,
            local: get_str(m, "local").and_then(DateTime::parse),
            unix: get_int(m, "unix"),
        });
    }
    let (lens, data) = zip_records(&copies)?;
    let total: u64 = data.len() as u64 + copies.iter().map(|c| c.size).sum::<u64>();
    Ok((
        obj([
            ("headers", Value::Arr(lens.iter().map(|&l| int(l)).collect())),
            ("total", int(total as i64)),
        ]),
        data,
    ))
}
