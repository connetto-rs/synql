//! The generated `[workspace.dependencies]` declares a crate or a member only
//! when a generated crate or a member manifest inherits it with
//! `workspace = true`. While the manifest of a member does not exist yet, every
//! member and every crate registered with `SynQLBuilder::external_crate` stays
//! declared.

#[macro_use]
mod catalog;

use std::path::Path;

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

/// Returns the workspace manifest generated from `db` and `members`.
fn generate_workspace<DB: SynQLDatabaseLike>(
    db: &DB,
    members: &[(&str, Option<&str>)],
    configure: impl for<'db> FnOnce(SynQLBuilder<'db, DB>) -> SynQLBuilder<'db, DB>,
) -> Result<String, synql::Error> {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("synql_workspace_dependencies");
    let registered = ExternalCrate::new("registered")
        .expect("A valid crate name")
        .version("1.0")
        .expect("A valid version")
        .into();
    let mut builder = SynQL::new(db, &workspace_path)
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
    let synql: SynQL<_> = configure(builder).into();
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

over_both_catalogs! {
fn only_what_member_manifests_inherit_is_declared(db = "CREATE TABLE notes (id INT PRIMARY KEY);", &["public"]) {
    let manifest = generate_workspace(
        &db,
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
}
