//! Exports for bench.mjs: `alloc`, `solve_cnf`, `maxsat_wcnf`, `result_ptr`, `result_len`.
#![allow(unsafe_code)]

use satkit::maxsat::{self, Hooks, Options};
use satkit::{Solver, Status, dimacs};

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    /// Milliseconds from the host (performance.now()).
    fn now_ms() -> f64;
}

static mut RESULT: Vec<u8> = Vec::new();

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

fn input(ptr: *mut u8, len: usize) -> Vec<u8> {
    unsafe { Vec::from_raw_parts(ptr, len, len) }
}

fn set_result(s: String) {
    unsafe { RESULT = s.into_bytes() };
}

#[unsafe(no_mangle)]
pub extern "C" fn result_ptr() -> *const u8 {
    unsafe { (*std::ptr::addr_of!(RESULT)).as_ptr() }
}

#[unsafe(no_mangle)]
pub extern "C" fn result_len() -> usize {
    unsafe { (*std::ptr::addr_of!(RESULT)).len() }
}

/// 10 SAT, 20 UNSAT, 0 unknown, -1 parse error. Result text: "conflicts model_ok".
#[unsafe(no_mangle)]
pub extern "C" fn solve_cnf(ptr: *mut u8, len: usize) -> i32 {
    let bytes = input(ptr, len);
    let Ok(cnf) = dimacs::parse_cnf(&bytes) else { return -1 };
    let mut s = Solver::new();
    cnf.load_into(&mut s);
    let st = s.solve();
    let ok = st != Status::Sat || cnf.first_falsified(s.model()).is_none();
    set_result(format!("{} {}", s.stats().conflicts, ok));
    match st {
        Status::Sat => 10,
        Status::Unsat => 20,
        Status::Unknown => 0,
    }
}

/// Weighted MaxSAT with a time limit in ms. Returns the cost (-1 none). Result text:
/// "outcome cost violated".
#[unsafe(no_mangle)]
pub extern "C" fn maxsat_wcnf(ptr: *mut u8, len: usize, limit_ms: f64) -> f64 {
    let bytes = input(ptr, len);
    let Ok(w) = dimacs::parse_wcnf(&bytes) else { return -1.0 };
    let t0 = unsafe { now_ms() };
    let mut stop = || unsafe { now_ms() } - t0 >= limit_ms;
    let r = maxsat::solve(&w, &Options::default(), &mut Hooks { terminate: Some(&mut stop), improved: None });
    set_result(format!("{:?} {:?} {}", r.outcome, r.cost, r.violated.len()));
    r.cost.map_or(-1.0, |c| c as f64)
}
