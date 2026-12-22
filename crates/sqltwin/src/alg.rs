//! What a query is computed over.
//!
//! [`crate::eval`] is written once, against [`Alg`]. With [`Concrete`] a condition is a `bool`
//! and a value is a [`Val`]: that runs the query on given rows. With a symbolic algebra a
//! condition is a literal and a value is a set of guarded constants: that runs it on every
//! table of a given size at once, with the same code and so the same meaning.

use crate::val::Val;

/// Conditions and values.
pub trait Alg {
    /// A condition.
    type B: Clone;
    /// A value.
    type V: Clone;

    /// True or false.
    fn lit(&mut self, b: bool) -> Self::B;
    /// Is the condition known to be true or false?
    fn known(&self, b: &Self::B) -> Option<bool>;
    /// Both.
    fn and(&mut self, a: &Self::B, b: &Self::B) -> Self::B;
    /// Either.
    fn or(&mut self, a: &Self::B, b: &Self::B) -> Self::B;
    /// Not.
    fn not(&mut self, a: &Self::B) -> Self::B;

    /// A constant.
    fn val(&mut self, v: Val) -> Self::V;
    /// The constant a value is known to be.
    fn constant<'v>(&self, v: &'v Self::V) -> Option<&'v Val>;
    /// `f` of the values. `f` is pure: a symbolic algebra calls it once per combination.
    fn map(&mut self, a: &[&Self::V], f: &mut dyn FnMut(&[Val]) -> Val) -> Self::V;
    /// A condition on the values.
    fn test(&mut self, a: &[&Self::V], f: &mut dyn FnMut(&[Val]) -> bool) -> Self::B;
    /// `a` where `c` holds, else `b`.
    fn ite(&mut self, c: &Self::B, a: &Self::V, b: &Self::V) -> Self::V;
    /// The computation has grown past what the algebra takes; results no longer matter.
    fn full(&self) -> bool {
        false
    }
    /// Values are plain [`Val`]s: loops may stop as soon as a condition is false.
    fn concrete(&self) -> bool {
        false
    }
}

/// Plain values.
#[derive(Clone, Copy, Debug, Default)]
pub struct Concrete;

impl Alg for Concrete {
    type B = bool;
    type V = Val;

    fn lit(&mut self, b: bool) -> bool {
        b
    }
    fn known(&self, b: &bool) -> Option<bool> {
        Some(*b)
    }
    fn and(&mut self, a: &bool, b: &bool) -> bool {
        *a && *b
    }
    fn or(&mut self, a: &bool, b: &bool) -> bool {
        *a || *b
    }
    fn not(&mut self, a: &bool) -> bool {
        !*a
    }
    fn val(&mut self, v: Val) -> Val {
        v
    }
    fn constant<'v>(&self, v: &'v Val) -> Option<&'v Val> {
        Some(v)
    }
    fn map(&mut self, a: &[&Val], f: &mut dyn FnMut(&[Val]) -> Val) -> Val {
        match a {
            [x] => f(core::slice::from_ref(*x)),
            [x, y] => f(&[(*x).clone(), (*y).clone()]),
            _ => f(&a.iter().map(|v| (*v).clone()).collect::<Vec<_>>()),
        }
    }
    fn test(&mut self, a: &[&Val], f: &mut dyn FnMut(&[Val]) -> bool) -> bool {
        match a {
            [x] => f(core::slice::from_ref(*x)),
            [x, y] => f(&[(*x).clone(), (*y).clone()]),
            _ => f(&a.iter().map(|v| (*v).clone()).collect::<Vec<_>>()),
        }
    }
    fn ite(&mut self, c: &bool, a: &Val, b: &Val) -> Val {
        if *c { a.clone() } else { b.clone() }
    }
    fn concrete(&self) -> bool {
        true
    }
}
