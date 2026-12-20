//! Tests for which tables and members end up in a generated workspace.

#[macro_use]
mod catalog;

use sql_traits::prelude::*;
use synql::prelude::*;

const SCHEMA: &str = "
    CREATE TABLE users (id INT PRIMARY KEY, name TEXT NOT NULL);
    CREATE TABLE comments (id INT PRIMARY KEY, user_id INT NOT NULL REFERENCES users(id));
    CREATE TABLE isolated (id INT PRIMARY KEY, data TEXT);
";

over_both_catalogs! {
fn denied_tables_and_their_dependents_are_not_generated(db = SCHEMA, &["public"]) {
    let users = db
        .table_by_target(TargetName::new("users", false), IdentifierCase::AsWritten)
        .expect("Unable to look up users")
        .expect("users exists");

    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("synql_deny");
    let synql: SynQL<_> = SynQL::new(&db, &workspace_path)
        .name("synql-deny")
        .deny(users)
        .generate_workspace_toml()
        .into();
    synql.generate().expect("Unable to generate workspace");

    assert!(!workspace_path.join("synql-deny-users").exists());
    assert!(!workspace_path.join("synql-deny-comments").exists());
    assert!(workspace_path.join("synql-deny-isolated").exists());

    let workspace_toml = std::fs::read_to_string(workspace_path.join("Cargo.toml"))
        .expect("Unable to read the workspace manifest");
    assert!(workspace_toml.contains("synql-deny-isolated"));
    assert!(!workspace_toml.contains("synql-deny-users"));
    assert!(!workspace_toml.contains("synql-deny-comments"));
}
}
