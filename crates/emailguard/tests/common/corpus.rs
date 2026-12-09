//! The address corpus the parser models are checked on.
//!
//! The same function feeds the real parsers (`cargo run --example corpus`,
//! then research/emailguard/oracles/run.py) and the models (tests/models.rs),
//! so the corpus itself is not checked in, only the digests of what the real
//! parsers made of it (tests/data/oracle-record.tsv).
//!
//! Every entry is valid UTF-8 (all modeled APIs take a string). Entries may
//! hold any character, line breaks and NUL included: the oracles read hex lines.
#![allow(dead_code)]

/// Characters for the exhaustive part: every string of up to 4 of these.
pub const SMALL: &[char] = &['a', '@', '.', '"', '\\', '(', ')', '<', '>', '[', ']', ' ', ','];

/// Characters for a second exhaustive part (up to 3), placed inside an address.
pub const SMALL2: &[char] = &[
    'a', '@', '.', ':', ';', '-', '_', '\r', '\n', '\t', '\0', '%', '!', '=', '?', '#', '+', '/', '{', '~', '\u{7f}',
    '\u{80}', 'é', 'ſ', 'K', 'İ', 'ı', '\u{a0}', '\u{2028}', '\u{200b}', '\u{feff}', '\u{301}', '＠', '．', '。', '😀',
    '\u{1c}', '\u{85}', 'Ⅻ', '٣', 'ｇ',
];

/// Tokens for the random part.
pub const TOKENS: &[&str] = &[
    "a",
    "b",
    "x",
    "ab",
    "abc",
    "user",
    "alice",
    "bob",
    "A",
    "Z",
    "0",
    "1",
    "12",
    "255",
    "256",
    "300",
    "01",
    "00",
    "9",
    "@",
    "@@",
    ".",
    "..",
    "-",
    "--",
    "_",
    "+",
    "=",
    "?",
    "!",
    "#",
    "$",
    "%",
    "&",
    "'",
    "*",
    "/",
    "^",
    "`",
    "{",
    "|",
    "}",
    "~",
    "\"",
    "\\",
    "\\\"",
    "\\\\",
    "\\@",
    "(",
    ")",
    "()",
    "(c)",
    "((c))",
    "(\\))",
    "<",
    ">",
    "<>",
    "[",
    "]",
    "[]",
    ",",
    ";",
    ":",
    " ",
    "  ",
    "\t",
    "\r",
    "\n",
    "\r\n",
    "\r\n ",
    "\n ",
    "\0",
    "\u{1}",
    "\u{b}",
    "\u{c}",
    "\u{1f}",
    "\u{7f}",
    "com",
    "org",
    "net",
    "example",
    "example.com",
    "good.com",
    "evil.com",
    "c0m",
    "xn--",
    "xn--a",
    "xn--bcher-kva",
    "xn--0049",
    "xn--abc-",
    "localhost",
    "test",
    "invalid",
    "local",
    "gmail",
    "googlemail.com",
    "IPv6:",
    "ipv6:",
    "IPV6:",
    "IPv4:",
    "::",
    ":1",
    "::1",
    "1.2.3.4",
    "127.0.0.1",
    "0.0.0.0",
    "256.1.1.1",
    "1.2.3",
    "01.2.3.4",
    "fe80::1",
    "::ffff:1.2.3.4",
    "1:2:3:4:5:6:7:8",
    "1:2:3:4:5:6:7",
    "1:2:3:4:5:6:1.2.3.4",
    "a:b",
    "x:y",
    "%eth0",
    "=?",
    "?=",
    "=?utf-8?q?a?=",
    "=?x?q?=40?=",
    "=?utf-8?b?YUBi?=",
    "=?iso-8859-1?q?=E9?=",
    "=?x-unknown?q?a?=",
    "=?utf-8?q?=3e?=",
    "mailto",
    "mailto:",
    "To:",
    "Re:",
    "é",
    "ü",
    "u\u{308}",
    "ß",
    "ſ",
    "K",
    "İ",
    "ı",
    "а",
    "о",
    "е",
    "ｇ",
    "ｏ",
    "ｄ",
    "＠",
    "．",
    "。",
    "｡",
    "﹫",
    "\u{a0}",
    "\u{2000}",
    "\u{2028}",
    "\u{200b}",
    "\u{200c}",
    "\u{200d}",
    "\u{feff}",
    "\u{202e}",
    "\u{301}",
    "\u{338}",
    "中",
    "文",
    "ب",
    "א",
    "٣",
    "Ⅻ",
    "😀",
    "\u{10ffff}",
    "\u{fffd}",
    "\u{e000}",
    "\u{fdd0}",
    "\u{ff21}",
    "\u{ff41}",
    "\u{1d400}",
    "\u{85}",
    "\u{9f}",
    "\u{d7ff}",
    "\u{f900}",
    "\u{fdf0}",
    "\u{ffef}",
    "\u{fff0}",
];

