//! A table keyed by several columns gets a key struct, which its model returns,
//! which converts into the keys of the tables it extends, which the models of
//! the tables referencing it return and their builders take, and which finds
//! its row. A name the key surface would share with a column is refused.
//!
//! The test generates a workspace, adds a crate of assertions over the
//! generated code, and runs the assertions with `cargo test` on SQLite.

use std::{path::Path, process::Command};

use sql_traits::prelude::ParserDB;
use sqlparser::dialect::PostgreSqlDialect;
use synql::prelude::*;

const SCHEMA: &str = "
CREATE TABLE parents (
    namespace_id UUID,
    id UUID,
    PRIMARY KEY (namespace_id, id)
);
CREATE TABLE children (
    namespace_id UUID,
    id UUID,
    owner_namespace_id UUID NOT NULL,
    owner_id UUID NOT NULL,
    guardian_namespace UUID,
    guardian UUID,
    PRIMARY KEY (namespace_id, id),
    FOREIGN KEY (namespace_id, id) REFERENCES parents (namespace_id, id),
    FOREIGN KEY (owner_namespace_id, owner_id) REFERENCES parents (namespace_id, id),
    FOREIGN KEY (guardian_namespace, guardian) REFERENCES parents (namespace_id, id)
);
CREATE TABLE grandchildren (
    namespace_id UUID,
    id UUID,
    PRIMARY KEY (namespace_id, id),
    FOREIGN KEY (namespace_id, id) REFERENCES children (namespace_id, id)
);
CREATE TABLE tags (
    id UUID PRIMARY KEY,
    label TEXT NOT NULL
);
CREATE TABLE folders (
    namespace_id UUID,
    id UUID,
    name TEXT NOT NULL,
    PRIMARY KEY (namespace_id, id),
    UNIQUE (namespace_id, name)
);
CREATE TABLE notes (
    id UUID PRIMARY KEY,
    folder_namespace_id UUID,
    folder_id UUID,
    shelf_namespace_id UUID,
    shelf_name TEXT,
    columns TEXT,
    FOREIGN KEY (folder_namespace_id, folder_id) REFERENCES folders (namespace_id, id),
    FOREIGN KEY (shelf_namespace_id, shelf_name) REFERENCES folders (namespace_id, name)
);
";

const ASSERTIONS_MANIFEST: &str = r#"[package]
name = "assertions"
version = "0.1.0"
edition = "2024"

[dependencies]
diesel = { workspace = true, features = ["sqlite", "returning_clauses_for_sqlite_3_35"] }
diesel-builders.workspace = true
rosetta-uuid.workspace = true
demo-folders.workspace = true
demo-parents.workspace = true
demo-tags.workspace = true
"#;

const ASSERTIONS_LIB: &str = r"//! Assertions over composite keys on SQLite.
//!
//! The key of a parent is a parent key.
//!
//! ```
//! fn key_of(parent: &demo_parents::Parent) -> demo_parents::ParentKey {
//!     parent.key()
//! }
//! ```
//!
//! The key of a parent is never a child key.
//!
//! ```compile_fail,E0308
//! fn key_of(parent: &demo_parents::Parent) -> demo_parents::ChildKey {
//!     parent.key()
//! }
//! ```
";

const ASSERTIONS_TEST: &str = r#"//! Assertions over composite keys on SQLite.

use diesel::{connection::SimpleConnection, prelude::*};
use diesel_builders::prelude::*;
use demo_parents::*;
use rosetta_uuid::Uuid;

