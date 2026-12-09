//! Reading the `Cookie` request header on the server.
//!
//! RFC 6265bis gives servers a grammar (§4.2.1) but no parsing algorithm. What
//! a browser sends is fully determined by the retrieval model, though: each
//! stored cookie becomes `name=value`, or just `value` when the name is empty,
//! and the cookies are joined with `"; "` (§5.8.3 step 6). Stored names and
//! values never contain `;` or a CTL other than HTAB, never start or end with
//! SP or HTAB, a name never contains `=`, and a nameless cookie's value never
//! starts with `__Secure-` or `__Host-` (§5.6, §5.7).
//!
//! [`audit`] inverts that serialization. For each piece of the header it
//! reports the cookie it denotes, and whether a conforming browser could have
//! sent it at all. Headers that no browser could produce are the ones that
//! other server parsers disagree about (see [`crate::desync`]), so they are
//! worth flagging even when this reader can make sense of them.
//!
//! The serialization is not one-to-one: `Set-Cookie: =a=b` stores a nameless
//! cookie with value `a=b`, which is sent as `a=b`, the same bytes as a cookie
//! named `a`. [`Piece::maybe_nameless`] says when that is possible. It is
//! never possible for a name that starts with `__Secure-` or `__Host-`, which
//! is what makes those prefixes trustworthy.

use crate::prefix::Prefix;
use crate::set_cookie::MAX_NAME_VALUE;
use crate::text::{is_cookie_octet, is_forbidden_ctl, is_tchar, is_wsp, trim_wsp};
use alloc::vec::Vec;

/// How a piece of a `Cookie` header can have come from a browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Only as a cookie with a name (`name=value`).
    Named,
    /// Only as a nameless cookie (the whole piece is the value).
    Nameless,
    /// As either: a named cookie, or a nameless one whose value contains `=`.
    /// The named reading is the one [`Piece::name`] and [`Piece::value`] give.
    Either,
    /// No conforming browser sends this piece.
    Impossible,
}

/// One `;`-separated piece of a `Cookie` header that holds a cookie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece<'a> {
    /// Offset of the piece (after any leading whitespace) in the header.
    pub at: usize,
    /// The piece without leading and trailing WSP.
    pub raw: &'a [u8],
    /// The cookie-name: the bytes before the first `=`, trimmed, or empty for a
    /// nameless cookie.
    pub name: &'a [u8],
    /// The cookie-value: the bytes after the first `=`, trimmed, or the whole
    /// piece for a nameless cookie.
    pub value: &'a [u8],
    /// How a browser can have sent it.
    pub origin: Origin,
}

impl Piece<'_> {
    /// A browser may have sent this piece for a nameless cookie.
    pub fn maybe_nameless(&self) -> bool {
        matches!(self.origin, Origin::Nameless | Origin::Either)
    }
}

