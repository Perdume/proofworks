//! DRAT proof output.
//!
//! A [`Solver`](crate::Solver) with a proof sink reports every clause it learns and every
//! clause it deletes. Written as DRAT (text or binary) the log certifies an UNSAT answer:
//! `drat-trim formula.cnf proof.drat` (or [`check_drat`](crate::check_drat)) replays it and
//! must reach the empty clause. Every learned clause is a RUP lemma (reverse unit propagation),
//! so a plain RUP checker is enough.

use alloc::vec::Vec;

use crate::lit::Lit;

/// Receives the solver's proof steps.
pub trait ProofSink {
    /// A clause the solver derived (a RUP lemma). The empty slice is the empty clause.
    fn add(&mut self, clause: &[Lit]);
    /// A clause the solver no longer uses.
    fn delete(&mut self, clause: &[Lit]);
}

/// DRAT encoding: text (`1 -2 0`, `d 1 -2 0`) or binary (`a`/`d` + variable-length literals).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DratFormat {
    /// One clause per line, deletions prefixed by `d`.
    Text,
    /// drat-trim's binary format: `0x61` (add) or `0x64` (delete), each literal as
    /// `2*var + negated` in 7-bit groups (high bit = more), then a zero byte.
    Binary,
}

/// Append one proof step to `out`.
pub fn encode_step(format: DratFormat, delete: bool, clause: &[Lit], out: &mut Vec<u8>) {
    match format {
        DratFormat::Text => {
            if delete {
                out.extend_from_slice(b"d ");
            }
            for &l in clause {
                push_int(out, l.to_dimacs() as i64);
                out.push(b' ');
            }
            out.extend_from_slice(b"0\n");
        }
        DratFormat::Binary => {
            out.push(if delete { b'd' } else { b'a' });
            for &l in clause {
                // drat-trim: 2 * |lit| + (lit < 0), with 1-based variables.
                let mut u = 2 * (l.var().to_dimacs() as u64) + l.is_negative() as u64;
                while u > 127 {
                    out.push((u as u8 & 0x7f) | 0x80);
                    u >>= 7;
                }
                out.push(u as u8);
            }
            out.push(0);
        }
    }
}

pub(crate) fn push_int(out: &mut Vec<u8>, n: i64) {
    if n < 0 {
        out.push(b'-');
    }
    let mut v = n.unsigned_abs();
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend_from_slice(&buf[i..]);
}

/// A proof kept in memory: the DRAT bytes.
#[derive(Clone, Debug)]
pub struct DratBuffer {
    /// Encoding used for every step.
    pub format: DratFormat,
    /// The proof so far.
    pub bytes: Vec<u8>,
    /// Number of added clauses.
    pub added: u64,
    /// Number of deleted clauses.
    pub deleted: u64,
}

impl DratBuffer {
    /// An empty proof in `format`.
    pub fn new(format: DratFormat) -> Self {
        DratBuffer { format, bytes: Vec::new(), added: 0, deleted: 0 }
    }
}

impl ProofSink for DratBuffer {
    fn add(&mut self, clause: &[Lit]) {
        self.added += 1;
        encode_step(self.format, false, clause, &mut self.bytes);
    }
    fn delete(&mut self, clause: &[Lit]) {
        self.deleted += 1;
        encode_step(self.format, true, clause, &mut self.bytes);
    }
}

/// Parse a DRAT proof, text or binary (detected like drat-trim: a binary proof starts with
/// `a` or `d` followed by a byte that is not a space). Calls `step(delete, clause)` for each
/// step. Errors carry the byte offset.
pub fn parse_drat(bytes: &[u8], mut step: impl FnMut(bool, &[Lit])) -> Result<(), (usize, &'static str)> {
    let binary = is_binary_drat(bytes);
    let mut clause: Vec<Lit> = Vec::new();
    let mut i = 0usize;
    if binary {
        while i < bytes.len() {
            let delete = match bytes[i] {
                b'a' => false,
                b'd' => true,
                _ => return Err((i, "binary DRAT step must start with 'a' or 'd'")),
            };
            i += 1;
            clause.clear();
            loop {
                let mut u: u64 = 0;
                let mut shift = 0u32;
                loop {
                    let Some(&b) = bytes.get(i) else { return Err((i, "binary DRAT ends inside a clause")) };
                    i += 1;
                    if shift > 35 {
                        return Err((i, "binary DRAT literal too large"));
                    }
                    u |= ((b & 0x7f) as u64) << shift;
                    shift += 7;
                    if b & 0x80 == 0 {
                        break;
                    }
                }
                if u == 0 {
                    break;
                }
                let var = u >> 1;
                if var == 0 || var > crate::lit::MAX_VAR as u64 {
                    return Err((i, "binary DRAT literal out of range"));
                }
                clause.push(crate::lit::Var(var as u32 - 1).lit(u & 1 == 0));
            }
            step(delete, &clause);
        }
    } else {
        let mut delete = false;
        let mut in_clause = false;
        while i < bytes.len() {
            let b = bytes[i];
            match b {
                b' ' | b'\t' | b'\n' | b'\r' => i += 1,
                b'c' if !in_clause => {
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                }
                b'd' if !in_clause => {
                    delete = true;
                    in_clause = true;
                    i += 1;
                }
                b'-' | b'0'..=b'9' => {
                    let start = i;
                    let neg = b == b'-';
                    if neg {
                        i += 1;
                    }
                    let mut v: u64 = 0;
                    let digits = i;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        v = v * 10 + (bytes[i] - b'0') as u64;
                        if v > crate::lit::MAX_VAR as u64 {
                            return Err((start, "DRAT literal out of range"));
                        }
                        i += 1;
                    }
                    if i == digits {
                        return Err((start, "'-' without digits"));
                    }
                    if v == 0 {
                        step(delete, &clause);
                        clause.clear();
                        delete = false;
                        in_clause = false;
                    } else {
                        in_clause = true;
                        clause.push(crate::lit::Var(v as u32 - 1).lit(!neg));
                    }
                }
                _ => return Err((i, "unexpected byte in text DRAT")),
            }
        }
        if in_clause {
            return Err((bytes.len(), "text DRAT ends inside a clause"));
        }
    }
    Ok(())
}

/// Binary or text? Binary when the proof starts with `a`, with `d` not followed by a space,
/// or has a byte among its first 64 that text DRAT never contains. A leading `c` (comment)
/// means text.
pub fn is_binary_drat(bytes: &[u8]) -> bool {
    match bytes.first() {
        None | Some(b'c') => return false,
        Some(b'a') => return true,
        Some(b'd') if bytes.get(1).is_some_and(|&c| c != b' ') => return true,
        _ => {}
    }
    bytes.iter().take(64).any(|&b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'-' | b'0'..=b'9' | b'd'))
}
