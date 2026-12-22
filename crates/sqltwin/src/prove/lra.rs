//! Linear arithmetic over the rationals: can these bounds on linear forms hold together?
//!
//! The general simplex of Dutertre and de Moura ("A Fast Linear-Arithmetic Solver for DPLL(T)",
//! CAV 2006). Every linear form gets a variable of its own, so a constraint is a bound on one
//! variable. Strict bounds are bounds moved by an infinitely small `δ`. A failed check names the
//! bounds that cannot hold together and the multipliers that show it (Farkas' lemma): the
//! multiplied bounds add up to `0 < 0`, which [`super::cert`] adds up again on its own.

use core::ops::{Add, Mul, Sub};

use super::rat::Rat;

/// `r + d·δ`
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Eps {
    /// The number.
    pub r: Rat,
    /// How many `δ` are added.
    pub d: Rat,
}

impl Eps {
    /// A plain number.
    pub fn of(r: Rat) -> Eps {
        Eps { r, d: Rat::ZERO }
    }
    const ZERO: Eps = Eps { r: Rat::ZERO, d: Rat::ZERO };
    fn bad(self) -> bool {
        self.r.is_bad() || self.d.is_bad()
    }
}

impl Add for Eps {
    type Output = Eps;
    fn add(self, o: Eps) -> Eps {
        Eps { r: self.r + o.r, d: self.d + o.d }
    }
}

impl Sub for Eps {
    type Output = Eps;
    fn sub(self, o: Eps) -> Eps {
        Eps { r: self.r - o.r, d: self.d - o.d }
    }
}

impl Mul<Rat> for Eps {
    type Output = Eps;
    fn mul(self, k: Rat) -> Eps {
        Eps { r: self.r * k, d: if self.d.is_zero() { self.d } else { self.d * k } }
    }
}

/// Bounds that cannot hold together: which ones (as named when they were set) and the positive
/// multiplier of each.
pub type Clash = Vec<(u32, Rat)>;

/// What a check found.
#[derive(Clone, Debug, PartialEq)]
pub enum Fit {
    /// All bounds hold for [`Simplex::value`].
    Ok,
    /// They cannot.
    No(Clash),
    /// Numbers left the range.
    Range,
}

#[derive(Clone, Copy, Debug)]
struct Bound {
    v: Eps,
    why: u32,
}

/// `basic = Σ c·x` over non-basic variables, sorted by variable.
#[derive(Clone, Debug)]
struct Row {
    basic: usize,
    c: Vec<(usize, Rat)>,
}

/// The tableau.
#[derive(Clone, Debug, Default)]
pub struct Simplex {
    /// Row of a basic variable.
    row: Vec<Option<usize>>,
    rows: Vec<Row>,
    lo: Vec<Option<Bound>>,
    hi: Vec<Option<Bound>>,
    val: Vec<Eps>,
}

impl Simplex {
    /// A variable without bounds.
    pub fn var(&mut self) -> usize {
        self.row.push(None);
        self.lo.push(None);
        self.hi.push(None);
        self.val.push(Eps::ZERO);
        self.row.len() - 1
    }

    /// A variable that is always `Σ c·x`.
    pub fn form(&mut self, c: &[(usize, Rat)]) -> usize {
        // Basic variables are replaced by their rows.
        let mut acc: Vec<(usize, Rat)> = Vec::new();
        for &(x, k) in c {
            match self.row[x] {
                None => acc = combine(&acc, &[(x, Rat::ONE)], k),
                Some(r) => acc = combine(&acc, &self.rows[r].c, k),
            }
        }
        let v = self.var();
        self.val[v] = acc.iter().fold(Eps::ZERO, |s, &(x, k)| s + self.val[x] * k);
        self.row[v] = Some(self.rows.len());
        self.rows.push(Row { basic: v, c: acc });
        v
    }

    /// Forget every bound; the values stay as a starting point.
    pub fn clear(&mut self) {
        self.lo.fill(None);
        self.hi.fill(None);
    }

    /// The value found by the last [`Simplex::check`].
    pub fn value(&self, x: usize) -> Eps {
        self.val[x]
    }

    /// `x ≤ v`
    pub fn at_most(&mut self, x: usize, v: Eps, why: u32) -> Result<(), Clash> {
        if self.hi[x].is_some_and(|b| b.v <= v) {
            return Ok(());
        }
        if let Some(l) = self.lo[x].filter(|l| l.v > v) {
            return Err(vec![(l.why, Rat::ONE), (why, Rat::ONE)]);
        }
        self.hi[x] = Some(Bound { v, why });
        if self.row[x].is_none() && self.val[x] > v {
            self.shift(x, v);
        }
        Ok(())
    }

