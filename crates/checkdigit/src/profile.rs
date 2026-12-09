//! Exact error-detection profiles.
//!
//! For a scheme at a fixed length `n` the universe is every *valid* string
//! (each character allowed at its position, check passes) together with every
//! way one typing error of a class turns it into another *well-formed* string
//! (each character still allowed at its position; an error that produces an
//! impossible character, such as an `X` moved into the digits of an ISBN, is
//! caught by any format check and is not counted). The profile counts, per
//! class, how many of these (string, error) pairs exist and how many of them
//! land on another valid string, i.e. go undetected.
//!
//! The counts are exact (`u128`) and come from a dynamic program over pairs
//! of automaton states, so lengths far beyond enumeration are fine: the
//! automaton runs on the original string and the corrupted one side by side;
//! before the error window both are in the same state, inside the window they
//! read different characters, after it the same ones. Schemes whose check is a
//! weighted sum modulo `m` (all pure ISO 7064 systems, IBAN) also have a
//! convolution path that is linear in the number of states, used when the
//! pair table would be large; the tests run both paths against each other and
//! against brute-force enumeration.

use crate::{Error, Scheme, DIGITS, LETTERS};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// An error class (Verhoeff 1969's classification of decimal typing errors).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ErrorClass {
    /// One character replaced: `a -> b`.
    Single,
    /// Adjacent transposition: `ab -> ba` (`a != b`).
    Transposition,
    /// Twin error: `aa -> bb` (`a != b`).
    Twin,
    /// Jump transposition: `acb -> bca` (`a != b`).
    JumpTransposition,
    /// Jump twin error: `aca -> bcb` (`a != b`).
    JumpTwin,
    /// Phonetic error (decimal, English "fifty"/"fifteen"): `a0 <-> 1a`, `a = 2..9`.
    Phonetic,
}

impl ErrorClass {
    /// All classes, in report order.
    pub const ALL: [ErrorClass; 6] = [
        ErrorClass::Single,
        ErrorClass::Transposition,
        ErrorClass::Twin,
        ErrorClass::JumpTransposition,
        ErrorClass::JumpTwin,
        ErrorClass::Phonetic,
    ];

    /// The command-line / JSON name.
    pub const fn name(self) -> &'static str {
        match self {
            ErrorClass::Single => "single",
            ErrorClass::Transposition => "transposition",
            ErrorClass::Twin => "twin",
            ErrorClass::JumpTransposition => "jump-transposition",
            ErrorClass::JumpTwin => "jump-twin",
            ErrorClass::Phonetic => "phonetic",
        }
    }

    /// An example of the class.
    pub const fn example(self) -> &'static str {
        match self {
            ErrorClass::Single => "1 -> 7",
            ErrorClass::Transposition => "12 -> 21",
            ErrorClass::Twin => "11 -> 22",
            ErrorClass::JumpTransposition => "123 -> 321",
            ErrorClass::JumpTwin => "121 -> 323",
            ErrorClass::Phonetic => "50 -> 15",
        }
    }

    /// Looks a class up by name (also `adjacent`, `jump`, `t`, `w`, `jt`, `jw`).
    pub fn from_name(s: &str) -> Option<ErrorClass> {
        let s = s.trim();
        let pick = |a: &str| s.eq_ignore_ascii_case(a);
        Some(if pick("single") || pick("s") {
            ErrorClass::Single
        } else if pick("transposition") || pick("adjacent") || pick("t") {
            ErrorClass::Transposition
        } else if pick("twin") || pick("w") {
            ErrorClass::Twin
        } else if pick("jump-transposition") || pick("jump") || pick("jt") {
            ErrorClass::JumpTransposition
        } else if pick("jump-twin") || pick("jw") {
            ErrorClass::JumpTwin
        } else if pick("phonetic") || pick("p") {
            ErrorClass::Phonetic
        } else {
            return None;
        })
    }

    /// Number of consecutive positions the error touches.
    pub const fn width(self) -> usize {
        match self {
            ErrorClass::Single => 1,
            ErrorClass::Transposition | ErrorClass::Twin | ErrorClass::Phonetic => 2,
            ErrorClass::JumpTransposition | ErrorClass::JumpTwin => 3,
        }
    }
}

