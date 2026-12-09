//! Oracle test for `base85`: a differential against CPython `base64.a85*`
//! (defaults) and `base64.b85*` (RFC 1924).
mod corpus;

use base85::{ascii85_decode, ascii85_encode, base85_decode, base85_encode};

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
    for &(input_hex, a85, b85) in corpus::ENC {
        let data = unhex(input_hex);
        assert_eq!(ascii85_encode(&data), a85, "ascii85_encode of {input_hex}");
        assert_eq!(base85_encode(&data), b85, "base85_encode of {input_hex}");
    }
    println!("oracle: {} inputs encode identically to Python a85/b85 (and Go ascii85 on encode)", corpus::ENC.len());
}

#[test]
fn decode_differential() {
    let mut a_rej = 0usize;
    for &(input, expected) in corpus::DEC_A85 {
        let got = ascii85_decode(input).ok().map(|v| v);
        match expected {
            Some(hexout) => assert_eq!(got, Some(unhex(hexout)), "ascii85_decode of {input:?}"),
            None => {
                assert!(ascii85_decode(input).is_err(), "ascii85_decode should reject {input:?}");
                a_rej += 1;
            }
        }
    }
    let mut b_rej = 0usize;
    for &(input, expected) in corpus::DEC_B85 {
        match expected {
            Some(hexout) => {
                assert_eq!(base85_decode(input).ok(), Some(unhex(hexout)), "base85_decode of {input:?}")
            }
            None => {
                assert!(base85_decode(input).is_err(), "base85_decode should reject {input:?}");
                b_rej += 1;
            }
        }
    }
    println!(
        "oracle: {} a85-decode ({a_rej} rejected) + {} b85-decode ({b_rej} rejected) agree with Python, 0 mismatch",
        corpus::DEC_A85.len(),
        corpus::DEC_B85.len()
    );
}

#[test]
fn documented() {
    // z shortcut and strict overlong (Python's strictness, not Go's overflow).
    assert_eq!(ascii85_encode(&[0, 0, 0, 0]), "z");
    assert_eq!(ascii85_decode("z").unwrap(), [0, 0, 0, 0]);
    assert!(ascii85_decode("uuuuu").is_err());
    assert!(ascii85_decode("!z").is_err()); // z mid-group
    // whitespace skipped (not form-feed).
    assert_eq!(ascii85_decode("9 jqo\n^").unwrap(), b"Man ");
    assert!(ascii85_decode("9jqo\x0c^").is_err()); // \f is not whitespace here
    // lone trailing char -> nothing.
    assert_eq!(ascii85_decode("!").unwrap(), b"");
    // base85/RFC 1924: no shortcuts, no whitespace.
    assert_eq!(base85_encode(b"Man"), "O<`^");
    assert!(base85_decode(" 0 0 ").is_err());
    println!("documented: z shortcut, strict overlong, whitespace rule (no \\f), lone-char, b85 alphabet");
}
