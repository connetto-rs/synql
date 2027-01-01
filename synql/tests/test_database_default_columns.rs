//! Unset columns with SQL defaults, and unset nullable columns, receive their
//! stored values from the database.
//!
//! The test generates a workspace, adds a crate of assertions over the
//! generated code, and runs the assertions with `cargo test` against SQLite
//! tables standing in for the PostgreSQL ones.

#[macro_use]
mod catalog;

use std::{path::Path, process::Command};

use synql::prelude::*;

const SCHEMA: &str = "
CREATE FUNCTION next_priority() RETURNS INT AS 'SELECT 3' LANGUAGE SQL;
CREATE TABLE rules (
    id INT PRIMARY KEY,
    name TEXT NOT NULL,
    in_use BOOLEAN NOT NULL DEFAULT FALSE,
    note TEXT DEFAULT 'none',
    priority INT NOT NULL DEFAULT next_priority(),
    editor TEXT,
    reviewer TEXT DEFAULT NULL
);
CREATE TABLE signatures (
    id INT PRIMARY KEY,
    author TEXT,
    editor TEXT,
    CHECK (author IS NOT NULL OR editor IS NOT NULL)
);
";

const ASSERTIONS_MANIFEST: &str = r#"[package]
name = "assertions"
version = "0.1.0"
edition = "2024"

[dependencies]
diesel = { workspace = true, features = ["sqlite", "returning_clauses_for_sqlite_3_35"] }
diesel-builders.workspace = true
defaults-rules.workspace = true
defaults-signatures.workspace = true
"#;

const ASSERTIONS_TEST: &str = r#"//! Assertions over columns the database fills, on SQLite.

use diesel::{connection::SimpleConnection, prelude::*};
use diesel_builders::{BuilderError, prelude::*};
use defaults_rules::*;
use defaults_signatures::*;

/// Opens an in-memory SQLite database whose tables stand in for the
/// PostgreSQL ones.
///
/// Each SQLite default differs from the PostgreSQL default of its column, so
/// a model holding the SQLite value shows that the insert left the column
/// out. The signatures carry no check, so only the builder can refuse one.
fn connection() -> SqliteConnection {
    let mut connection = SqliteConnection::establish(":memory:").expect("open SQLite");
    // The typed DSL has no form for DDL.
    connection
        .batch_execute(
            "CREATE TABLE rules (
                id INTEGER PRIMARY KEY NOT NULL,
                name TEXT NOT NULL,
                in_use INTEGER NOT NULL DEFAULT 1,
                note TEXT DEFAULT 'kept',
                priority INTEGER NOT NULL DEFAULT 7,
                editor TEXT DEFAULT 'left out',
                reviewer TEXT DEFAULT 'left out'
            );
            CREATE TABLE signatures (
                id INTEGER PRIMARY KEY NOT NULL,
                author TEXT,
                editor TEXT
            );",
        )
        .expect("create the stand-in tables");
    connection
}

#[test]
fn unset_columns_take_the_database_default() {
    let mut connection = connection();
    let builder = rules::table::builder().id(1).name("fridge".to_owned());
    assert_eq!(builder.may_get_column_ref::<rules::in_use>(), None);
    assert_eq!(builder.may_get_column_ref::<rules::note>(), None);
    assert_eq!(builder.may_get_column_ref::<rules::priority>(), None);
    assert_eq!(builder.may_get_column_ref::<rules::editor>(), None);
    assert_eq!(builder.may_get_column_ref::<rules::reviewer>(), None);

    let rule = builder.insert(&mut connection).expect("insert the rule without its defaulted columns");
    assert_eq!(rule.get_column_ref::<rules::in_use>(), &true);
    assert_eq!(rule.get_column_ref::<rules::note>(), &Some("kept".to_owned()));
    assert_eq!(rule.get_column_ref::<rules::priority>(), &7);
    assert_eq!(rule.get_column_ref::<rules::editor>(), &Some("left out".to_owned()));
    assert_eq!(rule.get_column_ref::<rules::reviewer>(), &Some("left out".to_owned()));
}

#[test]
fn set_columns_are_written() {
    let mut connection = connection();
    let rule = rules::table::builder()
        .id(1)
        .name("freezer".to_owned())
        .in_use(false)
        .note(None::<String>)
        .priority(9)
        .editor(None::<String>)
        .reviewer("Ada".to_owned())
        .insert(&mut connection)
        .expect("insert the rule with every column set");
    assert_eq!(rule.get_column_ref::<rules::in_use>(), &false);
    assert_eq!(rule.get_column_ref::<rules::note>(), &None);
    assert_eq!(rule.get_column_ref::<rules::priority>(), &9);
    assert_eq!(rule.get_column_ref::<rules::editor>(), &None);
    assert_eq!(rule.get_column_ref::<rules::reviewer>(), &Some("Ada".to_owned()));
}

#[test]
fn checks_read_an_unset_nullable_column_as_null() {
    let mut connection = connection();
    let unsigned = signatures::table::builder().id(1).insert(&mut connection);
    assert!(matches!(unsigned, Err(BuilderError::Validation(_))), "{unsigned:?}");

    let signature = signatures::table::builder()
        .id(1)
        .author("Ada".to_owned())
        .insert(&mut connection)
        .expect("insert a signature without its editor");
    assert_eq!(signature.get_column_ref::<signatures::author>(), &Some("Ada".to_owned()));
    assert_eq!(signature.get_column_ref::<signatures::editor>(), &None);
}
"#;

over_both_catalogs! {
fn defaulted_columns_are_left_to_the_database(db = SCHEMA, &["public"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("defaults");

    let synql: SynQL<_> = SynQL::new_with_crate_base_path(&db, &workspace_path, Path::new("models"))
        .name("defaults")
        .member(TomlDependency::new("assertions").path("assertions").expect("A valid path"))
        .generate_workspace_toml()
        .into();
    synql.generate().expect("Unable to generate workspace");

    for (path, contents) in [
        ("assertions/Cargo.toml", ASSERTIONS_MANIFEST),
        ("assertions/tests/database_default_columns.rs", ASSERTIONS_TEST),
        ("assertions/src/lib.rs", "//! Assertions over columns with a SQL default, on SQLite.\n"),
    ] {
        let path = workspace_path.join(path);
        std::fs::create_dir_all(path.parent().expect("A parent directory"))
            .expect("Unable to create the directory");
        std::fs::write(&path, contents).expect("Unable to write the file");
    }

    let output = Command::new("cargo")
        .args(["test", "-p", "assertions"])
        .env("RUSTFLAGS", "-D warnings")
        .current_dir(&workspace_path)
        .output()
        .expect("Unable to run cargo test");
    assert!(
        output.status.success(),
        "The defaulted columns failed on SQLite:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
}
