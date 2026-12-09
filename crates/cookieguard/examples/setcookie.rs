//! Set-Cookie boundary corpus for `make verify-full`, checked against an
//! independent reading of RFC 6265bis (research/cookieguard/spec/reference.py).
//!
//!     cargo run --release -p cookieguard --example setcookie -- gen LINES.hex
//!     cargo run --release -p cookieguard --example setcookie -- parse LINES.hex > cookieguard.txt
//!
//! The corpus stresses what CANDIDATES-14 gate 5 names: OWS, control
//! characters, Max-Age and Expires boundaries, and the length limits.
use std::fmt::Write as _;

#[path = "../tests/common/corpus.rs"]
mod corpus;

use cookieguard::date::CookieDate;
use cookieguard::set_cookie::{self, Attribute, SameSite};

const AGE_LIMIT: i64 = 400 * 86_400;

const DATE_TOKENS: &[&str] = &[
    "Wed",
    "09",
    "9",
    "Jun",
    "june",
    "JUN",
    "Ju",
    "2021",
    "21",
    "69",
    "70",
    "99",
    "100",
    "1600",
    "1601",
    "9999",
    "10000",
    "0",
    "00",
    "000",
    "10:18:14",
    "23:59:59",
    "24:00:00",
    "23:60:00",
    "23:59:60",
    "1:2:3",
    "001:00:00",
    "12:34:567",
    "GMT",
    "Feb",
    "29",
    "30",
    "31",
    "32",
    "2000",
    "1900",
    "2100",
    "Thu",
    "01",
    "1970",
    "12abc",
    "2021x",
    "10:18:14z",
    "Junk",
    "1:2",
    "x10:18:14",
    "\u{e9}",
    "Dec",
    "Apr",
    "+",
    "\x7f",
];
const DATE_DELIMS: &[&str] = &[" ", ",", "-", "\t", "/", ", ", "  ", "@", "~"];
const MAX_AGE: &[&str] = &[
    "0",
    "-0",
    "-1",
    "1",
    "007",
    "+1",
    "34560000",
    "34560001",
    "9223372036854775807",
    "9223372036854775808",
    "-9223372036854775808",
    "-9223372036854775809",
    "99999999999999999999999",
    "-99999999999999999999999",
    "",
    "1a",
    "1 2",
    "--1",
    "-",
    "1.5",
    "\u{0661}",
    " 1",
    "1 ",
];
const TOKENS: &[&[u8]] = &[
    b"a",
    b"b",
    b"sid",
    b"__Host-x",
    b"=",
    b";",
    b"; ",
    b" ",
    b"\t",
    b"  ",
    b"\x00",
    b"\x01",
    b"\x0b",
    b"\x0d",
    b"\x0a",
    b"\x1f",
    b"\x7f",
    b"\x80",
    b"\xff",
    b"\"",
    b",",
    b"Expires",
    b"expires",
    b"EXPIRES",
    b"Max-Age",
    b"max-age",
    b"MAX-AGE",
    b"Domain",
    b"domain",
    b".",
    b".Example.COM",
    b"Path",
    b"path",
    b"/",
    b"/a b",
    b"Secure",
    b"secure",
    b"HttpOnly",
    b"httponly",
    b"SameSite",
    b"samesite",
    b"None",
    b"Strict",
    b"LAX",
    b"lax",
    b"x",
    b"Partitioned",
    b"Version",
    b"1",
    b"-1",
    b"0",
];

