//! The library example from README.md, kept compiling and true.
use b64strict::{ErrorKind, STANDARD, URL_SAFE_NO_PAD};

fn main() -> Result<(), b64strict::DecodeError> {
    assert_eq!(STANDARD.encode(b"hello"), "aGVsbG8=");
    assert_eq!(STANDARD.decode("aGVsbG8=")?, b"hello");

    let e = STANDARD.decode("aGVsbG9=").unwrap_err(); // same bits, other spelling
    assert_eq!((e.kind, e.offset), (ErrorKind::NonCanonical, 6));
    assert!(STANDARD.decode("aGVs bG8=").is_err()); // whitespace
    assert!(STANDARD.decode("aGVsbG8").is_err()); // missing padding
    assert!(URL_SAFE_NO_PAD.decode("a+/s").is_err()); // other alphabet

    // No allocator: slices.
    let mut buf = [0u8; 64];
    let n = URL_SAFE_NO_PAD.decode_slice(b"prtY2duu", &mut buf)?;
    assert_eq!(n, 6);

    // Secrets: no table lookups or branches on the data.
    let key = STANDARD.decode_ct("c2VjcmV0IGtleSBieXRlcw==")?;
    assert_eq!(key, b"secret key bytes");

    // How others read it (feature "alloc").
    let report = b64strict::lint::lint(b"ab==cd");
    assert_eq!(report.groups().len(), 3);
    let n = b64strict::model::Model::Node.decode(b"!!!!"); // Some([]): Node never fails
    assert_eq!(n, Some(vec![]));
    println!("readme: library example ok");
    Ok(())
}
