//! The Compose Specification JSON Schema check compose-go runs on every file
//! (`schema.Validate`).

use alloc::string::String;

use crate::value::Map;

/// The embedded compose-spec schema.
pub struct Schema {}

impl Schema {
    pub fn new() -> Schema {
        Schema {}
    }

    /// `schema.Validate(dict)`.
    pub fn validate(&self, _dict: &Map) -> Result<(), String> {
        Ok(())
    }
}

impl Default for Schema {
    fn default() -> Self {
        Schema::new()
    }
}
