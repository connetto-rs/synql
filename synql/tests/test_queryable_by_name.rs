//! With `generate_queryable_by_name`, `diesel::sql_query` loads rows into the
//! generated models, equal to the rows the typed query loads, including the
//! column named `columns`, whose field diesel reserves as `__columns` and
//! whose derive reads it under its SQL name since diesel-rs/diesel#5386.
//!
//! The test generates a workspace, adds a crate of assertions over the
//! generated code, and runs the assertions with `cargo test`. The PostgreSQL
//! implementation is checked at compile time, which needs no server.

use std::{path::Path, process::Command};

use sql_traits::prelude::ParserDB;
use sqlparser::dialect::PostgreSqlDialect;
use synql::prelude::*;

const SCHEMA: &str = "
CREATE TABLE templates (
    namespace_id UUID,
    id UUID,
    PRIMARY KEY (namespace_id, id)
);
CREATE TABLE slots (
    id UUID PRIMARY KEY,
    template_namespace_id UUID NOT NULL,
    template_id UUID NOT NULL,
    placed_at TIMESTAMPTZ NOT NULL,
    type TEXT,
    columns TEXT,
    FOREIGN KEY (template_namespace_id, template_id) REFERENCES templates (namespace_id, id)
);
";

const ASSERTIONS_MANIFEST: &str = r#"[package]
name = "assertions"
version = "0.1.0"
edition = "2024"

[dependencies]
diesel = { workspace = true, features = ["sqlite", "postgres_backend", "returning_clauses_for_sqlite_3_35"] }
diesel-builders.workspace = true
rosetta-utc.workspace = true
rosetta-uuid.workspace = true
demo-slots.workspace = true
demo-templates.workspace = true
"#;

const ASSERTIONS_LIB: &str = r"//! Assertions over the models loaded by name.

use diesel::{deserialize::QueryableByName, pg::Pg};

/// Requires `Model` to load by name on `Backend`.
fn loads_by_name<Model: QueryableByName<Backend>, Backend: diesel::backend::Backend>() {}

/// Requires the models to load by name on PostgreSQL.
pub fn models_load_by_name_on_postgres() {
    loads_by_name::<demo_slots::Slot, Pg>();
    loads_by_name::<demo_templates::Template, Pg>();
}
";

const ASSERTIONS_TEST: &str = r#"//! Assertions over the models loaded by name on SQLite.

use diesel::{connection::SimpleConnection, dsl::SqlTypeOf, prelude::*, sqlite::Sqlite};
use diesel_builders::prelude::*;
use demo_slots::*;
use demo_templates::*;
use rosetta_utc::TimestampUTC;
use rosetta_uuid::Uuid;

fn connection() -> SqliteConnection {
    let mut connection = SqliteConnection::establish(":memory:").expect("open SQLite");
    // The typed DSL has no form for DDL.
    connection
        .batch_execute(
            "CREATE TABLE templates (
                namespace_id BLOB NOT NULL,
                id BLOB NOT NULL,
                PRIMARY KEY (namespace_id, id)
            );
            CREATE TABLE slots (
                id BLOB PRIMARY KEY NOT NULL,
                template_namespace_id BLOB NOT NULL,
                template_id BLOB NOT NULL,
                placed_at TEXT NOT NULL,
                type TEXT,
                columns TEXT,
                FOREIGN KEY (template_namespace_id, template_id) REFERENCES templates (namespace_id, id)
            );",
        )
        .expect("create the tables");
    connection
}

fn insert_template(connection: &mut SqliteConnection) -> TemplateKey {
    let key = TemplateKey { namespace_id: Uuid::new_v4(), id: Uuid::new_v4() };
    templates::table::builder().key(key).insert(connection).expect("insert the template");
    key
}

fn insert_slot(connection: &mut SqliteConnection, template: TemplateKey, columns: Option<&str>) -> Slot {
    slots::table::builder()
        .id(Uuid::new_v4())
        .template_key(template)
        .placed_at(TimestampUTC::now())
        .r#type(Some("probe".to_owned()))
        .columns(columns.map(str::to_owned))
        .insert(connection)
        .expect("insert the slot")
}

#[test]
fn sql_query_loads_the_rows_the_typed_query_loads() {
    let mut connection = connection();
    let first = insert_template(&mut connection);
    let second = insert_template(&mut connection);
    let other = insert_template(&mut connection);
    let mut inserted = vec![
        insert_slot(&mut connection, first, Some("a, b")),
        insert_slot(&mut connection, first, None),
        insert_slot(&mut connection, second, Some("c")),
    ];
    insert_slot(&mut connection, other, Some("d"));
    inserted.sort_by_key(|slot| *slot.get_column_ref::<slots::id>());

    let typed: Vec<Slot> = slots::table
        .filter(
            slots::template_namespace_id
                .eq(first.namespace_id)
                .and(slots::template_id.eq(first.id))
                .or(slots::template_namespace_id
                    .eq(second.namespace_id)
                    .and(slots::template_id.eq(second.id))),
        )
        .order(slots::id)
        .select(Slot::as_select())
        .load(&mut connection)
        .expect("load the slots through the typed query");

    // The typed DSL has no row-value `IN` on SQLite, which takes the keys as
    // a bind list of runtime length.
    let keys = [first, second];
    let placeholders = vec!["(?, ?)"; keys.len()].join(", ");
    let mut query = diesel::sql_query(format!(
        "SELECT * FROM slots WHERE (template_namespace_id, template_id) IN ({placeholders}) ORDER BY id"
    ))
    .into_boxed::<Sqlite>();
    for key in keys {
        query = query
            .bind::<SqlTypeOf<slots::template_namespace_id>, _>(key.namespace_id)
            .bind::<SqlTypeOf<slots::template_id>, _>(key.id);
    }
    let raw: Vec<Slot> = query.load(&mut connection).expect("load the slots through sql_query");

    assert_eq!(typed, inserted);
    assert_eq!(raw, typed);
}

#[test]
fn sql_query_loads_a_composite_key_model() {
    let mut connection = connection();
    let key = insert_template(&mut connection);
    let templates: Vec<Template> = diesel::sql_query("SELECT * FROM templates")
        .load(&mut connection)
        .expect("load the templates through sql_query");
    assert_eq!(templates.iter().map(Template::key).collect::<Vec<_>>(), vec![key]);
}
"#;

#[test]
fn sql_query_loads_the_generated_models() {
    let db = ParserDB::parse(&PostgreSqlDialect {}, SCHEMA).expect("Unable to parse the schema");
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("demo");

    let synql: SynQL<ParserDB> =
        SynQL::new_with_crate_base_path(&db, &workspace_path, Path::new("models"))
            .name("demo")
            .one_crate_per_table()
            .generate_queryable_by_name()
            .crates_io_patch(
                TomlDependency::new("diesel")
                    .git("https://github.com/diesel-rs/diesel", None::<String>)
                    .and_then(|diesel| diesel.rev("4706e5f4a5112db3abb7491d5a675641dcee41f8"))
                    .expect("A valid git source"),
            )
            .member(TomlDependency::new("assertions").path("assertions").expect("A valid path"))
            .generate_workspace_toml()
            .into();
    synql.generate().expect("Unable to generate workspace");

    for (path, contents) in [
        ("assertions/Cargo.toml", ASSERTIONS_MANIFEST),
        ("assertions/src/lib.rs", ASSERTIONS_LIB),
        ("assertions/tests/sql_query.rs", ASSERTIONS_TEST),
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
        "sql_query failed to load the generated models:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
