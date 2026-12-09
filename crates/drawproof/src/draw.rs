//! SPEC.md section 6 and 7: the random stream, unbiased numbers, the shuffle and the five
//! kinds of draw.

use crate::sha256::Sha256;
use alloc::string::String;
use alloc::vec::Vec;

/// The random stream of a seed: number `c` is the first 8 bytes (big-endian) of
/// SHA-256(seed ‖ c as 8 bytes big-endian), for c = 0, 1, 2, ...
#[derive(Clone, Debug)]
pub struct Stream {
    seed: [u8; 32],
    counter: u64,
}

impl Stream {
    /// The stream of `seed`, at its start.
    pub fn new(seed: [u8; 32]) -> Self {
        Stream { seed, counter: 0 }
    }

    /// How many numbers have been taken.
    pub fn used(&self) -> u64 {
        self.counter
    }

    /// The next 64-bit number.
    pub fn next_u64(&mut self) -> u64 {
        let mut h = Sha256::new();
        h.update(&self.seed);
        h.update(&self.counter.to_be_bytes());
        self.counter += 1;
        let d = h.finish();
        u64::from_be_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]])
    }

    /// A number in `0..n` (n >= 1), every value equally likely: numbers at or above the
    /// largest multiple of n below 2^64 are thrown away and the next one taken.
    pub fn uniform(&mut self, n: u64) -> u64 {
        loop {
            if let Some(v) = reduce(self.next_u64(), n) {
                return v;
            }
        }
    }
}

/// SPEC.md 6.2 on one 64-bit number: `Some(x mod n)` when `x < 2^64 - (2^64 mod n)`,
/// `None` (rejected) otherwise. Every value in `0..n` has exactly `(2^64 - (2^64 mod n)) / n`
/// accepted preimages. `n` must be at least 1.
pub fn reduce(x: u64, n: u64) -> Option<u64> {
    assert!(n >= 1, "reduce: n must be at least 1");
    let rem = n.wrapping_neg() % n; // (2^64 - n) mod n = 2^64 mod n
    if rem != 0 && x > u64::MAX - rem { None } else { Some(x % n) }
}

/// SPEC.md 6.3: the first `len` places of a random order of `0..n` (Fisher-Yates from the
/// front): for i in 0..min(len, n-1), swap place i with place i + uniform(n - i).
/// The first `len` places of a longer prefix from the same stream are the same, so picking
/// k winners gives the first k of the full order.
pub fn shuffle_prefix(n: usize, len: usize, stream: &mut Stream) -> Vec<u32> {
    assert!(len <= n && n <= u32::MAX as usize);
    let mut a: Vec<u32> = (0..n as u32).collect();
    let steps = core::cmp::min(len, n.saturating_sub(1));
    for i in 0..steps {
        let j = i + stream.uniform((n - i) as u64) as usize;
        a.swap(i, j);
    }
    a.truncate(len);
    a
}

/// One prize tier: how many winners and what they win.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tier {
    /// Winners in this tier (at least 1).
    pub size: u32,
    /// What the tier is called, such as `1등` or `상품권 5만원`.
    pub label: String,
}

/// What the draw decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The order of every entry (발표 순서, 순번).
    Order,
    /// `k` winners, in the order drawn.
    Pick(u32),
    /// Prize tiers: the first tier's winners are drawn first, and so on.
    Tiers(Vec<Tier>),
    /// `g` groups as equal as possible (the first `m mod g` groups have one more).
    Groups(u32),
    /// Every entry of the roster gets a slot from the slot list (parking space, flat), or,
    /// with fewer slots than people, a slot or a place on the waiting list.
    Assign,
}

impl Kind {
    /// The name used in the announcement.
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Order => "order",
            Kind::Pick(_) => "pick",
            Kind::Tiers(_) => "tiers",
            Kind::Groups(_) => "groups",
            Kind::Assign => "assign",
        }
    }
}

/// A group of entries in the result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The tier label, or the group number as text for [`Kind::Groups`].
    pub label: String,
    /// 0-based roster positions, in the order drawn.
    pub members: Vec<u32>,
}

/// The result of a draw, with 0-based roster (and slot) positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// [`Kind::Order`] and [`Kind::Pick`]: entries in the order drawn.
    Ranked(Vec<u32>),
    /// [`Kind::Tiers`] and [`Kind::Groups`].
    Grouped(Vec<Group>),
    /// [`Kind::Assign`]. `pairs` are (person, slot). With at least as many slots as people
    /// (`by_draw` false) the slots were shuffled and `pairs` is in roster order; otherwise the
    /// people were shuffled, `pairs` is in the order drawn (person r gets slot r) and the rest
    /// are the waiting list in order.
    Assigned { pairs: Vec<(u32, u32)>, waitlist: Vec<u32>, by_draw: bool },
}

/// SPEC.md 7: the outcome of `kind` for `people` roster entries and `slots` slot entries
/// (0 unless [`Kind::Assign`]). The caller has checked the counts (see
/// [`crate::Announcement::new`]).
pub fn run(kind: &Kind, people: usize, slots: usize, seed: [u8; 32]) -> Outcome {
    let mut s = Stream::new(seed);
    match kind {
        Kind::Order => Outcome::Ranked(shuffle_prefix(people, people, &mut s)),
        Kind::Pick(k) => Outcome::Ranked(shuffle_prefix(people, *k as usize, &mut s)),
        Kind::Tiers(tiers) => {
            let total: usize = tiers.iter().map(|t| t.size as usize).sum();
            let p = shuffle_prefix(people, total, &mut s);
            let mut at = 0;
            let mut out = Vec::with_capacity(tiers.len());
            for t in tiers {
                out.push(Group { label: t.label.clone(), members: p[at..at + t.size as usize].to_vec() });
                at += t.size as usize;
            }
            Outcome::Grouped(out)
        }
        Kind::Groups(g) => {
            let g = *g as usize;
            let p = shuffle_prefix(people, people, &mut s);
            let (q, r) = (people / g, people % g);
            let mut at = 0;
            let mut out = Vec::with_capacity(g);
            for i in 0..g {
                let size = q + usize::from(i < r);
                out.push(Group { label: crate::record::itoa(i as u64 + 1), members: p[at..at + size].to_vec() });
                at += size;
            }
            Outcome::Grouped(out)
        }
        Kind::Assign => {
            if slots >= people {
                let p = shuffle_prefix(slots, people, &mut s);
                Outcome::Assigned {
                    pairs: p.iter().enumerate().map(|(i, &j)| (i as u32, j)).collect(),
                    waitlist: Vec::new(),
                    by_draw: false,
                }
            } else {
                let p = shuffle_prefix(people, people, &mut s);
                Outcome::Assigned {
                    pairs: p[..slots].iter().enumerate().map(|(r, &i)| (i, r as u32)).collect(),
                    waitlist: p[slots..].to_vec(),
                    by_draw: true,
                }
            }
        }
    }
}
