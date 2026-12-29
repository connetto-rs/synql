//! Tests for writing a workspace as a single crate, which holds every table
//! and enum type in its own module, carries the description of the workspace
//! and puts its models behind its default `models` feature.

#[macro_use]
mod catalog;
mod common;

use std::path::Path;

use common::{crate_directories, run};
use quote::quote;
use synql::prelude::*;

const SCHEMA: &str = "
CREATE SCHEMA authz;
CREATE TYPE authz.team_role AS ENUM ('member', 'admin');
CREATE TYPE mood AS ENUM ('happy', 'sad');
CREATE TABLE users (id UUID PRIMARY KEY, name TEXT NOT NULL CHECK (name <> ''), mood mood NOT NULL);
CREATE TABLE admins (id UUID PRIMARY KEY REFERENCES users (id), since DATE NOT NULL);
CREATE TABLE teams (id UUID PRIMARY KEY, owner_id UUID NOT NULL REFERENCES users (id));
CREATE TABLE memberships (
    id UUID PRIMARY KEY,
    team_id UUID NOT NULL REFERENCES teams (id),
    user_id UUID NOT NULL REFERENCES users (id),
    role authz.team_role NOT NULL
);
CREATE TABLE \"Tags\" (id UUID PRIMARY KEY, label TEXT NOT NULL);
";

const ASSERTIONS_MANIFEST: &str = r#"[package]
name = "assertions"
version = "0.1.0"
edition = "2024"

[dependencies]
single.workspace = true
"#;

const ASSERTIONS_LIB: &str = r#"//! Reaches the items of the single crate through its modules.

pub use single::authz_team_role::{TeamRole, sql_types::TeamRole as TeamRoleSqlType};
pub use single::public_mood::Mood;
pub use single::users_model::User as UserModel;
pub use single::{Admin, Membership, Owner, admins, memberships, teams, users};

pub const ADMIN: TeamRole = TeamRole::Admin;
pub const DESCRIPTION: &str = single::DESCRIPTION;

/// Returns whether `left` and `right` hold the same bytes.
const fn same_text(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

const _: () = assert!(same_text(single::SQL, include_str!("../schema.sql")));
"#;

/// Returns the packages the crate `package` of the workspace at `path`
/// builds on with `features`, one per line.
fn dependency_tree(path: &Path, package: &str, features: &[&str]) -> String {
    let mut arguments = vec!["tree", "-p", package, "-e", "normal", "--prefix", "none"];
    arguments.extend_from_slice(features);
    run("cargo", &arguments, path)
}

over_both_catalogs! {
fn a_single_crate_holds_the_whole_workspace(database = SCHEMA, &["public", "authz"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("single");
    let synql: SynQL<_> = SynQL::new(&database, &workspace_path)
        .name("single")
        .sql(SCHEMA)
        .single_crate()
        .generate_workspace_toml()
        .member(TomlDependency::new("assertions").path("assertions").expect("A valid path"))
        .toml_callback(|_table, _db| Ok(Some(TomlDependency::new("serde_json").version("1.0")?)))
        .sink_callback(|_tables, _db, _workspace| {
            Ok(Some(quote! {
                pub use crate::users_model::User as Owner;
                pub fn owner_name(owner: &Owner) -> &str {
                    owner.name()
                }
            }))
        })
        .sink_callback(|_tables, _db, _workspace| Ok(None))
        .sink_toml_callback(|_db| Ok(None))
        .sink_toml_callback(|_db| Ok(Some(TomlDependency::new("serde_json").version("1.0")?)))
        .sink_toml_callback(|_db| Ok(Some(TomlDependency::new("hex").version("0.4")?)))
        .into();
    synql.generate().expect("Unable to generate the workspace");

    for (path, contents) in [
        ("assertions/Cargo.toml", ASSERTIONS_MANIFEST),
        ("assertions/src/lib.rs", ASSERTIONS_LIB),
        ("assertions/schema.sql", SCHEMA),
    ] {
        let path = workspace_path.join(path);
        std::fs::create_dir_all(path.parent().expect("A parent directory"))
            .expect("Unable to create the directory");
        std::fs::write(&path, contents).expect("Unable to write the file");
    }

    assert_eq!(crate_directories(&workspace_path), ["assertions", "single"]);
    let description = std::fs::read_to_string(workspace_path.join("single/synql.toml"))
        .expect("The single crate carries the description");
    assert_eq!(
        BaseWorkspace::from_description(&description, &[SCHEMA])
            .expect("The description parses")
            .sql(),
        SCHEMA
    );

    run("cargo", &["check", "--workspace", "--quiet"], &workspace_path);
    run("cargo", &["check", "-p", "single", "--no-default-features", "--quiet"], &workspace_path);
    run(
        "cargo",
        &["check", "-p", "single", "--no-default-features", "--features", "models", "--quiet"],
        &workspace_path,
    );

    let description_only = dependency_tree(&workspace_path, "single", &["--no-default-features"]);
    assert_eq!(description_only.lines().count(), 1, "{description_only}");
    let postgres_models = dependency_tree(
        &workspace_path,
        "single",
        &["--no-default-features", "--features", "models"],
    );
    assert!(postgres_models.contains("diesel v"), "{postgres_models}");
    assert!(postgres_models.contains("serde_json v"), "{postgres_models}");
    assert!(postgres_models.contains("hex v"), "{postgres_models}");
    assert!(!postgres_models.contains("libsqlite3-sys"), "{postgres_models}");
    let default_models = dependency_tree(&workspace_path, "single", &[]);
    assert!(default_models.contains("libsqlite3-sys"), "{default_models}");
}
}
