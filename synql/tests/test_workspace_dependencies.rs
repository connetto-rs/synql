//! The generated `[workspace.dependencies]` declares a crate or a member only
//! when a generated crate or a member manifest inherits it with
//! `workspace = true`. While the manifest of a member does not exist yet, every
//! member and every crate registered with `SynQLBuilder::external_crate` stays
//! declared.

use std::path::Path;

use sql_traits::prelude::ParserDB;
use sqlparser::dialect::PostgreSqlDialect;
use synql::prelude::*;

const LEAF_MANIFEST: &str = r#"[package]
name = "leaf"
version = "0.1.0"

[dependencies]
shared.workspace = true

[target.'cfg(unix)'.dev-dependencies]
registered = { workspace = true }

[build-dependencies]
serde_json.workspace = true
"#;

const SHARED_MANIFEST: &str = r#"[package]
name = "shared"
version = "0.1.0"

[dependencies]
followed = "1.0"
"#;

/// Writes `manifest` as the manifest of the member `name` of the workspace
/// at `workspace_path`.
fn write_member_manifest(workspace_path: &Path, name: &str, manifest: &str) {
    let member_path = workspace_path.join(name);
    std::fs::create_dir_all(&member_path).expect("Unable to create the member directory");
    std::fs::write(member_path.join("Cargo.toml"), manifest)
        .expect("Unable to write the member manifest");
}

/// Generates the workspace of `schema` with an unused registered crate, a
/// sink crate and the `members`, each written beforehand with its manifest
/// when it has one, after `configure` adjusts the builder, and returns the
/// workspace manifest.
fn generate_workspace(
    schema: &str,
    members: &[(&str, Option<&str>)],
    configure: impl for<'db> FnOnce(SynQLBuilder<'db, ParserDB>) -> SynQLBuilder<'db, ParserDB>,
) -> Result<String, synql::Error> {
    let db = ParserDB::parse(&PostgreSqlDialect {}, schema).expect("Unable to parse the schema");
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("synql_workspace_dependencies");
    let registered = ExternalCrate::new("registered")
        .expect("A valid crate name")
        .version("1.0")
        .expect("A valid version")
        .into();
    let mut builder = SynQL::new(&db, &workspace_path)
        .name("synql-workspace-dependencies")
        .external_crate(registered)
        .generate_workspace_toml()
        .sink_crate("sink");
    for (name, manifest) in members {
        if let Some(manifest) = manifest {
            write_member_manifest(&workspace_path, name, manifest);
        }
        builder = builder.member(TomlDependency::new(*name).path(*name).expect("A valid path"));
    }
    let synql: SynQL<ParserDB> = configure(builder).into();
    synql.generate()?;

    Ok(std::fs::read_to_string(workspace_path.join("Cargo.toml"))
        .expect("Unable to read the workspace manifest"))
}

/// Returns the names the entries of `section` in `manifest` start with.
fn section_names(manifest: &str, section: &str) -> Vec<String> {
    manifest
        .lines()
        .skip_while(|line| *line != section)
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split([' ', '.', '=']).next())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Generates the workspace of `schema` without members, after `configure`
/// adjusts the builder, and returns the names `[workspace.dependencies]`
/// declares.
fn workspace_dependencies(
    schema: &str,
    configure: impl for<'db> FnOnce(SynQLBuilder<'db, ParserDB>) -> SynQLBuilder<'db, ParserDB>,
) -> Vec<String> {
    let manifest =
        generate_workspace(schema, &[], configure).expect("Unable to generate workspace");
    section_names(&manifest, "[workspace.dependencies]")
}

/// Returns a crate published as version `1.0` and followed on git, which the
/// workspace patches for crates.io.
fn followed() -> ExternalCrate {
    ExternalCrate::new("followed")
        .expect("A valid crate name")
        .version("1.0")
        .expect("A valid version")
        .git("https://github.com/connetto-rs/followed", "main")
        .expect("A valid git source")
        .into()
}

#[test]
fn unused_built_in_crates_are_not_declared() {
    let dependencies = workspace_dependencies(
        "CREATE TABLE notes (id INT PRIMARY KEY, body TEXT NOT NULL CHECK (body <> ''));",
        |builder| builder,
    );
    for unused in [
        "sqlitegis",
        "rosetta-time",
        "rosetta-utc",
        "rosetta-uuid",
        "serde_json",
        "regex",
        "registered",
    ] {
        assert!(
            !dependencies.iter().any(|name| name == unused),
            "`{unused}` is declared but unused: {dependencies:?}"
        );
    }
    for used in ["serde", "diesel", "diesel-builders", "validation-errors"] {
        assert!(
            dependencies.iter().any(|name| name == used),
            "`{used}` is not declared: {dependencies:?}"
        );
    }
}

#[test]
fn built_in_crates_of_column_types_are_declared() {
    let dependencies = workspace_dependencies(
        "CREATE TABLE visits (id UUID PRIMARY KEY, day DATE NOT NULL, at TIMESTAMPTZ NOT NULL);",
        |builder| builder,
    );
    for used in ["rosetta-time", "rosetta-utc", "rosetta-uuid"] {
        assert!(
            dependencies.iter().any(|name| name == used),
            "`{used}` is not declared: {dependencies:?}"
        );
    }
    assert!(
        !dependencies.iter().any(|name| name == "sqlitegis"),
        "`sqlitegis` is declared but unused: {dependencies:?}"
    );
}

