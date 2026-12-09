//! WebAssembly exports for the offline page, and the JSON they answer with (shared with the
//! CLI and the tests).
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the result pointer,
//! low 32 bits its length). A result is `[u32 LE JSON length][JSON][binary]`; the caller
//! frees it with `mem_free`. Errors are `{"error": "..."}` with no binary part.
//!
//! - `op_solve(model JSON, {"seconds", "polls"})`: the solve report (see [`solve_json`]).
//!   Imports `env.now_ms() -> f64` (the clock) and `env.progress(ptr, len)` (called with the
//!   JSON `{"cost", "rows"}` of each better roster, at most every 250 ms, so a Web Worker
//!   can show the best roster so far and keep it if the user stops the search).
//! - `op_check(model JSON, roster JSON)`: violations and counts of a roster (hand edits).
//! - `op_xlsx(model JSON, roster JSON + "title")`: the printable workbook.
//! - `op_wcnf(model JSON)`: the MaxSAT instance in DIMACS WCNF, for anyone to re-solve.
#![allow(unsafe_code)]

use crate::json::{self, Json, Obj};
use crate::model::{self, Check, Model, Roster};
use crate::{Capacity, SolveOptions, Solved, describe, pin_problems, solve, spread, stats};

/// Solve options from JSON.
pub fn solve_options(j: &Json) -> SolveOptions {
    let d = SolveOptions::default();
    let seconds = match j.get("seconds") {
        Some(Json::Number(s)) if s.is_finite() && *s > 0.0 => s.min(600.0),
        _ => d.seconds,
    };
    let algorithm = match j.get("algorithm").and_then(Json::as_str) {
        Some("oll") => satkit::maxsat::Algorithm::Oll,
        _ => satkit::maxsat::Algorithm::Linear,
    };
    SolveOptions { seconds, polls: j.get("polls").and_then(Json::as_usize).map(|p| p as u64), algorithm }
}

fn violations_json(m: &Model, c: &Check) -> String {
    json::array(c.violations.iter().map(|v| {
        Obj::new()
            .str("rule", v.rule)
            .opt_num("who", v.who)
            .opt_num("day", v.day.map(|d| d + 1))
            .num("span", v.span)
            .num("prev", v.prev)
            .num("how_much", v.how_much)
            .bool("hard", v.hard)
            .num("cost", if v.hard { 0 } else { (v.weight as usize).saturating_mul(v.how_much) })
            .str("text", &describe(m, v))
            .end()
    }))
}

fn stats_json(m: &Model, r: &Roster) -> String {
    let st = stats(m, r);
    let people = json::array(st.iter().map(|s| {
        Obj::new()
            .raw("per_code", &json::array(s.per_code.iter().map(|n| n.to_string())))
            .num("nights", s.nights)
            .num("weekends", s.weekends)
            .num("holidays", s.holidays)
            .num("off", s.off)
            .end()
    }));
    let night_people: Vec<usize> = (0..m.people.len()).filter(|&p| m.can_nights(p)).collect();
    let per_day = json::array((0..m.shifts.len()).map(|s| {
        json::array((0..m.days).map(|d| (0..m.people.len()).filter(|&p| r.cells[p][d] == s).count().to_string()))
    }));
    let bands = m.fair_bands();
    let band = |b: (usize, usize)| json::array([b.0.to_string(), b.1.to_string()]);
    Obj::new()
        .raw("people", &people)
        .raw("per_day", &per_day)
        .raw(
            "spread",
            &Obj::new()
                .num("nights", spread(night_people.iter().map(|&p| st[p].nights)))
                .num("weekends", spread(st.iter().map(|s| s.weekends)))
                .num("holidays", spread(st.iter().map(|s| s.holidays)))
                .num("off", spread(st.iter().map(|s| s.off)))
                .end(),
        )
        .raw(
            "bands",
            &Obj::new()
                .raw("nights", &band(bands[0]))
                .raw("weekends", &band(bands[1]))
                .raw("holidays", &band(bands[2]))
                .end(),
        )
        .end()
}

