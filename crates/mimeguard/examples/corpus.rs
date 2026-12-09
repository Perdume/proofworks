//! Writes the oracle corpus: one escaped `Content-Type` value per line
//! (`\xHH` for bytes outside printable ASCII and for `\`). Deterministic.
//!
//!   cargo run --release -p mimeguard --example corpus > corpus.txt
//!
//! The real Go, Python and Node runs over this corpus make
//! `tests/data/oracle-record.tsv` (research/mimeguard/oracles.sh).
//!
//! Sections:
//!   A  WPT mime-types + generated-mime-types (isomorphic encoded)
//!   B  WPT fetch content-types: every header value, and each list joined
//!   C  structured values: leading bytes, type, slash, subtype, 0-3
//!      parameters (separator, name, `=`, value), trailing bytes
//!   D  RFC 2231 parameters: every name form x codec x language x value,
//!      with a plain `charset` before, after or absent
//!   E  byte mutations of A and C (control bytes, quotes, backslashes,
//!      NBSP/NEL/U+2028/U+3000 in UTF-8, U+0130, U+212A, 0x80-0xFF)
//!   F  RFC 2231 charset names through Python's codec lookup: transparent,
//!      non-text and opaque codecs, odd spellings, `%00` (ValueError)
//!   G  junk after a quoted parameter value (Node v22 util.MIMEType)
//!   H  the strict canonical form and the repair of every value above

#[path = "../tests/common/mod.rs"]
mod common;

use common::values::*;
use common::*;
use mimeguard::guard;
use std::collections::HashSet;
use std::io::Write;

fn main() {
    let mut seen: HashSet<Vec<u8>> = HashSet::new();
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut push = |v: Vec<u8>, out: &mut Vec<Vec<u8>>| {
        // A header line ends at LF; keep values on one line of the corpus.
        if seen.insert(v.clone()) {
            out.push(v);
        }
    };
    // A
    let mut a = Vec::new();
    for (input, _, _) in wpt_parse_cases() {
        if let Some(b) = latin1(&input) {
            a.push(b.clone());
            push(b, &mut out);
        }
    }
    // B
    for e in load("content-types.json").as_arr() {
        let vals: Vec<Vec<u8>> = e.get("contentType").unwrap().as_arr().iter().map(|v| latin1(v.as_str().unwrap()).unwrap()).collect();
        for v in &vals {
            push(v.clone(), &mut out);
        }
        let refs: Vec<&[u8]> = vals.iter().map(|v| v.as_slice()).collect();
        push(mimeguard::fetch::combine(&refs), &mut out);
    }
    // C
    let mut r = Rng::new(0x6d696d65);
    let mut c = Vec::new();
    for _ in 0..4000 {
        let v = structured(&mut r);
        c.push(v.clone());
        push(v, &mut out);
    }
    // D
    for v in rfc2231() {
        push(v, &mut out);
    }
    // E
    for i in 0..2500 {
        let src = if i % 3 == 0 { r.pick(&a).clone() } else { r.pick(&c).clone() };
        push(mutate(&mut r, &src), &mut out);
    }
    // F
    let names: &[&[u8]] = &[
        b"cp1252",
        b"windows-1252",
        b"koi8_r",
        b"gbk",
        b"shift_jis",
        b"euc-kr",
        b"big5",
        b"mac_roman",
        b"cp437",
        b"iso8859.1",
        b"UTF 8",
        b"utf--8",
        b"u.t.f.8",
        b"utf\xe98",
        b"\xa0utf-8",
        b"rot13",
        b"base64",
        b"hex",
        b"zlib",
        b"utf-7",
        b"utf-16",
        b"UTF-16LE",
        b"cp037",
        b"idna",
        b"hz",
        b"iso2022_jp",
        b"unicode_escape",
        b"punycode",
        b"undefined",
        b"utf%008",
        b"%00",
        b"a%00b",
        b"x-mac-cyrillic",
        b"646",
    ];
    for n in names {
        for val in [&b"gbk"[..], b"%67bk", b"+AGc-bk", b"%87%82%92", b"xn--gbk", b"~{gbk", b"%E9"] {
            for name in [&b"charset*"[..], b"charset*0*"] {
                let mut v = b"text/plain;".to_vec();
                v.extend_from_slice(name);
                v.push(b'=');
                v.extend_from_slice(n);
                v.extend_from_slice(b"''");
                v.extend_from_slice(val);
                push(v, &mut out);
            }
        }
    }
    // G
    for junk in [&b"z"[..], b"zz", b" ", b"\t", b"!", b"\x80", b"\"", b"\\", b"x ", b"(", b"=", b";"] {
        for tail in [&b"charset=utf-7"[..], b"charset=gbk;x=y", b"x=y", b"boundary=b"] {
            for head in [&b"text/html;x=\"a\""[..], b"text/html;charset=\"utf-8\"", b"text/html;x=\"\""] {
                let mut v = head.to_vec();
                v.extend_from_slice(junk);
                v.extend_from_slice(tail);
                push(v, &mut out);
            }
        }
    }
    // H
    let snapshot = out.clone();
    for v in &snapshot {
        if let Ok(canon) = guard::canonicalize(v) {
            push(canon, &mut out);
        }
        if let Some(rep) = guard::repair(&[v]) {
            push(rep.value, &mut out);
        }
    }
    let stdout = std::io::stdout();
    let mut w = std::io::BufWriter::new(stdout.lock());
    for v in &out {
        writeln!(w, "{}", esc(v)).unwrap();
    }
}
