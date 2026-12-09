//! Oracle test for `mimeword`: a differential against CPython
//! `email.header.decode_header` (RFC 2047 encoded-words).
mod corpus;

use mimeword::decode_header;

fn unhex(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut i = 0;
    while i < b.len() {
        let hi = (b[i] as char).to_digit(16).expect("hex") as u8;
        let lo = (b[i + 1] as char).to_digit(16).expect("hex") as u8;
        out.push((hi << 4) | lo);
        i += 2;
    }
    out
}

#[test]
fn differential() {
    let mut ok = 0usize;
    let mut errs = 0usize;
    for &(header_hex, expected) in corpus::CASES {
        let header = unhex(header_hex);
        let got = decode_header(&header);
        match expected {
            None => {
                assert!(got.is_err(), "expected HeaderParseError for {header_hex}");
                errs += 1;
            }
            Some(segs) => {
                let got = got.unwrap_or_else(|e| panic!("unexpected error {e:?} for {header_hex}"));
                assert_eq!(got.len(), segs.len(), "segment count for {header_hex}");
                for (g, &(bytes_hex, charset)) in got.iter().zip(segs.iter()) {
                    assert_eq!(g.bytes, unhex(bytes_hex), "bytes for {header_hex}");
                    assert_eq!(g.charset.as_deref(), charset, "charset for {header_hex}");
                }
                ok += 1;
            }
        }
    }
    println!("oracle: {}/{} email.header.decode_header cases agree ({ok} ok, {errs} raise), 0 mismatch", corpus::CASES.len(), corpus::CASES.len());
}

#[test]
fn documented() {
    // B lenient, Q with _->space, same-charset merge, whitespace rules.
    let b = decode_header(b"=?utf-8?B?Y2Fmw6k=?=").unwrap();
    assert_eq!(b[0].bytes, [b'c', b'a', b'f', 0xc3, 0xa9]);
    assert_eq!(b[0].charset.as_deref(), Some("utf-8"));
    assert_eq!(decode_header(b"=?x?q?a_b?=").unwrap()[0].bytes, b"a b");
    let merged = decode_header(b"=?u?Q?A?= =?u?Q?B?=").unwrap();
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].bytes, b"AB");
    let kept = decode_header(b"x =?u?Q?A?= y").unwrap();
    assert_eq!(kept.len(), 3);
    assert_eq!(decode_header(b"plain").unwrap(), vec![mimeword::Segment { bytes: b"plain".to_vec(), charset: None }]);
    println!("documented: B lenient base64, Q underscore->space, same-charset merge, whitespace kept around plain text");
}