/// Violations, cost and counts of a roster, as JSON.
pub fn check_json(m: &Model, r: &Roster) -> String {
    let c = model::check(m, r);
    Obj::new()
        .raw("rows", &rows_json(m, r))
        .num("cost", c.cost as usize)
        .num("hard_units", c.hard_units)
        .bool("valid", c.valid())
        .raw("violations", &violations_json(m, &c))
        .raw("stats", &stats_json(m, r))
        .end()
}

fn rows_json(m: &Model, r: &Roster) -> String {
    json::array(r.cells.iter().map(|row| json::array(row.iter().map(|&c| json::string(m.code_name(c))))))
}

fn capacity_json(c: &Capacity) -> String {
    Obj::new().num("needed", c.needed).num("possible", c.possible).num("short", c.short()).end()
}

/// The report of a solve.
pub fn solved_json(m: &Model, s: &Solved) -> String {
    let mut o = Obj::new()
        .str("status", s.status.code())
        .opt_num("cost", s.cost.map(|c| c as usize))
        .num("lower_bound", s.lower_bound as usize)
        .raw("capacity", &capacity_json(&s.capacity))
        .raw("size", &Obj::new().num("vars", s.size.0 as usize).num("hard", s.size.1).num("soft", s.size.2).end())
        .num("elapsed_ms", s.elapsed_ms.max(0.0) as usize)
        .num("improvements", s.improvements);
    if let (Some(r), Some(_)) = (&s.roster, &s.check) {
        o = o.raw("result", &check_json(m, r));
    }
    o.end()
}

/// `op_solve` without the memory plumbing.
pub fn solve_json(
    model_src: &str,
    opts: &str,
    now: &mut dyn FnMut() -> f64,
    progress: &mut dyn FnMut(u64, &Model, &Roster),
) -> Result<String, String> {
    let m = model::model_from_json(model_src).map_err(|e| e.0)?;
    let probs = pin_problems(&m);
    if !probs.is_empty() {
        return Err(probs.join("\n"));
    }
    let o = solve_options(&json::parse(opts).unwrap_or(Json::Null));
    let s = solve(&m, &o, now, &mut |cost, r| progress(cost, &m, r));
    Ok(solved_json(&m, &s))
}

/// `op_check` without the memory plumbing.
pub fn check_op(model_src: &str, roster_src: &str) -> Result<String, String> {
    let m = model::model_from_json(model_src).map_err(|e| e.0)?;
    let r = model::roster_from_json(&m, roster_src).map_err(|e| e.0)?;
    Ok(check_json(&m, &r))
}

/// `op_xlsx` without the memory plumbing: (JSON meta, workbook bytes).
pub fn xlsx_op(model_src: &str, roster_src: &str) -> Result<(String, Vec<u8>), String> {
    let m = model::model_from_json(model_src).map_err(|e| e.0)?;
    let r = model::roster_from_json(&m, roster_src).map_err(|e| e.0)?;
    let j = json::parse(roster_src).unwrap_or(Json::Null);
    let (y, mo, _) = m.start;
    let default_title = format!("{y}년 {mo}월 근무표");
    let title = j.get("title").and_then(Json::as_str).filter(|t| !t.trim().is_empty()).unwrap_or(&default_title);
    let bytes = crate::xlsx(&m, &r, title);
    let filename = format!("{}.xlsx", title.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_"));
    Ok((Obj::new().str("filename", &filename).num("size", bytes.len()).end(), bytes))
}

/// `op_wcnf` without the memory plumbing: the instance as DIMACS WCNF.
pub fn wcnf_op(model_src: &str) -> Result<(String, Vec<u8>), String> {
    let m = model::model_from_json(model_src).map_err(|e| e.0)?;
    let (w, _) = model::encode(&m);
    let bytes = satkit::dimacs::write_wcnf(&w);
    let meta = Obj::new().num("vars", w.num_vars() as usize).num("hard", w.hard.len()).num("soft", w.soft.len()).end();
    Ok((meta, bytes))
}

/// The JSON a progress report carries.
pub fn progress_json(m: &Model, cost: u64, r: &Roster) -> String {
    Obj::new().num("cost", cost as usize).raw("rows", &rows_json(m, r)).end()
}

#[cfg(target_arch = "wasm32")]
mod host {
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        /// Milliseconds from the host (performance.now()).
        pub fn now_ms() -> f64;
        /// A better roster: JSON bytes at ptr..ptr+len.
        pub fn progress(ptr: *const u8, len: usize);
    }
}