fn generate() -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut rng = corpus::Rng::new(0x5e7c_00c1e);
    // Expires: every date of up to 3 tokens with one delimiter, then random
    // dates of 4 to 7 tokens with random delimiters.
    for a in DATE_TOKENS {
        for b in DATE_TOKENS {
            for d in &DATE_DELIMS[..3] {
                out.push(format!("a=b; Expires={a}{d}{b}").into_bytes());
                for c in DATE_TOKENS.iter().step_by(3) {
                    out.push(format!("a=b; expires={d}{a}{d}{b} {c}{d}").into_bytes());
                }
            }
        }
    }
    for _ in 0..150_000 {
        let mut s = String::from("a=b; Expires=");
        for i in 0..4 + rng.below(4) {
            if i > 0 || rng.below(4) == 0 {
                s.push_str(DATE_DELIMS[rng.below(DATE_DELIMS.len())]);
            }
            s.push_str(DATE_TOKENS[rng.below(DATE_TOKENS.len())]);
        }
        out.push(s.into_bytes());
    }
    // Structured dates: one day, month, year and time token each, in a
    // random order, near the validity boundaries (leap years, month ends,
    // two-digit years, 23:59:59), sometimes with a junk token.
    const DAYS: &[&str] = &["1", "01", "28", "29", "30", "31", "32", "0", "00", "001", "9x", "31st"];
    const MONTHS: &[&str] = &["Jan", "feb", "FEBRUARY", "Apr", "jun", "Sep", "Nov", "Dec", "Fe", "Febr", "xJan"];
    const YEARS: &[&str] = &[
        "1600", "1601", "1900", "2000", "2100", "2024", "2023", "69", "70", "99", "00", "0", "100", "9999", "10000",
        "1999x",
    ];
    const TIMES: &[&str] =
        &["0:0:0", "00:00:00", "23:59:59", "24:00:00", "23:60:00", "23:59:60", "9:5:7", "09:05:07z", "123:0:0"];
    for _ in 0..120_000 {
        let mut parts = vec![
            DAYS[rng.below(DAYS.len())],
            MONTHS[rng.below(MONTHS.len())],
            YEARS[rng.below(YEARS.len())],
            TIMES[rng.below(TIMES.len())],
        ];
        if rng.below(3) == 0 {
            parts.push(DATE_TOKENS[rng.below(DATE_TOKENS.len())]);
        }
        for i in (1..parts.len()).rev() {
            parts.swap(i, rng.below(i + 1));
        }
        let mut s = String::from("a=b; Expires=");
        for (i, p) in parts.iter().enumerate() {
            if i > 0 {
                s.push_str(DATE_DELIMS[rng.below(DATE_DELIMS.len())]);
            }
            s.push_str(p);
        }
        out.push(s.into_bytes());
    }
    // Max-Age with whitespace around it and around '='.
    for v in MAX_AGE {
        for ws in ["", " ", "\t", " \t "] {
            out.push(format!("a=b; Max-Age{ws}={ws}{v}{ws}").into_bytes());
            out.push(format!("a=b;max-age={v}; Max-Age=1;MAX-AGE={ws}{v}").into_bytes());
        }
    }
    // Length limits: name + value around 4096, attribute values around 1024.
    for n in [0usize, 1, 2048, 4095, 4096] {
        for v in [0usize, 1, 2048, 4095, 4096] {
            for extra in [0usize, 1] {
                if n + v + extra > 4098 || n + v + extra < 4094 && n + v != 0 {
                    continue;
                }
                let mut l = vec![b'n'; n];
                l.push(b'=');
                l.extend(std::iter::repeat_n(b'v', v + extra));
                out.push(l);
            }
        }
    }
    for len in [1022usize, 1023, 1024, 1025, 1026] {
        for attr in ["Path=/", "Domain=", "Expires=Wed, 09 Jun 2021 10:18:14 GMT", "Max-Age=1", "SameSite=Lax"] {
            let pad = len.saturating_sub(attr.len() - attr.find('=').unwrap() - 1);
            out.push(format!("a=b; {attr}{} ; Secure", " ".repeat(0) + &"x".repeat(pad)).into_bytes());
            out.push(format!("a=b; {attr}{}{} ; Secure", "\t".repeat(3), "0".repeat(pad)).into_bytes());
        }
    }
    // Structure: random token sequences.
    for _ in 0..250_000 {
        let mut l = Vec::new();
        for _ in 0..1 + rng.below(12) {
            l.extend_from_slice(TOKENS[rng.below(TOKENS.len())]);
        }
        out.push(l);
    }
    out
}

fn show(c: &set_cookie::SetCookie<'_>) -> String {
    let mut s = String::new();
    let hex = |b: &[u8]| {
        b.iter().fold(String::new(), |mut s, x| {
            let _ = write!(s, "{x:02x}");
            s
        })
    };
    let _ = write!(s, "N{} V{}", hex(c.name), hex(c.value));
    for a in &c.attributes {
        match a {
            Attribute::Expires(CookieDate { year, month, day, hour, minute, second }) => {
                let _ = write!(s, " expires={year}-{month}-{day}-{hour}-{minute}-{second}");
            }
            Attribute::MaxAge(n) => {
                let n = (*n).min(AGE_LIMIT);
                if n <= 0 {
                    s.push_str(" max-age=expire");
                } else {
                    let _ = write!(s, " max-age={n}");
                }
            }
            Attribute::Domain(d) => {
                let _ = write!(s, " domain={}", hex(d));
            }
            Attribute::Path(Some(p)) => {
                let _ = write!(s, " path={}", hex(p));
            }
            Attribute::Path(None) => s.push_str(" path=default"),
            Attribute::Secure => s.push_str(" secure"),
            Attribute::HttpOnly => s.push_str(" httponly"),
            Attribute::SameSite(e) => {
                let e = match e {
                    SameSite::Default => "Default",
                    SameSite::None => "None",
                    SameSite::Strict => "Strict",
                    SameSite::Lax => "Lax",
                };
                let _ = write!(s, " samesite={e}");
            }
        }
    }
    s
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let usage = "usage: setcookie gen|parse FILE";
    let (mode, path) = (args.get(1).expect(usage), args.get(2).expect(usage));
    match mode.as_str() {
        "gen" => {
            let lines = generate();
            let mut s = String::new();
            for l in &lines {
                s.push_str(&corpus::hex(l));
                s.push('\n');
            }
            std::fs::write(path, s).unwrap();
            eprintln!("setcookie: {} lines", lines.len());
        }
        "parse" => {
            let text = std::fs::read_to_string(path).unwrap();
            let mut out = String::new();
            for l in text.lines() {
                let b: Vec<u8> =
                    (0..l.len()).step_by(2).map(|i| u8::from_str_radix(&l[i..i + 2], 16).unwrap()).collect();
                match set_cookie::parse(&b) {
                    Err(_) => out.push_str("ignore"),
                    Ok(c) => out.push_str(&show(&c)),
                }
                out.push('\n');
            }
            print!("{out}");
        }
        _ => panic!("{usage}"),
    }
}