fn connection() -> SqliteConnection {
    let mut connection = SqliteConnection::establish(":memory:").expect("open SQLite");
    // The typed DSL has no form for DDL.
    connection
        .batch_execute(
            "PRAGMA foreign_keys = ON;
            CREATE TABLE parents (
                namespace_id BLOB NOT NULL,
                id BLOB NOT NULL,
                PRIMARY KEY (namespace_id, id)
            );
            CREATE TABLE children (
                namespace_id BLOB NOT NULL,
                id BLOB NOT NULL,
                owner_namespace_id BLOB NOT NULL,
                owner_id BLOB NOT NULL,
                guardian_namespace BLOB,
                guardian BLOB,
                PRIMARY KEY (namespace_id, id),
                FOREIGN KEY (namespace_id, id) REFERENCES parents (namespace_id, id),
                FOREIGN KEY (owner_namespace_id, owner_id) REFERENCES parents (namespace_id, id),
                FOREIGN KEY (guardian_namespace, guardian) REFERENCES parents (namespace_id, id)
            );
            CREATE TABLE grandchildren (
                namespace_id BLOB NOT NULL,
                id BLOB NOT NULL,
                PRIMARY KEY (namespace_id, id),
                FOREIGN KEY (namespace_id, id) REFERENCES children (namespace_id, id)
            );
            CREATE TABLE folders (
                namespace_id BLOB NOT NULL,
                id BLOB NOT NULL,
                name TEXT NOT NULL,
                PRIMARY KEY (namespace_id, id),
                UNIQUE (namespace_id, name)
            );
            CREATE TABLE notes (
                id BLOB PRIMARY KEY NOT NULL,
                folder_namespace_id BLOB,
                folder_id BLOB,
                shelf_namespace_id BLOB,
                shelf_name TEXT,
                columns TEXT,
                FOREIGN KEY (folder_namespace_id, folder_id) REFERENCES folders (namespace_id, id),
                FOREIGN KEY (shelf_namespace_id, shelf_name) REFERENCES folders (namespace_id, name)
            );",
        )
        .expect("create the tables");
    connection
}

fn insert_parent(connection: &mut SqliteConnection, key: ParentKey) -> Parent {
    parents::table::builder().key(key).insert(connection).expect("insert the parent")
}

#[test]
fn a_child_carries_its_key_into_its_ancestors_and_its_references() {
    let mut connection = connection();
    let namespace_id = Uuid::new_v4();
    let owner_key = ParentKey { namespace_id, id: Uuid::new_v4() };
    let owner = insert_parent(&mut connection, owner_key);
    assert_eq!(owner.key(), owner_key);

    let child_key = ChildKey { namespace_id, id: Uuid::new_v4() };
    let child = children::table::builder()
        .key(child_key)
        .owner_key(owner_key)
        .insert(&mut connection)
        .expect("insert the child");
    assert_eq!(child.key(), child_key);
    assert_eq!(child.owner_key(), owner_key);
    assert_eq!(child.parent_key(), None);
    assert_eq!(
        ParentKey::from(child.key()),
        ParentKey { namespace_id: child_key.namespace_id, id: child_key.id }
    );

    let found: Child = children::table.find(child_key).first(&mut connection).expect("find the child");
    assert_eq!(found, child);
    let ancestor: Parent =
        parents::table.find(ParentKey::from(child_key)).first(&mut connection).expect("find the ancestor");
    assert_eq!(ancestor.key(), ParentKey::from(child_key));
    let missing = children::table
        .find(ChildKey { namespace_id: Uuid::new_v4(), id: child_key.id })
        .first::<Child>(&mut connection)
        .optional()
        .expect("look up a missing child");
    assert_eq!(missing, None);
}

#[test]
fn a_nullable_reference_reads_as_a_key_only_once_set() {
    let mut connection = connection();
    let namespace_id = Uuid::new_v4();
    let owner_key = ParentKey { namespace_id, id: Uuid::new_v4() };
    insert_parent(&mut connection, owner_key);
    let guardian_key = ParentKey { namespace_id, id: Uuid::new_v4() };
    insert_parent(&mut connection, guardian_key);

    let child = children::table::builder()
        .key(ChildKey { namespace_id, id: Uuid::new_v4() })
        .owner_key(owner_key)
        .parent_key(guardian_key)
        .insert(&mut connection)
        .expect("insert the child");
    assert_eq!(child.parent_key(), Some(guardian_key));
}

#[test]
fn a_grandchild_key_converts_into_every_ancestor_key() {
    let mut connection = connection();
    let namespace_id = Uuid::new_v4();
    let owner_key = ParentKey { namespace_id, id: Uuid::new_v4() };
    insert_parent(&mut connection, owner_key);

    let grandchild_key = GrandchildKey { namespace_id, id: Uuid::new_v4() };
    let grandchild = grandchildren::table::builder()
        .key(grandchild_key)
        .owner_key(owner_key)
        .insert(&mut connection)
        .expect("insert the grandchild");
    assert_eq!(grandchild.key(), grandchild_key);
    let child: Child = children::table
        .find(ChildKey::from(grandchild_key))
        .first(&mut connection)
        .expect("find the child row");
    assert_eq!(child.owner_key(), owner_key);
    assert_eq!(ParentKey::from(grandchild_key), ParentKey::from(child.key()));
}

