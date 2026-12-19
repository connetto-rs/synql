//! Submodule defining a `Workspace` struct representing a Cargo
//! workspace.

mod builder;
use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
};
mod core_types;

pub use builder::{WorkspaceBuilder, WorkspaceBuilderError};
use syn::Type;

use crate::structs::{
    BaseCrates, ExternalCrate, ExternalFunctionRef, ExternalTypeRef, TomlDependency,
};

#[derive(Debug, Clone)]
/// Struct defining a Cargo workspace.
pub struct Workspace {
    /// External crates made available within the workspace.
    external_crates: Vec<ExternalCrate>,
    /// Name of the workspace.
    name: String,
    /// Path where the workspace is being created.
    path: PathBuf,
    /// Path inside the workspace where the crates will be created.
    crate_base_path: PathBuf,
    /// Version of the workspace.
    version: (u8, u8, u8),
    /// Edition of the workspace.
    edition: u16,
    /// SPDX license expression every crate of the workspace inherits.
    license: Option<String>,
    /// URL of the repository every crate of the workspace inherits.
    repository: Option<String>,
    /// The snake-cased name of the table naming the crate of each table
    /// grouped with others.
    crate_tables: HashMap<String, String>,
    /// The crates of the base workspace holding its tables and enum types.
    base_crates: BaseCrates,
    /// Whether the workspace is written as a single crate named after it.
    single_crate: bool,
}

impl Workspace {
    /// Inizializes a new `WorkspaceBuilder`.
    #[must_use]
    pub fn new() -> WorkspaceBuilder {
        WorkspaceBuilder::default()
    }

    /// Returns the version tuple of the workspace.
    #[inline]
    #[must_use]
    pub fn version(&self) -> (u8, u8, u8) {
        self.version
    }

    /// Returns the edition of the workspace.
    #[inline]
    #[must_use]
    pub fn edition(&self) -> u16 {
        self.edition
    }

    /// Returns the SPDX license expression every crate of the workspace
    /// inherits, if any.
    #[inline]
    #[must_use]
    pub fn license(&self) -> Option<&str> {
        self.license.as_deref()
    }

    /// Returns the URL of the repository every crate of the workspace
    /// inherits, if any.
    #[inline]
    #[must_use]
    pub fn repository(&self) -> Option<&str> {
        self.repository.as_deref()
    }

    /// Returns the `[package]` section of the manifest of the crate `name`
    /// the workspace generates, at the version of the workspace, inheriting
    /// its edition, license and repository, and described by `description`.
    pub(crate) fn package_section(&self, name: &str, description: &str) -> String {
        let (major, minor, patch) = self.version;
        let mut section = format!(
            "[package]\nname = \"{name}\"\nversion = \"{major}.{minor}.{patch}\"\nedition.workspace = true\n"
        );
        if self.license.is_some() {
            section.push_str("license.workspace = true\n");
        }
        if self.repository.is_some() {
            section.push_str("repository.workspace = true\n");
        }
        section.push_str("description = ");
        section.push_str(&toml_string(description));
        section.push('\n');
        section
    }

    /// Returns the workspace dependency on the crate `name` the workspace
    /// generates at `relative_path`, pinned at the version of the workspace
    /// so that the crate packages for crates.io.
    pub(crate) fn member_dependency(&self, name: String, relative_path: &Path) -> TomlDependency {
        let (major, minor, patch) = self.version;
        TomlDependency::new(name)
            .version(format!("={major}.{minor}.{patch}"))
            .and_then(|dependency| dependency.path(relative_path.display().to_string()))
            .expect("A dependency which is not a workspace dependency takes a version and a path")
    }

    /// Returns the path where the workspace is being created.
    #[inline]
    #[must_use]
    pub fn path(&self) -> &Path {
        self.path.as_path()
    }

    #[inline]
    #[must_use]
    /// Returns the path inside the workspace where the crates will be created.
    pub fn crate_base_path(&self) -> &Path {
        self.crate_base_path.as_path()
    }

    #[inline]
    #[must_use]
    /// Returns the name of the workspace.
    pub fn name(&self) -> &str {
        &self.name
    }

    #[inline]
    #[must_use]
    /// Returns the snake-cased name of the table naming the crate which holds
    /// the table named `table_snake_name`, which is the table itself unless
    /// it is grouped with others.
    pub fn crate_table_name<'name>(&'name self, table_snake_name: &'name str) -> &'name str {
        self.crate_tables.get(table_snake_name).map_or(table_snake_name, String::as_str)
    }

    #[inline]
    #[must_use]
    /// Returns the dependency on the crate of the base workspace holding the
    /// table named `table_snake_name`, or `None` when the workspace
    /// generates the table itself.
    pub fn base_table_crate(&self, table_snake_name: &str) -> Option<&TomlDependency> {
        self.base_crates.table(table_snake_name)
    }

