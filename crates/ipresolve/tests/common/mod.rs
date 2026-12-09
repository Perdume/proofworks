//! Shared test machinery: the oracle protocol (research/ipresolve/oracle.rs),
//! model rows in the same format, input generators and a tiny PRNG.
#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::IpAddr;
use std::process::{Command, Stdio};

use ipresolve::{DigitsDots, Family, Gai, Hints, Libc, glibc, musl};

pub const COLUMNS: [&str; 10] = [
    "inet_aton",
    "inet_aton_exact",
    "inet_pton4",
    "inet_pton6",
    "gai_unspec",
    "gai_inet",
    "gai_inet6",
    "gai_inet6_v4mapped",
    "digits_dots_inet",
    "digits_dots_inet6",
];

/// Interface table used by both the model and (implicitly) the oracle host.
#[derive(Clone, Default)]
pub struct IfTable(pub HashMap<Vec<u8>, u32>);

impl ipresolve::Interfaces for IfTable {
    fn if_nametoindex(&self, name: &[u8]) -> u32 {
        self.0.get(name).copied().unwrap_or(0)
    }
}

pub fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{x:02x}"));
    }
    s
}

pub fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

/// Printable form of an input for failure messages.
pub fn show(b: &[u8]) -> String {
    let mut s = String::new();
    for &c in b {
        if (0x20..0x7f).contains(&c) && c != b'\\' {
            s.push(c as char);
        } else {
            s.push_str(&format!("\\x{c:02x}"));
        }
    }
    s
}

fn v6hex(a: std::net::Ipv6Addr) -> String {
    format!("6:{}", hex(&a.octets()))
}

fn gai_cell(g: Gai) -> String {
    match g {
        Gai::Addr(a) => match a.ip {
            IpAddr::V4(v4) => format!("4:{v4}"),
            IpAddr::V6(v6) => format!("{}%{}", v6hex(v6), a.scope_id),
        },
        Gai::Error(e) => format!("E{}", e.code()),
        Gai::Lookup => "LOOKUP".into(), // never produced with AI_NUMERICHOST
    }
}

fn dd_cell(d: DigitsDots) -> String {
    match d {
        DigitsDots::NotHandled => "N".into(),
        DigitsDots::NotFound => "F".into(),
        DigitsDots::Found(IpAddr::V4(a)) => a.to_string(),
        DigitsDots::Found(IpAddr::V6(a)) => v6hex(a),
    }
}

/// The ten oracle columns, computed by the model.
pub fn model_row(l: Libc, s: &[u8], ifs: &IfTable) -> String {
    let n = |f: Family| Hints::family(f).numeric();
    let opt4 = |a: Option<std::net::Ipv4Addr>| a.map_or("-".to_string(), |a| a.to_string());
    let opt6 = |a: Option<std::net::Ipv6Addr>| a.map_or("-".to_string(), v6hex);
    let cols: [String; 10] = match l {
        Libc::Glibc => [
            opt4(glibc::inet_aton(s)),
            opt4(glibc::inet_aton_exact(s)),
            opt4(glibc::inet_pton4(s)),
            opt6(glibc::inet_pton6(s)),
            gai_cell(glibc::getaddrinfo(s, n(Family::Unspec), ifs)),
            gai_cell(glibc::getaddrinfo(s, n(Family::Inet), ifs)),
            gai_cell(glibc::getaddrinfo(s, n(Family::Inet6), ifs)),
            gai_cell(glibc::getaddrinfo(s, n(Family::Inet6).v4mapped(), ifs)),
            dd_cell(glibc::digits_dots(s, Family::Inet)),
            dd_cell(glibc::digits_dots(s, Family::Inet6)),
        ],
        Libc::Musl | Libc::Musl32 => {
            let w = if l == Libc::Musl { musl::Word::Lp64 } else { musl::Word::Ilp32 };
            [
                opt4(musl::inet_aton_word(s, w)),
                "x".into(),
                opt4(musl::inet_pton4(s)),
                opt6(musl::inet_pton6(s)),
                gai_cell(musl::getaddrinfo_word(s, n(Family::Unspec), ifs, w)),
                gai_cell(musl::getaddrinfo_word(s, n(Family::Inet), ifs, w)),
                gai_cell(musl::getaddrinfo_word(s, n(Family::Inet6), ifs, w)),
                gai_cell(musl::getaddrinfo_word(s, n(Family::Inet6).v4mapped(), ifs, w)),
                "x".into(),
                "x".into(),
            ]
        }
        _ => unreachable!("unknown libc"),
    };
    cols.join("\t")
}