/// Something about a `Cookie` header that a server should know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// The separator before the piece at this offset is not exactly `"; "`, or
    /// the header starts or ends with whitespace. Browsers always use `"; "`.
    Separator {
        /// Offset of the separator or whitespace.
        at: usize,
    },
    /// An empty piece (`;;` or `; ;`). Browsers never send one, and Python's
    /// `http.cookies` stops parsing there, hiding every later cookie.
    EmptyPiece {
        /// Offset of the empty piece.
        at: usize,
    },
    /// A CTL other than HTAB. Browsers never send one; HTTP servers reject the
    /// request or pass it through, depending on the stack.
    Control {
        /// Offset of the byte.
        at: usize,
    },
    /// A piece no conforming browser sends (see [`Origin::Impossible`]).
    Impossible {
        /// Index of the piece.
        piece: usize,
        /// Why.
        why: &'static str,
    },
    /// A piece without `=`: a nameless cookie. Valid, but server parsers treat
    /// it as a name, as a value, or drop it.
    Nameless {
        /// Index of the piece.
        piece: usize,
    },
    /// The same name more than once. Browsers send this for cookies of the same
    /// name with different paths or domains (longest path first), and an
    /// attacker on a sibling domain can use it to plant a cookie the server
    /// reads instead of its own: some parsers keep the first, some the last.
    Duplicate {
        /// Indexes of the pieces.
        pieces: Vec<usize>,
    },
    /// A name that starts with `__Secure-` or `__Host-` in another case, such
    /// as `__HOST-sid`. Browsers enforce the prefix for it too, but a server
    /// that compares names case-insensitively cannot tell it from the real one
    /// (§5.4).
    PrefixCase {
        /// Index of the piece.
        piece: usize,
    },
    /// A name or value that starts or ends with a Unicode space other than SP
    /// and HTAB (U+0085, U+00A0, U+1680, U+2000 to U+200A, U+2028, U+2029,
    /// U+202F, U+205F, U+3000, U+FEFF, in UTF-8 or as single bytes 0x85 and
    /// 0xA0). Browsers keep it; parsers that trim Unicode whitespace drop it, so
    /// `\u{2000}__Host-sid` turns into `__Host-sid` there without the browser
    /// having enforced the prefix.
    UnicodeSpace {
        /// Index of the piece.
        piece: usize,
        /// The trimmed name, when stripping the space makes it prefixed.
        makes_prefix: bool,
    },
    /// A name starting with `$` (`$Version`, `$Path`, `$Domain`): RFC 2109 /
    /// RFC 2965 syntax that some servers still interpret.
    Legacy {
        /// Index of the piece.
        piece: usize,
    },
    /// A value in double quotes. Browsers keep the quotes as part of the
    /// value; some parsers strip them and some unescape the inside.
    Quoted {
        /// Index of the piece.
        piece: usize,
    },
    /// A comma in a piece. RFC 2965 separated cookies with commas, and some
    /// parsers still split there.
    Comma {
        /// Index of the piece.
        piece: usize,
    },
    /// A `%XX` escape or a `+` in a name or value. Cookie values are opaque
    /// bytes, but several frameworks percent-decode them, and Rack also turns
    /// `+` into a space.
    Percent {
        /// Index of the piece.
        piece: usize,
    },
    /// A name that is not an RFC 9110 token (§4.1.1 `cookie-name`), such as
    /// `a b` or `a[0]`. Browsers send such names; strict parsers drop the
    /// cookie, others keep it, and PHP renames it.
    NameSyntax {
        /// Index of the piece.
        piece: usize,
    },
    /// A value outside the §4.1.1 `cookie-value` grammar (`cookie-octet`s,
    /// optionally in double quotes): spaces, commas, backslashes, inner
    /// quotes or non-ASCII bytes. Browsers send such values; parsers drop
    /// the cookie, cut the value, or decode it differently.
    ValueSyntax {
        /// Index of the piece.
        piece: usize,
    },
    /// A name that is also a `Set-Cookie` attribute name (`Path`, `Domain`,
    /// `Expires`, `Max-Age`, `Secure`, `HttpOnly`, `SameSite`, `Version`,
    /// `Comment`, `Partitioned`, in any case). Python's `http.cookies` takes it
    /// as an attribute of the cookie before it and hides it.
    Attribute {
        /// Index of the piece.
        piece: usize,
    },
    /// A name with `.`: PHP turns `.` (and spaces and `[`) into `_`, so the
    /// application sees another name.
    Dot {
        /// Index of the piece.
        piece: usize,
    },
    /// A name that is also a property of every JavaScript object
    /// (`constructor`, `toString`, `__proto__`, ...). Parsers that fill a
    /// plain object skip or mishandle it.
    ObjectKey {
        /// Index of the piece.
        piece: usize,
    },
    /// The header is not valid UTF-8. Stacks that need text reject the whole
    /// header or replace bytes; others pass the bytes through.
    NotUtf8 {
        /// Offset of the first invalid byte.
        at: usize,
    },
}