    /// `x ≥ v`
    pub fn at_least(&mut self, x: usize, v: Eps, why: u32) -> Result<(), Clash> {
        if self.lo[x].is_some_and(|b| b.v >= v) {
            return Ok(());
        }
        if let Some(h) = self.hi[x].filter(|h| h.v < v) {
            return Err(vec![(h.why, Rat::ONE), (why, Rat::ONE)]);
        }
        self.lo[x] = Some(Bound { v, why });
        if self.row[x].is_none() && self.val[x] < v {
            self.shift(x, v);
        }
        Ok(())
    }

    /// Move the non-basic `x` to `v`.
    fn shift(&mut self, x: usize, v: Eps) {
        let by = v - self.val[x];
        for r in &self.rows {
            if let Ok(i) = r.c.binary_search_by_key(&x, |t| t.0) {
                self.val[r.basic] = self.val[r.basic] + by * r.c[i].1;
            }
        }
        self.val[x] = v;
    }

    fn below(&self, x: usize) -> bool {
        self.lo[x].is_some_and(|b| self.val[x] < b.v)
    }
    fn above(&self, x: usize) -> bool {
        self.hi[x].is_some_and(|b| self.val[x] > b.v)
    }

    /// Find values within every bound.
    pub fn check(&mut self) -> Fit {
        loop {
            // Bland's rule: smallest index first, so the search cannot go in circles.
            let out = (0..self.rows.len()).filter(|&r| self.below(self.rows[r].basic) || self.above(self.rows[r].basic)).min_by_key(|&r| self.rows[r].basic);
            let Some(r) = out else {
                return if self.val.iter().any(|v| v.bad()) { Fit::Range } else { Fit::Ok };
            };
            let b = self.rows[r].basic;
            let up = self.below(b);
            // `b` must grow (`up`) or shrink: find a variable of its row that can still move that way.
            let free = |x: usize, k: Rat| {
                if (k.sign() > 0) == up {
                    self.hi[x].is_none_or(|h| self.val[x] < h.v)
                } else {
                    self.lo[x].is_none_or(|l| self.val[x] > l.v)
                }
            };
            let Some(&(x, k)) = self.rows[r].c.iter().find(|&&(x, k)| free(x, k)) else {
                return Fit::No(self.clash(r, up));
            };
            let to = if up { self.lo[b] } else { self.hi[b] };
            let to = to.expect("a bound is broken").v;
            // The value of x that brings b to its bound.
            let by = (to - self.val[b]) * (Rat::ONE / k);
            let v = self.val[x] + by;
            if by.bad() || v.bad() {
                return Fit::Range;
            }
            self.shift(x, v);
            self.val[b] = to;
            if !self.pivot(r, x) {
                return Fit::Range;
            }
        }
    }

    /// Every row that is out of bounds with no variable left to move: more reasons at once.
    pub fn clashes(&self) -> Vec<Clash> {
        let mut out = Vec::new();
        for (r, row) in self.rows.iter().enumerate() {
            let b = row.basic;
            let up = self.below(b);
            if !up && !self.above(b) {
                continue;
            }
            let stuck = row.c.iter().all(|&(x, k)| {
                if (k.sign() > 0) == up {
                    self.hi[x].is_some_and(|h| self.val[x] >= h.v)
                } else {
                    self.lo[x].is_some_and(|l| self.val[x] <= l.v)
                }
            });
            if stuck {
                out.push(self.clash(r, up));
            }
        }
        out
    }

    fn clash(&self, r: usize, up: bool) -> Clash {
        let row = &self.rows[r];
        let own = if up { self.lo[row.basic] } else { self.hi[row.basic] };
        let mut c = vec![(own.expect("a broken bound").why, Rat::ONE)];
        for &(x, k) in &row.c {
            let b = if (k.sign() > 0) == up { self.hi[x] } else { self.lo[x] };
            c.push((b.expect("a variable that cannot move has a bound").why, k.abs()));
        }
        c
    }