/// Labels for the domain part of structured addresses.
pub const LABELS: &[&str] = &[
    "a",
    "b",
    "x",
    "ab",
    "mail",
    "example",
    "good",
    "evil",
    "com",
    "org",
    "io",
    "c0m",
    "co-uk",
    "a-b",
    "a--b",
    "-a",
    "a-",
    "-",
    "0",
    "1",
    "123",
    "1a",
    "xn--bcher-kva",
    "xn--a",
    "xn--",
    "xn--zz",
    "ab--cd",
    "a_b",
    "_a",
    "A",
    "COM",
    "Ab",
    "localhost",
    "test",
    "invalid",
    "example",
    "local",
    "onion",
    "arpa",
    "gmail",
    "googlemail",
    "é",
    "bücher",
    "ſ",
    "K",
    "ｇｏｏｄ",
    "аpple",
    "中文",
    "😀",
    "ab\u{301}",
    "\u{200d}",
];

/// Atoms for local parts of structured addresses.
pub const ATOMS: &[&str] = &[
    "a",
    "b",
    "user",
    "alice",
    "bob",
    "first.last",
    "x+tag",
    "a-b",
    "a_b",
    "1",
    "0",
    "!#$%&'*+/=?^_`{|}~-",
    "A",
    "Ab",
    "postmaster",
    "Postmaster",
    "admin",
    "security",
    "INFO",
    "a%b",
    "a!b",
    "user%evil.com",
    "evil.com!user",
    "=?x?q?=40?=",
    "é",
    "ü",
    "ſ",
    "K",
    "а",
    "中",
    "😀",
    "\u{feff}",
    "\u{301}",
    "a\u{301}",
    "\u{200b}",
];

