//! Shared test helpers: the SplitMix64 input generator of research/drawproof/oracle.py, step
//! for step, and the corpus file reader.
#![allow(dead_code)]

use drawproof::*;

pub struct SplitMix(pub u64);

impl SplitMix {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

pub fn sha_inputs(cases: usize, seed: u64) -> impl Iterator<Item = Vec<u8>> {
    let mut r = SplitMix(seed);
    (0..cases).map(move |_| {
        let x = r.next();
        let n = if x % 4 == 0 { (x >> 8) % 1100 } else { (x >> 8) % 130 } as usize;
        let mut out = Vec::with_capacity(n + 8);
        while out.len() < n {
            out.extend_from_slice(&r.next().to_le_bytes());
        }
        out.truncate(n);
        out
    })
}

pub const NFC_RANGES: [(u32, u32); 24] = [
    (0x41, 0x5A),
    (0x300, 0x36F),
    (0xC0, 0x24F),
    (0x1100, 0x11FF),
    (0xAC00, 0xD7A3),
    (0x3130, 0x318F),
    (0x900, 0x97F),
    (0xF00, 0xFFF),
    (0x1E00, 0x1EFF),
    (0x1F00, 0x1FFF),
    (0xF900, 0xFAFF),
    (0x2000, 0x206F),
    (0x1D150, 0x1D1CF),
    (0x0, 0x10FFFF),
    (0x590, 0x5FF),
    (0xB00, 0xB7F),
    (0x3040, 0x30FF),
    (0x300, 0x314),
    (0x1100, 0x1112),
    (0x1161, 0x1175),
    (0x11A8, 0x11C2),
    (0x2F800, 0x2FA1F),
    (0x11100, 0x1114F),
    (0x16D40, 0x16D7F),
];

pub fn nfc_inputs(cases: usize, seed: u64) -> impl Iterator<Item = String> {
    let mut r = SplitMix(seed);
    (0..cases).map(move |_| {
        let n = r.below(12);
        let mut s = String::new();
        for _ in 0..n {
            let x = r.next();
            let (lo, hi) = NFC_RANGES[(x % NFC_RANGES.len() as u64) as usize];
            let cp = lo + ((x >> 16) % (hi - lo + 1) as u64) as u32;
            s.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
        }
        s
    })
}

fn hangul_nfd(cp: u32, out: &mut String) {
    let s = cp - 0xAC00;
    out.push(char::from_u32(0x1100 + s / 588).unwrap());
    out.push(char::from_u32(0x1161 + (s % 588) / 28).unwrap());
    if s % 28 != 0 {
        out.push(char::from_u32(0x11A7 + s % 28).unwrap());
    }
}

/// Raw inputs of one random draw, as oracle.py's `draw_case`.
pub struct Case {
    pub plan: Plan,
    pub roster_text: String,
    pub slots_text: Option<String>,
    pub secret: String,
    pub beacon_value: Option<String>,
}

pub fn draw_case(r: &mut SplitMix, i: usize) -> Case {
    let m = if r.below(10) != 0 { 1 + r.below(40) } else { 1 + r.below(1500) };
    let sep = ["\n", "\r\n", "\r"][r.below(3) as usize];
    let bom = r.below(20) == 0;
    let mut lines: Vec<String> = Vec::new();
    let mut prev: Option<String> = None;
    for _ in 0..m {
        if r.below(12) == 0 {
            lines.push(["", "  ", "\t\u{3000}"][r.below(3) as usize].to_string());
        }
        let nsyl = 1 + r.below(4);
        let syl: Vec<u32> = (0..nsyl).map(|_| 0xAC00 + r.below(11172) as u32).collect();
        let form = r.below(16);
        let plain: String = syl.iter().map(|&c| char::from_u32(c).unwrap()).collect();
        let name = match form {
            0 => {
                let mut s = String::new();
                for &c in &syl {
                    hangul_nfd(c, &mut s);
                }
                s
            }
            1 => plain + "e\u{301}",
            2 => format!("  {plain}\t"),
            3 => format!("\u{3000}{plain}\u{a0}"),
            4 => syl.iter().map(|&c| char::from_u32(c).unwrap().to_string()).collect::<Vec<_>>().join(" \t "),
            5 if prev.is_some() => prev.clone().unwrap(),
            _ => plain,
        };
        prev = Some(name.clone());
        lines.push(name);
    }
    let mut roster_text = String::new();
    if bom {
        roster_text.push('\u{FEFF}');
    }
    roster_text.push_str(&lines.join(sep));
    if r.below(2) != 0 {
        roster_text.push_str(sep);
    }
    let kk = r.below(5);
    let mut kind = Kind::Order;
    let mut slots_text = None;
    match kk {
        1 => kind = Kind::Pick(1 + r.below(m) as u32),
        2 => {
            let t = 1 + r.below(m.min(4));
            let mut tiers = Vec::new();
            let mut total = 0;
            for j in 0..t {
                let mx = (m - total) - (t - j - 1);
                let sz = 1 + r.below(mx);
                total += sz;
                let mut label = format!("{}등", j + 1);
                if r.below(2) != 0 {
                    label.push_str(" 상품권  5만원");
                }
                tiers.push(Tier { size: sz as u32, label });
            }
            kind = Kind::Tiers(tiers);
        }
        3 => {
            if m >= 2 {
                kind = Kind::Groups(2 + r.below(m.min(12) - 1) as u32);
            }
        }
        4 => {
            kind = Kind::Assign;
            let n = 1 + r.below(2 * m + 1);
            let v: Vec<String> = (0..n).map(|j| format!("B{}-{:03}", 1 + r.below(3), j + 1)).collect();
            slots_text = Some(v.join("\n"));
        }
        _ => {}
    }
    let nn = r.below(3);
    let notes = (0..nn).map(|j| format!("메모 {j}  끝")).collect();
    let sl = 1 + r.below(40);
    let secret: String = (0..sl).map(|_| char::from_u32(0x21 + r.below(94) as u32).unwrap()).collect();
    let bf = r.below(3);
    let (beacon_format, beacon, beacon_value) = match bf {
        0 => (BeaconFormat::None, String::new(), None),
        1 => {
            let cnt = 1 + r.below(7);
            let mut v = String::new();
            for j in 0..cnt {
                let x = r.below(46);
                let txt = if r.below(2) != 0 { format!("{x:02}") } else { format!("{x}") };
                if j > 0 {
                    v.push_str([", ", ",", " ", " + ", "·", "\u{3000}"][r.below(6) as usize]);
                }
                v.push_str(&txt);
            }
            if r.below(5) == 0 {
                v = v
                    .chars()
                    .map(|c| if c.is_ascii_digit() { char::from_u32(c as u32 - 0x30 + 0xFF10).unwrap() } else { c })
                    .collect();
            }
            (BeaconFormat::Numbers, "로또 번호".to_string(), Some(v))
        }
        _ => {
            let mut v = format!("{:016x}", r.next());
            if r.below(2) != 0 {
                v = v.to_uppercase();
            }
            (BeaconFormat::Text, "블록 해시".to_string(), Some(format!("  {v} ")))
        }
    };
    Case {
        plan: Plan { title: format!("추첨 {i}"), notes, kind, beacon_format, beacon },
        roster_text,
        slots_text,
        secret,
        beacon_value,
    }
}

/// Runs a case through the engine: announcement, draw.
pub fn run_case(c: &Case) -> Draw {
    let roster = Roster::parse(&c.roster_text).expect("roster");
    let slots = c.slots_text.as_ref().map(|t| Roster::parse_as("slots", t).expect("slots"));
    let ann =
        Announcement::new(&c.plan, &roster, slots.as_ref(), commitment(&c.secret).unwrap()).expect("announcement");
    Draw::new(&ann, &roster, slots.as_ref(), &c.secret, c.beacon_value.as_deref()).expect("draw")
}

/// `<kind> <block> <hex>` lines of a corpus file (comment lines skipped).
pub fn corpus(path: &str, kind: &str) -> Vec<[u8; 32]> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .enumerate()
        .map(|(i, l)| {
            let f: Vec<&str> = l.split(' ').collect();
            assert_eq!(f[0], kind, "{path}: line {l}");
            assert_eq!(f[1], i.to_string(), "{path}: block numbers");
            parse_hex32(f[2]).expect("hex")
        })
        .collect()
}

/// Block digests: SHA-256 over `per` consecutive items.
pub fn blocks(items: impl Iterator<Item = Vec<u8>>, per: usize) -> Vec<[u8; 32]> {
    let mut out = Vec::new();
    let mut h = Sha256::new();
    let mut n = 0;
    for it in items {
        h.update(&it);
        n += 1;
        if n % per == 0 {
            out.push(std::mem::take(&mut h).finish());
        }
    }
    if n % per != 0 {
        out.push(h.finish());
    }
    out
}
