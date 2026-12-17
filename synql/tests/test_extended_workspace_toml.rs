//! Tests for a schema generated on top of a base into the Cargo workspace of
//! that base, whose manifest the base run writes and the downstream run
//! extends.

#![expect(
    clippy::redundant_closure_for_method_calls,
    reason = "the methods of SynQLBuilder bind its lifetime early, so they do not satisfy the higher-ranked bound of generate_layer"
)]

#[expect(dead_code, reason = "this test lists no crate directories")]
mod common;

use std::{fmt::Write, path::Path, str::FromStr};

use common::run;
use sql_traits::prelude::*;
use sqlparser::dialect::PostgreSqlDialect;
use synql::prelude::*;

const CORE_SQL: &str = "CREATE TABLE users (id INT PRIMARY KEY);\n";

const LAYER_SQL: &str =
    "CREATE TABLE days (id DATE PRIMARY KEY, user_id INT NOT NULL REFERENCES users (id));\n";

/// Generates the core workspace of `CORE_SQL` at `path` as a single crate
/// owning the workspace manifest.
fn generate_core(path: &Path) {
    let database = ParserDB::parse(&PostgreSqlDialect {}, CORE_SQL).expect("Unable to parse");
    let synql: SynQL<ParserDB> = SynQL::new(&database, path)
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
fn generate_layer(
    path: &Path,
    name: &str,
    sql: &str,
    configure: impl for<'db> FnOnce(SynQLBuilder<'db, ParserDB>) -> SynQLBuilder<'db, ParserDB>,
) -> Result<(), synql::Error> {
    let description =
        std::fs::read_to_string(path.join("demo/synql.toml")).expect("The core describes itself");
    let base = BaseWorkspace::from_str(&description).expect("The description parses").path(".");
    let database =
        ParserDB::parse(&PostgreSqlDialect {}, &(base.sql() + sql)).expect("Unable to parse");
    let synql: SynQL<ParserDB> = configure(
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

#[test]
fn a_layer_declares_the_dependencies_its_crate_inherits() {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path();
    let generate = || {
        generate_core(path);
        generate_layer(path, "demo-layer", LAYER_SQL, |builder| builder.single_crate())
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
    generate_layer(path, "demo-layer", LAYER_SQL, |builder| builder.single_crate())
        .expect("Unable to regenerate the layer");
    assert_eq!(
        std::fs::read_to_string(path.join("Cargo.toml")).expect("Unable to read the manifest"),
        manifest
    );
}

#[test]
fn a_layer_wider_than_its_core_widens_the_column_features() {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path();
    generate_core(path);
    let core_manifest =
        std::fs::read_to_string(path.join("Cargo.toml")).expect("Unable to read the manifest");
    assert!(!dependency(&core_manifest, "diesel").contains("64-column-tables"));

    let mut columns = String::new();
    for column in 0..40 {
        write!(columns, ", note_{column} TEXT NOT NULL").expect("Writing to a string succeeds");
    }
    let sql = format!(
        "CREATE TABLE notes (id INT PRIMARY KEY REFERENCES users (id){columns});\n\
         CREATE TABLE tags (id INT PRIMARY KEY REFERENCES notes (id));\n"
    );
    generate_layer(path, "wide", &sql, |builder| builder.one_crate_per_table())
        .expect("Unable to generate the layer");

    let manifest =
        std::fs::read_to_string(path.join("Cargo.toml")).expect("Unable to read the manifest");
    assert!(
        manifest.contains(
            "members = [\"./demo\", \"./wide-notes\", \"./wide-tags\", \"./wide-synql\"]"
        ),
        "{manifest}"
    );
    assert!(dependency(&manifest, "diesel").contains("\"64-column-tables\""), "{manifest}");
    assert!(dependency(&manifest, "diesel-builders").contains("\"size-48\""), "{manifest}");
    assert!(dependency(&manifest, "wide-notes").contains("path = \"./wide-notes\""), "{manifest}");
    run("cargo", &["metadata", "--format-version", "1", "--quiet"], path);
}

#[test]
fn a_layer_extends_a_hand_written_workspace_toml() {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path();
    generate_core(path);
    std::fs::write(
        path.join("Cargo.toml"),
        "[workspace]\n\
         members = [\"demo\"]\n\
         \n\
         [workspace.dependencies]\n\
         demo = \"=0.1.0\"\n\
         serde = { version = \"1.0\", default-features = false }\n\
         rosetta-time = \"0.1.1\"\n\
         \n\
         [patch.crates-io]\n\
         serde = { path = \"../serde\" }\n",
    )
    .expect("Unable to write the manifest");

    let [serde_patch, diesel_patch] = ["serde", "diesel"].map(|name| {
        TomlDependency::new(name)
            .git(format!("https://github.com/serde-rs/{name}"), Some("main"))
            .expect("A git source is valid")
    });
    generate_layer(path, "demo-layer", LAYER_SQL, |builder| {
        builder.single_crate().crates_io_patch(serde_patch).crates_io_patch(diesel_patch)
    })
    .expect("Unable to generate the layer");

    let manifest =
        std::fs::read_to_string(path.join("Cargo.toml")).expect("Unable to read the manifest");
    assert!(
        manifest.starts_with("[workspace]\nmembers = [\"demo\", \"./demo-layer\"]\n"),
        "{manifest}"
    );
    assert_eq!(dependency(&manifest, "demo"), "demo = \"=0.1.0\"");
    assert_eq!(
        dependency(&manifest, "serde"),
        "serde = { version = \"1.0\", features = [\"derive\"] }"
    );
    assert_eq!(
        dependency(&manifest, "rosetta-time"),
        "rosetta-time = { version = \"0.1.1\", features = [\"diesel\", \"serde\"] }"
    );
    assert!(
        manifest.ends_with(
            "\n[patch.crates-io]\nserde = { path = \"../serde\" }\ndiesel = { git = \"https://github.com/serde-rs/diesel\", branch = \"main\" }\n"
        ),
        "{manifest}"
    );
}

#[test]
fn a_layer_adds_the_patch_section_its_core_lacks() {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path();
    generate_core(path);
    let diesel_patch = TomlDependency::new("diesel")
        .git("https://github.com/diesel-rs/diesel", Some("main"))
        .expect("A git source is valid");
    generate_layer(path, "demo-layer", LAYER_SQL, |builder| {
        builder.single_crate().crates_io_patch(diesel_patch)
    })
    .expect("Unable to generate the layer");

    let manifest =
        std::fs::read_to_string(path.join("Cargo.toml")).expect("Unable to read the manifest");
    assert!(
        manifest.ends_with(
            "invalid_rust_codeblocks = \"forbid\"\n\n[patch.crates-io]\ndiesel = { git = \"https://github.com/diesel-rs/diesel\", branch = \"main\" }\n"
        ),
        "{manifest}"
    );
}

#[test]
fn a_layer_without_a_workspace_manifest_is_refused() {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path();
    generate_core(path);
    std::fs::remove_file(path.join("Cargo.toml")).expect("Unable to remove the manifest");

    let error = generate_layer(path, "demo-layer", LAYER_SQL, |builder| builder.single_crate())
        .expect_err("There is no manifest to extend");
    assert!(
        matches!(
            &error,
            synql::Error::UnextendableWorkspaceManifest {
                path: manifest_path,
                defect: WorkspaceManifestDefect::Missing,
            } if manifest_path == &path.join("Cargo.toml")
        ),
        "Unexpected error: {error}"
    );
}

#[test]
fn a_malformed_workspace_manifest_is_refused_with_its_defect() {
    let cases = [
        ("[workspace\n", None),
        ("[package]\nname = \"demo\"\n", Some(WorkspaceManifestDefect::NoWorkspace)),
        ("[workspace]\nmembers = \"demo\"\n", Some(WorkspaceManifestDefect::MembersNotArray)),
        ("[workspace]\ndependencies = []\n", Some(WorkspaceManifestDefect::DependenciesNotTable)),
        (
            "[workspace.dependencies]\nserde = 1\n",
            Some(WorkspaceManifestDefect::DependencyNotTableOrVersion("serde".to_owned())),
        ),
        (
            "[workspace.dependencies]\nserde = { version = \"1.0\", features = \"derive\" }\n",
            Some(WorkspaceManifestDefect::FeaturesNotArray("serde".to_owned())),
        ),
        ("patch = 1\n\n[workspace]\n", Some(WorkspaceManifestDefect::CratesIoPatchNotTable)),
        (
            "[workspace]\n\n[patch]\ncrates-io = 1\n",
            Some(WorkspaceManifestDefect::CratesIoPatchNotTable),
        ),
    ];
    for (manifest, expected) in cases {
        let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
        let path = temp_dir.path();
        generate_core(path);
        std::fs::write(path.join("Cargo.toml"), manifest).expect("Unable to write the manifest");
        let diesel_patch = TomlDependency::new("diesel")
            .git("https://github.com/diesel-rs/diesel", Some("main"))
            .expect("A git source is valid");

        let error = generate_layer(path, "demo-layer", LAYER_SQL, |builder| {
            builder.single_crate().crates_io_patch(diesel_patch)
        })
        .expect_err("The manifest cannot be extended");
        let synql::Error::UnextendableWorkspaceManifest { defect, .. } = &error else {
            panic!("Unexpected error for {manifest:?}: {error}");
        };
        match &expected {
            Some(expected) => assert_eq!(defect, expected, "{manifest:?}"),
            None => {
                assert!(
                    matches!(defect, WorkspaceManifestDefect::Unparsable(_)),
                    "{manifest:?}: {defect}"
                );
            }
        }
        assert_eq!(
            std::fs::read_to_string(path.join("Cargo.toml")).expect("Unable to read the manifest"),
            manifest,
            "A refused manifest stays as written"
        );
    }
}

#[test]
fn an_unreadable_workspace_manifest_is_an_io_error() {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path();
    generate_core(path);
    std::fs::remove_file(path.join("Cargo.toml")).expect("Unable to remove the manifest");
    std::fs::create_dir(path.join("Cargo.toml")).expect("Unable to create the directory");

    let error = generate_layer(path, "demo-layer", LAYER_SQL, |builder| builder.single_crate())
        .expect_err("A directory is not a manifest");
    assert!(matches!(error, synql::Error::IO(_)), "Unexpected error: {error}");
}