    #[inline]
    #[must_use]
    /// Returns the dependency on the crate of the base workspace holding the
    /// enum type named `qualified_name`, qualified by its schema, or `None`
    /// when the workspace generates the type itself.
    pub fn base_type_crate(&self, qualified_name: &str) -> Option<&TomlDependency> {
        self.base_crates.enum_type(qualified_name)
    }

    /// Returns the names of the crates of the base workspace, each once and
    /// in order.
    pub(crate) fn base_crate_names(&self) -> BTreeSet<&str> {
        self.base_crates.names()
    }

    #[inline]
    #[must_use]
    /// Returns whether the workspace is written as a single crate named
    /// after it, which holds each table and enum type in its own module.
    pub fn is_single_crate(&self) -> bool {
        self.single_crate
    }

    #[inline]
    #[must_use]
    /// Returns whether the crate holding the enum type named
    /// `qualified_name` holds it in a module named after it, because the
    /// crate is a single crate of this workspace or of its base.
    pub fn is_enum_type_in_module(&self, qualified_name: &str) -> bool {
        self.base_type_crate(qualified_name)
            .map_or(self.single_crate, |dependency| self.is_single_base_crate(dependency.name()))
    }

    #[inline]
    #[must_use]
    /// Returns whether the crate `name` of the base workspace is a single
    /// crate, whose models sit behind its `models` feature.
    pub fn is_single_base_crate(&self, name: &str) -> bool {
        self.base_crates.is_single_crate(name)
    }

    /// Returns the external type ref corresponding to the provided Postgres
    /// name, if any.
    ///
    /// # Arguments
    /// * `postgres_type` - A string slice representing the postgres type.
    #[must_use]
    pub fn external_postgres_type(&self, postgres_type: &str) -> Option<ExternalTypeRef<'_>> {
        for ext_crate in &self.external_crates {
            if let Some(ext_type) = ext_crate.external_postgres_type(postgres_type) {
                return Some(ext_type);
            }
        }
        None
    }

    /// Returns the external type ref corresponding to the provided name, if
    /// any.
    ///
    /// # Arguments
    /// * `ident` - A reference to the type.
    #[must_use]
    pub fn external_type(&self, ident: &Type) -> Option<ExternalTypeRef<'_>> {
        for ext_crate in &self.external_crates {
            if let Some(ext_type) = ext_crate.external_type(ident) {
                return Some(ext_type);
            }
        }
        None
    }

    /// Returns the external function ref corresponding to the provided name, if
    /// any.
    ///
    /// # Arguments
    /// * `name` - A string slice representing the name of the external
    ///   function.
    #[must_use]
    pub fn external_function(&self, name: &str) -> Option<ExternalFunctionRef<'_>> {
        for ext_crate in &self.external_crates {
            if let Some(ext_function) = ext_crate.external_function_ref(name) {
                return Some(ext_function);
            }
        }
        None
    }

    /// Iterates over the external crates in the workspace.
    pub fn external_crates(&self) -> impl Iterator<Item = &ExternalCrate> {
        self.external_crates.iter()
    }

    /// Adds an external crate to the workspace, after the crates already in
    /// it, which keep precedence over it for the postgres types both map.
    pub(crate) fn add_external_crate(&mut self, external_crate: ExternalCrate) {
        self.external_crates.push(external_crate);
    }

    /// Writes the formatting rules for the workspace.
    ///
    /// # Errors
    ///
    /// Returns an `std::io::Error` if writing to the file fails.
    pub fn write_rustfmt(&self) -> std::io::Result<()> {
        use std::io::Write;

        let rustfmt_path = self.path.join("rustfmt.toml");
        let mut buffer = std::fs::File::create(rustfmt_path)?;

        writeln!(buffer, "edition = \"{}\"", self.edition)?;
        writeln!(buffer, "max_width = 100")?;
        writeln!(buffer, "use_small_heuristics = \"Max\"")?;
        writeln!(buffer, "reorder_imports = true")?;
        writeln!(buffer, "group_imports = \"StdExternalCrate\"")?;
        writeln!(buffer, "imports_granularity = \"Crate\"")?;
        writeln!(buffer, "reorder_modules = true")?;
        writeln!(buffer, "wrap_comments = true")?;
        writeln!(buffer, "format_code_in_doc_comments = true")?;
        writeln!(buffer, "comment_width = 80")?;
        writeln!(buffer, "normalize_comments = true")?;
        writeln!(buffer, "normalize_doc_attributes = true")?;
        writeln!(buffer, "force_multiline_blocks = true")?;
        writeln!(buffer, "fn_single_line = false")?;
        writeln!(buffer, "where_single_line = false")?;

        Ok(())
    }
}

/// Returns `text` as a TOML string, quoted and escaped.
pub(crate) fn toml_string(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}
