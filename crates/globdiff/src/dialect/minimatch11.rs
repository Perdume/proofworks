//! minimatch 11.0.12 (placeholder until the port lands).
use crate::{Options, PatternError};
pub fn matches(_: &str, _: &str, _: &Options) -> Result<bool, PatternError> {
    Err(PatternError::Unsupported("minimatch 11 not ported yet".into()))
}
