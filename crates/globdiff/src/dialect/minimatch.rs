//! minimatch 9.0.9 and 10.2.6 (placeholder until the port lands).
use crate::{Options, PatternError};
pub fn matches_9(_: &str, _: &str, _: &Options) -> Result<bool, PatternError> {
    Err(PatternError::Unsupported("minimatch 9 not ported yet".into()))
}
pub fn matches_10(_: &str, _: &str, _: &Options) -> Result<bool, PatternError> {
    Err(PatternError::Unsupported("minimatch 10 not ported yet".into()))
}