impl Finding {
    /// A short description.
    pub fn describe(&self) -> &'static str {
        match self {
            Finding::Separator { .. } => "separator other than \"; \" (browsers always send \"; \")",
            Finding::EmptyPiece { .. } => "empty piece (Python's http.cookies stops here)",
            Finding::Control { .. } => "control character",
            Finding::Impossible { .. } => "piece no browser sends",
            Finding::Nameless { .. } => "nameless cookie (no '=')",
            Finding::Duplicate { .. } => "same name more than once (first-wins and last-wins parsers disagree)",
            Finding::PrefixCase { .. } => "__Secure-/__Host- prefix in another case",
            Finding::UnicodeSpace { makes_prefix: true, .. } => {
                "Unicode space before a prefix: trimming parsers see a prefixed name the browser never checked"
            }
            Finding::UnicodeSpace { .. } => "Unicode space at the edge of a name or value",
            Finding::Legacy { .. } => "RFC 2109 $-attribute",
            Finding::Quoted { .. } => "quoted value (parsers keep, strip or unescape the quotes)",
            Finding::Comma { .. } => "comma (RFC 2965 parsers split there)",
            Finding::Percent { .. } => "%XX or '+' (decoded by some frameworks)",
            Finding::NameSyntax { .. } => "name is not a token (strict parsers drop the cookie)",
            Finding::ValueSyntax { .. } => "value outside cookie-octet (parsers drop, cut or decode it)",
            Finding::Attribute { .. } => "name is a Set-Cookie attribute name (Python's http.cookies hides it)",
            Finding::Dot { .. } => "name with '.' (PHP renames it)",
            Finding::ObjectKey { .. } => "name is a JavaScript Object.prototype property",
            Finding::NotUtf8 { .. } => "not UTF-8 (text-based stacks reject or replace bytes)",
        }
    }

    /// Only a non-browser client can send a header with this finding.
    pub fn is_structural(&self) -> bool {
        matches!(
            self,
            Finding::Separator { .. }
                | Finding::EmptyPiece { .. }
                | Finding::Control { .. }
                | Finding::Impossible { .. }
        )
    }
}

/// The result of reading a `Cookie` header.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Audit<'a> {
    /// The cookies, in header order.
    pub pieces: Vec<Piece<'a>>,
    /// What is unusual about the header, in order of first occurrence.
    pub findings: Vec<Finding>,
}

impl<'a> Audit<'a> {
    /// A conforming browser could have sent exactly this header (for some set
    /// of stored cookies).
    pub fn from_browser(&self) -> bool {
        !self.findings.iter().any(Finding::is_structural)
    }

    /// The value of the cookie named `name` when there is exactly one.
    /// `Err(n)` when there are `n > 1`: do not guess which one is real.
    pub fn get_unique(&self, name: &[u8]) -> Result<Option<&'a [u8]>, usize> {
        let mut it = self.pieces.iter().filter(|p| p.name == name);
        match (it.next(), it.count()) {
            (None, _) => Ok(None),
            (Some(p), 0) => Ok(Some(p.value)),
            (Some(_), n) => Err(n + 1),
        }
    }

    /// Every value sent for `name`, in header order (most specific path first,
    /// when the header comes from a browser).
    pub fn get_all<'s>(&'s self, name: &'s [u8]) -> impl Iterator<Item = &'a [u8]> + 's {
        self.pieces.iter().filter(move |p| p.name == name).map(|p| p.value)
    }

    /// The cookie named `name` that a server can trust to carry the guarantees
    /// of its `__Secure-` or `__Host-` prefix: the name must start with the
    /// prefix exactly as RFC 6265bis spells it, appear once, and come from a
    /// piece only a named cookie can produce. `None` otherwise.
    pub fn get_prefixed(&self, name: &[u8]) -> Option<&'a [u8]> {
        Prefix::of_exact(name)?;
        let v = self.get_unique(name).ok()??;
        let p = self.pieces.iter().find(|p| p.name == name)?;
        (p.origin == Origin::Named).then_some(v)
    }
}

/// The canonical cookie list of a header: `(name, value)` per piece, with the
/// reading of [`audit`].
pub fn parse(header: &[u8]) -> Vec<(&[u8], &[u8])> {
    audit(header).pieces.into_iter().map(|p| (p.name, p.value)).collect()
}

