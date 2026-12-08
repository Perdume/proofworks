//! 0-1 principle verifier.
//!
//! A min/max program commutes with every monotone map, so it returns rank `r` of its
//! inputs for all inputs (any totally ordered type) iff it does so for all 0-1 inputs.
//! With the `cols` precondition the same holds for 0-1 inputs whose columns are sorted:
//! thresholding a sorted column keeps it sorted. The verifier therefore enumerates every
//! admissible 0-1 vector, 64 at a time in the bits of a `u64` (min = AND, max = OR), and
//! compares each output with the rank it must hold. It is exhaustive, not sampled.

use crate::program::{Pre, Program};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// Largest input count verified exhaustively without a precondition (2^32 vectors).
pub const MAX_PLAIN_INPUTS: u32 = 32;
/// Largest number of admissible vectors under a `cols` precondition.
pub const MAX_COL_STATES: u64 = 1 << 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counterexample {
    /// The 0-1 input vector that fails.
    pub input: Vec<u8>,
    /// Index into `Program::outputs` of the wrong output.
    pub output: usize,
    pub got: u8,
    pub want: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Number of admissible 0-1 input vectors checked.
    pub vectors: u64,
    /// Live min/max operations, recounted from the program.
    pub live_ops: u32,
    /// First failing vector, if any.
    pub counterexample: Option<Counterexample>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.counterexample.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerifyError {
    /// The admissible input space is too large to enumerate.
    TooLarge,
    /// The program failed its structural check.
    Malformed(alloc::string::String),
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VerifyError::TooLarge => write!(f, "input space too large for exhaustive 0-1 verification"),
            VerifyError::Malformed(m) => write!(f, "malformed program: {m}"),
        }
    }
}

/// Compact instruction stream with dead halves removed.
struct Compiled {
    ops: Vec<(u32, u32, u32, u32)>, // a, b, min_dst or NONE, max_dst or NONE
    regs: usize,
    outputs: Vec<u32>,
    ranks: Vec<u32>,
}
const NONE: u32 = u32::MAX;

fn compile(p: &Program) -> Compiled {
    let q = p.without_dead_ops();
    Compiled {
        ops: q.instrs.iter().map(|i| (i.a, i.b, i.min_dst.unwrap_or(NONE), i.max_dst.unwrap_or(NONE))).collect(),
        regs: q.registers() as usize,
        outputs: q.outputs.clone(),
        ranks: q.output_ranks(),
    }
}

#[inline]
fn run(c: &Compiled, r: &mut [u64]) {
    for &(a, b, mn, mx) in &c.ops {
        let (x, y) = (r[a as usize], r[b as usize]);
        if mn != NONE {
            r[mn as usize] = x & y;
        }
        if mx != NONE {
            r[mx as usize] = x | y;
        }
    }
}

/// Verify `p` against its spec on every admissible 0-1 input.
pub fn verify(p: &Program) -> Result<Report, VerifyError> {
    p.check().map_err(VerifyError::Malformed)?;
    match p.pre {
        Pre::None => verify_plain(p),
        Pre::Cols { cols, height } => verify_cols(p, cols, height),
    }
}