/// The automaton of one scheme at one length, as tables.
#[derive(Clone, Debug)]
pub struct Layout {
    /// Length of the full string.
    pub n: usize,
    states: usize,
    start: u32,
    alpha: Vec<Vec<u8>>,
    /// `index[i][c]` = position of `c` in `alpha[i]`, or `u8::MAX`.
    index: Vec<[u8; 256]>,
    /// `trans[(i * states + s) * width_i + k]`, offsets in `off`.
    trans: Vec<u32>,
    off: Vec<usize>,
    accept: Vec<bool>,
    affine: Option<Affine>,
}

/// `valid <=> sum_i contrib[i][x_i] == target (mod m)`.
#[derive(Clone, Debug)]
struct Affine {
    m: usize,
    contrib: Vec<Vec<u32>>,
    target: u32,
}

/// Exact counts for one class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassCount {
    /// The class.
    pub class: ErrorClass,
    /// (valid string, error) pairs that produce a well-formed string.
    pub total: u128,
    /// Of those, the ones whose result is valid too (missed by the check).
    pub undetected: u128,
}

impl ClassCount {
    /// Fraction of errors missed, `undetected / total` (0 when `total` is 0).
    pub fn missed(&self) -> f64 {
        if self.total == 0 { 0.0 } else { self.undetected as f64 / self.total as f64 }
    }
}

/// A profile: the number of valid strings and the counts per class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// Length of the full string.
    pub n: usize,
    /// Number of valid strings of length `n`.
    pub words: u128,
    /// Counts, in the order the classes were asked for.
    pub classes: Vec<ClassCount>,
}

const OVERFLOW: Error = Error::Unsupported("counts exceed 128 bits at this length");

fn add(a: &mut u128, b: u128) -> Result<(), Error> {
    *a = a.checked_add(b).ok_or(OVERFLOW)?;
    Ok(())
}

fn mul(a: u128, b: u128) -> Result<u128, Error> {
    a.checked_mul(b).ok_or(OVERFLOW)
}

impl Layout {
    /// The automaton of `scheme` for full length `n`.
    pub fn new(scheme: Scheme, n: usize) -> Result<Layout, Error> {
        if scheme == Scheme::Iban {
            return Err(Error::Unsupported(
                "IBAN profiles need the country's BBAN layout: use Layout::iban (CLI: --iban CC:FORMAT, e.g. DE:18n)",
            ));
        }
        if !scheme.lengths().contains(n) {
            return Err(Error::Length { len: n, allowed: scheme.lengths() });
        }
        let states = scheme.states(n);
        let alpha: Vec<Vec<u8>> = (0..n).map(|i| scheme.allowed(n, i).to_vec()).collect();
        let affine = match scheme {
            Scheme::Mod11_2 => Some(horner(&alpha, n, 2, 11)),
            Scheme::Mod37_2 => Some(horner(&alpha, n, 2, 37)),
            Scheme::Mod97_10 => Some(horner(&alpha, n, 10, 97)),
            Scheme::Mod661_26 => Some(horner(&alpha, n, 26, 661)),
            Scheme::Mod1271_36 => Some(horner(&alpha, n, 36, 1271)),
            _ => None,
        };
        let mut l = Layout::build(n, states, scheme.start(), alpha, |i, s, c| scheme.step(n, i, s, c), |s| {
            scheme.accept(s)
        });
        l.affine = affine;
        Ok(l)
    }