/// Strings from published research and advisories about email address parsing.
pub const RESEARCH: &[&str] = &[
    // CVE-2023-27043 (Python email.utils), bpo-34155
    "alice@example.org)<bob@example.org>",
    "alice@example.org) <bob@example.org>",
    "a@malicious.org@important.com",
    "a@important.com@malicious.org",
    "alice@example.com <bob@example.com>",
    "\"alice@example.org\" <bob@example.org>",
    "alice\"@example.org",
    "\"alice\"@example.org",
    "alice@example.org\"<bob@example.org>",
    "alice@example.org,bob@example.org",
    "alice@example.org;bob@example.org",
    "alice@example.org (comment)",
    "(comment)alice@example.org",
    "alice(comment)@example.org",
    "alice@(comment)example.org",
    "alice@example.org(comment",
    "\"user@good.com\"@evil.com",
    "\"user@evil.com\"@good.com",
    "user@evil.com\\@good.com",
    "user\\@evil.com@good.com",
    "user@good.com\0@evil.com",
    "user@evil.com\0@good.com",
    "user@good.com\n@evil.com",
    "user@good.com\r\n@evil.com",
    "user@good.com\r\nBcc: x@evil.com",
    "user@good.com>,<x@evil.com",
    "<user@evil.com>@good.com",
    "<user@good.com>evil.com",
    "user@evil.com <x@good.com>",
    "x@good.com <user@evil.com>",
    "\"x@good.com\" <user@evil.com>",
    "user@evil.com (x@good.com)",
    "(x@good.com) user@evil.com",
    "user@evil.com, x@good.com",
    "g: user@evil.com;@good.com",
    "g:user@evil.com;",
    "Undisclosed-Recipient:;@good.com",
    "mailto:user@good.com",
    "<@evil.com:user@good.com>",
    "<@good.com:user@evil.com>",
    "<@a,@b:user@good.com>",
    "@evil.com:user@good.com",
    "user@[good.com]",
    "user@[127.0.0.1]",
    "user@[IPv6:::1]",
    "user@[IPv6:2001:db8::1]",
    "user@[::1]",
    "user@[evil.com]@good.com",
    "user@good.com.",
    "user@.good.com",
    "user@good..com",
    "user.@good.com",
    ".user@good.com",
    "us..er@good.com",
    "user@good.com ",
    " user@good.com",
    "user@good.com\t",
    "user@GOOD.COM",
    "user@good.com\u{200b}",
    "user@good\u{2024}com",
    "user@good。com",
    "user@good．com",
    "user@good\u{ff61}com",
    "user＠good.com",
    "user﹫good.com",
    "user@ｇｏｏｄ.com",
    "user@good.c\u{f6}m",
    "user@xn--gd-1ia.com",
    "user@good.com\u{338}",
    "user<\u{338}@good.com",
    // PortSwigger, "Splitting the email atom" (2024)
    "=?x?q?=41=42=43collab=40psres.net=3e=20?=@psres.net",
    "=?x?q?collab=40psres.net=3e=00?=foo@example.com",
    "=?utf-8?q?collab=40psres.net=3e=20?=@example.com",
    "=?iso-8859-1?q?collab=40psres.net?=@example.com",
    "=?x?b?Y29sbGFiQHBzcmVzLm5ldD4=?=@example.com",
    "=?utf8?q?=61=62=63?=<collab@psres.net>",
    "!#$%&'*+\\/=?^_`{|}~-collab\\@psres.net",
    "oastify.com!collab\\@example.com",
    "\"psres.net!collab\"(\\\"@example.com",
    "collab%psres.net(@example.com",
    "collab%psres.net@[127.0.0.1]",
    "\"@\"@example.com",
    "\"\\\"\"@example.com",
    "\"foo\\\\\"@psres.net> ORCPT=test;admin\"@example.com",
    "(foo)user@(bar)example.com",
    "x@xn--0117",
    "x@xn--svg/-9x6",
    "x@xn--0049.com",
    // HTML, RFC 3696 and RFC 5321 examples
    "Abc\\@def@example.com",
    "Fred\\ Bloggs@example.com",
    "Joe.\\\\Blow@example.com",
    "\"Abc@def\"@example.com",
    "\"Fred Bloggs\"@example.com",
    "customer/department=shipping@example.com",
    "$A12345@example.com",
    "!def!xyz%abc@example.com",
    "_somename@example.com",
    "\" \"@example.org",
    "\"john..doe\"@example.org",
    "mailhost!username@example.org",
    "user%example.com@example.org",
    "user-@example.org",
    "postmaster@[123.123.123.123]",
    "postmaster@[IPv6:2001:0db8:85a3:0000:0000:8a2e:0370:7334]",
    "_test@[IPv6:2001:0db8:85a3:0000:0000:8a2e:0370:7334]",
    "i.like.underscores@but_they_are_not_allowed_in_this_part",
    "admin@example",
    "example@s.example",
    "Pete(A nice \\) chap) <pete(his account)@silly.test(his host)>",
    "A Group:Ed Jones <c@a.test>,joe@where.test,John <jdoe@one.test>;",
    "Undisclosed recipients:;",
    "\"Joe Q. Public\" <john.q.public@example.com>",
    "Mary Smith <@node.test:mary@example.net>, , jdoe@test  . example",
    "Joe Q. Public <john.q.public@example.com>",
    "john.q.public@example.com (Joe Q. Public)",
    "jdoe@machine(comment).  example",
    "1234   @   local(blah)  .machine .example",
];

/// Deterministic xorshift64*.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

