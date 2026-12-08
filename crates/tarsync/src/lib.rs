//! tarsync: a reject-if-ambiguous tar verifier (work in progress).
//!
//! The full design is in `CANDIDATES.md` §2.1. This stub only holds the
//! crate's place in the workspace so the root gate has something to run.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(feature = "std")]
extern crate std;
extern crate alloc;

/// Size of one tar block.
pub const BLOCK: usize = 512;

#[cfg(test)]
mod tests {
    #[test]
    fn block_size() {
        assert_eq!(super::BLOCK, 512);
    }
}
