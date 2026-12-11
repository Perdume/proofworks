//! The step before JSON: how a reader turns the bytes of a document into the
//! text its parser reads. Measured with eight ways of reading JSON in Go,
//! Python and Node (research/round17/json/bytes, recorded in
//! `tests/data/bytes-record.tsv`).

/// The UTF-8 byte order mark.
pub(crate) const BOM: &[u8] = b"\xef\xbb\xbf";

/// How many byte order marks at the front of `doc` some reader drops: one for
/// Python's `json.loads` of the bytes (it decodes them as `utf-8-sig`), a
/// `TextDecoder` and Node's `require()`, two for `Response.json()` (undici
/// drops one itself and decodes the rest with a `TextDecoder`, which drops
/// the next). A third is left for the parser, which refuses it.
pub(crate) fn leading_boms(doc: &[u8]) -> usize {
    let mut boms = 0;
    while boms < 2 && doc[boms * BOM.len()..].starts_with(BOM) {
        boms += 1;
    }
    boms
}