fn exhaustive(alphabet: &[char], max: usize, out: &mut Vec<String>) {
    let mut cur: Vec<usize> = Vec::new();
    loop {
        out.push(cur.iter().map(|&i| alphabet[i]).collect());
        // next string in length-lexicographic order
        let mut i = cur.len();
        loop {
            if i == 0 {
                if cur.len() == max {
                    return;
                }
                cur = vec![0; cur.len() + 1];
                break;
            }
            i -= 1;
            if cur[i] + 1 < alphabet.len() {
                cur[i] += 1;
                for c in cur.iter_mut().skip(i + 1) {
                    *c = 0;
                }
                break;
            }
        }
    }
}

fn atext_run(r: &mut Rng, n: usize) -> String {
    const A: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!#$%&'*+-/=?^_`{|}~";
    (0..n).map(|_| *r.pick(A) as char).collect()
}

fn ldh_label(r: &mut Rng, n: usize) -> String {
    const A: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789-";
    let mut s: String = (0..n).map(|_| *r.pick(A) as char).collect();
    if r.chance(3, 4) && n > 0 {
        // mostly well-formed: letter first and last
        s.replace_range(0..1, "a");
        let l = s.len();
        s.replace_range(l - 1..l, "z");
    }
    s
}

fn quoted(r: &mut Rng) -> String {
    let mut s = String::from("\"");
    for _ in 0..r.below(6) {
        let t = match r.below(12) {
            0 => "\\\"",
            1 => "\\\\",
            2 => "@",
            3 => " ",
            4 => "\\ ",
            5 => ".",
            6 => "\\a",
            7 => "\t",
            8 => r.pick(&["\r\n ", "\0", "\u{1}", "\u{7f}", "\\\0", "\\\r", "<", ">", ",", ";", "(", ")"]),
            9 => r.pick(ATOMS),
            _ => r.pick(TOKENS),
        };
        s.push_str(t);
    }
    if r.chance(9, 10) {
        s.push('"');
    }
    s
}

fn cfws(r: &mut Rng) -> &'static str {
    r.pick(&[" ", "\t", "(c)", " (c) ", "(a(b))", "\r\n ", "( x@evil.com )", "(\\()", "(", ")", "\r\n"])
}

fn local_part(r: &mut Rng) -> String {
    let mut s = String::new();
    let words = 1 + r.below(3);
    for i in 0..words {
        if i > 0 {
            s.push_str(r.pick(&[".", ".", ".", "..", ". ", " .", "(c).", "@"]));
        }
        if r.chance(1, 12) {
            s.push_str(cfws(r));
        }
        match r.below(10) {
            0 | 1 => s.push_str(&quoted(r)),
            2 => s.push_str(r.pick(TOKENS)),
            3 => {
                let n = r.below(4);
                s.push_str(&atext_run(r, n))
            }
            _ => s.push_str(r.pick(ATOMS)),
        }
        if r.chance(1, 12) {
            s.push_str(cfws(r));
        }
    }
    if r.chance(1, 20) {
        s.insert(0, '.');
    }
    if r.chance(1, 20) {
        s.push('.');
    }
    s
}

fn ipv6(r: &mut Rng) -> String {
    let groups = r.below(10);
    let mut parts: Vec<String> = (0..groups)
        .map(|_| match r.below(8) {
            0 => String::new(),
            1 => "0".into(),
            2 => "ffff".into(),
            3 => "FFFF".into(),
            4 => "12345".into(),
            5 => "g".into(),
            6 => "00000".into(),
            _ => format!("{:x}", r.below(0x10000)),
        })
        .collect();
    if r.chance(1, 3) && !parts.is_empty() {
        let n = parts.len();
        parts[r.below(n)] = String::new();
    }
    let mut s = parts.join(":");
    if r.chance(1, 3) {
        s = format!("::{s}");
    }
    if r.chance(1, 4) {
        s.push_str(r.pick(&["::", ":", ":1.2.3.4", "1.2.3.4", ":255.255.255.255", ":1.2.3.04", "%eth0", "%"]));
    }
    s
}

fn ipv4(r: &mut Rng) -> String {
    let n = if r.chance(5, 6) { 4 } else { r.below(7) };
    (0..n)
        .map(|_| match r.below(10) {
            0 => "0".into(),
            1 => "00".into(),
            2 => "01".into(),
            3 => "255".into(),
            4 => "256".into(),
            5 => String::new(),
            6 => "1234".into(),
            _ => r.below(256).to_string(),
        })
        .collect::<Vec<String>>()
        .join(".")
}

