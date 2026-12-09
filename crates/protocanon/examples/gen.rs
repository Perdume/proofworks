//! Prints differential inputs, one "TYPE HEX" line each:
//!
//!     cargo run --release --example gen -- SEED COUNT MUTATIONS
//!
//! Random message values of every torture type (canonically encoded), then
//! MUTATIONS rounds of the structure-aware mutator applied to each (0: the
//! canonical encodings only). tests/oracle_record.rs regenerates the same
//! inputs from the same arguments.
#[path = "../tests/common/mod.rs"]
mod common;
use common::*;

fn main() {
    let a: Vec<u64> = std::env::args().skip(1).map(|x| x.parse().expect("number")).collect();
    let (seed, count, rounds) = (a.first().copied().unwrap_or(1), a.get(1).copied().unwrap_or(1000), a.get(2).copied().unwrap_or(0));
    let s = schema();
    for (mi, b) in gen_inputs(&s, seed, count, rounds) {
        let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
        println!("{} {hex}", s.messages[mi].name);
    }
}
