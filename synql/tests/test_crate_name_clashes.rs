//! A generation refuses two crates of its workspace sharing a Rust crate name
//! or a directory, whether it writes them, the base workspace holds them, or
//! the caller registers them as external crates or members.

use std::{path::Path, str::FromStr};

use sql_traits::prelude::ParserDB;
use sqlparser::dialect::PostgreSqlDialect;
use synql::prelude::*;

const SCHEMA: &str = "CREATE TYPE mood AS ENUM ('happy', 'sad');
CREATE TABLE notes (id INT PRIMARY KEY, mood mood NOT NULL);";

/// Generates the workspace `ws` of `schema` at `path`, after `configure`
/// adjusts the builder.
fn generate(
    schema: &str,
    path: &Path,
    configure: impl for<'db> FnOnce(SynQLBuilder<'db, ParserDB>) -> SynQLBuilder<'db, ParserDB>,
) -> Result<(), synql::Error> {
    let db = ParserDB::parse(&PostgreSqlDialect {}, schema).expect("Unable to parse the schema");
    let synql: SynQL<ParserDB> =
        configure(SynQL::new(&db, path).name("ws").generate_workspace_toml()).into();
    synql.generate().map(|_| ())
}

/// Returns the error generating the workspace of [`SCHEMA`] after
/// `configure` adjusts the builder.
fn refusal(
    configure: impl for<'db> FnOnce(SynQLBuilder<'db, ParserDB>) -> SynQLBuilder<'db, ParserDB>,
) -> synql::Error {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    generate(SCHEMA, &temp_dir.path().join("ws"), configure)
        .expect_err("The generation refuses the clash")
}

/// Returns a crate published as version `1.0` under `name`.
fn versioned(name: &str) -> ExternalCrate {
    ExternalCrate::new(name)
        .expect("A valid crate name")
        .version("1.0")
        .expect("A valid version")
        .into()
}

/// Returns the member `name` at `path`.
fn member(name: &str, path: &str) -> TomlDependency {
    TomlDependency::new(name).path(path).expect("A valid path")
}

/// Asserts that `error` is the clash of `first` and `second` on the Rust
/// crate name `crate_ident`.
fn assert_name_clash(error: &synql::Error, first: &str, second: &str, crate_ident: &str) {
    assert!(
        matches!(
            error,
            synql::Error::CrateNameClash { first: found_first, second: found_second, crate_ident: found_ident }
                if found_first == first && found_second == second && found_ident == crate_ident
        ),
        "Unexpected error: {error:?}"
    );
}

#[test]
fn a_member_named_as_a_built_in_crate_is_refused() {
    let error = refusal(|builder| builder.member(member("serde_json", "serde_json")));
    assert_name_clash(&error, "external crate `serde_json`", "member `serde_json`", "serde_json");
}

#[test]
fn a_member_named_as_a_table_crate_is_refused() {
    let error = refusal(|builder| builder.member(member("ws-notes", "elsewhere")));
    assert_name_clash(&error, "table `notes`", "member `ws-notes`", "ws_notes");
}

#[test]
fn an_external_crate_named_as_an_enum_crate_is_refused() {
    let error = refusal(|builder| builder.external_crate(versioned("ws-public-mood")));
    assert_name_clash(
        &error,
        "enum type `public.mood`",
        "external crate `ws-public-mood`",
        "ws_public_mood",
    );
}

#[test]
fn an_external_crate_named_as_the_single_crate_is_refused() {
    let error = refusal(|builder| builder.single_crate().external_crate(versioned("ws")));
    assert_name_clash(&error, "single crate `ws`", "external crate `ws`", "ws");
}

#[test]
fn a_sink_crate_named_as_a_table_crate_is_refused_before_writing() {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path().join("ws");
    let error = generate(SCHEMA, &path, |builder| builder.sink_crate("ws-notes"))
        .expect_err("The generation refuses the clash");
    assert_name_clash(&error, "table `notes`", "sink crate `ws-notes`", "ws_notes");
    assert!(!path.join("ws-notes").exists(), "The refused generation wrote the table crate");
}

#[test]
fn a_dag_sink_crate_named_as_a_table_crate_is_refused() {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let error = generate(
        "CREATE TABLE notes (id INT PRIMARY KEY);
        CREATE TABLE drafts (id INT PRIMARY KEY REFERENCES notes (id));",
        &temp_dir.path().join("ws"),
        |builder| builder.one_crate_per_table().dag_sink_crate_prefix("ws-"),
    )
    .expect_err("The generation refuses the clash");
    assert_name_clash(&error, "table `notes`", "DAG sink crate of table `notes`", "ws_notes");
}

#[test]
fn two_members_of_one_name_are_refused() {
    let error = refusal(|builder| {
        builder.member(member("shared", "first")).member(member("shared", "second"))
    });
    assert_name_clash(&error, "member `shared`", "member `shared`", "shared");
}

#[test]
fn a_member_at_the_path_of_a_generated_crate_is_refused() {
    let error = refusal(|builder| builder.member(member("other", "./ws-notes")));
    assert!(
        matches!(
            &error,
            synql::Error::CratePathClash { first, second, path }
                if first == "table `notes`" && second == "member `other`" && path == "./ws-notes"
        ),
        "Unexpected error: {error:?}"
    );
}

#[test]
fn a_member_named_as_a_base_crate_is_refused() {
    let base = BaseWorkspace::from_str(
        r#"
        name = "base"
        version = "0.1.0"
        sql = "CREATE TABLE users (id INT PRIMARY KEY);"

        [[crates]]
        name = "base-users"
        tables = ["users"]
        "#,
    )
    .expect("The description parses");
    let schema = base.sql() + "CREATE TABLE notes (id INT PRIMARY KEY);";
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let error = generate(&schema, &temp_dir.path().join("ws"), |builder| {
        builder.base(base).member(member("base-users", "elsewhere"))
    })
    .expect_err("The generation refuses the clash");
    assert_name_clash(&error, "base crate `base-users`", "member `base-users`", "base_users");
}