fn domain_literal(r: &mut Rng) -> String {
    let inner = match r.below(9) {
        0 | 1 => ipv4(r),
        2 | 3 => format!("{}{}", r.pick(&["IPv6:", "ipv6:", "IPV6:", "IPv6:"]), ipv6(r)),
        4 => ipv6(r),
        5 => format!("{}:{}", r.pick(&["x", "tag", "a-b", "-", "IPv7", ""]), r.pick(TOKENS)),
        6 => r.pick(LABELS).to_string(),
        7 => r.pick(TOKENS).to_string(),
        _ => format!(
            "{}{}",
            r.pick(&["IPv6:", ""]),
            r.pick(&["::1", "1.2.3.4", "fe80::1%eth0", "::ffff:1.2.3.4", " 1.2.3.4 ", "1.2.3.4\\]"])
        ),
    };
    let mut s = format!("[{inner}]");
    if r.chance(1, 10) {
        s.pop();
    }
    s
}

fn domain(r: &mut Rng) -> String {
    if r.chance(1, 8) {
        return domain_literal(r);
    }
    let n = 1 + r.below(4);
    let mut s = String::new();
    for i in 0..n {
        if i > 0 {
            s.push_str(r.pick(&[".", ".", ".", ".", "..", "。", "．", " .", ". ", "(c)."]));
        }
        match r.below(8) {
            0 => {
                let n = r.below(10);
                s.push_str(&ldh_label(r, n))
            }
            1 => s.push_str(r.pick(TOKENS)),
            _ => s.push_str(r.pick(LABELS)),
        }
    }
    if r.chance(1, 12) {
        s.push('.');
    }
    if r.chance(1, 12) {
        s.push_str(cfws(r));
    }
    s
}

fn address(r: &mut Rng) -> String {
    let mut s = format!("{}@{}", local_part(r), domain(r));
    if r.chance(1, 10) {
        // a second @-sign somewhere
        let at = r.below(s.len() + 1);
        if s.is_char_boundary(at) {
            s.insert_str(at, r.pick(&["@", "@evil.com", "\\@", "\"@\""]));
        }
    }
    s
}

fn header_form(r: &mut Rng) -> String {
    let a = address(r);
    match r.below(12) {
        0 => format!("<{a}>"),
        1 => format!("Name <{a}>"),
        2 => format!("\"Name\" <{a}>"),
        3 => format!("{} <{a}>", r.pick(TOKENS)),
        4 => format!("{a} ({})", r.pick(TOKENS)),
        5 => format!("{} {a}", r.pick(TOKENS)),
        6 => format!("{a}{}", r.pick(TOKENS)),
        7 => format!("{}{a}", r.pick(TOKENS)),
        8 => format!("g: {a};"),
        9 => format!("{a}, {}", address(r)),
        10 => format!("<{a}> {}", r.pick(TOKENS)),
        _ => format!("{} <{a}> ", quoted(r)),
    }
}

/// Mostly well-formed addresses, each with at most one small change, so that the
/// validators' acceptance paths are exercised as much as their rejections.
fn wellformed(r: &mut Rng) -> String {
    let mut local = String::new();
    if r.chance(1, 6) {
        local.push('"');
        for _ in 0..1 + r.below(6) {
            local.push_str(
                r.pick(&["a", "b", " ", "@", ".", "\\\"", "\\\\", "(", ")", ",", ";", ":", "<", ">", "[", "]", "x.y"]),
            );
        }
        local.push('"');
    } else {
        for i in 0..1 + r.below(3) {
            if i > 0 {
                local.push('.');
            }
            let n = 1 + r.below(8);
            local.push_str(&atext_run(r, n));
        }
    }
    let mut dom = String::new();
    if r.chance(1, 10) {
        dom = format!(
            "[{}]",
            r.pick(&[
                "127.0.0.1",
                "IPv6:::1",
                "IPv6:2001:db8::1",
                "IPv6:::ffff:1.2.3.4",
                "1.2.3.4",
                "::1",
                "IPv6:1:2:3:4:5:6:7:8",
                "IPv6:1:2:3:4:5:6:1.2.3.4",
                "IPv6:1::2:3:4:5:6:7"
            ])
        );
    } else {
        for i in 0..2 + r.below(3) {
            if i > 0 {
                dom.push('.');
            }
            let n = 1 + r.below(12);
            dom.push_str(&ldh_label(r, n));
        }
        if r.chance(1, 3) {
            dom.push_str(r.pick(&[".com", ".org", ".io", ".museum", ".xn--p1ai", ".c0m", ".123"]));
        }
    }
    let mut s = format!("{local}@{dom}");
    if r.chance(1, 4) {
        let mut c: Vec<char> = s.chars().collect();
        let at = r.below(c.len() + 1);
        match r.below(4) {
            0 => c.insert(at, *r.pick(SMALL2)),
            1 => c.insert(at, *r.pick(SMALL)),
            2 if at < c.len() => {
                c.remove(at);
            }
            _ => {
                if at < c.len() {
                    c[at] = c[at].to_ascii_uppercase();
                }
            }
        }
        s = c.into_iter().collect();
    }
    s
}

