//! Tomcat 11: `org.apache.tomcat.util.http.parser.Cookie.parseCookie` (RFC 6265
//! mode, cookiesWithoutEquals=name, the default), then what
//! `org.apache.catalina.connector.Request.convertCookies` does with each
//! cookie: the value is decoded as UTF-8 and backslash-unescaped.

use super::Pair;
use crate::text::is_tchar;
use alloc::string::String;
use alloc::vec::Vec;

fn is_cookie_octet(b: u8) -> bool {
    !(b < 0x21 || b == b'"' || b == b',' || b == b';' || b == b'\\' || b == 0x7f)
}

struct Buf<'a> {
    b: &'a [u8],
    pos: usize,
}

impl Buf<'_> {
    fn skip_lws(&mut self) {
        while self.pos < self.b.len() && matches!(self.b[self.pos], b' ' | b'\t') {
            self.pos += 1;
        }
    }
    fn skip_until_semicolon(&mut self) {
        while self.pos < self.b.len() {
            self.pos += 1;
            if self.b[self.pos - 1] == b';' {
                break;
            }
        }
    }
    /// Ok(found) / Err(eof)
    fn skip_byte(&mut self, t: u8) -> Result<bool, ()> {
        if self.pos >= self.b.len() {
            return Err(());
        }
        if self.b[self.pos] == t {
            self.pos += 1;
            Ok(true)
        } else {
            Ok(false)
        }
    }
    fn read_token(&mut self) -> (usize, usize) {
        let start = self.pos;
        while self.pos < self.b.len() && is_tchar(self.b[self.pos]) {
            self.pos += 1;
        }
        (start, self.pos)
    }
    /// readCookieValueRfc6265
    fn read_value(&mut self) -> Option<(usize, usize)> {
        let mut quoted = false;
        let start = self.pos;
        let mut end = self.b.len();
        while self.pos < self.b.len() {
            let b = self.b[self.pos];
            self.pos += 1;
            if is_cookie_octet(b) {
                // value byte
            } else if b == b';' || b == b' ' || b == b'\t' {
                end = self.pos - 1;
                self.pos = end;
                break;
            } else if b == b'"' && start == self.pos - 1 {
                quoted = true;
            } else if quoted && b == b'"' {
                end = self.pos;
                break;
            } else {
                return None;
            }
        }
        Some((start, end))
    }
}

pub(super) fn parse(header: &[u8]) -> Vec<Pair> {
    let mut out = Vec::new();
    let mut bb = Buf { b: header, pos: 0 };
    let mut more = true;
    while more {
        bb.skip_lws();
        let (ns, ne) = bb.read_token();
        let mut value = None;
        bb.skip_lws();
        if bb.skip_byte(b'=') == Ok(true) {
            bb.skip_lws();
            match bb.read_value() {
                Some(v) => value = Some(v),
                None => {
                    bb.skip_until_semicolon();
                    continue;
                }
            }
            bb.skip_lws();
        }
        match bb.skip_byte(b';') {
            Ok(true) => {}
            Ok(false) => {
                bb.skip_until_semicolon();
                continue;
            }
            Err(()) => more = false,
        }
        if ne > ns {
            let v = match value {
                Some((s, e)) => String::from_utf8_lossy(&header[s..e]).into_owned().into_bytes(),
                None => Vec::new(),
            };
            out.push((header[ns..ne].to_vec(), Some(v)));
        }
    }
    out
}
