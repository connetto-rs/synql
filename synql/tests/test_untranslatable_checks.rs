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

over_both_catalogs! {
fn a_nan_literal_is_unsupported(db =
    "CREATE TABLE t (id INT PRIMARY KEY, ratio DOUBLE PRECISION CHECK (ratio <> 'NaN'));",
    &["public"]
) {
    let reason = unsupported_reason(&db);
    assert!(matches!(reason, UnsupportedCheck::NotANumber(_)), "Unexpected reason: {reason:?}");
}
}

over_both_catalogs! {
fn an_integer_compared_with_a_fraction_it_never_equals_is_unsupported(db =
    "CREATE TABLE t (id INT PRIMARY KEY, a INT CHECK (a <> 1.5));",
    &["public"]
) {
    unsupported_reason(&db);
}
}

over_both_catalogs! {
fn a_simple_case_is_unsupported(db =
    "CREATE TABLE t (id INT PRIMARY KEY, a INT, CHECK (CASE a WHEN 1 THEN id > 0 ELSE TRUE END));",
    &["public"]
) {
    let reason = unsupported_reason(&db);
    assert!(matches!(reason, UnsupportedCheck::Expression(_)), "Unexpected reason: {reason:?}");
}
}

over_both_catalogs! {
fn a_case_between_numbers_is_unsupported(db =
    "CREATE TABLE t (id INT PRIMARY KEY, a INT, CHECK (CASE WHEN a > 1 THEN id ELSE a END > 0));",
    &["public"]
) {
    let reason = unsupported_reason(&db);
    assert!(matches!(reason, UnsupportedCheck::Expression(_)), "Unexpected reason: {reason:?}");
}
}

#[test]
fn a_literal_the_column_type_has_no_value_of_is_unsupported() {
    for check in ["enabled = 'maybe'", "owner <> 'five'"] {
        let db = catalog::parse(&format!(
            "CREATE TABLE t (id INT PRIMARY KEY, enabled BOOLEAN, owner OID, CHECK ({check}));"
        ));
        let reason = unsupported_reason(&db);
        assert!(
            matches!(reason, UnsupportedCheck::MixedTypes { .. }),
            "Unexpected reason for `{check}`: {reason:?}"
        );
    }
}
