//! Docker Compose's variable interpolation and `.env` reading, with a caller-supplied
//! environment: the same model as [`crate::Dialect::Compose`] (compose-go v2.17.0
//! `template.Substitute` and `dotenv.ParseWithLookup`), opened up for tools that resolve a
//! whole Compose project (the `composespec` crate).
//!
//! ```
//! use dotenv_canon::interpolation::{Detail, Interpolator};
//!
//! let mut it = Interpolator::new();
//! let env = |k: &str| (k == "TAG").then(|| "1.2".to_string());
//! assert_eq!(it.substitute("nginx:${TAG:-latest}", &env).0, Ok("nginx:1.2".into()));
//! assert_eq!(it.substitute("$$HOME", &env).0, Ok("$HOME".into()));
//! let (r, unset) = it.substitute("${DB:?set DB first} $X", &env);
//! assert_eq!(r, Err(Detail::MissingRequired { variable: "DB".into(), reason: "set DB first".into() }));
//! assert_eq!(unset, vec!["X".to_string()]);
//! ```

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

pub use crate::dialect::compose::Detail;
use crate::dialect::compose::{compile, parse_into_with, parse_with, substitute_with};
use crate::dialect::re::{Regex, Scratch};
use crate::dialect::{Budget, MAX_EXPANSION};

/// Why a `.env` file could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DotenvError {
    /// The file does not follow compose-go's `.env` syntax (an invalid key, an unclosed quote).
    Syntax,
    /// A value's interpolation failed.
    Interpolation(Detail),
}

/// A compiled interpolation pattern and its scratch space, reused between calls.
///
/// The model follows references up to a size: one call fetches at most
/// [`MAX_EXPANSION`](crate::dialect::MAX_EXPANSION) bytes of variable values and fails with
/// [`Detail::TooLarge`] beyond that (compose-go has no such limit and builds whatever the
/// references ask for). The text that nested `${NAME:-...}`-style references make the
/// model read again comes out of the same allowance, and spending it there fails with
/// [`Detail::TooDeep`]. A tool that resolves a whole document makes many calls, and a
/// thousand strings that each refer to one long variable are a thousand copies of it:
/// [`Interpolator::with_allowance`] puts all the calls under one allowance.
pub struct Interpolator {
    re: Regex,
    sc: Scratch,
    /// The one allowance of every call, when there is one.
    shared: Option<Budget>,
    /// The first limit of the model that a call ran into.
    limit: Option<Detail>,
}

impl Default for Interpolator {
    fn default() -> Self {
        Self::new()
    }
}

impl Interpolator {
    pub fn new() -> Interpolator {
        Interpolator { re: compile(), sc: Scratch::new(), shared: None, limit: None }
    }

    /// An interpolator whose calls together may fetch `bytes` of variable values (and read
    /// that much text again in nested references, out of the same allowance). The call that
    /// goes beyond fails with [`Detail::TooLarge`], and nothing is left for the calls after
    /// it: one that fetches a value that is not empty fails in the same way.
    ///
    /// ```
    /// use dotenv_canon::interpolation::{Detail, Interpolator};
    ///
    /// let mut it = Interpolator::with_allowance(10);
    /// let env = |k: &str| (k == "V").then(|| "12345678".to_string());
    /// assert_eq!(it.substitute("a $V", &env).0, Ok("a 12345678".into()));
    /// assert_eq!(it.allowance_left(), Some(2));
    /// assert_eq!(it.substitute("b $V", &env).0, Err(Detail::TooLarge));
    /// assert_eq!(it.substitute("c $V", &env).0, Err(Detail::TooLarge));
    /// assert_eq!(it.substitute("no reference", &env).0, Ok("no reference".into()));
    /// ```
    pub fn with_allowance(bytes: usize) -> Interpolator {
        Interpolator { re: compile(), sc: Scratch::new(), shared: Some(Budget::new(bytes)), limit: None }
    }

    /// What is left of the allowance of [`Interpolator::with_allowance`]; `None` for an
    /// interpolator without one.
    pub fn allowance_left(&self) -> Option<usize> {
        self.shared.as_ref().map(Budget::left)
    }

    /// The first limit of the model that a call on this interpolator ran into:
    /// [`Detail::TooDeep`] or [`Detail::TooLarge`]. Such a call fails where compose-go would
    /// have gone on, so a tool that reports what Docker Compose does has nothing to report:
    /// the error is the model's, not Compose's.
    pub fn beyond_model(&self) -> Option<&Detail> {
        self.limit.as_ref()
    }

    fn note(&mut self, detail: Option<&Detail>) {
        if let Some(d @ (Detail::TooDeep | Detail::TooLarge)) = detail
            && self.limit.is_none()
        {
            self.limit = Some(d.clone());
        }
    }

    /// compose-go `template.Substitute(template, lookup)`: the result or the first error, and
    /// the variables referenced without a default (`$NAME`, `${NAME}`) that `lookup` did not
    /// find, in order (compose-go warns "The \"NAME\" variable is not set. Defaulting to a
    /// blank string." for each).
    pub fn substitute(&mut self, template: &str, lookup: &dyn Fn(&str) -> Option<String>) -> (Result<String, Detail>, Vec<String>) {
        let mut own = Budget::new(MAX_EXPANSION);
        let budget = self.shared.as_mut().unwrap_or(&mut own);
        let (r, unset) = substitute_with(&self.re, &mut self.sc, budget, template, lookup);
        self.note(r.as_ref().err());
        (r, unset)
    }

    /// compose-go `dotenv.ParseWithLookup(text, lookup)`: a key alone on its line takes its
    /// value from `lookup` (and is left out if `lookup` has none); `$` references in values
    /// look in `lookup` first, then in the variables read earlier in the same file.
    pub fn parse_dotenv(
        &mut self,
        text: &str,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> (Result<BTreeMap<String, String>, DotenvError>, Vec<String>) {
        let mut own = Budget::new(MAX_EXPANSION);
        let budget = self.shared.as_mut().unwrap_or(&mut own);
        let (r, unset) = parse_with(&self.re, &mut self.sc, budget, text, lookup);
        self.note(r.as_ref().err().and_then(Option::as_ref));
        (
            r.map_err(|d| match d {
                Some(d) => DotenvError::Interpolation(d),
                None => DotenvError::Syntax,
            }),
            unset,
        )
    }

    /// compose-go's `parseWithLookup(r, vars, lookupFn)` writing into `vars`, as
    /// `dotenv.GetEnvFromFile` (several `--env-file`s into one map) and service `env_file`
    /// loading use it: `$` references look in `lookup` first, then in `vars` as it is so far
    /// (earlier files, earlier lines). A key alone on its line takes its value from `lookup`,
    /// and also from `vars` when `inherit_from_vars` (GetEnvFromFile's lookup sees the map).
    pub fn parse_dotenv_into(
        &mut self,
        text: &str,
        vars: BTreeMap<String, String>,
        lookup: &dyn Fn(&str) -> Option<String>,
        inherit_from_vars: bool,
    ) -> (Result<BTreeMap<String, String>, DotenvError>, Vec<String>) {
        let mut own = Budget::new(MAX_EXPANSION);
        let budget = self.shared.as_mut().unwrap_or(&mut own);
        let (r, unset) = parse_into_with(&self.re, &mut self.sc, budget, text, lookup, vars, inherit_from_vars);
        self.note(r.as_ref().err().and_then(Option::as_ref));
        (
            r.map_err(|d| match d {
                Some(d) => DotenvError::Interpolation(d),
                None => DotenvError::Syntax,
            }),
            unset,
        )
    }
}
