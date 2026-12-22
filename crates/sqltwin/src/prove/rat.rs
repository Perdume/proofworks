//! Exact fractions for the arithmetic solver.
//!
//! Numerator and denominator are `i128`. An operation that does not fit answers [`Rat::BAD`],
//! which every later operation keeps, like a NaN: the solver looks once at the end of a step and
//! gives up ("unknown") instead of going on with a wrong number.

use core::cmp::Ordering;
use core::ops::{Add, Div, Mul, Neg, Sub};

/// A fraction in lowest terms with a positive denominator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rat {
    n: i128,
    d: i128,
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Rat {
    /// 0
    pub const ZERO: Rat = Rat { n: 0, d: 1 };
    /// 1
    pub const ONE: Rat = Rat { n: 1, d: 1 };
    /// Out of range.
    pub const BAD: Rat = Rat { n: 0, d: 0 };

    /// A whole number.
    pub fn int(n: i128) -> Rat {
        if n == i128::MIN { Rat::BAD } else { Rat { n, d: 1 } }
    }

    /// `n / d`; [`Rat::BAD`] for `d = 0` or when it does not fit.
    pub fn new(n: i128, d: i128) -> Rat {
        if d == 0 || n == i128::MIN || d == i128::MIN {
            return Rat::BAD;
        }
        let g = gcd(n.unsigned_abs(), d.unsigned_abs()) as i128;
        let g = if d < 0 { -g } else { g };
        Rat { n: n / g, d: d / g }
    }

    /// Did a computation leave the range?
    pub fn is_bad(self) -> bool {
        self.d == 0
    }
    /// Is it 0? Not for [`Rat::BAD`].
    pub fn is_zero(self) -> bool {
        self.n == 0 && self.d != 0
    }
    /// A whole number?
    pub fn is_int(self) -> bool {
        self.d == 1
    }
    /// Sign: -1, 0, 1.
    pub fn sign(self) -> i32 {
        self.n.signum() as i32
    }
    /// Numerator.
    pub fn num(self) -> i128 {
        self.n
    }
    /// Denominator.
    pub fn den(self) -> i128 {
        self.d
    }
    /// Largest whole number not above.
    pub fn floor(self) -> Rat {
        if self.d == 0 { self } else { Rat { n: self.n.div_euclid(self.d), d: 1 } }
    }
    /// Smallest whole number not below.
    pub fn ceil(self) -> Rat {
        -(-self).floor()
    }
    /// Absolute value.
    pub fn abs(self) -> Rat {
        Rat { n: self.n.abs(), d: self.d }
    }
}

impl Add for Rat {
    type Output = Rat;
    fn add(self, o: Rat) -> Rat {
        if self.d == 1 && o.d == 1 {
            return self.n.checked_add(o.n).map_or(Rat::BAD, Rat::int);
        }
        if self.is_bad() || o.is_bad() {
            return Rat::BAD;
        }
        // Over the least common denominator, so that sums of like fractions stay small.
        let g = gcd(self.d as u128, o.d as u128) as i128;
        let (a, b) = (o.d / g, self.d / g);
        let sum = || self.n.checked_mul(a)?.checked_add(o.n.checked_mul(b)?).zip(self.d.checked_mul(a));
        sum().map_or(Rat::BAD, |(n, d)| Rat::new(n, d))
    }
}

impl Neg for Rat {
    type Output = Rat;
    fn neg(self) -> Rat {
        Rat { n: -self.n, d: self.d }
    }
}

impl Sub for Rat {
    type Output = Rat;
    fn sub(self, o: Rat) -> Rat {
        self + -o
    }
}

