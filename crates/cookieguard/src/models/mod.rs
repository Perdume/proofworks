//! Models of how server stacks read a `Cookie` header.
//!
//! Each model reproduces one real parser byte for byte, and is checked against
//! that parser on every header of the corpus in `tests/common/corpus.rs`
//! (digests of the real results in `tests/data/oracle-record.tsv`; the
//! harnesses are in `research/cookieguard/oracles/`).
//!
//! A model returns what the application gets: the list of `(name, value)`
//! pairs in the order the stack exposes them, after the stack's own
//! decoding. Names and values are bytes. Stacks that work on text are mapped
//! back to bytes the way they decoded the header: Python, Node and PHP read
//! the header as Latin-1, so a code point up to U+00FF is one byte, and code
//! points above U+00FF (only produced by decoding steps such as
//! `decodeURIComponent`) are written in UTF-8; Tomcat decodes values as UTF-8,
//! so its values are UTF-8.

use alloc::vec::Vec;

mod go;
mod node;
mod php;
mod python;
mod rack;
mod rustcookie;
mod tomcat;
mod werkzeug;

/// One cookie as a stack exposes it. The value is `None` where the stack has
/// a name without a value (Rack's `nil`).
pub type Pair = (Vec<u8>, Option<Vec<u8>>);

/// What a stack makes of a header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    /// The cookies, in the order the stack exposes them.
    Ok(Vec<Pair>),
    /// The stack raises an error for the whole header.
    Err(&'static str),
}

impl Output {
    /// The cookies (none for an error).
    pub fn pairs(&self) -> &[Pair] {
        match self {
            Output::Ok(p) => p,
            Output::Err(_) => &[],
        }
    }
}

/// Which value `cookies[name]` returns when a name occurs more than once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// The first one in the header.
    First,
    /// The last one in the header.
    Last,
}

/// A modeled server stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Model {
    /// Go `net/http` `Request.Cookies` (Go 1.24).
    Go,
    /// Python `http.cookies.SimpleCookie` (3.13): Bottle, CherryPy, aiohttp's
    /// legacy path, CGI scripts.
    Python,
    /// Django `django.http.cookie.parse_cookie` (6.1): Django, and Tornado
    /// (which copies it).
    Django,
    /// Werkzeug `parse_cookie` (3.1): Flask.
    Werkzeug,
    /// npm `cookie` 0.7.2 `parse`: Express through cookie-parser.
    NodeCookie07,
    /// npm `cookie` 2.0.2 `parseCookie`.
    NodeCookie2,
    /// Rack `Utils.parse_cookies_header` (3.2): Rails, Sinatra.
    Rack,
    /// Tomcat 11 `Rfc6265CookieProcessor` and `Request.convertCookies`:
    /// Spring Boot, Jakarta EE servers built on Tomcat.
    Tomcat,
    /// PHP 8.3 `$_COOKIE`, flattened (`a[b]` is the key `b` of the array `a`,
    /// written `a[b]`).
    Php,
    /// Rust `cookie` 0.18 `Cookie::split_parse`, successful items (actix-web,
    /// axum-extra and Rocket build on the crate).
    RustCookie,
}

impl Model {
    /// Every model.
    pub const ALL: [Model; 10] = [
        Model::Go,
        Model::Python,
        Model::Django,
        Model::Werkzeug,
        Model::NodeCookie07,
        Model::NodeCookie2,
        Model::Rack,
        Model::Tomcat,
        Model::Php,
        Model::RustCookie,
    ];

    /// Short identifier, as in the oracle record.
    pub fn id(self) -> &'static str {
        match self {
            Model::Go => "go",
            Model::Python => "python",
            Model::Django => "django",
            Model::Werkzeug => "werkzeug",
            Model::NodeCookie07 => "node-cookie-0.7",
            Model::NodeCookie2 => "node-cookie-2",
            Model::Rack => "rack",
            Model::Tomcat => "tomcat",
            Model::Php => "php",
            Model::RustCookie => "rust-cookie",
        }
    }

    /// The model with identifier `id`.
    pub fn from_id(id: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.id() == id)
    }

    /// The parser and the frameworks that use it.
    pub fn describe(self) -> &'static str {
        match self {
            Model::Go => "Go net/http 1.24 Request.Cookies",
            Model::Python => "Python 3.13 http.cookies.SimpleCookie (Bottle, CherryPy)",
            Model::Django => "Django 6.1 parse_cookie (Django, Tornado)",
            Model::Werkzeug => "Werkzeug 3.1 parse_cookie (Flask)",
            Model::NodeCookie07 => "npm cookie 0.7.2 (Express via cookie-parser)",
            Model::NodeCookie2 => "npm cookie 2.0.2",
            Model::Rack => "Rack 3.2 parse_cookies_header (Rails, Sinatra)",
            Model::Tomcat => "Tomcat 11 Rfc6265CookieProcessor (Spring Boot)",
            Model::Php => "PHP 8.3 $_COOKIE",
            Model::RustCookie => "Rust cookie 0.18 split_parse (actix-web, axum-extra, Rocket)",
        }
    }

    /// What `cookies[name]` gives for a repeated name. For stacks that build a
    /// map ([`Output`] already has one entry per name) this is how the map was
    /// filled; for stacks that keep a list it is what the usual accessor does
    /// (`Request.Cookie`, `MultiDict.__getitem__`, the first matching
    /// `jakarta.servlet.http.Cookie`, `CookieJar::add` replacing earlier ones).
    pub fn lookup(self) -> Lookup {
        match self {
            Model::Python | Model::Django | Model::RustCookie => Lookup::Last,
            _ => Lookup::First,
        }
    }

    /// Run the model on a `Cookie` header value.
    pub fn parse(self, header: &[u8]) -> Output {
        match self {
            Model::Go => Output::Ok(go::parse(header)),
            Model::Python => python::simple_cookie(header),
            Model::Django => Output::Ok(python::django(header)),
            Model::Werkzeug => Output::Ok(werkzeug::parse(header)),
            Model::NodeCookie07 => Output::Ok(node::parse(header, node::Version::V07)),
            Model::NodeCookie2 => Output::Ok(node::parse(header, node::Version::V2)),
            Model::Rack => Output::Ok(rack::parse(header)),
            Model::Tomcat => Output::Ok(tomcat::parse(header)),
            Model::Php => Output::Ok(php::parse(header)),
            Model::RustCookie => rustcookie::parse(header),
        }
    }

    /// The value `cookies[name]` returns.
    pub fn get<'o>(self, out: &'o Output, name: &[u8]) -> Option<Option<&'o [u8]>> {
        let mut it = out.pairs().iter().filter(|(n, _)| n == name);
        let p = match self.lookup() {
            Lookup::First => it.next(),
            Lookup::Last => it.next_back(),
        }?;
        Some(p.1.as_deref())
    }
}

/// Bytes of a Latin-1 string, where code points above U+00FF are in UTF-8.
pub(crate) fn push_char(out: &mut Vec<u8>, c: char) {
    let u = u32::from(c);
    if u < 0x100 {
        out.push(u as u8);
    } else {
        let mut buf = [0u8; 4];
        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    }
}

/// Hex digit value.
pub(crate) fn hexval(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
