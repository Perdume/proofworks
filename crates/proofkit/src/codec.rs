//! `encode` / `decode`: binary-to-text codecs that match their reference
//! implementations byte for byte. Decoding is strict: a spelling that some
//! decoders would read differently is an error, not a guess.

/// One codec.
pub struct Codec {
    /// Name on the command line.
    pub name: &'static str,
    /// What it is and what it matches.
    pub about: &'static str,
    encode: fn(&[u8]) -> Result<Vec<u8>, String>,
    decode: fn(&[u8]) -> Result<Vec<u8>, String>,
}

/// Every codec, in the order `proofkit list` prints them.
pub const CODECS: &[Codec] = &[
    Codec { name: "base64", about: "RFC 4648 base64 with padding (canonical form only when decoding)", encode: |d| Ok(b64strict::STANDARD.encode(d).into_bytes()), decode: |t| b64(b64strict::STANDARD, t) },
    Codec { name: "base64-nopad", about: "RFC 4648 base64 without padding", encode: |d| Ok(b64strict::STANDARD_NO_PAD.encode(d).into_bytes()), decode: |t| b64(b64strict::STANDARD_NO_PAD, t) },
    Codec { name: "base64url", about: "URL-safe base64 without padding (JWT, RFC 7515)", encode: |d| Ok(b64strict::URL_SAFE_NO_PAD.encode(d).into_bytes()), decode: |t| b64(b64strict::URL_SAFE_NO_PAD, t) },
    Codec { name: "base64url-pad", about: "URL-safe base64 with padding", encode: |d| Ok(b64strict::URL_SAFE.encode(d).into_bytes()), decode: |t| b64(b64strict::URL_SAFE, t) },
    Codec { name: "base32", about: "RFC 4648 base32 (canonical form only when decoding)", encode: |d| Ok(base32::encode(d).into_bytes()), decode: |t| base32::decode(ascii(t)?).map_err(|e| e.to_string()) },
    Codec { name: "base32hex", about: "RFC 4648 base32hex", encode: |d| Ok(base32::encode_hex(d).into_bytes()), decode: |t| base32::decode_hex(ascii(t)?).map_err(|e| e.to_string()) },
    Codec { name: "hex", about: "lowercase hex; decoding takes hex digits only, either case", encode: |d| Ok(hex_lower(d).into_bytes()), decode: |t| hexguard::decode_strict(t).map_err(|e| crate::words(&e)) },
    Codec { name: "ascii85", about: "Ascii85 as Python base64.a85encode and Go encoding/ascii85", encode: |d| Ok(base85::ascii85_encode(d).into_bytes()), decode: |t| base85::ascii85_decode(ascii(t)?).map_err(|e| crate::words(&e)) },
    Codec { name: "base85", about: "base85 with the RFC 1924 alphabet, as Python base64.b85encode", encode: |d| Ok(base85::base85_encode(d).into_bytes()), decode: |t| base85::base85_decode(ascii(t)?).map_err(|e| crate::words(&e)) },
    Codec { name: "percent", about: "RFC 3986 percent-encoding; everything but unreserved characters is escaped", encode: |d| Ok(percent_encode(d).into_bytes()), decode: |t| pctguard::decode_strict(t).map_err(|e| crate::words(&e)) },
    Codec { name: "qp", about: "quoted-printable (RFC 2045) as Python binascii", encode: |d| Ok(qprint::encode_default(d)), decode: |t| Ok(qprint::decode_default(t)) },
    Codec { name: "uu", about: "uuencode, a whole file with begin/end lines", encode: |d| Ok(uucode::uuencode(d, 0o644, "data", false).into_bytes()), decode: |t| uucode::uudecode(ascii(t)?).map(|f| f.data).map_err(|e| crate::words(&e)) },
    Codec { name: "punycode", about: "RFC 3492 Punycode of Unicode text (one label, without the xn-- prefix)", encode: |d| punycode::encode(utf8(d)?).map(String::into_bytes).map_err(|e| e.to_string()), decode: |t| punycode::decode(ascii(t)?).map(String::into_bytes).map_err(|e| e.to_string()) },
];

/// The codec with this name.
pub fn find(name: &str) -> Option<&'static Codec> {
    CODECS.iter().find(|c| c.name == name)
}

fn unknown(name: &str) -> String {
    let names: Vec<&str> = CODECS.iter().map(|c| c.name).collect();
    format!("unknown codec '{name}' (codecs: {})", names.join(", "))
}

