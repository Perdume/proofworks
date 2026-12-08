//! Column composition: sort every column of a `k x k` window, then select.
//!
//! If `sort` is a sorting network on `k` inputs (verified with `spec sort`) and `select`
//! returns the median for every input whose `k` columns are sorted (verified with
//! `pre cols k k`), then the composition returns the median of all `k * k` inputs: on any
//! 0-1 input the sorting stage produces sorted columns, and the 0-1 principle lifts this to
//! every ordered type. This is how the 7x7 kernel (2^49 plain inputs, far beyond
//! exhaustive checking) is verified: 2^7 vectors for the sorter and 8^7 for the selector.
//! [`compose_columns`] builds the flat program so the argument can also be cross-checked
//! by brute force where that is feasible (3x3, 5x5).

use crate::program::{Instr, Pre, Program, Spec};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// Flatten "sort each column with `sort`, then run `select`" into one plain program on
/// `k * k` inputs in column-major order.
pub fn compose_columns(sort: &Program, select: &Program) -> Result<Program, String> {
    let k = sort.n;
    if sort.spec != Spec::Sort || sort.pre != Pre::None {
        return Err("first program must be a plain sorting network (spec sort)".into());
    }
    if select.pre != (Pre::Cols { cols: k, height: k }) {
        return Err("second program must have precondition `cols k k`".into());
    }
    let mut next = k * k; // next free register
    let mut instrs = Vec::new();
    let mut sel_inputs = vec![0u32; (k * k) as usize];
    for c in 0..k {
        let mut map: Vec<u32> = (0..sort.registers()).map(|r| if r < k { c * k + r } else { u32::MAX }).collect();
        for ins in &sort.instrs {
            let mut fresh = |r: u32, map: &mut Vec<u32>| {
                if map[r as usize] == u32::MAX {
                    map[r as usize] = next;
                    next += 1;
                }
                map[r as usize]
            };
            let a = map[ins.a as usize];
            let b = map[ins.b as usize];
            let mn = ins.min_dst.map(|d| fresh(d, &mut map));
            let mx = ins.max_dst.map(|d| fresh(d, &mut map));
            instrs.push(Instr { a, b, min_dst: mn, max_dst: mx });
        }
        for (j, &o) in sort.outputs.iter().enumerate() {
            sel_inputs[(c * k) as usize + j] = map[o as usize];
        }
    }
    // rename the selector: its inputs read the sorted registers, writes go to fresh registers
    // (a write to an input register must not clobber a sorted value another input still
    // needs, so every selector register gets its own slot)
    let mut map: Vec<u32> = vec![u32::MAX; select.registers() as usize];
    let mut written = vec![false; select.registers() as usize];
    for ins in &select.instrs {
        let rd = |r: u32, map: &Vec<u32>, written: &Vec<bool>| {
            if written[r as usize] { map[r as usize] } else { sel_inputs[r as usize] }
        };
        let a = rd(ins.a, &map, &written);
        let b = rd(ins.b, &map, &written);
        let mut wr = |d: u32| {
            map[d as usize] = next;
            written[d as usize] = true;
            next += 1;
            next - 1
        };
        let mn = ins.min_dst.map(&mut wr);
        let mx = ins.max_dst.map(&mut wr);
        instrs.push(Instr { a, b, min_dst: mn, max_dst: mx });
    }
    let outputs = select
        .outputs
        .iter()
        .map(|&o| if written[o as usize] { map[o as usize] } else { sel_inputs[o as usize] })
        .collect();
    let p = Program {
        name: alloc::format!("{}+{}", sort.name, select.name),
        n: k * k,
        pre: Pre::None,
        spec: select.spec.clone(),
        instrs,
        outputs,
        claimed_live: None,
        comments: Vec::new(),
    };
    p.check()?;
    Ok(p)
}