    /// The automaton of IBANs of one country. `country` is the two-letter
    /// code and `bban` the BBAN format in the SWIFT registry's notation
    /// (`18n`, `4a14n`, `5n1a`): `n` digits, `a` upper-case letters. Positions
    /// that may hold either (`c`) give a variable-width number and are not
    /// supported.
    pub fn iban(country: &str, bban: &str) -> Result<Layout, Error> {
        let cc = country.as_bytes();
        if cc.len() != 2 || !cc.iter().all(|c| c.is_ascii_uppercase()) {
            return Err(Error::Unsupported("IBAN country code must be two upper-case letters"));
        }
        let mut kinds: Vec<u8> = Vec::new();
        let mut num = 0usize;
        for &b in bban.as_bytes() {
            match b {
                b'0'..=b'9' => num = num * 10 + (b - b'0') as usize,
                b'n' | b'a' => {
                    if num == 0 || num > 30 {
                        return Err(Error::Unsupported("BBAN format: a count of 1..30 must precede n or a"));
                    }
                    kinds.extend(core::iter::repeat_n(b, num));
                    num = 0;
                }
                b'c' => {
                    return Err(Error::Unsupported(
                        "BBAN positions of type c (letter or digit) give a variable-width number; not supported",
                    ));
                }
                _ => return Err(Error::Unsupported("BBAN format: use counts followed by n or a, e.g. 4a14n")),
            }
        }
        if num != 0 || kinds.is_empty() || kinds.len() > 30 {
            return Err(Error::Unsupported("BBAN format: 1..30 characters, counts followed by n or a"));
        }
        let n = 4 + kinds.len();
        let mut alpha: Vec<Vec<u8>> = vec![vec![cc[0]], vec![cc[1]], DIGITS.to_vec(), DIGITS.to_vec()];
        for &k in &kinds {
            alpha.push(if k == b'n' { DIGITS.to_vec() } else { LETTERS.to_vec() });
        }
        // rearranged order: BBAN, country, check digits; width 2 for letters
        let order: Vec<usize> = (4..n).chain(0..4).collect();
        let width = |i: usize| if alpha[i][0].is_ascii_digit() { 1usize } else { 2 };
        let mut exp = vec![0usize; n];
        let mut w = 0usize;
        for &i in order.iter().rev() {
            exp[i] = w;
            w += width(i);
        }
        let contrib: Vec<Vec<u32>> = (0..n)
            .map(|i| {
                let p = crate::weight(10, exp[i], 97);
                alpha[i].iter().map(|&c| crate::alnum_value(c) * p % 97).collect()
            })
            .collect();
        let aff = Affine { m: 97, contrib, target: 1 };
        let c2 = aff.contrib.clone();
        let a2 = alpha.clone();
        let mut l = Layout::build(
            n,
            97,
            0,
            alpha,
            move |i, s, c| {
                let k = a2[i].iter().position(|&x| x == c).unwrap_or(0);
                (s + c2[i][k]) % 97
            },
            |s| s == 1,
        );
        l.affine = Some(aff);
        Ok(l)
    }

    fn build(
        n: usize,
        states: usize,
        start: u32,
        alpha: Vec<Vec<u8>>,
        step: impl Fn(usize, u32, u8) -> u32,
        accept: impl Fn(u32) -> bool,
    ) -> Layout {
        let mut index = vec![[u8::MAX; 256]; n];
        let mut off = Vec::with_capacity(n + 1);
        let mut trans = Vec::new();
        for i in 0..n {
            for (k, &c) in alpha[i].iter().enumerate() {
                index[i][c as usize] = k as u8;
            }
            off.push(trans.len());
            for s in 0..states as u32 {
                for &c in &alpha[i] {
                    let t = step(i, s, c);
                    assert!((t as usize) < states, "automaton leaves its state set at position {i}");
                    trans.push(t);
                }
            }
        }
        off.push(trans.len());
        let accept = (0..states as u32).map(accept).collect();
        Layout { n, states, start, alpha, index, trans, off, accept, affine: None }
    }

    /// Number of automaton states.
    pub fn states(&self) -> usize {
        self.states
    }

    /// Characters allowed at position `i`.
    pub fn allowed(&self, i: usize) -> &[u8] {
        &self.alpha[i]
    }

    #[inline]
    fn go(&self, i: usize, s: u32, c: u8) -> Option<u32> {
        let k = self.index[i][c as usize];
        if k == u8::MAX {
            return None;
        }
        Some(self.trans[self.off[i] + s as usize * self.alpha[i].len() + k as usize])
    }

    #[inline]
    fn go_k(&self, i: usize, s: u32, k: usize) -> u32 {
        self.trans[self.off[i] + s as usize * self.alpha[i].len() + k]
    }

    /// Whether the automaton accepts `s` (which must be well formed).
    pub fn accepts(&self, s: &[u8]) -> bool {
        let mut st = self.start;
        for (i, &c) in s.iter().enumerate() {
            match self.go(i, st, c) {
                Some(t) => st = t,
                None => return false,
            }
        }
        self.accept[st as usize]
    }

