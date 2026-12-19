//! Submodule defining a builder for the `Workspace` struct.

use std::{collections::HashMap, path::PathBuf};

use crate::structs::{
    BaseCrates, BaseWorkspace, ExternalCrate, Workspace, external_crate::MaximalNumberOfColumns,
};

/// Builder for the `Workspace` struct.
pub struct WorkspaceBuilder {
    /// External crates the caller makes available within the workspace.
    external_crates: Vec<ExternalCrate>,
    /// Crates SynQL ships, made available unless the caller describes a
    /// crate of the same name.
    built_in_crates: Vec<ExternalCrate>,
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

impl Default for WorkspaceBuilder {
    fn default() -> Self {
        Self {
            external_crates: Vec::new(),
            built_in_crates: Vec::new(),
            name: "synql-workspace".to_string(),
            path: PathBuf::from("synql_workspace"),
            crate_base_path: PathBuf::from("."),
            version: (0, 1, 0),
            edition: 2024,
            license: None,
            repository: None,
            crate_tables: HashMap::new(),
            base_crates: BaseCrates::default(),
            single_crate: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, thiserror::Error)]
/// Enumeration of errors that can occur during the building of a
/// `Workspace`.
pub enum WorkspaceBuilderError {
    #[error("The name of the workspace is invalid")]
    /// The name of the workspace is invalid.
    InvalidName,
    #[error("The external crate `{0}` is described twice, differently")]
    /// Two different descriptions of the external crate of this name, which
    /// the workspace TOML would declare twice.
    DuplicateExternalCrate(String),
}

impl WorkspaceBuilder {
    /// Sets the name of the workspace.
    ///
    /// # Arguments
    /// * `name` - The name of the workspace.
    ///
    /// # Errors
    ///
    /// Returns `WorkspaceBuilderError::InvalidName` if the name is empty or
    /// contains spaces.
    pub fn name<S: ToString + ?Sized>(mut self, name: &S) -> Result<Self, WorkspaceBuilderError> {
        let name = name.to_string();
        if name.trim().is_empty() || name.contains(' ') {
            return Err(WorkspaceBuilderError::InvalidName);
        }
        self.name = name;
        Ok(self)
    }

    /// Sets the path where the workspace is being created.
    ///
    /// # Arguments
    /// * `path` - The path where the workspace is being created.
    #[must_use]
    pub fn path(mut self, path: std::path::PathBuf) -> Self {
        self.path = path;
        self
    }

    /// Sets the crate base path inside the workspace where the crates will be
    /// created.
    ///
    /// # Arguments
    ///
    /// * `crate_base_path` - The crate base path inside the workspace.
    #[must_use]
    pub fn crate_base_path(mut self, crate_base_path: std::path::PathBuf) -> Self {
        self.crate_base_path = crate_base_path;
        self
    }

    /// Sets the version of the workspace.
    ///
    /// # Arguments
    /// * `major` - The major version number.
    /// * `minor` - The minor version number.
    /// * `patch` - The patch version number.
    #[must_use]
    pub fn version(mut self, major: u8, minor: u8, patch: u8) -> Self {
        self.version = (major, minor, patch);
        self
    }

    /// Sets the edition of the workspace.
    ///
    /// # Arguments
    /// * `edition` - The Rust edition year (e.g., 2021, 2024).
    #[must_use]
    pub fn edition(mut self, edition: u16) -> Self {
        self.edition = edition;
        self
    }

    /// Sets the SPDX license expression, such as `MIT OR Apache-2.0`, that
    /// every crate of the workspace inherits.
    #[must_use]
    pub fn license(mut self, license: &str) -> Self {
        self.license = Some(license.to_owned());
        self
    }

    /// Sets the URL of the repository every crate of the workspace inherits.
    #[must_use]
    pub fn repository(mut self, repository: &str) -> Self {
        self.repository = Some(repository.to_owned());
        self
    }

    /// Sets the crate of each table grouped with others.
    ///
    /// # Arguments
    /// * `crate_tables` - Maps the snake-cased name of each grouped table to
    ///   the snake-cased name of the table naming its crate.
    #[must_use]
    pub fn crate_tables(mut self, crate_tables: HashMap<String, String>) -> Self {
        self.crate_tables = crate_tables;
        self
    }

    /// Writes the workspace as a single crate named after it, which holds
    /// each table and enum type in its own module.
    #[must_use]
    pub fn single_crate(mut self) -> Self {
        self.single_crate = true;
        self
    }

    /// Sets the base workspace on top of which the workspace is generated,
    /// whose tables and enum types its crates take from the crates of
    /// `base`.
    #[must_use]
    pub fn base(mut self, base: &BaseWorkspace) -> Self {
        self.base_crates = base.crates();
        self
    }

