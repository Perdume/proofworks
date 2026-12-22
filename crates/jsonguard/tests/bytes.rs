//! The step before JSON: how each reader turns a document's bytes into text.
//! A byte order mark, UTF-16 and UTF-32, bytes that are not UTF-8 and data
//! after the value are read by some readers and refused, or read otherwise, by
//! others (GAPS.md G29).
//!
//! `tests/data/bytes-record.tsv` is what eight ways of reading JSON in Go,
//! Python and Node did with the documents of research/round17/json/bytes
//! (`cases.py`; the probes and `compare.py` next to it write the record, and
//! `make verify-full` runs them again and compares). Two readers read a
//! document alike when their columns are equal; a refusal is one answer, as in
//! tests/oracle.rs.

use jsonguard::{hazards, Hazard};

const RECORD: &str = include_str!("data/bytes-record.tsv");

/// The readers of the record, in its order.
const READERS: [&str; 8] = ["go-unmarshal", "go-decoder", "py-bytes", "py-text", "node-text", "node-fatal", "node-fetch", "node-require"];

/// Every document of the record, in its order, with the hazards `hazards()`
/// reports for it.
const CASES: &[(&str, &[Hazard])] = &[
    ("plain", &[]),
    ("plain_ws", &[]),
    ("ufeff_in_string", &[]),
    ("ls_in_string", &[]),
    ("nul_in_string", &[]),
    ("nbsp_as_ws", &[]),
    ("utf8_bom", &[Hazard::ByteOrderMark]),
    ("bom_then_ws", &[Hazard::ByteOrderMark]),
    ("bom_scalar", &[Hazard::ByteOrderMark]),
    // Python reads the integer exactly and Node rounds it; Go refuses the document.
    ("bom_unsafe_int", &[Hazard::UnsafeInteger, Hazard::ByteOrderMark]),
    ("bom_nan", &[Hazard::NanInfinityLiteral, Hazard::ByteOrderMark]),
    // Only fetch's Response.json() drops two marks, and none drops three.
    ("bom_twice", &[Hazard::ByteOrderMark]),
    ("bom_thrice", &[]),
    ("bom_only", &[]),
    ("bom_broken", &[]),
    ("ws_then_bom", &[]),
    ("bom_inside_ws", &[]),
    ("bom_at_end", &[]),
    ("utf16le_bom", &[Hazard::Utf16OrUtf32]),
    ("utf16be_bom", &[Hazard::Utf16OrUtf32]),
    ("utf16le", &[Hazard::Utf16OrUtf32]),
    ("utf16be", &[Hazard::Utf16OrUtf32]),
    ("utf32le_bom", &[Hazard::Utf16OrUtf32]),
    ("utf32be_bom", &[Hazard::Utf16OrUtf32]),
    ("utf32le", &[Hazard::Utf16OrUtf32]),
    ("utf32be", &[Hazard::Utf16OrUtf32]),
    ("utf16le_non_ascii", &[Hazard::Utf16OrUtf32]),
    ("utf16le_lone_surrogate", &[Hazard::Utf16OrUtf32]),
    // An odd number of bytes is not UTF-16 to Python either.
    ("utf16le_odd_length", &[]),
    // "1" in UTF-16: Go's Decoder reads the 1 of the bytes too.
    ("utf16le_two_bytes", &[Hazard::Utf16OrUtf32]),
    ("utf16le_broken", &[]),
    ("ff_in_string", &[]),
    ("ff_in_key", &[]),
    ("continuation_in_string", &[]),
    ("latin1_in_string", &[]),
    ("overlong_c0", &[]),
    ("overlong_e0", &[]),
    ("f5_lead", &[]),
    ("above_10ffff", &[]),
    ("cut_1_of_2", &[]),
    ("cut_2_of_3", &[]),
    ("cut_2_of_4", &[]),
    ("cut_3_of_4", &[]),
    ("cut_then_char", &[]),
    ("cut_in_key", &[]),
    ("surrogate_high", &[]),
    ("surrogate_low", &[]),
    ("surrogate_pair", &[]),
    ("surrogate_cut", &[]),
    ("surrogate_and_ff", &[]),
    ("unsafe_int_and_ff", &[Hazard::UnsafeInteger]),
    ("cut_at_end", &[]),
    ("ff_as_ws", &[]),
    ("ff_in_number", &[]),
    ("surrogate_as_ws", &[]),
    ("trailing_letter", &[]),
    ("two_values", &[]),
    ("two_lines", &[]),
    ("extra_bracket", &[]),
    ("trailing_comma", &[]),
    ("trailing_ff", &[]),
    ("trailing_nul", &[]),
    ("number_then_letters", &[]),
    ("leading_zero", &[]),
    // The scanner takes "1.5.3" for one number token, and one too large for f64.
    ("two_dots", &[Hazard::Overflow]),
    ("literal_then_letter", &[]),
    ("string_then_string", &[]),
    ("dot_then_letter", &[]),
    ("broken_then_more", &[]),
    ("trailing_ws", &[]),
];

