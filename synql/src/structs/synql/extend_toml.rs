//! Submodule implementing the extension of a workspace TOML, which another
//! generation or the user writes, with the entries of a generation.

use std::path::{Component, Path};

use toml_edit::{Array, DocumentMut, InlineTable, Item, TableLike};

use super::WorkspaceTomlEntries;
use crate::{
    structs::{SynQL, TomlDependency, WorkspaceManifestDefect},
    traits::SynQLDatabaseLike,
};

impl<DB: SynQLDatabaseLike> SynQL<'_, DB> {
    /// Adds `entries` to the workspace TOML at the path of the workspace,
    /// keeping everything it already holds.
    ///
    /// A member whose path the TOML already lists, and a patch of a crate the
    /// TOML already patches, are left alone. A dependency the TOML already
    /// declares keeps its source and gains the features of the entry, and
    /// its default features when the entry enables them.
    ///
    /// # Errors
    ///
    /// Returns
    /// [`Error::UnextendableWorkspaceManifest`](crate::Error::UnextendableWorkspaceManifest)
    /// when the TOML does not exist, does not parse, declares no workspace,
    /// or holds one of the extended items with another type, and
    /// [`Error::IO`](crate::Error::IO) when it cannot be read or written.
    pub(super) fn extend_toml(
        &self,
        entries: &WorkspaceTomlEntries<'_>,
    ) -> Result<(), crate::Error> {
        let manifest_path = self.path.join("Cargo.toml");
        let manifest = match std::fs::read_to_string(&manifest_path) {
            Ok(manifest) => manifest,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(crate::Error::UnextendableWorkspaceManifest {
                    path: manifest_path,
                    defect: WorkspaceManifestDefect::Missing,
                });
            }
            Err(error) => return Err(error.into()),
        };
        match extend_manifest(&manifest, entries) {
            Ok(extended) => Ok(std::fs::write(&manifest_path, extended)?),
            Err(defect) => {
                Err(crate::Error::UnextendableWorkspaceManifest { path: manifest_path, defect })
            }
        }
    }
}

/// Returns `manifest` extended with `entries`.
///
/// # Errors
///
/// Returns the [`WorkspaceManifestDefect`] which keeps `manifest` from being
/// extended.
fn extend_manifest(
    manifest: &str,
    entries: &WorkspaceTomlEntries<'_>,
) -> Result<String, WorkspaceManifestDefect> {
    let mut document: DocumentMut = manifest.parse()?;

    let workspace = document
        .get_mut("workspace")
        .and_then(Item::as_table_like_mut)
        .ok_or(WorkspaceManifestDefect::NoWorkspace)?;
    let members = workspace
        .entry("members")
        .or_insert(Item::Value(Array::new().into()))
        .as_array_mut()
        .ok_or(WorkspaceManifestDefect::MembersNotArray)?;
    for member in &entries.members {
        if !members
            .iter()
            .any(|listed| listed.as_str().is_some_and(|listed| same_path(listed, member)))
        {
            members.push(member.as_str());
        }
    }

    let dependencies = workspace
        .entry("dependencies")
        .or_insert(toml_edit::table())
        .as_table_like_mut()
        .ok_or(WorkspaceManifestDefect::DependenciesNotTable)?;
    for dependency in &entries.dependencies {
        merge_dependency(dependencies, dependency)?;
    }

    if !entries.patches.is_empty() {
        let crates_io = document
            .entry("patch")
            .or_insert_with(|| {
                let mut patch = toml_edit::Table::new();
                patch.set_implicit(true);
                Item::Table(patch)
            })
            .as_table_like_mut()
            .and_then(|patch| {
                patch.entry("crates-io").or_insert(toml_edit::table()).as_table_like_mut()
            })
            .ok_or(WorkspaceManifestDefect::CratesIoPatchNotTable)?;
        for entry in &entries.patches {
            if !crates_io.contains_key(entry.name()) {
                crates_io.insert(entry.name(), dependency_item(entry));
            }
        }
    }

    Ok(document.to_string())
}

/// Returns whether the relative paths `left` and `right` name the same
/// directory, whether or not they start with `./`.
fn same_path(left: &str, right: &str) -> bool {
    /// Returns the components of `path` past any `.`.
    fn components(path: &str) -> impl Iterator<Item = Component<'_>> {
        Path::new(path).components().filter(|component| *component != Component::CurDir)
    }
    components(left).eq(components(right))
}

/// Returns `dependency` as the value of its entry in a TOML table, laid out
/// as the generated workspace TOML lays it out.
fn dependency_item(dependency: &TomlDependency) -> Item {
    let mut entry: DocumentMut =
        dependency.to_string().parse().expect("A dependency renders as a TOML entry");
    let mut value = entry
        .remove(dependency.name())
        .expect("A dependency renders its own name")
        .into_value()
        .expect("A dependency renders as a value or a dotted table");
    value.decor_mut().clear();
    Item::Value(value)
}

/// Declares `dependency` in `dependencies`, or makes the declared entry
/// enable its features and, when it enables them, its default features.
///
/// # Errors
///
/// Returns the [`WorkspaceManifestDefect`] of a declared entry which is
/// neither a table nor a version, or whose features are not an array.
fn merge_dependency(
    dependencies: &mut dyn TableLike,
    dependency: &TomlDependency,
) -> Result<(), WorkspaceManifestDefect> {
    let Some(declared) = dependencies.get_mut(dependency.name()) else {
        dependencies.insert(dependency.name(), dependency_item(dependency));
        return Ok(());
    };
    let enables_defaults = dependency.get_default_features() != Some(false);
    let disables_defaults = |table: &dyn TableLike| {
        ["default-features", "default_features"]
            .into_iter()
            .any(|key| table.get(key).and_then(Item::as_bool) == Some(false))
    };
    if let Some(version) = declared.as_str() {
        if dependency.features().is_empty() {
            return Ok(());
        }
        let mut table = InlineTable::new();
        table.insert("version", version.into());
        *declared = Item::Value(table.into());
    }
    let table = declared.as_table_like_mut().ok_or_else(|| {
        WorkspaceManifestDefect::DependencyNotTableOrVersion(dependency.name().to_owned())
    })?;
    for feature in dependency.features() {
        let features = table
            .entry("features")
            .or_insert(Item::Value(Array::new().into()))
            .as_array_mut()
            .ok_or_else(|| {
                WorkspaceManifestDefect::FeaturesNotArray(dependency.name().to_owned())
            })?;
        if !features.iter().any(|declared| declared.as_str() == Some(feature)) {
            features.push(feature.as_str());
        }
    }
    if enables_defaults && disables_defaults(table) {
        table.remove("default-features");
        table.remove("default_features");
    }
    Ok(())
}
