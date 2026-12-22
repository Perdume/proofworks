//! WebAssembly exports for the offline page.
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the result pointer,
//! low 32 bits its length). A result is `[u32 LE JSON length][JSON][binary]`; the caller
//! frees it with `mem_free`. Errors are `{"error": "..."}` with no binary part. The JSON of
//! each operation is described in [`crate::ops`].
//!
//! - `op_import(file bytes, draft options)`, `op_group_blocks(project, {"groups"})` (blocks
//!   after the 선택군), `op_bound(project)`,
//!   `op_check(project, plan)`, `op_compare(project, {"plan", "earlier"})` (the check, and
//!   what moved since the plan before 수강 정정), `op_xlsx(project, plan)` (binary: the
//!   workbook), `op_wcnf(project)` (binary: DIMACS WCNF);
//! - `op_solve(project, {"seconds", "polls", "start", "keep"})` (`keep`: the plan before
//!   수강 정정, to keep the most of) imports `env.now_ms() -> f64` (the clock)
//!   and `env.progress(ptr, len)`, called with `{"cost", "plan"}` of each better plan at
//!   most every 250 ms, so a Web Worker can show the best plan so far and keep it if the
//!   user stops the search;
//! - `op_whatif(project, {"plan", "seconds", "polls", "limit"})`: what one more section, one
//!   more student per section, one more classroom or a teacher for a section would buy;
//!   `env.progress` hears `{"done", "of", "same", "trial"}` after each search (a handful in
//!   all, none dropped);
//! - the exam timetable: `op_exam_draft(project, {"plan", "days", "periods", ...,
//!   "grades", "shared"})` (with other grades' weeks, the whole school's),
//!   `op_exam_roster(file bytes, {"common", "days", ...})` (a grade that sits the same
//!   exams, from its list of students), `op_exam_bound(exam week)`, `op_exam_solve(exam week, {"seconds", "polls", "start"})`
//!   (the same imports, `{"cost", "timetable"}` of each better timetable),
//!   `op_exam_merge([exam week, ...], {"shared"})` (a school's grades as one week),
//!   `op_exam_check(exam week, timetable)`, `op_exam_xlsx(exam week, timetable)` (binary:
//!   the workbook), `op_exam_proctor(exam week, timetable with "first_day" and
//!   "seating")` (binary: the workbook for the proctor app);
//! - the exam rooms (고사실 배정): `op_exam_rooms(exam week, {"timetable", "rooms",
//!   "mode", ..., "seconds", "polls"})` (`env.progress` hears `{"cost"}` of each better
//!   seating), `op_exam_rooms_check(exam week, seating with "timetable")`,
//!   `op_exam_seatmap(exam week, timetable with "seating" and "columns")` (binary: the
//!   seat charts, an HTML page to print), `op_exam_slips(exam week, timetable with
//!   "seating" or none)` (binary: every student's slip, an HTML page to print).
#![allow(unsafe_code)]

use crate::ops::{
    bound_op, check_op, compare_op, error_json, exam_bound_op, exam_check_op, exam_draft_op, exam_merge_op,
    exam_proctor_op, exam_rooms_check_op, exam_rooms_op, exam_roster_op, exam_seatmap_op, exam_slips_op, exam_solve_op,
    exam_xlsx_op, group_blocks_op, import_op, solve_op, wcnf_op, whatif_op, xlsx_op,
};