pub fn libc_name(l: Libc) -> &'static str {
    match l {
        Libc::Glibc => "glibc",
        Libc::Musl => "musl",
        Libc::Musl32 => "musl32",
        _ => "?",
    }
}

/// Path of the oracle binary for `libc`, from IPRESOLVE_ORACLE_GLIBC /
/// IPRESOLVE_ORACLE_MUSL (set by `make verify`).
pub fn oracle_path(l: Libc) -> Option<String> {
    let var = match l {
        Libc::Glibc => "IPRESOLVE_ORACLE_GLIBC",
        Libc::Musl => "IPRESOLVE_ORACLE_MUSL",
        Libc::Musl32 => "IPRESOLVE_ORACLE_MUSL32",
        _ => return None,
    };
    std::env::var(var).ok().filter(|p| !p.is_empty())
}

/// Run the oracle over `inputs` (one output line per input).
pub fn run_oracle(path: &str, inputs: &[Vec<u8>]) -> Vec<String> {
    let mut child = Command::new(path).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap_or_else(|e| panic!("cannot run oracle {path}: {e}"));
    let mut stdin = child.stdin.take().unwrap();
    let lines: Vec<String> = inputs.iter().map(|s| hex(s)).collect();
    let writer = std::thread::spawn(move || {
        let mut w = std::io::BufWriter::with_capacity(1 << 20, &mut stdin);
        for l in lines {
            w.write_all(l.as_bytes()).unwrap();
            w.write_all(b"\n").unwrap();
        }
        w.flush().unwrap();
    });
    let out = BufReader::with_capacity(1 << 20, child.stdout.take().unwrap());
    let rows: Vec<String> = out.lines().map(|l| l.unwrap()).collect();
    writer.join().unwrap();
    assert!(child.wait().unwrap().success(), "oracle {path} failed");
    assert_eq!(rows.len(), inputs.len(), "oracle {path} returned {} rows for {} inputs", rows.len(), inputs.len());
    rows
}

/// Ask the oracle for if_nametoindex of each name.
pub fn oracle_interfaces(path: &str, names: &[&str]) -> IfTable {
    let mut child = Command::new(path).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        for n in names {
            writeln!(stdin, "if {n}").unwrap();
        }
    }
    let out = BufReader::new(child.stdout.take().unwrap());
    let mut t = IfTable::default();
    for (n, l) in names.iter().zip(out.lines()) {
        let i: u32 = l.unwrap().trim().parse().unwrap();
        if i != 0 {
            t.0.insert(n.as_bytes().to_vec(), i);
        }
    }
    child.wait().unwrap();
    t
}

/// Compare model and oracle on `inputs`; returns the mismatches.
pub fn differential(l: Libc, path: &str, inputs: &[Vec<u8>], ifs: &IfTable) -> Vec<(Vec<u8>, String, String)> {
    let rows = run_oracle(path, inputs);
    let mut bad = Vec::new();
    for (s, o) in inputs.iter().zip(rows) {
        let m = model_row(l, s, ifs);
        if m != o {
            bad.push((s.clone(), m, o));
        }
    }
    bad
}

pub fn explain(l: Libc, bad: &[(Vec<u8>, String, String)]) -> String {
    let mut msg = format!("{} mismatches against {}:\n", bad.len(), libc_name(l));
    for (s, m, o) in bad.iter().take(15) {
        msg.push_str(&format!("  input  {:?}\n", show(s)));
        for ((c, mv), ov) in COLUMNS.iter().zip(m.split('\t')).zip(o.split('\t')) {
            if mv != ov {
                msg.push_str(&format!("    {c:20} model {mv:45} libc {ov}\n"));
            }
        }
    }
    msg
}