fn token_soup(r: &mut Rng) -> String {
    let n = 1 + r.below(10);
    (0..n).map(|_| *r.pick(TOKENS)).collect()
}

/// Strings built around the length limits of the libraries and RFC 5321.
fn lengths(out: &mut Vec<String>) {
    let label = |n: usize| -> String { "a".repeat(n) };
    for n in [1, 62, 63, 64, 65, 66, 127, 128, 200, 253, 254, 255, 256, 300, 319, 320, 321] {
        // local part of n characters
        out.push(format!("{}@example.com", label(n)));
        out.push(format!("{}@example.com", "a.".repeat(n / 2) + "a"));
        out.push(format!("\"{}\"@example.com", label(n.saturating_sub(2))));
        out.push(format!("\"{}\"@example.com", "\\a".repeat(n / 2)));
        out.push(format!("\"{}\"@example.com", "a\\\"".repeat(n / 3)));
        out.push(format!("{}@example.com", "é".repeat(n / 2)));
        out.push(format!("{}@example.com", "😀".repeat(n / 4 + 1)));
        // a label of n characters
        out.push(format!("a@{}.com", label(n)));
        out.push(format!("a@{}", label(n)));
        out.push(format!("a@b.{}", label(n)));
        out.push(format!("a@{}.com", "é".repeat(n / 2)));
        out.push(format!("a@xn--{}.com", label(n.saturating_sub(4))));
        // a domain of n characters
        let mut d = String::new();
        while d.len() + 2 <= n {
            d.push_str("a.");
        }
        d.push('a');
        out.push(format!("a@{d}"));
        out.push(format!("a@{d}om"));
        out.push(format!("a@{d}.com"));
        // a whole address of n characters
        for at in [1usize, 32, 64, 65, 100] {
            if at + 6 < n {
                let dom = n - at - 1 - 4;
                out.push(format!("{}@{}.com", label(at), "b".repeat(dom.min(63))));
                let mut d = String::new();
                while d.len() + 63 + 1 < dom {
                    d.push_str(&label(62));
                    d.push('.');
                }
                let rest = dom - d.len();
                if rest > 0 {
                    d.push_str(&label(rest));
                }
                out.push(format!("{}@{d}.com", label(at)));
            }
        }
    }
    for n in [60usize, 63, 64, 65, 66, 70, 100, 130, 254, 255, 256, 260] {
        // runs of PHP's quoted "units" before the @-sign
        out.push(format!("{}@example.com", "\"a\"".repeat(n / 3)));
        out.push(format!("{}@example.com", "a\"\"".repeat(n / 3) + "a"));
        out.push(format!("\"{}\"@example.com", "a".repeat(n)));
        out.push(format!("\"{}\".a@example.com", "a\"\"a".repeat(n / 4)));
        out.push(format!("{}@b.com", "\\a".repeat(n / 2)));
        out.push(format!("{}\"@b.com", "a".repeat(n)));
        out.push(format!("{}@b.com@c.com", "a".repeat(n)));
    }
}

