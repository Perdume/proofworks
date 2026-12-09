//! Oracle test for `uucode`: a differential against CPython
//! `binascii.b2a_uu` / `binascii.a2b_uu`.
mod corpus;

use uucode::{a2b_uu, b2a_uu, uudecode, uuencode, UuError};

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
    for &(data, def, back) in corpus::ENC {
        let d = unhex(data);
        assert_eq!(b2a_uu(&d, false).unwrap(), unhex(def), "b2a_uu default of {data}");
        assert_eq!(b2a_uu(&d, true).unwrap(), unhex(back), "b2a_uu backtick of {data}");
    }
    println!(
        "oracle: {}/{} inputs encode identically to binascii.b2a_uu (both modes), 0 mismatch",
        corpus::ENC.len(),
        corpus::ENC.len()
    );
}

#[test]
fn decode_differential() {
    let (mut ok, mut raise) = (0usize, 0usize);
    for &(line, out) in corpus::DEC {
        let l = unhex(line);
        match (a2b_uu(&l), out) {
            (Ok(got), Some(exp)) => {
                assert_eq!(got, unhex(exp), "a2b_uu of {line}");
                ok += 1;
            }
            (Err(_), None) => raise += 1,
            (got, exp) => panic!("a2b_uu mismatch for {line}: crate={got:?}, oracle={exp:?}"),
        }
    }
    println!(
        "oracle: {}/{} lines decode identically to binascii.a2b_uu ({ok} ok, {raise} raise), 0 mismatch",
        corpus::DEC.len(),
        corpus::DEC.len()
    );
}

#[test]
fn documented() {
    // Length byte + body.
    assert_eq!(b2a_uu(b"Cat", false).unwrap(), b"#0V%T\n");
    assert_eq!(a2b_uu(b"#0V%T\n").unwrap(), b"Cat");
    // Empty input: length byte only.
    assert_eq!(b2a_uu(b"", false).unwrap(), b" \n");
    assert_eq!(b2a_uu(b"", true).unwrap(), b"`\n");
    // backtick avoids trailing spaces for zero groups.
    assert_eq!(b2a_uu(b"\x00", false).unwrap(), b"!    \n");
    assert_eq!(b2a_uu(b"\x00", true).unwrap(), b"!````\n");
    // Short line is zero-padded to the declared length; `\x60` reads as 0.
    assert_eq!(a2b_uu(b"#0V\n").unwrap(), b"C`\x00");
    assert_eq!(a2b_uu(b"!````\n").unwrap(), b"\x00");
    // Error paths.
    assert_eq!(b2a_uu(&[0u8; 46], false), Err(UuError::LineTooLong));
    assert_eq!(a2b_uu(b""), Err(UuError::MissingLength));
    assert_eq!(a2b_uu(b"!0V%T\n"), Err(UuError::TrailingGarbage));
    assert_eq!(a2b_uu(b"!\x1f \n"), Err(UuError::IllegalChar));

    // Whole-file envelope.
    let file = uuencode(b"hello, world", 0o644, "greeting.txt", false);
    assert!(file.starts_with("begin 644 greeting.txt\n"));
    assert!(file.trim_end().ends_with("end"));
    let got = uudecode(&file).unwrap();
    assert_eq!(got.mode, 0o644);
    assert_eq!(got.name, "greeting.txt");
    assert_eq!(got.data, b"hello, world");
    // uudecode skips junk before `begin` and tolerates CRLF line endings.
    let crlf = "junk\r\nbegin 600 x\r\n#0V%T\r\n`\r\nend\r\n";
    assert_eq!(uudecode(crlf).unwrap().data, b"Cat");
    assert_eq!(uudecode("no begin here\n"), Err(UuError::MissingBegin));

    println!("documented: length byte, backtick zeros, short-line padding, errors, begin/end framing");
}
