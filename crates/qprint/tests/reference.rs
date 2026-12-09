//! Oracle test for `qprint`: a differential against CPython
//! `binascii.b2a_qp` / `a2b_qp` (RFC 2045 §6.7).
mod corpus;

use qprint::{decode, encode};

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
fn encode_differential() {
    for &(inp, def, tabs, hdr, bin) in corpus::ENC {
        let data = unhex(inp);
        assert_eq!(encode(&data, false, true, false), unhex(def), "default enc of {inp}");
        assert_eq!(encode(&data, true, true, false), unhex(tabs), "quotetabs enc of {inp}");
        assert_eq!(encode(&data, false, true, true), unhex(hdr), "header enc of {inp}");
        assert_eq!(encode(&data, false, false, false), unhex(bin), "binary enc of {inp}");
    }
    println!("oracle: {} inputs encode identically to binascii.b2a_qp across 4 flag combos, 0 mismatch", corpus::ENC.len());
}

#[test]
fn decode_differential() {
    for &(inp, dec, dec_hdr) in corpus::DEC {
        let data = unhex(inp);
        assert_eq!(decode(&data, false), unhex(dec), "decode of {inp}");
        assert_eq!(decode(&data, true), unhex(dec_hdr), "decode(header) of {inp}");
    }
    println!("oracle: {} inputs decode identically to binascii.a2b_qp (both header modes), 0 mismatch", corpus::DEC.len());
}

#[test]
fn documented() {
    use qprint::{decode_default, encode_default};
    assert_eq!(encode_default(b"end "), b"end=20"); // trailing ws encoded
    assert_eq!(encode_default(b"."), b"=2E"); // dot line
    assert_eq!(encode_default(b"a\r\nb"), b"a\r\nb"); // CRLF preserved
    assert_eq!(encode(b"a\nb", false, false, false), b"a=0Ab"); // binary mode
    assert_eq!(encode(b"a b", false, true, true), b"a_b"); // header space -> _
    assert_eq!(decode_default(b"=3d"), b"="); // lowercase hex
    assert_eq!(decode_default(b"bad=XYhere"), b"bad=XYhere"); // invalid escape kept
    assert_eq!(decode(b"a_b", true), b"a b"); // header _ -> space
    println!("documented: trailing-ws, dot line, CRLF, binary mode, header mode, lenient decode");
}
