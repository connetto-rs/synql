//! Submodule implementing the method `sql_values` for the [`ExternalCrate`]
//! struct which initializes a `ExternalCrate` instance describing the
//! `sql-values` crate.

use crate::structs::ExternalCrate;

impl ExternalCrate {
    /// Returns `ExternalCrate` instance describing the `sql-values` crate,
    /// which the generated code casts and orders values with as PostgreSQL
    /// does.
    #[must_use]
    pub fn sql_values() -> ExternalCrate {
        ExternalCrate::new("sql-values")
            .unwrap()
            .git("https://github.com/connetto-rs/sql-values", "main")
            .unwrap()
            .default_features(false)
            .into()
    }
}
