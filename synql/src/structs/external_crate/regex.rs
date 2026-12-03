//! Submodule implementing the method `regex` for the [`ExternalCrate`] struct
//! which initializes a `ExternalCrate` instance describing the `regex` crate.

use crate::structs::ExternalCrate;

impl ExternalCrate {
    /// Returns `ExternalCrate` instance describing the `regex` crate, which
    /// the generated code matches the regular expressions of check
    /// constraints with.
    #[must_use]
    pub fn regex() -> ExternalCrate {
        ExternalCrate::new("regex").unwrap().version("1.12").unwrap().into()
    }
}
