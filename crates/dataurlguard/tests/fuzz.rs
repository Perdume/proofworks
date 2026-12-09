//! Gate 4 and robustness: exhaustive base64 and marker checks, URL parser
//! idempotence, and random data: URLs (deterministic seed).

mod common;
use common::json::quote;
use dataurlguard::models::Backend;
use dataurlguard::{base64, canonical, check, parse};

/// Infra "forgiving-base64 decode", step by step on code points.
fn reference_forgiving(data: &str) -> Option<Vec<u8>> {
    let mut d: Vec<char> = data.chars().filter(|c| !matches!(c, '\t' | '\n' | '\x0c' | '\r' | ' ')).collect();
    if d.len() % 4 == 0 {
        if d.ends_with(&['=', '=']) {
            d.truncate(d.len() - 2);
        } else if d.ends_with(&['=']) {
            d.truncate(d.len() - 1);
        }
    }
    if d.len() % 4 == 1 {
        return None;
    }
    const A: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let mut buffer: Vec<bool> = Vec::new();
    for c in d {
        let v = A.find(c)?;
        for k in (0..6).rev() {
            buffer.push(v >> k & 1 == 1);
        }
        if buffer.len() == 24 {
            for byte in buffer.chunks(8) {
                out.push(byte.iter().fold(0u8, |a, &b| a << 1 | b as u8));
            }
            buffer.clear();
        }
    }
    match buffer.len() {
        12 => buffer.truncate(8),
        18 => buffer.truncate(16),
        _ => {}
    }
    for byte in buffer.chunks(8) {
        out.push(byte.iter().fold(0u8, |a, &b| a << 1 | b as u8));
    }
    Some(out)
}

fn strings(alphabet: &[char], max_len: usize, mut f: impl FnMut(&str)) {
    let mut idx: Vec<usize> = Vec::new();
    loop {
        let s: String = idx.iter().map(|&i| alphabet[i]).collect();
        f(&s);
        // next string in length-then-lexicographic order
        let mut k = idx.len();
        loop {
            if k == 0 {
                if idx.len() == max_len {
                    return;
                }
                idx = vec![0; idx.len() + 1];
                break;
            }
            k -= 1;
            idx[k] += 1;
            if idx[k] < alphabet.len() {
                break;
            }
            idx[k] = 0;
        }
    }
}

/// Every string of length <= 7 over a hostile 8-symbol alphabet: the
/// decoder equals the spec-literal reference.
#[test]
fn base64_exhaustive_against_reference() {
    let alphabet = ['A', 'w', '+', '=', ' ', '\x0c', '-', '\u{e9}'];
    let (mut n, mut ok) = (0u64, 0u64);
    strings(&alphabet, 7, |s| {
        let bytes: Vec<u8> = s.chars().map(|c| c as u32 as u8).collect();
        let got = base64::forgiving_decode(&bytes);
        assert_eq!(got, reference_forgiving(s), "{}", quote(s));
        n += 1;
        ok += got.is_some() as u64;
    });
    println!("fuzz: forgiving-base64 = reference on all {n} strings of length <= 7 ({ok} valid)");
}

/// The same strings as a data: URL body, through the URL parser and the
/// processor, against the reference and against the data-url crate's
/// streaming decoder (an independent algorithm).
#[test]
fn base64_bodies_exhaustive() {
    let alphabet = ['A', 'w', '/', '=', ' ', '\x0c', '\t', '%'];
    let mut n = 0u64;
    strings(&alphabet, 6, |s| {
        let url = format!("data:;base64,{s}");
        let ours = parse(&url).ok().map(|d| d.body);
        // What the URL parser hands the processor: tab removed, trailing
        // spaces stripped, '%' kept (no hex digits follow in this alphabet
        // except via "%" + nothing).
        let body: String = url["data:;base64,".len()..].chars().filter(|&c| c != '\t').collect();
        let body = body.trim_end_matches(|c: char| c <= ' ');
        assert_eq!(ours, reference_forgiving(body), "{}", quote(&url));
        let rdu = Backend::RustDataUrl.decode(&url).ok().map(|d| d.body);
        assert_eq!(rdu, ours, "data-url crate disagrees on {}", quote(&url));
        n += 1;
    });
    println!("fuzz: {n} base64 bodies (length <= 6): processor = reference = data-url crate");
}