    /// Adds an external crate to the workspace, which replaces the built-in
    /// crate of its name and precedes the built-in crates for the postgres
    /// types both map.
    ///
    /// # Arguments
    /// * `external_crate` - The external crate to add.
    ///
    /// # Errors
    ///
    /// Returns `WorkspaceBuilderError::DuplicateExternalCrate` if the
    /// workspace already holds a different external crate of the same name.
    pub fn external_crate(
        mut self,
        external_crate: ExternalCrate,
    ) -> Result<Self, WorkspaceBuilderError> {
        match self.external_crates.iter().find(|held| held.name() == external_crate.name()) {
            Some(held) if *held == external_crate => {}
            Some(_) => {
                return Err(WorkspaceBuilderError::DuplicateExternalCrate(
                    external_crate.name().to_owned(),
                ));
            }
            None => self.external_crates.push(external_crate),
        }
        Ok(self)
    }

    /// Adds a crate SynQL ships, which replaces the built-in crate of its
    /// name.
    fn built_in_crate(mut self, external_crate: ExternalCrate) -> Self {
        self.built_in_crates.retain(|held| held.name() != external_crate.name());
        self.built_in_crates.push(external_crate);
        self
    }

    /// Adds the `std` external crate to the workspace.
    #[must_use]
    pub fn std(self) -> Self {
        self.built_in_crate(ExternalCrate::std())
    }

    /// Adds the `rosetta_time` external crate to the workspace.
    #[must_use]
    pub fn rosetta_time(self) -> Self {
        self.built_in_crate(ExternalCrate::rosetta_time())
    }

    /// Adds the `serde` external crate to the workspace.
    #[must_use]
    pub fn serde(self) -> Self {
        self.built_in_crate(ExternalCrate::serde())
    }

    /// Adds the `serde_json` external crate to the workspace.
    #[must_use]
    pub fn serde_json(self) -> Self {
        self.built_in_crate(ExternalCrate::serde_json())
    }

    /// Adds the `diesel_builders` external crate to the workspace.
    #[must_use]
    pub fn diesel_builders(self, number_of_columns: MaximalNumberOfColumns) -> Self {
        self.built_in_crate(ExternalCrate::diesel_builders(number_of_columns))
    }

    /// Adds the `rosetta_utc` external crate to the workspace.
    #[must_use]
    pub fn rosetta_utc(self) -> Self {
        self.built_in_crate(ExternalCrate::rosetta_utc())
    }

    /// Adds the `regex` external crate to the workspace.
    #[must_use]
    pub fn regex(self) -> Self {
        self.built_in_crate(ExternalCrate::regex())
    }

    /// Adds the `sql-values` external crate to the workspace.
    #[must_use]
    pub fn sql_values(self) -> Self {
        self.built_in_crate(ExternalCrate::sql_values())
    }

    /// Adds the `validation_errors` external crate to the workspace.
    #[must_use]
    pub fn validation_errors(self) -> Self {
        self.built_in_crate(ExternalCrate::validation_errors())
    }

    /// Adds the core external crate to the workspace.
    #[must_use]
    pub fn core(self) -> Self {
        self.built_in_crate(ExternalCrate::core())
    }

    /// Adds the diesel external crate to the workspace.
    #[must_use]
    pub fn diesel(self, number_of_columns: MaximalNumberOfColumns) -> Self {
        self.built_in_crate(ExternalCrate::diesel(number_of_columns))
    }

    /// Adds the `sqlitegis` external crate, and the `diesel` crate it
    /// extends, to the workspace.
    #[must_use]
    pub fn sqlitegis(self, number_of_columns: MaximalNumberOfColumns) -> Self {
        self.built_in_crate(ExternalCrate::sqlitegis()).diesel(number_of_columns)
    }

    /// Adds the `rosetta_uuid` external crate to the workspace.
    #[must_use]
    pub fn rosetta_uuid(self) -> Self {
        self.built_in_crate(ExternalCrate::rosetta_uuid())
    }

    /// Adds multiple external crates to the workspace, each as
    /// [`external_crate`](Self::external_crate) adds it.
    ///
    /// # Arguments
    /// * `external_crates` - The external crates to add.
    ///
    /// # Errors
    ///
    /// Returns `WorkspaceBuilderError::DuplicateExternalCrate` if two
    /// different external crates share a name.
    pub fn external_crates<I>(mut self, external_crates: I) -> Result<Self, WorkspaceBuilderError>
    where
        I: IntoIterator<Item = ExternalCrate>,
    {
        for external_crate in external_crates {
            self = self.external_crate(external_crate)?;
        }
        Ok(self)
    }
}

impl From<WorkspaceBuilder> for Workspace {
    fn from(builder: WorkspaceBuilder) -> Self {
        let mut built_in_crates = builder.built_in_crates;
        built_in_crates.retain(|built_in| {
            builder
                .external_crates
                .iter()
                .all(|external_crate| external_crate.name() != built_in.name())
        });
        let mut external_crates = builder.external_crates;
        external_crates.append(&mut built_in_crates);
        Workspace {
            external_crates,
            name: builder.name,
            path: builder.path,
            crate_base_path: builder.crate_base_path,
            version: builder.version,
            edition: builder.edition,
            license: builder.license,
            repository: builder.repository,
            crate_tables: builder.crate_tables,
            base_crates: builder.base_crates,
            single_crate: builder.single_crate,
        }
    }
}
