//! A generation refuses two crates of its workspace sharing a Rust crate name
//! or a directory, whether it writes them, the base workspace holds them, or
//! the caller registers them as external crates or members.

#[macro_use]
mod catalog;

use std::path::Path;

use synql::prelude::*;

const SCHEMA: &str = "CREATE TYPE mood AS ENUM ('happy', 'sad');
CREATE TABLE notes (id INT PRIMARY KEY, mood mood NOT NULL);";

/// Generates the workspace `ws` from `db` at `path`.
fn generate<DB: SynQLDatabaseLike>(
    db: &DB,
    path: &Path,
    configure: impl for<'db> FnOnce(SynQLBuilder<'db, DB>) -> SynQLBuilder<'db, DB>,
) -> Result<(), synql::Error> {
    let synql: SynQL<_> =
        configure(SynQL::new(db, path).name("ws").generate_workspace_toml()).into();
    synql.generate().map(|_| ())
}

/// Returns the error from generating the configured workspace.
fn refusal<DB: SynQLDatabaseLike>(
    db: &DB,
    configure: impl for<'db> FnOnce(SynQLBuilder<'db, DB>) -> SynQLBuilder<'db, DB>,
) -> synql::Error {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    generate(db, &temp_dir.path().join("ws"), configure)
        .expect_err("The generation refuses the clash")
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

over_both_catalogs! {
fn a_member_named_as_a_table_crate_is_refused(db = SCHEMA, &["public"]) {
    let error = refusal(&db, |builder| builder.member(member("ws-notes", "elsewhere")));
    assert_name_clash(&error, "table `notes`", "member `ws-notes`", "ws_notes");
}
}