/// The `;base64` marker: every combination of separator, spaces, case and
/// surrounding text, against a direct reading of the Fetch Standard step.
#[test]
fn base64_marker_exhaustive() {
    let mut n = 0;
    let prefixes = ["", "x/y", "x/y;a=b", " ", "text/html ", ";"];
    let seps = ["", ";", ";;", "=", "%3B", "\x0c;"];
    let words: Vec<String> = (0..64u32)
        .map(|m| "base64".chars().enumerate().map(|(i, c)| if m >> i & 1 == 1 { c.to_ascii_uppercase() } else { c }).collect())
        .chain(["base 64", "bas64", "base64x", "xbase64", "%62ase64"].iter().map(|s| s.to_string()))
        .collect();
    for p in prefixes {
        for sep in seps {
            for pre in 0..3 {
                for w in &words {
                    for post in 0..3 {
                        let mime = format!("{p}{sep}{}{w}{}", " ".repeat(pre), " ".repeat(post));
                        let d = parse(&format!("data:{mime},WA")).unwrap();
                        // Fetch: strip leading/trailing ASCII whitespace, then
                        // "ends with ';', zero or more spaces, base64 (any case)".
                        let m = mime.trim_matches(' ');
                        let lower = m.to_ascii_lowercase();
                        let want = lower.strip_suffix("base64").map(|rest| rest.trim_end_matches(' ').ends_with(';')).unwrap_or(false);
                        assert_eq!(d.base64, want, "{}", quote(&mime));
                        assert_eq!(d.body, if want { b"X".to_vec() } else { b"WA".to_vec() });
                        n += 1;
                    }
                }
            }
        }
    }
    println!("fuzz: ;base64 marker decided as specified for {n} type strings");
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "data:",
    "DATA:",
    "data://",
    ",",
    ",",
    ",",
    "data:/",
    "//",
    "/",
    "/./",
    "/../",
    "..",
    ".",
    "%2e",
    ";",
    ",",
    ";base64",
    "; BASE64",
    "base64",
    "=",
    "==",
    "#",
    "?",
    "@",
    ":",
    "[",
    "]",
    "[::1]",
    " ",
    "\t",
    "\n",
    "\r",
    "\x0c",
    "\0",
    "%",
    "%2",
    "%20",
    "%3B",
    "%2C",
    "%23",
    "%FF",
    "%C3%A9",
    "+",
    "-",
    "_",
    "\"",
    "\\",
    "<",
    ">",
    "^",
    "`",
    "{",
    "|",
    "é",
    "†",
    "💩",
    "\u{2028}",
    "\u{85}",
    "\u{a0}",
    "\u{feff}",
    "text/html",
    "image/svg+xml",
    "text/plain",
    "charset=",
    "UTF-8",
    "x",
    "PGI+",
    "WA",
    "AAAA",
    "<script>",
    "a=b",
    "80",
    "65536",
    "u:p@",
];

/// URL serializer/parser idempotence on random data: URLs.
#[test]
fn url_parse_serialize_idempotent() {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let mut parsed = 0;
    for _ in 0..100_000 {
        let n = 1 + rng.below(8);
        let s: String = std::iter::once("data:").chain((0..n).map(|_| PIECES[rng.below(PIECES.len())])).collect();
        let Ok(u) = dataurlguard::url::parse(&s) else { continue };
        parsed += 1;
        let s1 = u.serialize(false);
        let u2 = dataurlguard::url::parse(&s1).unwrap_or_else(|e| panic!("{} -> {} fails: {e:?}", quote(&s), quote(&s1)));
        assert_eq!(u2.serialize(false), s1, "not idempotent: {}", quote(&s));
        // The data: URL processor reads the same thing from both.
        assert_eq!(dataurlguard::process(&u2), dataurlguard::process(&u), "{}", quote(&s));
    }
    println!("fuzz: 100000 random data: URLs, {parsed} parsed, serialization idempotent");
}

/// Random data: URLs: nothing panics, and the canonical form of every URL
/// browsers load keeps body and type and has no backend finding.
#[test]
fn random_urls_robust_and_canonical() {
    let mut rng = Rng(0xD1B54A32D192ED03);
    let (mut loaded, mut flagged) = (0, 0);
    for _ in 0..100_000 {
        let n = 1 + rng.below(10);
        let mut s: String = (0..n).map(|_| PIECES[rng.below(PIECES.len())]).collect();
        if rng.below(4) != 0 {
            s.insert_str(0, "data:");
        }
        let r = check(&s);
        flagged += !r.findings.is_empty() as u32;
        for b in Backend::ALL {
            let _ = b.decode(&s);
        }
        if let Ok(d) = &r.browser {
            loaded += 1;
            let c = canonical(&s).unwrap();
            let d2 = parse(&c).unwrap();
            assert_eq!((&d2.body, d2.mime_type.essence()), (&d.body, d.mime_type.essence()), "{}", quote(&s));
            let rc = check(&c);
            assert!(rc.findings.is_empty() && rc.canonical, "{} -> {} {:?}", quote(&s), quote(&c), rc.findings);
        }
    }
    println!("fuzz: 100000 random URLs, {loaded} loaded by browsers, {flagged} with backend findings, 0 panics, canonical forms clean");
}