/// Every string over `alphabet` of length 1..=max_len.
pub fn exhaustive(alphabet: &[u8], max_len: usize) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut cur: Vec<Vec<u8>> = vec![Vec::new()];
    for _ in 0..max_len {
        let mut next = Vec::with_capacity(cur.len() * alphabet.len());
        for p in &cur {
            for &c in alphabet {
                let mut q = p.clone();
                q.push(c);
                next.push(q);
            }
        }
        out.extend(next.iter().cloned());
        cur = next;
    }
    out
}

/// splitmix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
}

/// Scope names the generators use. Each is looked up on the oracle host.
pub const SCOPE_NAMES: &[&str] = &[
    "lo",
    "eth0",
    "ifb0",
    "LO",
    "nonexistent",
    "",
    "0",
    "1",
    "01",
    "00000000001",
    "4294967295",
    "4294967296",
    "99999999999999999999999",
    "1x",
    "x1",
    "lo%x",
    "%",
    "lo ",
    " 1",
    "loxxxxxxxxxxxxxxxx",
    "123456789012345",
    "lo:",
    "lo:1",
    ":lo",
    "eth0:0",
    "ifb0:",
    "lo:aaaaaaaaaaa",
    "lo:aaaaaaaaaaaa",
    "lo:aaaaaaaaaaaaa",
    "lo:aaaaaaaaaaaaaaaaaaaa",
    ":",
];

fn number_text(r: &mut Rng, v: u64) -> String {
    match r.below(6) {
        0 | 1 => format!("{v}"),
        2 => format!("0{v:o}"),
        3 => format!("0x{v:x}"),
        4 => format!("0X{v:X}"),
        _ => {
            let zeros = "0".repeat(1 + r.below(20) as usize);
            match r.below(3) {
                0 => format!("{zeros}{v:o}"),
                1 => format!("0x{zeros}{v:x}"),
                _ => format!("{zeros}{v}"),
            }
        }
    }
}

fn boundary(r: &mut Rng) -> u64 {
    const B: &[u64] =
        &[0, 1, 7, 8, 9, 10, 127, 255, 256, 65535, 65536, 0xff_ffff, 0x100_0000, 0xffff_ffff, 0x1_0000_0000, u64::MAX, u64::MAX - 1, 2130706433, 0xa9fe_a9fe];
    let b = *r.pick(B);
    match r.below(4) {
        0 => b,
        1 => b.wrapping_add(1),
        2 => b.wrapping_sub(1),
        _ => r.next() >> r.below(64),
    }
}

const JUNK: &[&[u8]] = &[
    b" ",
    b"\t",
    b"\n",
    b"\r",
    b"\x0b",
    b"\x0c",
    b" evil.com",
    b"\tx",
    b".",
    b"..",
    b"x",
    b"g",
    b"%",
    b"%1",
    b":",
    b"\xa0",
    b"\x85",
    b"\xff",
    b"-",
    b"+",
    b"/",
    b"#",
    b"@",
    b"\x01",
];

/// IPv4-ish: 1..=5 parts with random radix, boundary values, junk.
pub fn gen_v4(r: &mut Rng) -> Vec<u8> {
    let parts = 1 + r.below(5) as usize;
    let mut s = Vec::new();
    if r.chance(1, 20) {
        s.extend_from_slice(r.pick(JUNK));
    }
    for i in 0..parts {
        if i > 0 {
            s.push(b'.');
        }
        if r.chance(1, 40) {
            continue; // empty part
        }
        let v = if r.chance(1, 2) { r.below(300) } else { boundary(r) };
        s.extend_from_slice(number_text(r, v).as_bytes());
    }
    if r.chance(1, 4) {
        s.extend_from_slice(r.pick(JUNK));
        if r.chance(1, 3) {
            s.extend_from_slice(b"127.0.0.1");
        }
    }
    s
}