    /// Runs the window `w` from state `s` at position `i`; `None` if a
    /// character is not allowed there.
    #[inline]
    fn run(&self, i: usize, mut s: u32, w: &[u8]) -> Option<u32> {
        for (j, &c) in w.iter().enumerate() {
            s = self.go(i + j, s, c)?;
        }
        Some(s)
    }

    /// The (original, corrupted) windows of `class` starting at position `i`.
    pub fn patterns(&self, class: ErrorClass, i: usize, mut f: impl FnMut(&[u8], &[u8])) {
        let n = self.n;
        if i + class.width() > n {
            return;
        }
        let a0 = &self.alpha[i];
        let ok = |p: usize, c: u8| self.index[p][c as usize] != u8::MAX;
        match class {
            ErrorClass::Single => {
                for &a in a0 {
                    for &b in a0 {
                        if a != b {
                            f(&[a], &[b]);
                        }
                    }
                }
            }
            ErrorClass::Transposition => {
                for &a in a0 {
                    for &b in &self.alpha[i + 1] {
                        if a != b && ok(i, b) && ok(i + 1, a) {
                            f(&[a, b], &[b, a]);
                        }
                    }
                }
            }
            ErrorClass::Twin => {
                for &a in a0 {
                    if !ok(i + 1, a) {
                        continue;
                    }
                    for &b in a0 {
                        if a != b && ok(i + 1, b) {
                            f(&[a, a], &[b, b]);
                        }
                    }
                }
            }
            ErrorClass::JumpTransposition => {
                for &a in a0 {
                    for &c in &self.alpha[i + 1] {
                        for &b in &self.alpha[i + 2] {
                            if a != b && ok(i, b) && ok(i + 2, a) {
                                f(&[a, c, b], &[b, c, a]);
                            }
                        }
                    }
                }
            }
            ErrorClass::JumpTwin => {
                for &a in a0 {
                    if !ok(i + 2, a) {
                        continue;
                    }
                    for &c in &self.alpha[i + 1] {
                        for &b in a0 {
                            if a != b && ok(i + 2, b) {
                                f(&[a, c, a], &[b, c, b]);
                            }
                        }
                    }
                }
            }
            ErrorClass::Phonetic => {
                for x in b'2'..=b'9' {
                    let p = [b'1', x];
                    let q = [x, b'0'];
                    if ok(i, b'1') && ok(i + 1, x) && ok(i, x) && ok(i + 1, b'0') {
                        f(&p, &q);
                        f(&q, &p);
                    }
                }
            }
        }
    }

    /// Exact profile by the pair-state dynamic program (any automaton).
    pub fn profile_pairs(&self, classes: &[ErrorClass]) -> Result<Profile, Error> {
        let (n, ns) = (self.n, self.states);
        if ns > 2048 {
            return Err(Error::Unsupported("too many automaton states for the pair-state program"));
        }
        // forward counts of prefixes
        let mut fwd = vec![vec![0u128; ns]; n + 1];
        fwd[0][self.start as usize] = 1;
        for i in 0..n {
            for s in 0..ns {
                let v = fwd[i][s];
                if v == 0 {
                    continue;
                }
                for k in 0..self.alpha[i].len() {
                    let t = self.go_k(i, s as u32, k) as usize;
                    add(&mut fwd[i + 1][t], v)?;
                }
            }
        }
        let mut words = 0u128;
        for s in 0..ns {
            if self.accept[s] {
                add(&mut words, fwd[n][s])?;
            }
        }
        let mut out: Vec<ClassCount> =
            classes.iter().map(|&class| ClassCount { class, total: 0, undetected: 0 }).collect();
        // backward table over state pairs: b[t * ns + u] = number of suffixes
        // accepted from both t and u
        let mut b = vec![0u128; ns * ns];
        for t in 0..ns {
            for u in 0..ns {
                b[t * ns + u] = u128::from(self.accept[t] && self.accept[u]);
            }
        }
        let mut nb = vec![0u128; ns * ns];
        let mut j = n;
        loop {
            // windows that end right before position j
            for (ci, &class) in classes.iter().enumerate() {
                let w = class.width();
                if j < w {
                    continue;
                }
                let i = j - w;
                let mut tot = 0u128;
                let mut und = 0u128;
                let mut err = None;
                for s in 0..ns {
                    let f = fwd[i][s];
                    if f == 0 {
                        continue;
                    }
                    let mut ts = 0u128;
                    let mut us = 0u128;
                    self.patterns(class, i, |x, y| {
                        if err.is_some() {
                            return;
                        }
                        let (Some(t), Some(u)) = (self.run(i, s as u32, x), self.run(i, s as u32, y)) else {
                            return;
                        };
                        let r1 = add(&mut ts, b[t as usize * ns + t as usize]);
                        let r2 = add(&mut us, b[t as usize * ns + u as usize]);
                        if r1.is_err() || r2.is_err() {
                            err = Some(OVERFLOW);
                        }
                    });
                    if let Some(e) = err {
                        return Err(e);
                    }
                    add(&mut tot, mul(f, ts)?)?;
                    add(&mut und, mul(f, us)?)?;
                }
                add(&mut out[ci].total, tot)?;
                add(&mut out[ci].undetected, und)?;
            }
            if j == 0 {
                break;
            }
            j -= 1;
            // b_j from b_{j+1}
            let al = self.alpha[j].len();
            for t in 0..ns {
                for u in 0..ns {
                    let mut acc = 0u128;
                    for k in 0..al {
                        let tt = self.go_k(j, t as u32, k) as usize;
                        let uu = self.go_k(j, u as u32, k) as usize;
                        add(&mut acc, b[tt * ns + uu])?;
                    }
                    nb[t * ns + u] = acc;
                }
            }
            core::mem::swap(&mut b, &mut nb);
        }
        Ok(Profile { n, words, classes: out })
    }