/// Join several `Cookie` header fields the way RFC 6265bis §4.2.1 allows
/// (HTTP/2 and HTTP/3 may split one cookie-string into several fields).
pub fn join_fields<'a>(fields: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, f) in fields.into_iter().enumerate() {
        if i > 0 {
            out.extend_from_slice(b"; ");
        }
        out.extend_from_slice(f);
    }
    out
}

/// Unicode spaces (other than SP and HTAB) at the start of `s`: the length of
/// the space, when there is one.
pub(crate) fn unicode_space_prefix(s: &[u8]) -> Option<usize> {
    const UTF8: [&[u8]; 18] = [
        "\u{85}".as_bytes(),
        "\u{a0}".as_bytes(),
        "\u{1680}".as_bytes(),
        "\u{2000}".as_bytes(),
        "\u{2001}".as_bytes(),
        "\u{2002}".as_bytes(),
        "\u{2003}".as_bytes(),
        "\u{2004}".as_bytes(),
        "\u{2005}".as_bytes(),
        "\u{2006}".as_bytes(),
        "\u{2007}".as_bytes(),
        "\u{2008}".as_bytes(),
        "\u{2009}".as_bytes(),
        "\u{200a}".as_bytes(),
        "\u{2028}".as_bytes(),
        "\u{2029}".as_bytes(),
        "\u{202f}".as_bytes(),
        "\u{205f}".as_bytes(),
    ];
    const MORE: [&[u8]; 2] = ["\u{3000}".as_bytes(), "\u{feff}".as_bytes()];
    if let Some(u) = UTF8.iter().chain(MORE.iter()).find(|u| s.starts_with(u)) {
        return Some(u.len());
    }
    // Latin-1 readings of the header (WSGI, Node, PHP) see 0x85 and 0xA0 alone.
    matches!(s.first(), Some(0x85 | 0xA0)).then_some(1)
}

pub(crate) fn unicode_space_suffix(s: &[u8]) -> Option<usize> {
    for n in 1..=3.min(s.len()) {
        if unicode_space_prefix(&s[s.len() - n..]) == Some(n) {
            return Some(n);
        }
    }
    None
}

/// Strip Unicode spaces (and WSP) from both ends.
pub(crate) fn trim_unicode(mut s: &[u8]) -> &[u8] {
    loop {
        let t = trim_wsp(s);
        let t = match unicode_space_prefix(t) {
            Some(n) => &t[n..],
            None => t,
        };
        let t = match unicode_space_suffix(t) {
            Some(n) => &t[..t.len() - n],
            None => t,
        };
        if t.len() == s.len() {
            return t;
        }
        s = t;
    }
}

/// Attribute names that Python's `http.cookies` reserves.
const ATTRIBUTES: [&[u8]; 10] = [
    b"expires",
    b"path",
    b"comment",
    b"domain",
    b"max-age",
    b"secure",
    b"httponly",
    b"version",
    b"samesite",
    b"partitioned",
];

/// Properties of `Object.prototype` (and `__proto__`).
const OBJECT_KEYS: [&[u8]; 12] = [
    b"__proto__",
    b"constructor",
    b"hasOwnProperty",
    b"isPrototypeOf",
    b"propertyIsEnumerable",
    b"toLocaleString",
    b"toString",
    b"valueOf",
    b"__defineGetter__",
    b"__defineSetter__",
    b"__lookupGetter__",
    b"__lookupSetter__",
];

fn is_object_key(name: &[u8]) -> bool {
    OBJECT_KEYS.contains(&name)
}