/// Encode `data`. The result is ASCII text.
pub fn encode(codec: &str, data: &[u8]) -> Result<Vec<u8>, String> {
    let c = find(codec).ok_or_else(|| unknown(codec))?;
    (c.encode)(data).map_err(|e| format!("{codec}: cannot encode: {e}"))
}

/// Decode `text`, strictly.
pub fn decode(codec: &str, text: &[u8]) -> Result<Vec<u8>, String> {
    let c = find(codec).ok_or_else(|| unknown(codec))?;
    (c.decode)(text).map_err(|e| format!("{codec}: cannot decode: {e}"))
}

fn b64(codec: b64strict::Codec, text: &[u8]) -> Result<Vec<u8>, String> {
    codec.decode(text).map_err(|e| format!("{e} (`proofkit check base64` shows how each decoder reads it)"))
}

fn ascii(text: &[u8]) -> Result<&str, String> {
    match core::str::from_utf8(text) {
        Ok(t) if t.is_ascii() => Ok(t),
        _ => Err("the input is not ASCII text".to_string()),
    }
}

fn utf8(data: &[u8]) -> Result<&str, String> {
    core::str::from_utf8(data).map_err(|_| "the input is not valid UTF-8 text".to_string())
}

/// Lowercase hex of `data`.
pub fn hex_lower(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 2);
    for b in data {
        out.push(char::from_digit(u32::from(b >> 4), 16).unwrap_or('0'));
        out.push(char::from_digit(u32::from(b & 0xf), 16).unwrap_or('0'));
    }
    out
}

/// RFC 3986 section 2.3: letters, digits and `-._~` stay; every other byte
/// becomes `%XX` with uppercase hex (section 2.1).
fn percent_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len());
    for &b in data {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(char::from_digit(u32::from(b >> 4), 16).unwrap_or('0').to_ascii_uppercase());
            out.push(char::from_digit(u32::from(b & 0xf), 16).unwrap_or('0').to_ascii_uppercase());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic bytes of every length up to `max` (splitmix64).
    fn samples(max: usize) -> Vec<Vec<u8>> {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        let mut out = Vec::new();
        for len in 0..=max {
            for _ in 0..4 {
                out.push((0..len).map(|_| next() as u8).collect());
            }
        }
        out.push(vec![0; 9]);
        out.push(vec![0xff; 9]);
        out
    }

    #[test]
    fn binary_codecs_round_trip() {
        let mut cases = 0;
        for codec in CODECS.iter().filter(|c| !matches!(c.name, "punycode" | "qp")) {
            for data in samples(70) {
                let text = encode(codec.name, &data).unwrap();
                assert!(text.is_ascii(), "{}", codec.name);
                assert_eq!(decode(codec.name, &text).unwrap(), data, "{} {:?}", codec.name, data);
                cases += 1;
            }
        }
        println!("documented: {cases} encode/decode round trips across {} codecs", CODECS.len() - 2);
    }

    #[test]
    fn known_answers() {
        for (codec, data, text) in [
            ("base64", &b"hi"[..], "aGk="),
            ("base64-nopad", b"hi", "aGk"),
            ("base64url", b"\xfb\xff", "-_8"),
            ("base64url-pad", b"\xfb\xff", "-_8="),
            ("base32", b"f", "MY======"),
            ("base32hex", b"f", "CO======"),
            ("hex", b"\xde\xad", "dead"),
            ("ascii85", b"hello", "BOu!rDZ"),
            ("base85", b"hello", "Xk~0{Zv"),
            ("percent", b"a b/\xc3\xa9", "a%20b%2F%C3%A9"),
            ("qp", b"caf\xc3\xa9", "caf=C3=A9"),
            ("punycode", "bücher".as_bytes(), "bcher-kva"),
        ] {
            assert_eq!(String::from_utf8(encode(codec, data).unwrap()).unwrap(), text, "{codec} encode");
            assert_eq!(decode(codec, text.as_bytes()).unwrap(), data, "{codec} decode");
        }
    }

    #[test]
    fn decoding_is_strict() {
        for (codec, text) in [("base64", "aGk"), ("base64", "aGl="), ("base64", "aGk=\n"), ("base64url", "-_8="), ("base32", "MZ======"), ("base32", "my======"), ("hex", "dead beef"), ("hex", "dea"), ("percent", "%zz")] {
            assert!(decode(codec, text.as_bytes()).is_err(), "{codec} must reject {text:?}");
        }
        assert!(decode("rot13", b"x").unwrap_err().contains("unknown codec"));
    }
}