    /// Whether the convolution path is available (weighted-sum schemes).
    pub fn has_affine(&self) -> bool {
        self.affine.is_some()
    }

    /// Exact profile by convolution of prefix and suffix sums (weighted-sum
    /// schemes only).
    pub fn profile_affine(&self, classes: &[ErrorClass]) -> Result<Profile, Error> {
        let aff = self.affine.as_ref().ok_or(Error::Unsupported("not a weighted-sum scheme"))?;
        let (n, m) = (self.n, aff.m);
        let mut pre = vec![vec![0u128; m]; n + 1];
        pre[0][0] = 1;
        for i in 0..n {
            for s in 0..m {
                let v = pre[i][s];
                if v == 0 {
                    continue;
                }
                for &c in &aff.contrib[i] {
                    add(&mut pre[i + 1][(s + c as usize) % m], v)?;
                }
            }
        }
        let mut suf = vec![vec![0u128; m]; n + 1];
        suf[n][0] = 1;
        for j in (0..n).rev() {
            for s in 0..m {
                let v = suf[j + 1][s];
                if v == 0 {
                    continue;
                }
                for &c in &aff.contrib[j] {
                    add(&mut suf[j][(s + c as usize) % m], v)?;
                }
            }
        }
        let words = pre[n][aff.target as usize];
        let mut out: Vec<ClassCount> =
            classes.iter().map(|&class| ClassCount { class, total: 0, undetected: 0 }).collect();
        let mut conv = vec![0u128; m];
        for (ci, &class) in classes.iter().enumerate() {
            let w = class.width();
            for i in 0..n.saturating_sub(w - 1) {
                // conv[r] = number of (prefix, suffix) around the window with sum r
                conv.iter_mut().for_each(|x| *x = 0);
                for (a, &p) in pre[i].iter().enumerate() {
                    if p == 0 {
                        continue;
                    }
                    for (bb, &q) in suf[i + w].iter().enumerate() {
                        if q != 0 {
                            add(&mut conv[(a + bb) % m], mul(p, q)?)?;
                        }
                    }
                }
                let sum = |x: &[u8]| -> usize {
                    x.iter()
                        .enumerate()
                        .map(|(j, &c)| aff.contrib[i + j][self.index[i + j][c as usize] as usize] as usize)
                        .sum::<usize>()
                        % m
                };
                let mut err = None;
                self.patterns(class, i, |x, y| {
                    let (sx, sy) = (sum(x), sum(y));
                    let cnt = conv[(aff.target as usize + m - sx) % m];
                    if add(&mut out[ci].total, cnt).is_err() || (sx == sy && add(&mut out[ci].undetected, cnt).is_err()) {
                        err = Some(OVERFLOW);
                    }
                });
                if let Some(e) = err {
                    return Err(e);
                }
            }
        }
        Ok(Profile { n, words, classes: out })
    }

