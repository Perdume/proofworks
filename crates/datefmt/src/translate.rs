//! Cross-dialect translation (filled in below).
use alloc::string::String;
use alloc::vec::Vec;

/// A token that has no equivalent in the target dialect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Untranslatable {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub reason: String,
}

/// Result of [`translate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Translation {
    pub pattern: String,
    pub untranslatable: Vec<Untranslatable>,
}

pub fn translate() {}
