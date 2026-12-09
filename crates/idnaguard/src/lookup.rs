//! Lookups into the generated range tables.

/// Value of a run-length table: `starts` is sorted, starts at 0, and
/// `values[i]` holds for `starts[i] ..< starts[i + 1]`.
#[inline]
pub(crate) fn range_value(starts: &[u32], values: &[u8], cp: u32) -> u8 {
    let i = starts.partition_point(|&s| s <= cp);
    values[i - 1]
}

/// Membership in a boundary list: `cp` is in the set iff an odd number of
/// boundaries are `<= cp`.
#[inline]
pub(crate) fn in_set(bounds: &[u32], cp: u32) -> bool {
    bounds.partition_point(|&s| s <= cp) & 1 == 1
}

/// Slice of a string pool addressed by byte offset and byte length.
#[inline]
pub(crate) fn pool_str(pool: &'static str, off: usize, len: usize) -> &'static str {
    &pool[off..off + len]
}
