//! Test module to verify that the generated workspace passes `cargo clippy`
//! with warnings denied, as written by `synql` and before any `cargo fmt`.

#[macro_use]
mod catalog;

use std::process::Command;

use synql::prelude::*;

/// Asserts that `cargo clippy` accepts the generated workspace.
fn assert_clippy_accepts<DB: SynQLDatabaseLike>(db: &DB) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("clippy_workspace");
    let synql: SynQL<_> =
        SynQL::new(db, &workspace_path).name("clippy").generate_workspace_toml().into();
    synql.generate().expect("Unable to generate workspace");

    let output = Command::new("cargo")
        .args(["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])
        .current_dir(&workspace_path)
        .output()
        .expect("Unable to run cargo clippy");
    assert!(
        output.status.success(),
        "cargo clippy rejected the generated workspace:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

const TEXT_KEYS: &str = "
CREATE TABLE folders (
    owner TEXT CHECK (owner <> ''),
    name TEXT,
    parent_owner TEXT,
    parent_name TEXT,
    PRIMARY KEY (owner, name),
    FOREIGN KEY (parent_owner, parent_name) REFERENCES folders (owner, name)
);
CREATE TABLE shared_folders (
    owner TEXT,
    name TEXT,
    PRIMARY KEY (owner, name),
    FOREIGN KEY (owner, name) REFERENCES folders (owner, name)
);";

over_both_catalogs! {
fn keys_of_cloned_and_checked_columns_pass_clippy(db = TEXT_KEYS, &["public"]) {
    assert_clippy_accepts(&db);
}
}

const CASES: &str = "
CREATE TABLE gauges (
    id INT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (CASE WHEN kind ~ '^x' THEN length(kind) > 3 ELSE kind <> 'y' END),
    level INT,
    trusted BOOLEAN NOT NULL,
    CHECK (CASE WHEN trusted THEN level > 1 ELSE TRUE END),
    CHECK (CASE WHEN trusted THEN kind = 'a' WHEN level > 10 THEN kind = 'b' ELSE TRUE END),
    CHECK (CASE WHEN trusted THEN level <= 100 WHEN level > 10 THEN kind = 'high' END),
    CHECK (trusted OR NOT CASE WHEN level = 7 THEN TRUE ELSE FALSE END),
    CHECK (CASE WHEN trusted THEN kind = 'a' WHEN kind = 'none' THEN FALSE ELSE TRUE END),
    CHECK (CASE WHEN trusted THEN TRUE WHEN level > 10 THEN TRUE ELSE kind LIKE 'a%' END),
    CHECK (CASE WHEN kind LIKE 'a%' THEN kind ~ 'b$' WHEN level > 10 THEN FALSE ELSE trusted END),
    CHECK (NOT CASE WHEN trusted THEN kind = 'a' ELSE kind = 'b' END)
);";

over_both_catalogs! {
fn searched_cases_pass_clippy(db = CASES, &["public"]) {
    assert_clippy_accepts(&db);
}
}
