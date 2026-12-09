//! cookie 0.18.1 `Cookie::split_parse` (the cookie crate behind actix-web,
//! axum-extra and Rocket).
//!
//! The crate takes `&str`, so a header that is not UTF-8 is lost as a whole
//! before it gets there. Pieces between `;` that are empty or all Unicode
//! white space are skipped; the rest is trimmed of Unicode white space, split
//! at the first `=`, and name and value are trimmed again. A piece without
//! `=` or with an empty name is an error the iterator yields, which
//! applications filter out. Quotes stay part of the value.

use alloc::vec::Vec;

use super::{Output, Pair};

pub(super) fn parse(h: &[u8]) -> Output {
    let Ok(s) = core::str::from_utf8(h) else {
        return Output::Err("utf8");
    };
    let mut out: Vec<Pair> = Vec::new();
    for piece in s.split(';') {
        if piece.chars().all(char::is_whitespace) {
            continue;
        }
        let piece = piece.trim();
        let Some(eq) = piece.find('=') else { continue };
        let name = piece[..eq].trim();
        let value = piece[eq + 1..].trim();
        if name.is_empty() {
            continue;
        }
        out.push((name.as_bytes().to_vec(), Some(value.as_bytes().to_vec())));
    }
    Output::Ok(out)
}