#[test]
fn built_in_crates_of_callback_workspace_dependencies_are_declared() {
    let dependencies =
        workspace_dependencies("CREATE TABLE notes (id INT PRIMARY KEY);", |builder| {
            builder
                .toml_callback(|_table, _db| {
                    Ok(Some(TomlDependency::new("serde_json").workspace(true)?))
                })
                .sink_toml_callback(|_db| {
                    Ok(Some(TomlDependency::new("rosetta-time").workspace(true)?))
                })
        });
    for used in ["serde_json", "rosetta-time"] {
        assert!(
            dependencies.iter().any(|name| name == used),
            "`{used}` is not declared: {dependencies:?}"
        );
    }
}

#[test]
fn only_what_member_manifests_inherit_is_declared() {
    let manifest = generate_workspace(
        "CREATE TABLE notes (id INT PRIMARY KEY);",
        &[("leaf", Some(LEAF_MANIFEST)), ("shared", Some(SHARED_MANIFEST))],
        |builder| builder.external_crate(followed()),
    )
    .expect("Unable to generate workspace");
    let dependencies = section_names(&manifest, "[workspace.dependencies]");
    for used in ["shared", "registered", "serde_json"] {
        assert!(
            dependencies.iter().any(|name| name == used),
            "`{used}` is not declared: {dependencies:?}"
        );
    }
    for unused in ["leaf", "followed"] {
        assert!(
            !dependencies.iter().any(|name| name == unused),
            "`{unused}` is declared but unused: {dependencies:?}"
        );
    }
    assert_eq!(section_names(&manifest, "[patch.crates-io]"), ["followed"], "{manifest}");
}

#[test]
fn a_member_without_a_manifest_keeps_members_and_registered_crates_declared() {
    let manifest = generate_workspace(
        "CREATE TABLE notes (id INT PRIMARY KEY);",
        &[("leaf", Some(LEAF_MANIFEST)), ("later", None)],
        |builder| builder.external_crate(followed()),
    )
    .expect("Unable to generate workspace");
    let dependencies = section_names(&manifest, "[workspace.dependencies]");
    for declared in ["leaf", "later", "registered", "followed"] {
        assert!(
            dependencies.iter().any(|name| name == declared),
            "`{declared}` is not declared: {dependencies:?}"
        );
    }
}

#[test]
fn an_unparsable_member_manifest_is_refused() {
    let result = generate_workspace(
        "CREATE TABLE notes (id INT PRIMARY KEY);",
        &[("broken", Some("[package"))],
        |builder| builder,
    );
    assert!(matches!(result, Err(synql::Error::UnparsableMemberManifest { .. })), "{result:?}");
}

#[test]
fn an_unreadable_member_manifest_is_refused() {
    let db = ParserDB::parse(&PostgreSqlDialect {}, "CREATE TABLE notes (id INT PRIMARY KEY);")
        .expect("Unable to parse the schema");
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("synql_unreadable_member");
    std::fs::create_dir_all(workspace_path.join("unreadable").join("Cargo.toml"))
        .expect("Unable to create the directory in place of the manifest");
    let synql: SynQL<ParserDB> = SynQL::new(&db, &workspace_path)
        .name("synql-unreadable-member")
        .member(TomlDependency::new("unreadable").path("unreadable").expect("A valid path"))
        .generate_workspace_toml()
        .into();
    let result = synql.generate();
    assert!(matches!(result, Err(synql::Error::IO(_))), "{result:?}");
}

#[test]
fn a_registered_crate_named_as_a_built_in_one_is_declared_once() {
    let manifest = generate_workspace(
        "CREATE TABLE readings (id INT PRIMARY KEY, value REAL NOT NULL CHECK (value > 0.5));",
        &[],
        |builder| {
            builder.external_crate(
                ExternalCrate::new("sql-values")
                    .expect("A valid crate name")
                    .version("0.7")
                    .expect("A valid version")
                    .git("https://github.com/connetto-rs/sql-values", "main")
                    .expect("A valid git source")
                    .into(),
            )
        },
    )
    .expect("Unable to generate workspace");
    let declarations = manifest
        .lines()
        .skip_while(|line| *line != "[workspace.dependencies]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| line.starts_with("sql-values "))
        .collect::<Vec<_>>();
    assert_eq!(declarations.len(), 1, "{manifest}");
    assert!(declarations[0].contains("version = \"0.7\""), "{manifest}");
}

#[test]
fn two_different_registered_crates_of_one_name_are_refused() {
    let result = generate_workspace("CREATE TABLE notes (id INT PRIMARY KEY);", &[], |builder| {
        builder.external_crate(followed()).external_crate(
            ExternalCrate::new("followed")
                .expect("A valid crate name")
                .version("2.0")
                .expect("A valid version")
                .into(),
        )
    });
    assert!(
        matches!(
            &result,
            Err(synql::Error::Workspace(WorkspaceBuilderError::DuplicateExternalCrate(name)))
                if name == "followed"
        ),
        "{result:?}"
    );
}

#[test]
fn a_crate_registered_twice_is_declared_once() {
    let manifest = generate_workspace(
        "CREATE TABLE notes (id INT PRIMARY KEY);",
        &[("later", None)],
        |builder| builder.external_crate(followed()).external_crate(followed()),
    )
    .expect("Unable to generate workspace");
    let dependencies = section_names(&manifest, "[workspace.dependencies]");
    assert_eq!(dependencies.iter().filter(|name| *name == "followed").count(), 1, "{manifest}");
}
