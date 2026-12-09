#![allow(dead_code)]
//! Shared helpers: the escaped-TSV format of tests/data/*.tsv.

/// Undo the TSV escaping: \\ \t \n \r \u{X}; `\N` is None.
pub fn unesc(s: &str) -> Option<String> {
    if s == "\\N" {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('\\') => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('u') => {
                assert_eq!(it.next(), Some('{'));
                let mut hex = String::new();
                for d in it.by_ref() {
                    if d == '}' {
                        break;
                    }
                    hex.push(d);
                }
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
            }
            other => panic!("bad escape {other:?} in {s:?}"),
        }
    }
    Some(out)
}

/// Escape for logs and recorded files (inverse of `unesc`).
pub fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || ('\u{80}'..='\u{9f}').contains(&c) || matches!(c, '\u{2028}' | '\u{2029}') => {
                o.push_str(&format!("\\u{{{:x}}}", c as u32))
            }
            c => o.push(c),
        }
    }
    o
}

/// Escape like the oracle record (esc.py / main.go): `esc`, plus `\\xHH`
/// for bytes that are not valid UTF-8, and a leading `#` as `\\u{23}`.
pub fn esc_bytes(b: &[u8]) -> String {
    let mut o = String::new();
    for chunk in b.utf8_chunks() {
        o.push_str(&esc(chunk.valid()));
        for x in chunk.invalid() {
            o.push_str(&format!("\\x{x:02x}"));
        }
    }
    lead(o)
}

/// `esc` with the record's leading-`#` rule.
pub fn esc_rec(s: &str) -> String {
    lead(esc(s))
}

fn lead(o: String) -> String {
    match o.strip_prefix('#') {
        Some(r) => format!("\\u{{23}}{r}"),
        None => o,
    }
}

/// Rows of a data file (comments skipped), split on tabs.
/// `URLGUARD_RECORD=<path>` replaces `oracle-record.tsv` and
/// `URLGUARD_IDNA_RECORD=<path>` `pyclients-idna-record.tsv` (fresh runs of
/// `make verify-full`).
pub fn rows(name: &str) -> Vec<Vec<String>> {
    let var = match name {
        "oracle-record.tsv" => "URLGUARD_RECORD",
        "pyclients-idna-record.tsv" => "URLGUARD_IDNA_RECORD",
        _ => "",
    };
    let path = match std::env::var(var) {
        Ok(p) if !var.is_empty() => p,
        _ => format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR")),
    };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| l.split('\t').map(str::to_owned).collect())
        .collect()
}

/// xorshift64* — deterministic, dependency-free.
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
}

/// Random URL built to stress the authority (same spirit as
/// research/urlguard/gen_inputs.py, but in-process and seedable).
pub fn random_url(r: &mut Rng) -> String {
    const SCHEMES: &[&str] = &["http", "https", "HTTP", "Https", "ws", "wss", "ftp", "file", "foo", "", "h"];
    const SEPS: &[&str] = &["//", "//", "//", "//", "//", "/", "///", "\\\\", "/\\", "", " //", "\t//", "////"];
    const USERS: &[&str] = &["", "", "", "", "", "", "user@", "a:b@", "evil.com@", "a@b@", "\\@", "@", ":@", "a%40b@", "x%2f@", "[::1]@", "a\t@"];
    const HOSTS: &[&str] = &[
        "example.com", "EXAMPLE.com", "a", "a-b", "a_b", "a.b.c", "localhost", "127.0.0.1", "10.0.0.1", "255.255.255.255",
        "2130706433", "0x7f.1", "0177.0.0.1", "127.1", "1.2.3.4.5", "01.2.3.4", "1.2.3.256", "1.2.3", "a.1", "1.a", "0x", "0xg",
        "[::1]", "[::ffff:127.0.0.1]", "[::ffff:7f00:1]", "[0:0::1]", "[1::]", "[1:2:3:4:5:6:7:8]", "[::1%25eth0]", "[v1.x]",
        "[::1", "::1", "[]", "１２７.０.０.１", "①②⑦.⓪.⓪.①", "a。b", "xn--ls8h.la", "xn--", "faß.de", "İ.com", "Σ.com",
        "%2e", "%41.com", "a%E3%80%82b", "%00", "a b", "a\\b", "a@b", "a:b", "a#b", "a?b", "", "a..b", ".a", "a.", "09",
        "4294967295", "a$b", "a!b", "a~b", "a%b", "a^b", "a|b", "\u{2100}", "a\u{ff0f}b", "ß",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.com",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.com",
        "*.a", "a.*", "[fe80::1%25eth0]", "[::1%41]", "\u{212a}.com", "xn--bcher-kva", "a\u{3002}",
    ];
    const PORTS: &[&str] = &["", "", "", "", ":80", ":443", ":8080", ":0080", ":", ":65535", ":65536", ":8a", ":0", ":00", ":1:2", ": 80", ":99999"];
    const PATHS: &[&str] = &["", "/", "/x", "/a/b?c=d#e", "\\x", "/%2", "/%zz", "/@evil.com", "/..", "?q", "#f", "?@x#@y", "/ x", "/[x]", "#a#b", "/%41", "/^", "/`"];
    const SPECIAL: &[&str] = &["@", ":", "/", "\\", "?", "#", "[", "]", "%", ".", " ", "\t", "\n", "\u{0}", "\u{7f}", "%2f", "%40", "。", "\u{200b}", "\u{ad}", "0", "x", "-"];
    let mut s = String::new();
    if r.chance(95, 100) {
        s.push_str(r.pick(SCHEMES));
        s.push(':');
    }
    s.push_str(r.pick(SEPS));
    s.push_str(r.pick(USERS));
    s.push_str(r.pick(HOSTS));
    s.push_str(r.pick(PORTS));
    s.push_str(r.pick(PATHS));
    for _ in 0..*r.pick(&[0usize, 0, 0, 1, 1, 2, 3]) {
        let mut idx = r.below(s.len() + 1);
        while !s.is_char_boundary(idx) {
            idx -= 1;
        }
        s.insert_str(idx, r.pick(SPECIAL));
    }
    s
}