#[cfg(target_arch = "wasm32")]
fn host_now() -> f64 {
    // SAFETY: a host function without arguments.
    unsafe { host::now_ms() }
}

#[cfg(not(target_arch = "wasm32"))]
fn host_now() -> f64 {
    use std::sync::OnceLock;
    static T0: OnceLock<std::time::Instant> = OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
}

#[cfg(target_arch = "wasm32")]
fn host_progress(s: &str) {
    // SAFETY: the host copies the bytes out during the call.
    unsafe { host::progress(s.as_ptr(), s.len()) }
}

#[cfg(not(target_arch = "wasm32"))]
fn host_progress(_: &str) {}

#[unsafe(no_mangle)]
pub extern "C" fn mem_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` and `len` must come from `mem_alloc(len)` or be an `op_*` result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mem_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: allocated as a Vec<u8> with capacity `len.max(1)` (mem_alloc) or a boxed
        // slice of exactly `len` bytes (result), both with alignment 1.
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }
}

fn slice<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the host wrote `len` bytes at `p`, a buffer from mem_alloc.
    unsafe { std::slice::from_raw_parts(p, len) }
}

fn text<'a>(p: *const u8, len: usize) -> &'a str {
    std::str::from_utf8(slice(p, len)).unwrap_or("")
}

fn result(meta: &str, data: &[u8]) -> u64 {
    let mut v = Vec::with_capacity(4 + meta.len() + data.len());
    v.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    v.extend_from_slice(meta.as_bytes());
    v.extend_from_slice(data);
    // keep capacity == len so mem_free(ptr, len) frees it exactly
    let b = v.into_boxed_slice();
    let len = b.len();
    let p = Box::into_raw(b) as *mut u8;
    ((p as usize as u64) << 32) | len as u64
}

fn error(e: &str) -> u64 {
    result(&Obj::new().str("error", e).end(), &[])
}

/// Solve a model (input) with options `{"seconds", "polls"}`.
#[unsafe(no_mangle)]
pub extern "C" fn op_solve(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let mut last = f64::NEG_INFINITY;
    let mut now = host_now;
    let mut progress = |cost: u64, m: &Model, r: &Roster| {
        let t = host_now();
        if t - last >= 250.0 {
            last = t;
            host_progress(&progress_json(m, cost, r));
        }
    };
    match solve_json(text(ip, il), text(op, ol), &mut now, &mut progress) {
        Ok(meta) => result(&meta, &[]),
        Err(e) => error(&e),
    }
}

/// Check a roster (options: `{"rows": [...]}`) against a model (input).
#[unsafe(no_mangle)]
pub extern "C" fn op_check(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match check_op(text(ip, il), text(op, ol)) {
        Ok(meta) => result(&meta, &[]),
        Err(e) => error(&e),
    }
}

/// The printable workbook of a roster (options: `{"rows": [...], "title"}`).
#[unsafe(no_mangle)]
pub extern "C" fn op_xlsx(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match xlsx_op(text(ip, il), text(op, ol)) {
        Ok((meta, bytes)) => result(&meta, &bytes),
        Err(e) => error(&e),
    }
}

/// The model as DIMACS WCNF.
#[unsafe(no_mangle)]
pub extern "C" fn op_wcnf(ip: *const u8, il: usize, _op: *const u8, _ol: usize) -> u64 {
    match wcnf_op(text(ip, il)) {
        Ok((meta, bytes)) => result(&meta, &bytes),
        Err(e) => error(&e),
    }
}