/// Strings at the edges of the RFC grammars: folding white space next to every
/// construct, every control character and some non-ASCII characters in every
/// context, IPv6 literals of every group count, address literal tags, U-labels
/// around the 63-octet A-label limit, nested comments and obsolete routes.
fn grammar_edges(r: &mut Rng, out: &mut Vec<String>) {
    const FOLDS: &[&str] = &[
        "",
        " ",
        "\t",
        "\r\n",
        "\r\n ",
        "\r\n\t",
        "\r",
        "\n",
        " \r\n ",
        "\r\n \r\n ",
        " \r\n\r\n ",
        "\r\n\r\n ",
        "\n ",
        "\r ",
        "  \t ",
    ];
    for f in FOLDS {
        for t in [
            "{f}a{f}.{f}b{f}@{f}c{f}.{f}d{f}",
            "\"{f}a{f}\"@b",
            "a@b{f}",
            "{f}a@b",
            "(c{f})a@b",
            "({f})a@b",
            "a(c){f}@b",
            "a@[{f}1.2.3.4{f}]",
            "a@{f}[1.2.3.4]",
            "{f}N{f}<{f}a@b{f}>{f}",
            "\"N{f}\" <a@b>",
            "a{f}b <a@b>",
            "a.{f}\"b\"@c",
            "\"{f}\"@b",
            "a@b{f}.c",
            "a{f}{f}b <a@b>",
            "a{f}{f}{f}b <a@b>",
            "{f}{f}<a@b>",
            "a{f}{f}<a@b>",
            "\"a\"{f}{f}\"b\" <a@b>",
            "a{f}(c){f}{f}b <a@b>",
            "<{f}{f}@a:b@c>",
            "<@a,{f}{f}@b:c@d>",
        ] {
            out.push(t.replace("{f}", f));
        }
    }
    let mut chars: Vec<char> = (0u8..32).map(char::from).collect();
    chars.extend(['\u{7f}', '\u{80}', '\u{a0}', 'é', 'ſ', 'K', 'İ', '\u{200b}', '\u{2028}', '\u{feff}', '😀', 'ü']);
    for &c in &chars {
        for t in [
            "a{c}b@c",
            "\"a{c}b\"@c",
            "\"a\\{c}b\"@c",
            "(a{c}b)a@c",
            "(a\\{c}b)a@c",
            "a@[a{c}b]",
            "a@[a\\{c}b]",
            "N{c} <a@b>",
            "\"N{c}\" <a@b>",
            "a@b{c}c.d",
            "a@b.c{c}",
            "{c}a@b",
            "a@b{c}",
            "a@[IPv6:{c}::1]",
        ] {
            out.push(t.replace("{c}", &c.to_string()));
        }
    }
    // IPv6 literals: a groups before "::", b after, with and without IPv4
    for a in 0..8 {
        for b in 0..8 {
            let h = |n: usize| (1..=n).map(|i| format!("{i:x}")).collect::<Vec<_>>().join(":");
            out.push(format!("a@[IPv6:{}::{}]", h(a), h(b)));
            let v4 = if b == 0 { "1.2.3.4".to_string() } else { format!("{}:1.2.3.4", h(b)) };
            out.push(format!("a@[IPv6:{}::{v4}]", h(a)));
        }
    }
    for n in 4..10 {
        let h = (1..=n).map(|i| format!("{i:x}")).collect::<Vec<_>>().join(":");
        out.push(format!("a@[IPv6:{h}]"));
        out.push(format!("a@[IPv6:{h}:1.2.3.4]"));
        out.push(format!("a@[{h}]"));
    }
    for tag in ["IPv6", "ipv6", "IPV6", "x", "x-", "-x", "1", "a-b", "", "IPv6x", "IPv4", "tag", "a.b"] {
        for content in ["::1", "1.2.3.4", "x", "", ":", "a:b", "@", "a b", "[", "\\]"] {
            out.push(format!("a@[{tag}:{content}]"));
        }
    }
    for sn in ["0", "00", "000", "0000", "255", "256", "099", "999", "1e1", "-1", "+1", " 1"] {
        out.push(format!("a@[{sn}.1.1.1]"));
        out.push(format!("a@[1.1.1.{sn}]"));
    }
    // U-labels: A-label length around 63, hyphen rules, mixed scripts
    for n in 1..=64 {
        out.push(format!("a@{}.com", "ü".repeat(n)));
        out.push(format!("a@{}ü.com", "a".repeat(n)));
        out.push(format!("a@{}.com", "日".repeat(n / 2 + 1)));
    }
    for l in [
        "ab--ü",
        "a--ü",
        "ü-",
        "-ü",
        "ü--a",
        "xn--ü",
        "Ü",
        "ü\u{a0}",
        "ü\u{3000}",
        "ü\u{85}",
        "ü\u{200b}",
        "ü_a",
        "ü.",
        "üa-b",
        "a-ü",
    ] {
        out.push(format!("a@{l}.com"));
        out.push(format!("é@{l}"));
    }
    // nested comments
    for k in [1usize, 2, 3, 10, 50] {
        let open = "(".repeat(k);
        let close = ")".repeat(k);
        out.push(format!("{open}{close}a@b"));
        out.push(format!("a@b{open}c{close}"));
        out.push(format!("a{open}c{close}@b"));
        out.push(format!("a@b{open}c{}", ")".repeat(k - 1)));
        out.push(format!("N {open}x{close} <a@b>"));
    }
    // obsolete routes and phrases
    for t in [
        "<@a:b@c>",
        "<,@a,,@b:c@d>",
        "<@a,:b@c>",
        "<@[1.2.3.4]:b@c>",
        "< @a : b@c >",
        "<(c)@a:b@c>",
        "<@a(c),(d)@b:x@y>",
        "<@a,@b,c@d>",
        "<@:b@c>",
        "<@a:>",
        "<:a@b>",
        "<@a.:b@c>",
        "N <@a:b@c>",
        "a.b <c@d>",
        ". <c@d>",
        "a . <c@d>",
        "\"a\".b <c@d>",
        "a..b <c@d>",
        "a. <c@d>",
        "a.(c). <c@d>",
    ] {
        out.push(t.to_string());
    }
    const PIECES: &[&str] = &[
        "a", "b", ".", "@", "\"", "\\", "(", ")", "[", "]", "<", ">", ",", ":", " ", "\t", "\r\n", "\r\n ", "\0",
        "\u{1}", "\u{7f}", "é", "1", "::", "IPv6:", "-",
    ];
    for _ in 0..6_000 {
        let n = 1 + r.below(12);
        out.push((0..n).map(|_| *r.pick(PIECES)).collect());
    }
}

