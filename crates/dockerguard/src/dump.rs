//! The canonical one-line rendering of a parse result. The buildkit oracle
//! (`research/dockerguard/oracle/main.go.txt`) prints the same format, so
//! "dockerguard parses like buildkit" is a byte comparison of two lines.
//!
//! ```text
//! OK esc:92 w:[(line "short"),...] n:[NODE,...]
//! ERR l:START-END m:"message"
//! NODE = {v:"RUN" o:"RUN <<EOF" f:["--x"] j:0 s:2 e:5 c:["comment"] a:[ARG,...] h:[<"EOF" 0 1 0 "body">]}
//! ARG  = "word" | {"":NODE}
//! ```
//!
//! Strings are byte strings: printable ASCII other than `"` and `\` as is,
//! every other byte as `\xHH`.

use alloc::vec::Vec;

use crate::parser::{Arg, Dockerfile, Node, ParseError, push_decimal};

/// Appends `s` quoted with the canonical byte escaping.
pub fn esc(out: &mut Vec<u8>, s: &[u8]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push(b'"');
    for &c in s {
        if (0x20..=0x7e).contains(&c) && c != b'"' && c != b'\\' {
            out.push(c);
        } else {
            out.extend_from_slice(b"\\x");
            out.push(HEX[(c >> 4) as usize]);
            out.push(HEX[(c & 15) as usize]);
        }
    }
    out.push(b'"');
}

fn num(out: &mut Vec<u8>, v: u64) {
    push_decimal(out, v);
}

fn list<T>(out: &mut Vec<u8>, items: &[T], mut f: impl FnMut(&mut Vec<u8>, &T)) {
    for (i, it) in items.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        f(out, it);
    }
}

fn node(out: &mut Vec<u8>, n: &Node) {
    out.extend_from_slice(b"{v:");
    esc(out, &n.value);
    out.extend_from_slice(b" o:");
    esc(out, &n.original);
    out.extend_from_slice(b" f:[");
    list(out, &n.flags, |o, f| esc(o, f));
    out.extend_from_slice(if n.json { b"] j:1 s:" } else { b"] j:0 s:" });
    num(out, n.start_line as u64);
    out.extend_from_slice(b" e:");
    num(out, n.end_line as u64);
    out.extend_from_slice(b" c:[");
    list(out, &n.prev_comment, |o, c| esc(o, c));
    out.extend_from_slice(b"] a:[");
    list(out, &n.args, |o, a| match a {
        Arg::Word(w) => esc(o, w),
        Arg::Sub(child) => {
            o.extend_from_slice(b"{\"\":");
            node(o, child);
            o.push(b'}');
        }
    });
    out.extend_from_slice(b"] h:[");
    list(out, &n.heredocs, |o, h| {
        o.push(b'<');
        esc(o, &h.name);
        o.push(b' ');
        num(o, h.file_descriptor);
        o.extend_from_slice(if h.expand { b" 1" } else { b" 0" });
        o.extend_from_slice(if h.chomp { b" 1 " } else { b" 0 " });
        esc(o, &h.content);
        o.push(b'>');
    });
    out.extend_from_slice(b"]}");
}

/// The canonical line for a parse result (without the trailing newline).
pub fn canonical(r: &Result<Dockerfile, ParseError>) -> Vec<u8> {
    let mut out = Vec::new();
    match r {
        Ok(df) => {
            out.extend_from_slice(b"OK esc:");
            num(&mut out, df.escape_token as u64);
            out.extend_from_slice(b" w:[");
            list(&mut out, &df.warnings, |o, w| {
                o.push(b'(');
                num(o, w.line as u64);
                o.push(b' ');
                esc(o, &w.short);
                o.push(b')');
            });
            out.extend_from_slice(b"] n:[");
            list(&mut out, &df.children, node);
            out.push(b']');
        }
        Err(e) => {
            out.extend_from_slice(b"ERR l:");
            num(&mut out, e.start_line as u64);
            out.push(b'-');
            num(&mut out, e.end_line as u64);
            out.extend_from_slice(b" m:");
            esc(&mut out, &e.message);
        }
    }
    out
}

/// 64-bit FNV-1a, used to record oracle verdicts compactly.
pub fn fnv1a(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}
