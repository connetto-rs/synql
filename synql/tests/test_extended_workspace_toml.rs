//! Tests for a schema generated on top of a base into the Cargo workspace of
//! that base, whose manifest the base run writes and the downstream run
//! extends.

#![expect(
    clippy::redundant_closure_for_method_calls,
    reason = "the methods of SynQLBuilder bind its lifetime early, so they do not satisfy the higher-ranked bound of generate_layer"
)]

#[macro_use]
mod catalog;

#[expect(dead_code, reason = "this test lists no crate directories")]
mod common;

use std::path::Path;

use common::run;
use synql::prelude::*;

const CORE_SQL: &str = "CREATE TABLE users (id INT PRIMARY KEY);\n";

const LAYER_SQL: &str =
    "CREATE TABLE days (id DATE PRIMARY KEY, user_id INT NOT NULL REFERENCES users (id));\n";

/// Generates the core workspace of `CORE_SQL` at `path` as a single crate
/// owning the workspace manifest.
fn generate_core<DB: SynQLDatabaseLike>(read_catalog: impl Fn(&str, &[&str]) -> DB, path: &Path) {
    let database = read_catalog(CORE_SQL, &["public"]);
    let synql: SynQL<_> = SynQL::new(&database, path)
        .name("demo")
        .sql(CORE_SQL)
        .clear_existing()
        .generate_workspace_toml()
        .single_crate()
        .into();
    synql.generate().expect("Unable to generate the core");
}

/// Generates the layer `name` of `sql` on top of the core at `path`, set up
/// by `configure`, extending the manifest of the core.
fn generate_layer<DB: SynQLDatabaseLike>(
    read_catalog: impl Fn(&str, &[&str]) -> DB,
    path: &Path,
    name: &str,
    sql: &str,
    configure: impl for<'db> FnOnce(SynQLBuilder<'db, DB>) -> SynQLBuilder<'db, DB>,
) -> Result<(), synql::Error> {
    let description =
        std::fs::read_to_string(path.join("demo/synql.toml")).expect("The core describes itself");
    let base = BaseWorkspace::from_description(&description, &[CORE_SQL])
        .expect("The description parses")
        .path(".");
    let database = read_catalog(&(base.sql() + sql), &["public"]);
    let synql: SynQL<_> = configure(
        SynQL::new(&database, path).name(name).sql(sql).base(base).extend_workspace_toml(),
    )
    .into();
    synql.generate().map(drop)
}

/// Returns the `[workspace.dependencies]` entry of `name` in `manifest`.
fn dependency<'manifest>(manifest: &'manifest str, name: &str) -> &'manifest str {
    manifest
        .lines()
        .find(|line| line.starts_with(&format!("{name} = ")))
        .unwrap_or_else(|| panic!("`{name}` is not declared:\n{manifest}"))
}

over_both_catalogs! {
fn a_layer_declares_the_dependencies_its_crate_inherits(read_catalog) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path();
    let generate = || {
        generate_core(read_catalog, path);
        generate_layer(read_catalog, path, "demo-layer", LAYER_SQL, |builder| builder.single_crate())
            .expect("Unable to generate the layer");
        std::fs::read_to_string(path.join("Cargo.toml")).expect("Unable to read the manifest")
    };

    let manifest = generate();
    assert!(
        manifest.starts_with(
            "[workspace]\nresolver = \"2\"\nmembers = [\"./demo\", \"./demo-layer\"]\n"
        ),
        "{manifest}"
    );
    assert!(dependency(&manifest, "rosetta-time").contains("version"), "{manifest}");
    run("cargo", &["metadata", "--format-version", "1", "--quiet"], path);

    assert_eq!(generate(), manifest);
    generate_layer(read_catalog, path, "demo-layer", LAYER_SQL, |builder| builder.single_crate())
        .expect("Unable to regenerate the layer");
    assert_eq!(
        std::fs::read_to_string(path.join("Cargo.toml")).expect("Unable to read the manifest"),
        manifest
    );
}
}