/// Classify one trimmed, non-empty piece.
fn classify(raw: &[u8]) -> (&[u8], &[u8], Origin, Option<&'static str>) {
    let nameless_ok = Prefix::of_ci(raw).is_none() && raw.len() <= MAX_NAME_VALUE;
    let Some(k) = raw.iter().position(|&b| b == b'=') else {
        let why = (!nameless_ok).then_some(if raw.len() > MAX_NAME_VALUE {
            "longer than 4096 octets"
        } else {
            "a nameless cookie cannot start with __Secure- or __Host-"
        });
        return (&raw[..0], raw, if nameless_ok { Origin::Nameless } else { Origin::Impossible }, why);
    };
    let (n, v) = (&raw[..k], &raw[k + 1..]);
    let (name, value) = (trim_wsp(n), trim_wsp(v));
    let named_ok = !n.is_empty()
        && !is_wsp(n[n.len() - 1])
        && !v.first().is_some_and(|&b| is_wsp(b))
        && name.len() + value.len() <= MAX_NAME_VALUE;
    let origin = match (named_ok, nameless_ok) {
        (true, true) => Origin::Either,
        (true, false) => Origin::Named,
        (false, true) => Origin::Nameless,
        (false, false) => Origin::Impossible,
    };
    let why = match origin {
        Origin::Impossible if n.is_empty() => Some("empty name before '=' and the value starts with a prefix"),
        Origin::Impossible if name.len() + value.len() > MAX_NAME_VALUE => Some("longer than 4096 octets"),
        Origin::Impossible => Some("whitespace around '=' in a prefixed cookie"),
        _ => None,
    };
    match origin {
        Origin::Nameless => (&raw[..0], raw, origin, None),
        _ => (name, value, origin, why),
    }
}

