//! JSON Web Tokens (RFC 7519): `header.payload.signature` in base64url, or
//! five parts for an encrypted token (JWE).
//!
//! Part boundaries come from [`Dots`], a forward-only list of `.` positions,
//! so parsing at many starts inside one long run stays linear.

use alloc::collections::VecDeque;
use alloc::string::String;

use crate::check::b64_decode;

const MAX_HEADER: usize = 8 << 10;
const MAX_PART: usize = 256 << 10;

/// Positions of `.` found so far, scanned forward once.
pub struct Dots<'a> {
    b: &'a [u8],
    q: VecDeque<usize>,
    scanned: usize,
}

impl<'a> Dots<'a> {
    pub fn new(b: &'a [u8]) -> Dots<'a> {
        Dots {
            b,
            q: VecDeque::new(),
            scanned: 0,
        }
    }
    /// Forget dots before `p` (no query will ask about them again).
    pub fn forget_before(&mut self, p: usize) {
        while self.q.front().is_some_and(|&f| f < p) {
            self.q.pop_front();
        }
    }
    /// The first `.` at or after `p` and before `lim`.
    pub fn next(&mut self, p: usize, lim: usize) -> Option<usize> {
        loop {
            if let Some(&d) = self.q.iter().find(|&&d| d >= p) {
                return (d < lim).then_some(d);
            }
            if self.scanned >= lim.min(self.b.len()) {
                return None;
            }
            // scan forward to the next dot (or lim)
            let from = self.scanned.max(p.min(self.scanned));
            match self.b[from..lim.min(self.b.len())]
                .iter()
                .position(|&c| c == b'.')
            {
                Some(k) => {
                    self.q.push_back(from + k);
                    self.scanned = from + k + 1;
                }
                None => {
                    self.scanned = lim.min(self.b.len());
                }
            }
        }
    }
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
    let mut a = 0;
    let mut z = j.len();
    while a < z && j[a].is_ascii_whitespace() {
        a += 1;
    }
    while z > a && j[z - 1].is_ascii_whitespace() {
        z -= 1;
    }
    z > a && j[a] == b'{' && j[z - 1] == b'}'
}

/// The outcome of [`parse_at`].
pub struct Parsed {
    /// `None`: not shaped like a JWT. `Some(Ok(alg))`: well formed.
    /// `Some(Err(why))`: shaped like one but broken.
    pub result: Option<Result<String, &'static str>>,
    /// End of the token (valid when `result` is `Some`).
    pub end: usize,
    /// End of the header part: no other token can start before it.
    pub header_end: usize,
}

/// Parse a JWT starting at `i` within a base64url-and-dots run ending at `e`.
pub fn parse_at(b: &[u8], i: usize, e: usize, dots: &mut Dots) -> Parsed {
    let none = |h| Parsed {
        result: None,
        end: i,
        header_end: h,
    };
    let Some(d1) = dots.next(i, e.min(i + MAX_HEADER)) else {
        return none(e);
    };
    let Some(d2) = dots.next(d1 + 1, e.min(d1 + 1 + MAX_PART)) else {
        return none(d1);
    };
    let lim3 = e.min(d2 + 1 + MAX_PART);
    let d3 = dots.next(d2 + 1, lim3).unwrap_or(lim3);
    let (h, p, s) = (&b[i..d1], &b[d1 + 1..d2], &b[d2 + 1..d3]);
    if h.len() < 10 || p.is_empty() {
        return none(d1);
    }
    let some = |r, end| Parsed {
        result: Some(r),
        end,
        header_end: d1,
    };
    let Some(hd) = b64_decode(h) else {
        return some(Err("머리말이 base64url이 아님 (잘렸거나 바뀜)"), d3);
    };
    if !is_object(&hd) {
        return some(Err("머리말이 JSON이 아님"), d3);
    }
    let Some(alg) = json_string_field(&hd, b"alg") else {
        return some(Err("머리말에 alg가 없음"), d3);
    };
    if hd.windows(5).any(|w| w == b"\"enc\"") {
        // JWE: five parts
        let Some(d4) = (d3 < e)
            .then(|| dots.next(d3 + 1, e.min(d3 + 1 + MAX_PART)))
            .flatten()
        else {
            return some(Err("암호화 JWT의 부분이 모자람"), d3);
        };
        let lim5 = e.min(d4 + 1 + MAX_PART);
        let d5 = dots.next(d4 + 1, lim5).unwrap_or(lim5);
        for part in [p, s, &b[d3 + 1..d4], &b[d4 + 1..d5]] {
            if b64_decode(part).is_none() {
                return some(Err("암호화 JWT의 부분이 base64url이 아님"), d5);
            }
        }
        return some(Ok(alg), d5);
    }
    match b64_decode(p) {
        Some(body) if is_object(&body) => {}
        Some(_) => return some(Err("내용이 JSON이 아님"), d3),
        None => return some(Err("내용이 base64url이 아님 (잘렸거나 바뀜)"), d3),
    }
    if b64_decode(s).is_none() {
        return some(Err("서명이 base64url이 아님 (잘렸거나 바뀜)"), d3);
    }
    if s.is_empty() && alg != "none" {
        return some(Err("서명이 비어 있음"), d3);
    }
    some(Ok(alg), d3)
}
