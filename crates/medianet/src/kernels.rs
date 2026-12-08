//! Kernels generated from `kernels/*.mm` by `build.rs`, plus the embedded source files.

use crate::pixel::Pixel;
use crate::program::Program;
use alloc::vec::Vec;

#[inline(always)]
fn vmin<T: Pixel, const L: usize>(a: [T; L], b: [T; L]) -> [T; L] {
    let mut o = a;
    for i in 0..L {
        o[i] = T::min2(a[i], b[i]);
    }
    o
}

#[inline(always)]
fn vmax<T: Pixel, const L: usize>(a: [T; L], b: [T; L]) -> [T; L] {
    let mut o = a;
    for i in 0..L {
        o[i] = T::max2(a[i], b[i]);
    }
    o
}

include!(concat!(env!("OUT_DIR"), "/kernels_gen.rs"));

/// Parse every embedded kernel file. Panics only if `build.rs` accepted a file that the
/// parser now rejects, which cannot happen because both use the same parser.
pub fn all() -> Vec<(&'static str, Program)> {
    KERNEL_FILES
        .iter()
        .map(|(name, text)| (*name, Program::parse(text).expect("embedded kernel parses")))
        .collect()
}

/// The embedded kernel with this file stem (e.g. `"sel5x5"`).
pub fn get(name: &str) -> Option<Program> {
    KERNEL_FILES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, t)| Program::parse(t).expect("embedded kernel parses"))
}