/// Documents the readers read differently that `hazards()` does not flag yet:
/// what is left of GAPS.md G29. A document leaves this list when the detector
/// learns what parts the readers.
const NOT_FLAGGED_YET: &[&str] = &[
    // Bytes in a string that are not UTF-8: Go and Node put U+FFFD in their
    // place, Python and a fatal TextDecoder refuse the document.
    "ff_in_string",
    "ff_in_key",
    "continuation_in_string",
    "latin1_in_string",
    "overlong_c0",
    "overlong_e0",
    "f5_lead",
    "above_10ffff",
    "cut_1_of_2",
    "surrogate_cut",
    "surrogate_and_ff",
    // A sequence cut short: Go writes one U+FFFD a byte, Node one a sequence.
    "cut_2_of_3",
    "cut_2_of_4",
    "cut_3_of_4",
    "cut_then_char",
    "cut_in_key",
    // A surrogate in UTF-8 form (CESU-8): Python reads the surrogate.
    "surrogate_high",
    "surrogate_low",
    "surrogate_pair",
    // More input after the value: one Decode call of Go's json.Decoder reads
    // the first value and leaves the rest.
    "bom_at_end",
    "trailing_letter",
    "two_values",
    "two_lines",
    "extra_bracket",
    "trailing_comma",
    "trailing_ff",
    "trailing_nul",
    "number_then_letters",
    "leading_zero",
    "literal_then_letter",
    "string_then_string",
];

struct Row {
    name: &'static str,
    doc: Vec<u8>,
    cells: Vec<&'static str>,
}

impl Row {
    /// The readers do not all read the document alike.
    fn parted(&self) -> bool {
        self.cells.iter().any(|cell| *cell != self.cells[0])
    }
}

fn unhex(hex: &str) -> Vec<u8> {
    assert!(hex.len() % 2 == 0, "odd-length hex {hex}");
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or_else(|_| panic!("not hex: {hex}"))).collect()
}

fn record() -> Vec<Row> {
    let mut lines = RECORD.lines().filter(|line| !line.starts_with('#'));
    let header: Vec<&str> = lines.next().expect("a header").split('\t').collect();
    assert_eq!(header[..2], ["name", "hex"]);
    assert_eq!(header[2..], READERS, "the readers of the record");
    lines
        .map(|line| {
            let fields: Vec<&'static str> = line.split('\t').collect();
            assert_eq!(fields.len(), 2 + READERS.len(), "{line}");
            Row { name: fields[0], doc: unhex(fields[1]), cells: fields[2..].to_vec() }
        })
        .collect()
}

#[test]
fn cases_are_the_recorded_documents() {
    let rows = record();
    let names: Vec<&str> = rows.iter().map(|row| row.name).collect();
    let cases: Vec<&str> = CASES.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, cases, "CASES lists the documents of the record, in its order");
    for name in NOT_FLAGGED_YET {
        assert!(names.contains(name), "{name} is not in the record");
        assert_eq!(NOT_FLAGGED_YET.iter().filter(|n| *n == name).count(), 1, "{name} twice");
    }
    for row in &rows {
        for cell in &row.cells {
            assert!(!cell.is_empty() && !cell.contains(char::is_control), "{}: {cell:?}", row.name);
        }
    }
}

#[test]
fn detector_reports_the_listed_hazards() {
    for (row, (name, want)) in record().iter().zip(CASES) {
        assert_eq!(hazards(&row.doc), want.to_vec(), "hazards for {name}");
    }
}

/// A document carries a hazard exactly when the readers part on it, but for
/// those still in [`NOT_FLAGGED_YET`].
#[test]
fn a_document_is_flagged_exactly_when_the_readers_part() {
    let (mut parted, mut alike) = (0, 0);
    for row in record() {
        let flagged = !hazards(&row.doc).is_empty();
        if NOT_FLAGGED_YET.contains(&row.name) {
            assert!(row.parted(), "{}: the readers agree on it; take it off NOT_FLAGGED_YET", row.name);
            assert!(!flagged, "{}: now flagged; take it off NOT_FLAGGED_YET", row.name);
        } else {
            assert_eq!(flagged, row.parted(), "{}: flagged {flagged}, readers {:?}", row.name, row.cells);
        }
        if row.parted() {
            parted += 1;
        } else {
            alike += 1;
        }
    }
    println!(
        "bytes: hazards() flags {} of the {parted} recorded documents that {} readers read differently and none of the {alike} they read alike ({} not flagged yet, GAPS.md G29)",
        parted - NOT_FLAGGED_YET.len(),
        READERS.len(),
        NOT_FLAGGED_YET.len()
    );
}