#[test]
fn a_table_keyed_by_one_column_reads_a_composite_reference_as_a_key() {
    use demo_folders::*;

    let mut connection = connection();
    let folder_key = FolderKey { namespace_id: Uuid::new_v4(), id: Uuid::new_v4() };
    let folder = folders::table::builder()
        .key(folder_key)
        .name("inbox".to_owned())
        .insert(&mut connection)
        .expect("insert the folder");
    let note = notes::table::builder()
        .id(Uuid::new_v4())
        .folder_key(folder.key())
        .shelf_namespace_id(Some(folder_key.namespace_id))
        .shelf_name(Some("inbox".to_owned()))
        .columns(Some("a, b".to_owned()))
        .insert(&mut connection)
        .expect("insert the note");
    assert_eq!(note.folder_key(), Some(folder_key));
    assert_eq!(note.columns().as_deref(), Some("a, b"));
}
"#;

/// Generates the workspace of `schema` at `workspace_path`.
fn generate(schema: &str, workspace_path: &Path) -> Result<(), synql::Error> {
    let db = ParserDB::parse(&PostgreSqlDialect {}, schema).expect("Unable to parse the schema");
    let synql: SynQL<ParserDB> =
        SynQL::new_with_crate_base_path(&db, workspace_path, Path::new("models"))
            .name("demo")
            .member(TomlDependency::new("assertions").path("assertions").expect("A valid path"))
            .generate_workspace_toml()
            .into();
    synql.generate().map(drop)
}

#[test]
fn composite_keys_are_typed_end_to_end() {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("demo");
    generate(SCHEMA, &workspace_path).expect("Unable to generate workspace");

    let tags = std::fs::read_to_string(workspace_path.join("models/demo-tags/src/lib.rs"))
        .expect("Unable to read the tags crate");
    assert!(!tags.contains("TagKey"), "A table keyed by one column has no key struct:\n{tags}");

    for (path, contents) in [
        ("assertions/Cargo.toml", ASSERTIONS_MANIFEST),
        ("assertions/tests/composite_keys.rs", ASSERTIONS_TEST),
        ("assertions/src/lib.rs", ASSERTIONS_LIB),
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
        "The composite keys failed on SQLite:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Asserts that generating `schema` fails on the key name `name` of `table`.
fn assert_key_name_clash(schema: &str, table: &str, name: &str) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    match generate(schema, &temp_dir.path().join("demo")) {
        Err(synql::Error::KeyNameClash { table_name, name: clashing_name, .. }) => {
            assert_eq!((table_name.as_str(), clashing_name.as_str()), (table, name));
        }
        other => panic!("Expected a key name clash on `{table}.{name}`, got {other:?}"),
    }
}

#[test]
fn a_column_named_key_clashes_with_the_key_getter() {
    assert_key_name_clash(
        "CREATE TABLE secrets (namespace_id UUID, id UUID, key TEXT NOT NULL, PRIMARY KEY (namespace_id, id));",
        "secrets",
        "key",
    );
}

#[test]
fn a_column_named_after_a_reference_clashes_with_its_getter() {
    assert_key_name_clash(
        "
CREATE TABLE parents (namespace_id UUID, id UUID, PRIMARY KEY (namespace_id, id));
CREATE TABLE children (
    id UUID PRIMARY KEY,
    owner_namespace_id UUID NOT NULL,
    owner_id UUID NOT NULL,
    owner_key TEXT NOT NULL,
    FOREIGN KEY (owner_namespace_id, owner_id) REFERENCES parents (namespace_id, id)
);",
        "children",
        "owner_key",
    );
}

#[test]
fn two_unprefixed_references_to_one_table_clash() {
    assert_key_name_clash(
        "
CREATE TABLE parents (namespace_id UUID, id UUID, PRIMARY KEY (namespace_id, id));
CREATE TABLE children (
    id UUID PRIMARY KEY,
    first_namespace UUID NOT NULL,
    first UUID NOT NULL,
    second_namespace UUID NOT NULL,
    second UUID NOT NULL,
    FOREIGN KEY (first_namespace, first) REFERENCES parents (namespace_id, id),
    FOREIGN KEY (second_namespace, second) REFERENCES parents (namespace_id, id)
);",
        "children",
        "parent_key",
    );
}

#[test]
fn a_key_struct_named_like_a_model_clashes() {
    assert_key_name_clash(
        "
CREATE TABLE parents (namespace_id UUID, id UUID, PRIMARY KEY (namespace_id, id));
CREATE TABLE parent_keys (id UUID PRIMARY KEY);",
        "parents",
        "ParentKey",
    );
}
