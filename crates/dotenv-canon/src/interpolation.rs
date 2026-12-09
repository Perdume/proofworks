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

/// Why a `.env` file could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DotenvError {
    /// The file does not follow compose-go's `.env` syntax (an invalid key, an unclosed quote).
    Syntax,
    /// A value's interpolation failed.
    Interpolation(Detail),
}

/// A compiled interpolation pattern and its scratch space, reused between calls.
pub struct Interpolator {
    re: Regex,
    sc: Scratch,
}

impl Default for Interpolator {
    fn default() -> Self {
        Self::new()
    }
}

impl Interpolator {
    pub fn new() -> Interpolator {
        Interpolator { re: compile(), sc: Scratch::new() }
    }

    /// compose-go `template.Substitute(template, lookup)`: the result or the first error, and
    /// the variables referenced without a default (`$NAME`, `${NAME}`) that `lookup` did not
    /// find, in order (compose-go warns "The \"NAME\" variable is not set. Defaulting to a
    /// blank string." for each).
    pub fn substitute(&mut self, template: &str, lookup: &dyn Fn(&str) -> Option<String>) -> (Result<String, Detail>, Vec<String>) {
        substitute_with(&self.re, &mut self.sc, template, lookup)
    }

    /// compose-go `dotenv.ParseWithLookup(text, lookup)`: a key alone on its line takes its
    /// value from `lookup` (and is left out if `lookup` has none); `$` references in values
    /// look in `lookup` first, then in the variables read earlier in the same file.
    pub fn parse_dotenv(
        &mut self,
        text: &str,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> (Result<BTreeMap<String, String>, DotenvError>, Vec<String>) {
        let (r, unset) = parse_with(&self.re, &mut self.sc, text, lookup);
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
        let (r, unset) = parse_into_with(&self.re, &mut self.sc, text, lookup, vars, inherit_from_vars);
        (
            r.map_err(|d| match d {
                Some(d) => DotenvError::Interpolation(d),
                None => DotenvError::Syntax,
            }),
            unset,
        )
    }
}