/// UTF-16 is flagged where Python reads the text, and Python refuses more
/// than the scanner does: an integer of more than 4,300 digits
/// (`sys.get_int_max_str_digits()`). How deep it nests is no reason to leave
/// it out: past `NESTING_ALL_READ` CPython 3.13 refuses the text and CPython
/// 3.14 reads it. What the text holds is not reported, as only Python reads
/// it.
#[test]
fn utf16_is_flagged_where_python_reads_it() {
    let utf16 = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let digits = "1".repeat(4_300);
    assert_eq!(hazards(&utf16(&digits)), [Hazard::Utf16OrUtf32]);
    assert_eq!(hazards(&utf16(&format!("-{digits}"))), [Hazard::Utf16OrUtf32]);
    assert_eq!(hazards(&utf16(&format!("{digits}1"))), []);
    assert_eq!(hazards(&utf16(&format!("-{digits}1"))), []);
    assert_eq!(hazards(&utf16(&format!("{digits}1.0"))), [Hazard::Utf16OrUtf32]);
    let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    assert_eq!(hazards(&utf16(&nested(jsonguard::NESTING_ALL_READ))), [Hazard::Utf16OrUtf32]);
    assert_eq!(hazards(&utf16(&nested(jsonguard::NESTING_ALL_READ + 1))), [Hazard::Utf16OrUtf32]);
    assert_eq!(jsonguard::nesting(&utf16(&nested(jsonguard::NESTING_ALL_READ + 1))), jsonguard::NESTING_ALL_READ + 1);
    assert_eq!(hazards(&utf16("[9007199254740993, NaN, \"\\ud800\"]")), [Hazard::Utf16OrUtf32]);
    // A byte order mark after the first is U+FEFF, which Python refuses.
    assert_eq!(hazards(&[b"\xff\xfe".as_slice(), &utf16("\u{feff}1")].concat()), []);
    assert_eq!(hazards(&[b"\xff\xfe".as_slice(), &utf16("1")].concat()), [Hazard::Utf16OrUtf32]);
}

/// A byte order mark parts the readers only where one of them reads what
/// follows it: Node any JSON (a byte that is not UTF-8 is U+FFFD to it),
/// Python, after one mark, JSON and `NaN` in bytes it can decode, with no
/// integer of more than 4,300 digits. What none of them reads has no
/// `ByteOrderMark`, though `NaN` in it is found as in any document.
#[test]
fn a_mark_is_flagged_where_somebody_reads_what_follows() {
    let bom = |marks: usize, doc: &[u8]| [&b"\xef\xbb\xbf".repeat(marks), doc].concat();
    let flagged = |doc: &[u8]| hazards(doc).contains(&Hazard::ByteOrderMark);
    let long = "1".repeat(4_301);
    // Node reads these, whatever Python does.
    for doc in [&b"[\"\xff\"]"[..], b"[\"\xed\xa0\x80\"]", b"[\"\xe2\x82\"]", long.as_bytes()] {
        assert!(flagged(&bom(1, doc)) && flagged(&bom(2, doc)), "{doc:.40?}");
    }
    // Python alone reads NaN, and in UTF-8 form it takes a surrogate too.
    for doc in [&b"[NaN]"[..], "[NaN,\"\u{e9}\u{1f600}\"]".as_bytes(), b"[NaN,\"\xed\xa0\x80\"]", b"[NaN,\"\xed\xb0\x80\"]"] {
        assert_eq!(hazards(&bom(1, doc)), [Hazard::NanInfinityLiteral, Hazard::ByteOrderMark], "{doc:?}");
        // Only fetch in Node drops two marks, and it refuses NaN.
        assert_eq!(hazards(&bom(2, doc)), [Hazard::NanInfinityLiteral], "{doc:?}");
    }
    // NaN with something Python refuses: nobody reads it.
    let integer = format!("[NaN,{long}]");
    for doc in [&b"[NaN,\"\xff\"]"[..], b"[NaN,\"\xc0\x80\"]", b"[NaN,\"\xe2\x82\"]", b"[NaN,\"\xf4\x90\x80\x80\"]", b"{\"\xe9\":NaN}", integer.as_bytes()] {
        assert!(!flagged(&bom(1, doc)), "{doc:.40?}");
    }
}