    /// Exact profile, choosing the cheaper program.
    pub fn profile(&self, classes: &[ErrorClass]) -> Result<Profile, Error> {
        if self.affine.is_some() && self.states > 128 {
            self.profile_affine(classes)
        } else {
            self.profile_pairs(classes)
        }
    }

    /// Number of well-formed strings (product of the alphabet sizes), if it fits.
    pub fn space(&self) -> Option<u128> {
        self.alpha.iter().try_fold(1u128, |acc, a| acc.checked_mul(a.len() as u128))
    }

    /// Profile by enumerating every well-formed string (for tests; refuses
    /// spaces above `limit`).
    pub fn profile_brute(&self, classes: &[ErrorClass], limit: u128) -> Result<Profile, Error> {
        let space = self.space().ok_or(OVERFLOW)?;
        if space > limit {
            return Err(Error::Unsupported("space too large to enumerate"));
        }
        let n = self.n;
        let mut out: Vec<ClassCount> =
            classes.iter().map(|&class| ClassCount { class, total: 0, undetected: 0 }).collect();
        let mut digits = vec![0usize; n];
        let mut word: Vec<u8> = (0..n).map(|i| self.alpha[i][0]).collect();
        let mut words = 0u128;
        let mut buf = word.clone();
        loop {
            if self.accepts(&word) {
                words += 1;
                for (ci, &class) in classes.iter().enumerate() {
                    for i in 0..n {
                        let w = class.width();
                        if i + w > n {
                            break;
                        }
                        let mut cnt = (0u128, 0u128);
                        let x = &word[i..i + w];
                        word_errors(class, x, &self.alpha[i], |y| {
                            buf.copy_from_slice(&word);
                            buf[i..i + w].copy_from_slice(y);
                            if (0..w).any(|j| self.index[i + j][y[j] as usize] == u8::MAX) {
                                return; // not well formed: not counted
                            }
                            cnt.0 += 1;
                            if self.accepts(&buf) {
                                cnt.1 += 1;
                            }
                        });
                        out[ci].total += cnt.0;
                        out[ci].undetected += cnt.1;
                    }
                }
            }
            // next string (odometer, last position fastest)
            let mut p = n;
            loop {
                if p == 0 {
                    return Ok(Profile { n, words, classes: out });
                }
                p -= 1;
                digits[p] += 1;
                if digits[p] < self.alpha[p].len() {
                    word[p] = self.alpha[p][digits[p]];
                    break;
                }
                digits[p] = 0;
                word[p] = self.alpha[p][0];
            }
        }
    }
}

/// The errors of `class` on the window `x` (independent of [`Layout::patterns`]:
/// generated from the word rather than enumerated). Replacement characters
/// come from `alpha` (the first window position's alphabet); the caller drops
/// results that are not well formed.
fn word_errors(class: ErrorClass, x: &[u8], alpha: &[u8], mut f: impl FnMut(&[u8])) {
    match class {
        ErrorClass::Single => {
            for &b in alpha {
                if b != x[0] {
                    f(&[b]);
                }
            }
        }
        ErrorClass::Transposition => {
            if x[0] != x[1] {
                f(&[x[1], x[0]]);
            }
        }
        ErrorClass::Twin => {
            if x[0] == x[1] {
                for &b in alpha {
                    if b != x[0] {
                        f(&[b, b]);
                    }
                }
            }
        }
        ErrorClass::JumpTransposition => {
            if x[0] != x[2] {
                f(&[x[2], x[1], x[0]]);
            }
        }
        ErrorClass::JumpTwin => {
            if x[0] == x[2] {
                for &b in alpha {
                    if b != x[0] {
                        f(&[b, x[1], b]);
                    }
                }
            }
        }
        ErrorClass::Phonetic => {
            if x[0] == b'1' && (b'2'..=b'9').contains(&x[1]) {
                f(&[x[1], b'0']);
            }
            if x[1] == b'0' && (b'2'..=b'9').contains(&x[0]) {
                f(&[b'1', x[0]]);
            }
        }
    }
}

