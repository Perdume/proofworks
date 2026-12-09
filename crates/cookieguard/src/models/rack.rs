//! Rack 3.2 `Rack::Utils.parse_cookies_header` (lib/rack/utils.rb):
//!
//! ```ruby
//! value.split(/; */n).each_with_object({}) do |cookie, cookies|
//!   next if cookie.empty?
//!   key, value = cookie.split('=', 2)
//!   cookies[key] = (unescape(value) rescue value) unless cookies.key?(key)
//! end
//! ```
//!
//! `unescape` is `URI.decode_www_form_component`: `+` is a space, `%XX` a
//! byte, and any `%` not followed by two hex digits raises (the raw value is
//! kept). A piece without `=` has the value `nil`.

use super::{Pair, hexval};
use alloc::vec::Vec;

fn unescape(v: &[u8]) -> Vec<u8> {
    let bad = v
        .iter()
        .enumerate()
        .any(|(i, &b)| b == b'%' && !(i + 2 < v.len() && hexval(v[i + 1]).is_some() && hexval(v[i + 2]).is_some()));
    if bad {
        return v.to_vec();
    }
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        match v[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                out.push(hexval(v[i + 1]).unwrap() << 4 | hexval(v[i + 2]).unwrap());
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

pub(super) fn parse(header: &[u8]) -> Vec<Pair> {
    // String#split(/; */): fields between matches; trailing empty fields dropped.
    let mut fields: Vec<&[u8]> = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < header.len() {
        if header[i] == b';' {
            fields.push(&header[start..i]);
            i += 1;
            while i < header.len() && header[i] == b' ' {
                i += 1;
            }
            start = i;
        } else {
            i += 1;
        }
    }
    fields.push(&header[start..]);
    while fields.last().is_some_and(|f| f.is_empty()) {
        fields.pop();
    }
    let mut out: Vec<Pair> = Vec::new();
    for f in fields {
        if f.is_empty() {
            continue;
        }
        let (key, value) = match f.iter().position(|&b| b == b'=') {
            Some(k) => (&f[..k], Some(&f[k + 1..])),
            None => (f, None),
        };
        if out.iter().any(|(k, _)| k == key) {
            continue;
        }
        out.push((key.to_vec(), value.map(unescape)));
    }
    out
}