#[cfg(target_arch = "wasm32")]
mod host {
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        /// Milliseconds from the host (performance.now()).
        pub fn now_ms() -> f64;
        /// A better plan: JSON bytes at ptr..ptr+len.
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

fn answer(r: Result<String, String>) -> u64 {
    match r {
        Ok(meta) => result(&meta, &[]),
        Err(e) => result(&error_json(&e), &[]),
    }
}

fn answer_bytes(r: Result<(String, Vec<u8>), String>) -> u64 {
    match r {
        Ok((meta, bytes)) => result(&meta, &bytes),
        Err(e) => result(&error_json(&e), &[]),
    }
}

/// Read a registration file (input: its bytes) and draft a project (options).
#[unsafe(no_mangle)]
pub extern "C" fn op_import(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer(import_op(slice(ip, il), text(op, ol)))
}

/// The project (input) with its blocks after the 선택군 (options `{"groups"}`).
#[unsafe(no_mangle)]
pub extern "C" fn op_group_blocks(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer(group_blocks_op(text(ip, il), text(op, ol)))
}

/// Counts and reasons before solving.
#[unsafe(no_mangle)]
pub extern "C" fn op_bound(ip: *const u8, il: usize, _op: *const u8, _ol: usize) -> u64 {
    answer(bound_op(text(ip, il)))
}

/// Solve a project (input) with options `{"seconds", "polls", "start", "keep"}`.
#[unsafe(no_mangle)]
pub extern "C" fn op_solve(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let mut last = f64::NEG_INFINITY;
    let mut now = host_now;
    let mut progress = |s: &str| {
        let t = host_now();
        if t - last >= 250.0 {
            last = t;
            host_progress(s);
        }
    };
    answer(solve_op(text(ip, il), text(op, ol), &mut now, &mut progress))
}

/// What one change of the settings would buy, options `{"plan", "seconds", "polls", "limit"}`.
#[unsafe(no_mangle)]
pub extern "C" fn op_whatif(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let mut now = host_now;
    let mut progress = |s: &str| host_progress(s);
    answer(whatif_op(text(ip, il), text(op, ol), &mut now, &mut progress))
}

/// Check a plan (options) against a project (input).
#[unsafe(no_mangle)]
pub extern "C" fn op_check(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer(check_op(text(ip, il), text(op, ol)))
}

/// Check a plan against a project (input) and set it beside the earlier plan (options
/// `{"plan", "earlier"}`).
#[unsafe(no_mangle)]
pub extern "C" fn op_compare(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer(compare_op(text(ip, il), text(op, ol)))
}

/// The workbook of a plan (options: the plan with `"title"`, `"notes"` and `"earlier"`).
#[unsafe(no_mangle)]
pub extern "C" fn op_xlsx(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer_bytes(xlsx_op(text(ip, il), text(op, ol)))
}

/// The project as DIMACS WCNF.
#[unsafe(no_mangle)]
pub extern "C" fn op_wcnf(ip: *const u8, il: usize, _op: *const u8, _ol: usize) -> u64 {
    answer_bytes(wcnf_op(text(ip, il)))
}

/// The exam week of a project (input), options `{"plan", "days", "periods", ...}` (with
/// `"grades"`, the whole school's).
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_draft(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer(exam_draft_op(text(ip, il), text(op, ol)))
}

/// The exam week of a list of students (input: file bytes), options `{"common", "days", ...}`.
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_roster(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer(exam_roster_op(slice(ip, il), text(op, ol)))
}

/// One exam week of several (input: their list), options `{"shared": [names]}`.
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_merge(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer(exam_merge_op(text(ip, il), text(op, ol)))
}

/// Exams with their takers and the reasons before solving.
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_bound(ip: *const u8, il: usize, _op: *const u8, _ol: usize) -> u64 {
    answer(exam_bound_op(text(ip, il)))
}

/// Solve an exam week (input) with options `{"seconds", "polls", "start"}`.
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_solve(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let mut last = f64::NEG_INFINITY;
    let mut now = host_now;
    let mut progress = |s: &str| {
        let t = host_now();
        if t - last >= 250.0 {
            last = t;
            host_progress(s);
        }
    };
    answer(exam_solve_op(text(ip, il), text(op, ol), &mut now, &mut progress))
}

/// Check a timetable (options) against an exam week (input).
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_check(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer(exam_check_op(text(ip, il), text(op, ol)))
}

/// The exam workbook (options: the timetable with `"title"` and `"notes"`).
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_xlsx(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer_bytes(exam_xlsx_op(text(ip, il), text(op, ol)))
}

/// The proctoring workbook (options: the timetable with `"title"` and `"first_day"`).
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_proctor(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer_bytes(exam_proctor_op(text(ip, il), text(op, ol)))
}

/// The seat charts of a seating (options: the timetable with `"seating"` and `"columns"`).
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_seatmap(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer_bytes(exam_seatmap_op(text(ip, il), text(op, ol)))
}

/// Every student's slip (options: the timetable, with `"seating"` or without).
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_slips(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer_bytes(exam_slips_op(text(ip, il), text(op, ol)))
}

/// Seat an exam week (input) in its rooms, options `{"timetable", "rooms", "mode", ...}`.
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_rooms(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let mut last = f64::NEG_INFINITY;
    let mut now = host_now;
    let mut progress = |s: &str| {
        let t = host_now();
        if t - last >= 250.0 {
            last = t;
            host_progress(s);
        }
    };
    answer(exam_rooms_op(text(ip, il), text(op, ol), &mut now, &mut progress))
}

/// Check a seating with its timetable (options) against an exam week (input).
#[unsafe(no_mangle)]
pub extern "C" fn op_exam_rooms_check(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer(exam_rooms_check_op(text(ip, il), text(op, ol)))
}