/// Every corpus entry, in a fixed order.
pub fn standard() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    exhaustive(SMALL, 4, &mut out);
    let mut small2: Vec<String> = Vec::new();
    exhaustive(SMALL2, 2, &mut small2);
    for x in &small2 {
        for (pre, post) in [("", "@b.com"), ("a", "@b.com"), ("a@", ".com"), ("a@b.", ""), ("a@b", ".com"), ("", "")] {
            out.push(format!("{pre}{x}{post}"));
        }
    }
    out.extend(RESEARCH.iter().map(|s| s.to_string()));
    lengths(&mut out);
    let mut r = Rng::new(0x0e3a_11ed);
    for _ in 0..24_000 {
        out.push(address(&mut r));
    }
    for _ in 0..6_000 {
        out.push(header_form(&mut r));
    }
    for _ in 0..6_000 {
        out.push(token_soup(&mut r));
    }
    for _ in 0..20_000 {
        out.push(wellformed(&mut r));
    }
    // mutations of the research strings: one token inserted, or one character dropped
    for (i, s) in RESEARCH.iter().enumerate() {
        let chars: Vec<char> = s.chars().collect();
        for k in 0..chars.len().min(40) {
            let mut c = chars.clone();
            c.remove(k);
            out.push(c.into_iter().collect());
        }
        for _ in 0..20 {
            let at = r.below(chars.len() + 1);
            let mut c = chars.clone();
            let t: Vec<char> = r.pick(TOKENS).chars().collect();
            c.splice(at..at, t);
            out.push(c.into_iter().collect());
        }
        let _ = i;
    }
    grammar_edges(&mut r, &mut out);
    out
}

pub fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}
