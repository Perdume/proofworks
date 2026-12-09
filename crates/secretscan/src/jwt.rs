//! JSON Web Tokens (RFC 7519): `header.payload.signature` in base64url, or
//! five parts for an encrypted token (JWE).

use alloc::string::String;
use alloc::vec::Vec;

use crate::check::b64_decode;

fn parts(seg: &[u8]) -> Vec<&[u8]> {
    seg.split(|&c| c == b'.').collect()
}

fn json_string_field(h: &[u8], key: &[u8]) -> Option<String> {
    let mut i = 0;
    while i + key.len() + 2 <= h.len() {
        if h[i] == b'"' && h[i + 1..].starts_with(key) && h.get(i + 1 + key.len()) == Some(&b'"') {
            let mut p = i + 2 + key.len();
            while p < h.len() && (h[p] == b' ' || h[p] == b':' || h[p] == b'\t') {
                p += 1;
            }
            if h.get(p) != Some(&b'"') {
                return None;
            }
            let s = p + 1;
            let mut e = s;
            while e < h.len() && h[e] != b'"' && e - s < 32 {
                e += 1;
            }
            return Some(String::from_utf8_lossy(&h[s..e]).into());
        }
        i += 1;
    }
    None
}

fn is_object(j: &[u8]) -> bool {
    let t: &[u8] = {
        let mut a = 0;
        let mut z = j.len();
        while a < z && j[a].is_ascii_whitespace() {
            a += 1;
        }
        while z > a && j[z - 1].is_ascii_whitespace() {
            z -= 1;
        }
        &j[a..z]
    };
    t.first() == Some(&b'{') && t.last() == Some(&b'}')
}

/// Number of parts the token has (3 or 5), from the header.
fn nparts(p: &[&[u8]]) -> usize {
    match b64_decode(p[0]) {
        Some(h) if h.windows(5).any(|w| w == b"\"enc\"") && p.len() >= 5 => 5,
        _ => 3,
    }
}

/// `None`: not shaped like a JWT. `Some(Ok(alg))`: a well-formed token.
/// `Some(Err(why))`: shaped like one but broken.
pub fn parse(seg: &[u8]) -> Option<Result<String, &'static str>> {
    let p = parts(seg);
    if p.len() < 3 || p[0].len() < 10 || p[1].is_empty() {
        return None;
    }
    let Some(h) = b64_decode(p[0]) else {
        return Some(Err("머리말이 base64url이 아님 (잘렸거나 바뀜)"));
    };
    if !is_object(&h) {
        return Some(Err("머리말이 JSON이 아님"));
    }
    let Some(alg) = json_string_field(&h, b"alg") else {
        return Some(Err("머리말에 alg가 없음"));
    };
    if nparts(&p) == 5 {
        if p[..5].iter().skip(1).any(|x| b64_decode(x).is_none()) {
            return Some(Err("암호화 JWT의 부분이 base64url이 아님"));
        }
        return Some(Ok(alg));
    }
    match b64_decode(p[1]) {
        Some(body) if is_object(&body) => {}
        Some(_) => return Some(Err("내용이 JSON이 아님")),
        None => return Some(Err("내용이 base64url이 아님 (잘렸거나 바뀜)")),
    }
    if b64_decode(p[2]).is_none() {
        return Some(Err("서명이 base64url이 아님 (잘렸거나 바뀜)"));
    }
    if p[2].is_empty() && alg != "none" {
        return Some(Err("서명이 비어 있음"));
    }
    Some(Ok(alg))
}

/// Byte length of the token's 3 (or 5) parts within `seg`.
pub fn span_len(seg: &[u8]) -> usize {
    let p = parts(seg);
    if p.len() < 3 {
        return seg.len();
    }
    let n = nparts(&p).min(p.len());
    p[..n].iter().map(|x| x.len()).sum::<usize>() + n - 1
}