fn horner(alpha: &[Vec<u8>], n: usize, r: u32, m: u32) -> Affine {
    let contrib = (0..n)
        .map(|i| {
            let w = crate::weight(r, n - 1 - i, m);
            alpha[i]
                .iter()
                .map(|&c| {
                    let v = match c {
                        b'X' if m == 11 => 10,
                        b'A'..=b'Z' if m == 661 => (c - b'A') as u32,
                        _ => crate::alnum_value(c),
                    };
                    v * w % m
                })
                .collect()
        })
        .collect();
    Affine { m: m as usize, contrib, target: 1 }
}

/// What a code file (one codeword per line) catches: see [`check_code`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeReport {
    /// Number of symbols `q` (symbols are `0..q`).
    pub q: usize,
    /// Codeword length.
    pub len: usize,
    /// Number of distinct codewords.
    pub words: usize,
    /// `q^(len-1)`: the number a code with one check symbol must have.
    pub expected: u128,
    /// Counts per class (`total` = all error patterns on codewords).
    pub classes: Vec<ClassCount>,
}

/// Checks a code given as codewords over symbols `0..q` (one check symbol:
/// `q^(len-1)` words, every single error detected). Errors are counted on
/// codewords exactly as in [`Layout::profile_pairs`], with every symbol
/// allowed everywhere.
pub fn check_code(q: usize, words: &[Vec<u8>], classes: &[ErrorClass]) -> Result<CodeReport, String> {
    let len = words.first().map_or(0, Vec::len);
    if len < 2 || !(2..=64).contains(&q) {
        return Err("need codewords of length >= 2 over 2..=64 symbols".into());
    }
    let size = (q as u128).checked_pow(len as u32).filter(|&s| s <= 1 << 28).ok_or("q^len too large")? as usize;
    let mut set = vec![false; size];
    let key = |w: &[u8]| w.iter().fold(0usize, |a, &s| a * q + s as usize);
    let mut distinct: Vec<&Vec<u8>> = Vec::new();
    for w in words {
        if w.len() != len || w.iter().any(|&s| s as usize >= q) {
            return Err("codeword of another length or with a symbol >= q".into());
        }
        let k = key(w);
        if !set[k] {
            set[k] = true;
            distinct.push(w);
        }
    }
    let mut out: Vec<ClassCount> = classes.iter().map(|&class| ClassCount { class, total: 0, undetected: 0 }).collect();
    let mut buf = vec![0u8; len];
    for w in &distinct {
        for (ci, &class) in classes.iter().enumerate() {
            let wd = class.width();
            if wd > len {
                continue;
            }
            for i in 0..=len - wd {
                let mut visit = |y: &[u8]| {
                    buf.copy_from_slice(w);
                    buf[i..i + wd].copy_from_slice(y);
                    out[ci].total += 1;
                    if set[key(&buf)] {
                        out[ci].undetected += 1;
                    }
                };
                code_patterns(class, q, &w[i..i + wd], &mut visit);
            }
        }
    }
    Ok(CodeReport { q, len, words: distinct.len(), expected: (q as u128).pow(len as u32 - 1), classes: out })
}

/// Error patterns over symbols `0..q` whose original window is `x`.
fn code_patterns(class: ErrorClass, q: usize, x: &[u8], f: &mut impl FnMut(&[u8])) {
    let q = q as u8;
    match class {
        ErrorClass::Single => {
            for b in 0..q {
                if b != x[0] {
                    f(&[b]);
                }
            }
        }
        ErrorClass::Transposition => {
            if x[0] != x[1] {
                f(&[x[1], x[0]]);
            }
        }
        ErrorClass::Twin => {
            if x[0] == x[1] {
                for b in 0..q {
                    if b != x[0] {
                        f(&[b, b]);
                    }
                }
            }
        }
        ErrorClass::JumpTransposition => {
            if x[0] != x[2] {
                f(&[x[2], x[1], x[0]]);
            }
        }
        ErrorClass::JumpTwin => {
            if x[0] == x[2] {
                for b in 0..q {
                    if b != x[0] {
                        f(&[b, x[1], b]);
                    }
                }
            }
        }
        ErrorClass::Phonetic => {
            if q == 10 {
                if x[0] == 1 && x[1] >= 2 {
                    f(&[x[1], 0]);
                }
                if x[1] == 0 && x[0] >= 2 {
                    f(&[1, x[0]]);
                }
            }
        }
    }
}