fn verify_plain(p: &Program) -> Result<Report, VerifyError> {
    let n = p.n;
    if n > MAX_PLAIN_INPUTS {
        return Err(VerifyError::TooLarge);
    }
    let c = compile(p);
    let low = n.min(6);
    let lanes: u64 = 1 << low;
    let valid: u64 = if lanes == 64 { !0 } else { (1u64 << lanes) - 1 };
    // ge[k] = lanes whose low-bit weight is >= k
    let mut ge = [0u64; 8];
    for (k, g) in ge.iter_mut().enumerate() {
        for j in 0..lanes {
            if (j.count_ones() as usize) >= k {
                *g |= 1 << j;
            }
        }
        *g &= valid;
    }
    let mut lane_word = [0u64; 6];
    for (i, w) in lane_word.iter_mut().enumerate().take(low as usize) {
        for j in 0..lanes {
            if (j >> i) & 1 == 1 {
                *w |= 1 << j;
            }
        }
    }
    let mut r = vec![0u64; c.regs];
    let high = n - low;
    for hb in 0u64..(1u64 << high) {
        r[..low as usize].copy_from_slice(&lane_word[..low as usize]);
        for t in 0..high {
            r[(low + t) as usize] = if (hb >> t) & 1 == 1 { !0 } else { 0 };
        }
        let w_hi = hb.count_ones() as i64;
        run(&c, &mut r);
        for (oi, (&o, &rank)) in c.outputs.iter().zip(&c.ranks).enumerate() {
            // rank-r output is 1 iff weight >= n - r
            let need = n as i64 - rank as i64 - w_hi;
            let want = if need <= 0 {
                valid
            } else if need > low as i64 {
                0
            } else {
                ge[need as usize]
            };
            let bad = (r[o as usize] ^ want) & valid;
            if bad != 0 {
                let lane = bad.trailing_zeros() as u64;
                let mut input = Vec::with_capacity(n as usize);
                for i in 0..low {
                    input.push(((lane >> i) & 1) as u8);
                }
                for t in 0..high {
                    input.push(((hb >> t) & 1) as u8);
                }
                return Ok(Report {
                    vectors: hb << low,
                    live_ops: p.live_ops(),
                    counterexample: Some(Counterexample {
                        input,
                        output: oi,
                        got: ((r[o as usize] >> lane) & 1) as u8,
                        want: ((want >> lane) & 1) as u8,
                    }),
                });
            }
        }
    }
    Ok(Report { vectors: 1u64 << n, live_ops: p.live_ops(), counterexample: None })
}

fn verify_cols(p: &Program, cols: u32, height: u32) -> Result<Report, VerifyError> {
    let n = p.n as usize;
    let (cols, h) = (cols as usize, height as usize);
    let mut total: u64 = 1;
    for _ in 0..cols {
        total = total.checked_mul(h as u64 + 1).ok_or(VerifyError::TooLarge)?;
        if total > MAX_COL_STATES {
            return Err(VerifyError::TooLarge);
        }
    }
    let c = compile(p);
    let mut r = vec![0u64; c.regs];
    let mut inputs = vec![0u64; n];
    let mut want = vec![0u64; c.outputs.len()];
    // state digit s_c = number of ones in column c; ones occupy the top s_c rows
    let mut digits = vec![0usize; cols];
    let mut done: u64 = 0;
    while done < total {
        let batch = (total - done).min(64) as usize;
        inputs.iter_mut().for_each(|w| *w = 0);
        want.iter_mut().for_each(|w| *w = 0);
        for lane in 0..batch {
            let mut weight = 0usize;
            for (col, &s) in digits.iter().enumerate() {
                for j in h - s..h {
                    inputs[col * h + j] |= 1 << lane;
                }
                weight += s;
            }
            for (k, &rank) in c.ranks.iter().enumerate() {
                if weight + rank as usize >= n {
                    want[k] |= 1 << lane;
                }
            }
            // advance the mixed-radix counter
            for d in digits.iter_mut() {
                *d += 1;
                if *d <= h {
                    break;
                }
                *d = 0;
            }
        }
        let valid: u64 = if batch == 64 { !0 } else { (1u64 << batch) - 1 };
        r[..n].copy_from_slice(&inputs);
        run(&c, &mut r);
        for (oi, &o) in c.outputs.iter().enumerate() {
            let bad = (r[o as usize] ^ want[oi]) & valid;
            if bad != 0 {
                let lane = bad.trailing_zeros();
                return Ok(Report {
                    vectors: done,
                    live_ops: p.live_ops(),
                    counterexample: Some(Counterexample {
                        input: inputs.iter().map(|w| ((w >> lane) & 1) as u8).collect(),
                        output: oi,
                        got: ((r[o as usize] >> lane) & 1) as u8,
                        want: ((want[oi] >> lane) & 1) as u8,
                    }),
                });
            }
        }
        done += batch as u64;
    }
    Ok(Report { vectors: total, live_ops: p.live_ops(), counterexample: None })
}
