//! The reference from a table's primary key to the primary key of a table it
//! extends is written once, by `ancestors(...)`, whatever the key columns are
//! named, and every other foreign key into that table stays explicit.
//!
//! The test adds a crate of assertions over the generated models and runs it
//! with `cargo test` against SQLite.

#[macro_use]
mod catalog;

use std::process::Command;

use synql::prelude::*;

const SCHEMA: &str = "
CREATE TABLE teams (namespace_id UUID, id UUID, label TEXT NOT NULL, PRIMARY KEY (namespace_id, id));
CREATE TABLE team_names (
    team_namespace_id UUID,
    team_id UUID,
    name TEXT NOT NULL,
    PRIMARY KEY (team_namespace_id, team_id),
    FOREIGN KEY (team_id, team_namespace_id) REFERENCES teams (id, namespace_id)
);
CREATE TABLE team_name_notes (
    name_namespace_id UUID,
    name_id UUID,
    note TEXT NOT NULL,
    PRIMARY KEY (name_namespace_id, name_id),
    FOREIGN KEY (name_namespace_id, name_id) REFERENCES team_names (team_namespace_id, team_id)
);
CREATE TABLE linked_teams (
    namespace_id UUID,
    id UUID,
    linked_id UUID NOT NULL,
    PRIMARY KEY (namespace_id, id),
    FOREIGN KEY (namespace_id, id) REFERENCES teams (namespace_id, id),
    FOREIGN KEY (namespace_id, linked_id) REFERENCES teams (namespace_id, id),
    FOREIGN KEY (id, namespace_id) REFERENCES teams (namespace_id, id)
);
CREATE TABLE users (id UUID PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE user_profiles (user_id UUID PRIMARY KEY REFERENCES users (id), bio TEXT NOT NULL);
";

const ASSERTIONS_MANIFEST: &str = r#"[package]
name = "assertions"
version = "0.1.0"
edition = "2024"

[dependencies]
demo.workspace = true
diesel = { workspace = true, features = ["sqlite", "returning_clauses_for_sqlite_3_35"] }
diesel-builders.workspace = true
rosetta-uuid.workspace = true
"#;

const ASSERTIONS_TEST: &str = r#"//! Assertions over the foreign keys of extension tables on SQLite.

use demo::*;
use diesel::{connection::SimpleConnection, prelude::*};
use diesel_builders::{IterForeignKeyExt, prelude::*};
use rosetta_uuid::Uuid;

type TeamKey = (teams::namespace_id, teams::id);

/// Opens an in-memory SQLite database holding the tables of the schema.
fn connection() -> SqliteConnection {
    let mut connection = SqliteConnection::establish(":memory:").expect("open SQLite");
    // The typed DSL has no form for DDL.
    connection
        .batch_execute(
            "PRAGMA foreign_keys = ON;
            CREATE TABLE teams (
                namespace_id BLOB NOT NULL,
                id BLOB NOT NULL,
                label TEXT NOT NULL,
                PRIMARY KEY (namespace_id, id)
            );
            CREATE TABLE team_names (
                team_namespace_id BLOB NOT NULL,
                team_id BLOB NOT NULL,
                name TEXT NOT NULL,
                PRIMARY KEY (team_namespace_id, team_id),
                FOREIGN KEY (team_id, team_namespace_id) REFERENCES teams (id, namespace_id)
            );
            CREATE TABLE team_name_notes (
                name_namespace_id BLOB NOT NULL,
                name_id BLOB NOT NULL,
                note TEXT NOT NULL,
                PRIMARY KEY (name_namespace_id, name_id),
                FOREIGN KEY (name_namespace_id, name_id)
                    REFERENCES team_names (team_namespace_id, team_id)
            );
            CREATE TABLE users (id BLOB PRIMARY KEY NOT NULL, name TEXT NOT NULL);
            CREATE TABLE user_profiles (
                user_id BLOB PRIMARY KEY NOT NULL REFERENCES users (id),
                bio TEXT NOT NULL
            );",
        )
        .expect("create the tables");
    connection
}

#[test]
fn a_renamed_key_still_references_its_ancestors() {
    assert_eq!(
        TeamName::iter_foreign_key_columns::<TeamKey>().collect::<Vec<_>>(),
        [(team_names::team_namespace_id.into(), (team_names::team_id.into(),))]
    );
    assert_eq!(
        TeamNameNote::iter_foreign_key_columns::<TeamKey>().collect::<Vec<_>>(),
        [(team_name_notes::name_namespace_id.into(), (team_name_notes::name_id.into(),))]
    );
    assert_eq!(
        TeamNameNote::iter_foreign_key_columns::<(
            team_names::team_namespace_id,
            team_names::team_id
        )>()
        .collect::<Vec<_>>(),
        [(team_name_notes::name_namespace_id.into(), (team_name_notes::name_id.into(),))]
    );
    assert_eq!(
        UserProfile::iter_foreign_key_columns::<(users::id,)>().collect::<Vec<_>>(),
        [(user_profiles::user_id.into(),)]
    );
}

#[test]
fn an_extension_key_is_listed_once_beside_the_other_references() {
    assert_eq!(
        LinkedTeam::iter_foreign_key_columns::<TeamKey>().collect::<Vec<_>>(),
        [
            (linked_teams::namespace_id.into(), (linked_teams::id.into(),)),
            (linked_teams::namespace_id.into(), (linked_teams::linked_id.into(),)),
            (linked_teams::id.into(), (linked_teams::namespace_id.into(),)),
        ]
    );
}

#[test]
fn a_nested_insert_writes_every_ancestor() {
    let mut connection = connection();
    let (namespace_id, id) = (Uuid::new_v4(), Uuid::new_v4());
    let note = SetTeamId::id(
        SetTeamNamespaceId::namespace_id(team_name_notes::table::builder(), namespace_id),
        id,
    )
    .label("label".to_owned())
    .name("name".to_owned())
    .note("note".to_owned())
    .insert(&mut connection)
    .expect("insert the team, its name and the note");
    let team: Team = note.ancestor(&mut connection).expect("load the team");
    assert_eq!((team.id(), team.label().as_str()), ((&namespace_id, &id), "label"));
    let name: TeamName = note.ancestor(&mut connection).expect("load the team name");
    assert_eq!((name.id(), name.name().as_str()), ((&namespace_id, &id), "name"));

    let profile = SetUserId::id(user_profiles::table::builder(), id)
        .name("name".to_owned())
        .bio("bio".to_owned())
        .insert(&mut connection)
        .expect("insert the user and the profile");
    let user: User = profile.ancestor(&mut connection).expect("load the user");
    assert_eq!(user.id(), &id);
}
"#;

over_both_catalogs! {
fn extension_keys_are_written_once(database = SCHEMA, &["public"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("demo");
    let synql: SynQL<_> = SynQL::new(&database, &workspace_path)
        .name("demo")
        .single_crate()
        .generate_workspace_toml()
        .member(TomlDependency::new("assertions").path("assertions").expect("A valid path"))
        .into();
    synql.generate().expect("Unable to generate the workspace");

    for (path, contents) in [
        ("assertions/Cargo.toml", ASSERTIONS_MANIFEST),
        ("assertions/tests/extension_keys.rs", ASSERTIONS_TEST),
        ("assertions/src/lib.rs", "//! Assertions over the foreign keys of extension tables.\n"),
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
        "The extension keys failed on SQLite:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
}