/// Read a `Cookie` header: the cookies, and what a server should know about it.
pub fn audit(header: &[u8]) -> Audit<'_> {
    let mut a = Audit::default();
    for (at, &b) in header.iter().enumerate() {
        if is_forbidden_ctl(b) {
            a.findings.push(Finding::Control { at });
        }
    }
    if let Err(e) = core::str::from_utf8(header) {
        a.findings.push(Finding::NotUtf8 { at: e.valid_up_to() });
    }
    if header.first().is_some_and(|&b| is_wsp(b)) {
        a.findings.push(Finding::Separator { at: 0 });
    }
    let mut start = 0;
    let mut first = true;
    loop {
        let end = header[start..].iter().position(|&b| b == b';').map_or(header.len(), |i| start + i);
        let seg = &header[start..end];
        // The separator: "; " exactly before every piece but the first.
        if !first {
            let ok = seg.len() >= 2 && seg[0] == b' ' && !is_wsp(seg[1]);
            if !ok && !trim_wsp(seg).is_empty() {
                a.findings.push(Finding::Separator { at: start - 1 });
            }
        }
        let lead = seg.iter().take_while(|&&b| is_wsp(b)).count();
        let raw = trim_wsp(seg);
        if raw.is_empty() {
            if !(first && end == header.len()) {
                a.findings.push(Finding::EmptyPiece { at: start });
            }
        } else {
            if seg.last().is_some_and(|&b| is_wsp(b)) {
                a.findings.push(Finding::Separator { at: end - 1 });
            }
            let (name, value, origin, why) = classify(raw);
            let piece = a.pieces.len();
            if let Some(why) = why {
                a.findings.push(Finding::Impossible { piece, why });
            }
            a.pieces.push(Piece { at: start + lead, raw, name, value, origin });
        }
        if end == header.len() {
            break;
        }
        start = end + 1;
        first = false;
    }
    // Per-piece notes.
    for (i, p) in a.pieces.iter().enumerate() {
        if p.origin == Origin::Nameless {
            a.findings.push(Finding::Nameless { piece: i });
        }
        if Prefix::of_ci(p.name).is_some() && Prefix::of_exact(p.name).is_none() {
            a.findings.push(Finding::PrefixCase { piece: i });
        }
        let edge = |s: &[u8]| unicode_space_prefix(s).is_some() || unicode_space_suffix(s).is_some();
        if edge(p.name) || edge(p.value) {
            let stripped = trim_unicode(p.name);
            let makes_prefix = Prefix::of_ci(stripped).is_some() && Prefix::of_ci(p.name).is_none();
            a.findings.push(Finding::UnicodeSpace { piece: i, makes_prefix });
        }
        if p.name.first() == Some(&b'$') {
            a.findings.push(Finding::Legacy { piece: i });
        }
        if p.value.len() >= 2 && p.value[0] == b'"' && p.value[p.value.len() - 1] == b'"' {
            a.findings.push(Finding::Quoted { piece: i });
        }
        if p.raw.contains(&b',') {
            a.findings.push(Finding::Comma { piece: i });
        }
        let pct = |s: &[u8]| s.windows(3).any(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit());
        if pct(p.name) || pct(p.value) || p.name.contains(&b'+') || p.value.contains(&b'+') {
            a.findings.push(Finding::Percent { piece: i });
        }
        if p.origin != Origin::Nameless {
            if p.name.is_empty() || !p.name.iter().all(|&b| is_tchar(b)) {
                a.findings.push(Finding::NameSyntax { piece: i });
            }
            let v = p.value;
            let inner = if v.len() >= 2 && v[0] == b'"' && v[v.len() - 1] == b'"' { &v[1..v.len() - 1] } else { v };
            if !inner.iter().all(|&b| is_cookie_octet(b)) {
                a.findings.push(Finding::ValueSyntax { piece: i });
            }
            if ATTRIBUTES.iter().any(|a| p.name.eq_ignore_ascii_case(a)) {
                a.findings.push(Finding::Attribute { piece: i });
            }
            if p.name.contains(&b'.') {
                a.findings.push(Finding::Dot { piece: i });
            }
            if is_object_key(p.name) {
                a.findings.push(Finding::ObjectKey { piece: i });
            }
        }
    }
    // Duplicates, by first occurrence.
    for (i, p) in a.pieces.iter().enumerate() {
        if a.pieces[..i].iter().any(|q| q.name == p.name) {
            continue;
        }
        let same: Vec<usize> = (i..a.pieces.len()).filter(|&j| a.pieces[j].name == p.name).collect();
        if same.len() > 1 {
            a.findings.push(Finding::Duplicate { pieces: same });
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_headers() {
        let a = audit(b"a=b; c; d==e; __Host-x=1");
        assert!(a.from_browser(), "{:?}", a.findings);
        let got: Vec<_> = a.pieces.iter().map(|p| (p.name, p.value, p.origin)).collect();
        assert_eq!(
            got,
            [
                (&b"a"[..], &b"b"[..], Origin::Either),
                (&b""[..], &b"c"[..], Origin::Nameless),
                (&b"d"[..], &b"=e"[..], Origin::Either),
                (&b"__Host-x"[..], &b"1"[..], Origin::Named),
            ]
        );
        assert_eq!(a.get_prefixed(b"__Host-x"), Some(&b"1"[..]));
        assert_eq!(audit(b"").pieces.len(), 0);
        assert!(audit(b"").from_browser());
    }

    #[test]
    fn not_from_browser() {
        for h in [&b"a=b;c=d"[..], b"a=b;  c=d", b" a=b", b"a=b ", b"a=b; ; c=d", b"a=b;", b"__Host-x", b"__Host-x =1"]
        {
            assert!(!audit(h).from_browser(), "{}", core::str::from_utf8(h).unwrap());
        }
        // A nameless cookie may hold anything else, spaces around '=' included.
        let a = audit(b"a =b");
        assert!(a.from_browser());
        assert_eq!((a.pieces[0].name, a.pieces[0].value), (&b""[..], &b"a =b"[..]));
    }

    #[test]
    fn findings() {
        let a = audit("sid=1; \u{2000}__Host-sid=2; __HOST-x=3; $Version=1; q=\"a\"; sid=4".as_bytes());
        assert!(a.findings.contains(&Finding::UnicodeSpace { piece: 1, makes_prefix: true }));
        assert!(a.findings.contains(&Finding::PrefixCase { piece: 2 }));
        assert!(a.findings.contains(&Finding::Legacy { piece: 3 }));
        assert!(a.findings.contains(&Finding::Quoted { piece: 4 }));
        assert!(a.findings.contains(&Finding::Duplicate { pieces: alloc::vec![0, 5] }));
        assert_eq!(a.get_unique(b"sid"), Err(2));
    }
}
