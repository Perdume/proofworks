//! QUOTED-PRINTABLE (RFC 2045 §6.7), the vCard 2.1 way to write Korean
//! text and line breaks: each octet outside printable ASCII is `=XX`, and a
//! line ending in `=` (a soft line break) continues on the next line.
use alloc::string::String;
use alloc::vec::Vec;

use crate::line::MAX_OCTETS;

/// A decoded QUOTED-PRINTABLE value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QpDecoded {
    pub bytes: Vec<u8>,
    /// Offsets in `bytes` where a soft line break was.
    pub breaks: Vec<usize>,
    /// `=` not followed by two hex digits or a line break (kept as written).
    pub bad: u32,
}

fn hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'A'..=b'F' => Some(c - b'A' + 10),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

/// Decodes `raw`: `=XX` (either case) is the octet XX, `=` followed by a
/// line break is a soft line break (removed), anything else is kept as it
/// is. A `=` at the very end is a soft line break with nothing after it.
///
/// ```
/// let d = vcardkit::qp_decode(b"=ED=99=8D=EA=B8=\n=B8=EB=8F=99 =0D=0A!");
/// assert_eq!(String::from_utf8(d.bytes).unwrap(), "홍길동 \r\n!");
/// assert_eq!(d.breaks, vec![5]); // the soft line break cut 길 after its second octet
/// ```
pub fn qp_decode(raw: &[u8]) -> QpDecoded {
    let mut d = QpDecoded { bytes: Vec::with_capacity(raw.len()), ..QpDecoded::default() };
    let mut i = 0;
    while i < raw.len() {
        let c = raw[i];
        if c != b'=' {
            d.bytes.push(c);
            i += 1;
            continue;
        }
        match (raw.get(i + 1), raw.get(i + 2)) {
            (Some(b'\n'), _) => {
                d.breaks.push(d.bytes.len());
                i += 2;
            }
            (Some(b'\r'), Some(b'\n')) => {
                d.breaks.push(d.bytes.len());
                i += 3;
            }
            (None, _) => {
                d.breaks.push(d.bytes.len());
                i += 1;
            }
            (Some(a), Some(b)) if hex(*a).is_some() && hex(*b).is_some() => {
                d.bytes.push(hex(*a).unwrap_or(0) * 16 + hex(*b).unwrap_or(0));
                i += 3;
            }
            _ => {
                d.bad += 1;
                d.bytes.push(b'=');
                i += 1;
            }
        }
    }
    d
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn push_octet(tok: &mut String, b: u8) {
    tok.push('=');
    tok.push(HEX[usize::from(b >> 4)] as char);
    tok.push(HEX[usize::from(b & 15)] as char);
}

/// Appends `head:VALUE` with `value` QUOTED-PRINTABLE encoded and soft line
/// breaks where needed so that no physical line is over 75 octets (`=`
/// included) and the `=XX` octets of one character are never split over two
/// lines. A line after a soft line break starts with `=XX`, so text in it
/// does not read as `END:VCARD`, or as a folded line when it starts with a
/// space. A line break in `value` is written `=0D=0A`. Each physical line ends
/// with CRLF.
///
/// ```
/// let mut out = String::new();
/// vcardkit::qp_line(&mut out, "NOTE;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE", &"가".repeat(11));
/// let lines: Vec<&str> = out.split("\r\n").filter(|l| !l.is_empty()).collect();
/// assert_eq!(lines[0], "NOTE;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=EA=B0=80=EA=B0=80=EA=B0=80=");
/// assert_eq!(lines[1], "=EA=B0=80".repeat(8));
/// ```
pub fn qp_line(out: &mut String, head: &str, value: &str) {
    out.push_str(head);
    out.push(':');
    let mut len = head.len() + 1;
    let mut tok = String::with_capacity(12);
    let mut it = value.chars().peekable();
    while let Some(c) = it.next() {
        tok.clear();
        let last = it.peek().is_none();
        match c {
            '\r' if it.peek() == Some(&'\n') => continue,
            '\r' | '\n' => tok.push_str("=0D=0A"),
            ' ' if last => tok.push_str("=20"),
            '!'..='<' | '>'..='~' | ' ' => tok.push(c),
            _ => {
                let mut buf = [0u8; 4];
                for b in c.encode_utf8(&mut buf).bytes() {
                    push_octet(&mut tok, b);
                }
            }
        }
        if len + tok.len() + 1 > MAX_OCTETS {
            out.push_str("=\r\n");
            len = 0;
            if let [b] = *tok.as_bytes() {
                tok.clear();
                push_octet(&mut tok, b);
            }
        }
        out.push_str(&tok);
        len += tok.len();
    }
    out.push_str("\r\n");
}
