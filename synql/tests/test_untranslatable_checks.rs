//! Check constraints with SQL that has no Rust translation fail generation with
//! an error naming the construct.

#[macro_use]
mod catalog;

use synql::prelude::*;

/// Generates a workspace for the table and returns the generation error.
fn generation_error<Database: SynQLDatabaseLike>(database: &Database) -> Error {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let synql: SynQL<_> = SynQL::new(database, temp_dir.path()).name("untranslatable").into();
    synql.generate().expect_err("The check constraint cannot be translated")
}

/// Returns the construct the check constraint of the table cannot translate.
fn unsupported_reason<Database: SynQLDatabaseLike>(database: &Database) -> UnsupportedCheck {
    match generation_error(database) {
        Error::UnsupportedCheckConstraint { reason, .. } => reason,
        other => panic!("Expected an unsupported check constraint, got {other:?}"),
    }
}

over_both_catalogs! {
fn a_check_that_is_not_a_predicate_is_unsupported(db =
    "CREATE TABLE t (id INT PRIMARY KEY, a INT, CHECK (a <> NULL AND a > 0));",
    &["public"]
) {
    let reason = unsupported_reason(&db);
    assert!(matches!(reason, UnsupportedCheck::Expression(_)), "Unexpected reason: {reason:?}");
}
}