    /// Exchange the basic variable of row `r` with the non-basic `x`. `false`: out of range.
    fn pivot(&mut self, r: usize, x: usize) -> bool {
        let b = self.rows[r].basic;
        let row = core::mem::take(&mut self.rows[r].c);
        let k = row[row.binary_search_by_key(&x, |t| t.0).expect("x is in the row")].1;
        // b = k·x + rest  =>  x = b/k - rest/k
        let inv = Rat::ONE / k;
        let mut c: Vec<(usize, Rat)> = row.iter().filter(|t| t.0 != x).map(|&(y, a)| (y, -(a * inv))).collect();
        let at = c.partition_point(|t| t.0 < b);
        c.insert(at, (b, inv));
        if c.iter().any(|t| t.1.is_bad()) {
            return false;
        }
        for (i, o) in self.rows.iter_mut().enumerate() {
            if i == r {
                continue;
            }
            if let Ok(j) = o.c.binary_search_by_key(&x, |t| t.0) {
                let k = o.c.remove(j).1;
                o.c = combine(&o.c, &c, k);
                if o.c.iter().any(|t| t.1.is_bad()) {
                    return false;
                }
            }
        }
        self.rows[r] = Row { basic: x, c };
        self.row[x] = Some(r);
        self.row[b] = None;
        true
    }
}

/// `a + k·b`, both sorted by variable.
pub fn combine(a: &[(usize, Rat)], b: &[(usize, Rat)], k: Rat) -> Vec<(usize, Rat)> {
    let mut o = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if j == b.len() || i < a.len() && a[i].0 < b[j].0 {
            o.push(a[i]);
            i += 1;
        } else if i == a.len() || b[j].0 < a[i].0 {
            o.push((b[j].0, b[j].1 * k));
            j += 1;
        } else {
            let s = a[i].1 + b[j].1 * k;
            if !s.is_zero() {
                o.push((a[i].0, s));
            }
            i += 1;
            j += 1;
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(v: i128) -> Rat {
        Rat::int(v)
    }

    /// Small random systems: a found point is inside every bound, a clash adds up to `0 < 0`.
    #[test]
    fn points_and_clashes() {
        let mut seed = 7u64;
        let mut rnd = |k: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % k
        };
        let (mut yes, mut no) = (0, 0);
        for _ in 0..20_000 {
            let vars = 1 + rnd(4) as usize;
            let mut s = Simplex::default();
            let mut forms: Vec<Vec<(usize, Rat)>> = Vec::new();
            for _ in 0..vars {
                let x = s.var();
                forms.push(vec![(x, Rat::ONE)]);
            }
            for _ in 0..rnd(4) {
                let c: Vec<(usize, Rat)> = (0..vars).map(|x| (x, n(rnd(5) as i128 - 2))).filter(|t| !t.1.is_zero()).collect();
                if c.is_empty() {
                    continue;
                }
                s.form(&c);
                forms.push(c);
            }
            // Two rounds over one tableau: the second starts from the first one's values.
            for _ in 0..2 {
                s.clear();
                let mut cons: Vec<(usize, bool, Eps)> = Vec::new();
                let mut fit = Fit::Ok;
                for _ in 0..2 + rnd(7) {
                    let (x, upper) = (rnd(forms.len() as u64) as usize, rnd(2) == 0);
                    let strict = rnd(3) == 0;
                    let d = if !strict { 0 } else if upper { -1 } else { 1 };
                    let v = Eps { r: n(rnd(9) as i128 - 4), d: n(d) };
                    cons.push((x, upper, v));
                    let why = cons.len() as u32 - 1;
                    let r = if upper { s.at_most(x, v, why) } else { s.at_least(x, v, why) };
                    if let Err(c) = r {
                        fit = Fit::No(c);
                        break;
                    }
                }
                if fit == Fit::Ok {
                    fit = s.check();
                }
                match fit {
                    Fit::Ok => {
                        yes += 1;
                        for (x, f) in forms.iter().enumerate() {
                            let v = f.iter().fold(Eps::ZERO, |a, &(y, k)| a + s.value(y) * k);
                            assert_eq!(v, s.value(x));
                        }
                        for &(x, upper, v) in &cons {
                            assert!(if upper { s.value(x) <= v } else { s.value(x) >= v });
                        }
                    }
                    Fit::No(c) => {
                        no += 1;
                        let (mut sum, mut rhs) = (Vec::new(), Eps::ZERO);
                        for (why, k) in c {
                            assert!(k.sign() > 0);
                            let (x, upper, v) = cons[why as usize];
                            // As `form <= v`.
                            let k = if upper { k } else { -k };
                            sum = combine(&sum, &forms[x], k);
                            rhs = rhs + v * k;
                        }
                        assert!(sum.is_empty() && rhs < Eps::ZERO, "{sum:?} <= {rhs:?}");
                    }
                    Fit::Range => panic!("small numbers fit"),
                }
            }
        }
        assert!(yes > 5_000 && no > 5_000, "{yes} {no}");
    }
}
