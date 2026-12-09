//! Variables and literals.

use core::fmt;
use core::ops::Not;

/// Largest variable number accepted anywhere (DIMACS `p` lines included): 2^24 - 1
/// (16,777,215).
///
/// A solver costs about 130 bytes per variable, so the bound caps what a single absurd
/// literal in an input file can make it allocate (about 2 GiB), and lets the parsers reject
/// such headers before allocating anything.
pub const MAX_VAR: u32 = (1 << 24) - 1;

/// A propositional variable, numbered from 0. DIMACS variable `n` is `Var::from_dimacs(n)`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Var(pub(crate) u32);

impl Var {
    /// The variable with index `index` (0-based). Panics past [`MAX_VAR`].
    pub fn new(index: u32) -> Var {
        assert!(index < MAX_VAR, "variable index out of range");
        Var(index)
    }
    /// DIMACS variable number `n` (1-based). `None` for 0 or past [`MAX_VAR`].
    pub fn from_dimacs(n: u32) -> Option<Var> {
        if n == 0 || n > MAX_VAR { None } else { Some(Var(n - 1)) }
    }
    /// 0-based index.
    pub fn index(self) -> usize {
        self.0 as usize
    }
    /// DIMACS number (1-based).
    pub fn to_dimacs(self) -> u32 {
        self.0 + 1
    }
    /// The positive literal of this variable.
    pub fn pos(self) -> Lit {
        Lit(self.0 << 1)
    }
    /// The negative literal of this variable.
    #[allow(clippy::should_implement_trait)]
    pub fn neg(self) -> Lit {
        Lit((self.0 << 1) | 1)
    }
    /// The literal of this variable with the given sign (`true` = positive).
    pub fn lit(self, positive: bool) -> Lit {
        Lit((self.0 << 1) | (!positive) as u32)
    }
}

/// A literal: a variable or its negation. Encoded as `2 * var + negated`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Lit(pub(crate) u32);

impl Lit {
    /// The literal of `var`, positive when `positive`.
    pub fn new(var: Var, positive: bool) -> Lit {
        var.lit(positive)
    }
    /// The DIMACS literal `n` (`-3` is "not variable 3"). `None` for 0 or past [`MAX_VAR`].
    pub fn from_dimacs(n: i32) -> Option<Lit> {
        let v = Var::from_dimacs(n.unsigned_abs())?;
        Some(v.lit(n > 0))
    }
    /// DIMACS form: variable number, negative when the literal is negated.
    pub fn to_dimacs(self) -> i32 {
        let v = (self.0 >> 1) as i32 + 1;
        if self.0 & 1 == 1 { -v } else { v }
    }
    /// The variable.
    pub fn var(self) -> Var {
        Var(self.0 >> 1)
    }
    /// `true` for `x`, `false` for `¬x`.
    pub fn is_positive(self) -> bool {
        self.0 & 1 == 0
    }
    /// `true` for `¬x`.
    pub fn is_negative(self) -> bool {
        self.0 & 1 == 1
    }
    /// The code `2 * var + negated`, usable as an array index.
    pub fn code(self) -> usize {
        self.0 as usize
    }
    /// Inverse of [`Lit::code`].
    pub fn from_code(code: u32) -> Lit {
        Lit(code)
    }
    #[inline]
    pub(crate) fn vi(self) -> usize {
        (self.0 >> 1) as usize
    }
}

impl Not for Lit {
    type Output = Lit;
    #[inline]
    fn not(self) -> Lit {
        Lit(self.0 ^ 1)
    }
}

impl fmt::Debug for Lit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_dimacs())
    }
}

impl fmt::Display for Lit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_dimacs())
    }
}

impl fmt::Display for Var {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_dimacs())
    }
}

/// Shorthand for building clauses in tests and examples: `lits(&[1, -2, 3])`.
/// Panics on 0.
pub fn lits(dimacs: &[i32]) -> alloc::vec::Vec<Lit> {
    dimacs.iter().map(|&n| Lit::from_dimacs(n).expect("0 is not a literal")).collect()
}