impl Mul for Rat {
    type Output = Rat;
    fn mul(self, o: Rat) -> Rat {
        if self.d == 1 && o.d == 1 {
            return self.n.checked_mul(o.n).map_or(Rat::BAD, Rat::int);
        }
        if self.is_bad() || o.is_bad() {
            return Rat::BAD;
        }
        // Cancel across first: the products are then already in lowest terms.
        let g = gcd(self.n.unsigned_abs(), o.d as u128).max(1) as i128;
        let h = gcd(o.n.unsigned_abs(), self.d as u128).max(1) as i128;
        match ((self.n / g).checked_mul(o.n / h), (self.d / h).checked_mul(o.d / g)) {
            (Some(n), Some(d)) if n != i128::MIN => if n == 0 { Rat::ZERO } else { Rat { n, d } },
            _ => Rat::BAD,
        }
    }
}

impl Div for Rat {
    type Output = Rat;
    fn div(self, o: Rat) -> Rat {
        if o.n == 0 || o.is_bad() {
            return Rat::BAD;
        }
        self * if o.n < 0 { Rat { n: -o.d, d: -o.n } } else { Rat { n: o.d, d: o.n } }
    }
}

impl PartialOrd for Rat {
    fn partial_cmp(&self, o: &Rat) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// By value, without leaving the range. [`Rat::BAD`] sorts below everything; callers look for it
/// before they rely on an order.
impl Ord for Rat {
    fn cmp(&self, o: &Rat) -> Ordering {
        if self.is_bad() || o.is_bad() {
            return o.is_bad().cmp(&self.is_bad());
        }
        if self.d == o.d {
            return self.n.cmp(&o.n);
        }
        if let (Some(a), Some(b)) = (self.n.checked_mul(o.d), o.n.checked_mul(self.d)) {
            return a.cmp(&b);
        }
        // Whole parts first, then the remainders turned upside down.
        let (mut a, mut b) = (*self, *o);
        let mut flip = false;
        loop {
            let (qa, qb) = (a.n.div_euclid(a.d), b.n.div_euclid(b.d));
            let (ra, rb) = (a.n.rem_euclid(a.d), b.n.rem_euclid(b.d));
            let c = qa.cmp(&qb).then_with(|| match (ra, rb) {
                (0, 0) => Ordering::Equal,
                (0, _) => Ordering::Less,
                (_, 0) => Ordering::Greater,
                _ => Ordering::Equal,
            });
            if c != Ordering::Equal || ra == 0 {
                return if flip { c.reverse() } else { c };
            }
            (a, b) = (Rat { n: a.d, d: ra }, Rat { n: b.d, d: rb });
            flip = !flip;
        }
    }
}

impl core::fmt::Display for Rat {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.d {
            0 => write!(f, "?"),
            1 => write!(f, "{}", self.n),
            d => write!(f, "{}/{d}", self.n),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_and_order() {
        let r = Rat::new;
        assert_eq!(r(6, -4), r(-3, 2));
        assert_eq!(r(1, 2) + r(1, 3), r(5, 6));
        assert_eq!(r(1, 2) - r(1, 2), Rat::ZERO);
        assert_eq!(r(2, 3) * r(9, 4), r(3, 2));
        assert_eq!(r(2, 3) / r(-4, 3), r(-1, 2));
        assert_eq!((r(-3, 2).floor(), r(-3, 2).ceil()), (Rat::int(-2), Rat::int(-1)));
        assert!((Rat::ONE / Rat::ZERO).is_bad() && (Rat::BAD + Rat::ONE).is_bad() && (Rat::BAD * Rat::ZERO).is_bad());
        let big = Rat::int(i128::MAX / 2);
        assert!((big * big).is_bad() && (big + big + big).is_bad());
        for a in -12..=12i128 {
            for b in 1..=7i128 {
                for c in -12..=12i128 {
                    for d in 1..=7i128 {
                        assert_eq!(r(a, b).cmp(&r(c, d)), (a * d).cmp(&(c * b)));
                        // The same comparison on numbers whose cross products do not fit.
                        let k = i128::MAX / 64;
                        let (x, y) = (r(a * k + 1, b * k), r(c * k + 1, d * k));
                        if !x.is_bad() && !y.is_bad() && r(a, b) != r(c, d) {
                            assert_eq!(x.cmp(&y), (a * d).cmp(&(c * b)), "{a}/{b} {c}/{d}");
                        }
                    }
                }
            }
        }
    }
}