fn hex_group(r: &mut Rng) -> String {
    let len = match r.below(10) {
        0 => 0,
        1 => 5,
        _ => 1 + r.below(4) as usize,
    };
    let digits = b"0123456789abcdefABCDEF";
    (0..len).map(|_| *r.pick(digits) as char).collect()
}

/// IPv6-ish: random groups, `::` placement, embedded IPv4, scope.
pub fn gen_v6(r: &mut Rng) -> Vec<u8> {
    let groups = r.below(10) as usize;
    let dc = if r.chance(2, 3) { Some(r.below(groups as u64 + 1) as usize) } else { None };
    let mut parts: Vec<String> = (0..groups).map(|_| hex_group(r)).collect();
    if r.chance(1, 3) {
        let v4 = match r.below(4) {
            0 => format!("{}.{}.{}.{}", r.below(256), r.below(256), r.below(256), r.below(256)),
            1 => format!("{}.{}.{}.{}", r.below(300), r.below(300), r.below(300), r.below(300)),
            2 => String::from_utf8(gen_v4(r)).unwrap_or_default(),
            _ => format!("{}.{}.{}", r.below(256), r.below(256), r.below(256)),
        };
        parts.push(v4);
    }
    let mut s = String::new();
    for (i, p) in parts.iter().enumerate() {
        if Some(i) == dc {
            s.push_str("::");
        } else if i > 0 {
            s.push(':');
        }
        s.push_str(p);
    }
    if dc == Some(parts.len()) {
        s.push_str("::");
    }
    if r.chance(1, 4) {
        s = match r.below(4) {
            0 => format!("::ffff:{s}"),
            1 => format!("fe80::{s}"),
            2 => format!("ff0{}::{s}", r.below(16)),
            _ => format!("64:ff9b::{s}"),
        };
    }
    let mut b = s.into_bytes();
    if r.chance(1, 3) {
        b.push(b'%');
        b.extend_from_slice(r.pick(SCOPE_NAMES).as_bytes());
    }
    if r.chance(1, 10) {
        b.extend_from_slice(r.pick(JUNK));
    }
    b
}

/// Random edits of a seed (insert, delete, replace, duplicate).
pub fn mutate(r: &mut Rng, mut s: Vec<u8>) -> Vec<u8> {
    const POOL: &[u8] = b"0123456789abcdefxX.:% \t\n\x0b\x0c\r+-g[]\xa0\xff";
    for _ in 0..1 + r.below(3) {
        let n = s.len();
        match r.below(4) {
            0 => s.insert(r.below(n as u64 + 1) as usize, *r.pick(POOL)),
            1 if n > 0 => {
                s.remove(r.below(n as u64) as usize);
            }
            2 if n > 0 => {
                let i = r.below(n as u64) as usize;
                s[i] = *r.pick(POOL);
            }
            _ if n > 0 => {
                let i = r.below(n as u64) as usize;
                let j = i + r.below((n - i) as u64 + 1) as usize;
                let chunk = s[i..j].to_vec();
                s.splice(j..j, chunk);
            }
            _ => s.push(*r.pick(POOL)),
        }
    }
    s
}

/// `n` structured random inputs (no NUL bytes).
pub fn structured(seed: u64, n: usize) -> Vec<Vec<u8>> {
    let mut r = Rng(seed);
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let s = match r.below(5) {
            0 | 1 => gen_v4(&mut r),
            2 | 3 => gen_v6(&mut r),
            _ => {
                let seed = if r.chance(1, 2) { gen_v4(&mut r) } else { gen_v6(&mut r) };
                mutate(&mut r, seed)
            }
        };
        // Pad some inputs with leading zeros to 250..=260 bytes: musl refuses
        // names of 255 bytes or more before parsing them, glibc does not.
        let s = if r.chance(1, 40) && s.first().is_some_and(u8::is_ascii_digit) {
            let target = 250 + r.below(11) as usize;
            let mut p = vec![b'0'; target.saturating_sub(s.len())];
            p.extend_from_slice(&s);
            p
        } else {
            s
        };
        if !s.contains(&0) {
            out.push(s);
        }
    }
    out
}
