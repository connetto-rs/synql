//! Submodule providing error types used in SynQL.

/// Enum representing errors that can occur in SynQL.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "Column type not found for column `{column_name}` in table `{table_name}` with SQL type `{sql_type}`"
    )]
    /// Unknown column type error.
    ColumnTypeNotFound {
        /// Name of the table where the error occurred.
        table_name: String,
        /// Name of the column whose type was not found.
        column_name: String,
        /// SQL type of the column, normalized as the workspace looks it up.
        sql_type: String,
    },
    #[error(
        "Default `{default}` of column `{column_name}` in table `{table_name}` has no Rust translation"
    )]
    /// A column default with no Rust translation for the type of the column.
    UnsupportedDefault {
        /// Name of the table of the column.
        table_name: String,
        /// Name of the column.
        column_name: String,
        /// SQL expression of the default.
        default: String,
    },
    #[error(
        "Foreign key `{foreign_key}` fixes column `{column_name}` to `{constant}`, which has no value of the column's Rust type"
    )]
    /// An extension key whose generated discriminator fixes a column of the
    /// extended table to a literal with no value of the column's Rust type,
    /// which the builders of the extending tables would have to write.
    UnsupportedDiscriminator {
        /// The foreign key, as its host and referenced columns.
        foreign_key: String,
        /// Name of the column of the extended table.
        column_name: String,
        /// SQL expression the key fixes the column to.
        constant: String,
    },
    #[error(
        "Column `{column_name}` in table `{table_name}` is a TIMESTAMP without time zone, which names no instant. Declare it TIMESTAMPTZ"
    )]
    /// A column of type `TIMESTAMP` without time zone, which synql refuses
    /// because it holds a wall clock reading of an unknown time zone.
    TimestampWithoutTimeZone {
        /// Name of the table of the column.
        table_name: String,
        /// Name of the column.
        column_name: String,
    },
    #[error(
        "Column `{column_name}` of table `{table_name}` takes its value from the database on every insert, while the builder sets the rest of its primary key"
    )]
    /// A column of a primary key that every insert takes from the database,
    /// as a generated column or one a `BEFORE INSERT` trigger overwrites,
    /// while the builder sets the other key columns. A column generated as a
    /// literal its Rust type can hold is accepted, since the builder knows
    /// that value before the insert.
    FilledKeyColumn {
        /// Name of the table of the column.
        table_name: String,
        /// Name of the column the database fills.
        column_name: String,
    },
    #[error(
        "Column `{column_name}` in table `{table_name}` is a TIME WITH TIME ZONE, an offset without a date that cannot follow daylight saving. Declare it TIME or TIMESTAMPTZ"
    )]
    /// A column of type `TIME WITH TIME ZONE`, which synql refuses because
    /// its offset, lacking a date, cannot follow daylight saving.
    TimeWithTimeZone {
        /// Name of the table of the column.
        table_name: String,
        /// Name of the column.
        column_name: String,
    },
    #[error("The {first} and the {second} would both be the Rust crate `{crate_ident}`")]
    /// Two crates of the workspace whose names fold to the same Rust crate
    /// name, as the crates of the enum types `"Mood"` and `mood`, the crate
    /// of the table `notes` and a member named after it, or a sink crate and
    /// an external crate of one name.
    CrateNameClash {
        /// What the crate claimed first holds or where it comes from.
        first: String,
        /// What the crate claimed second holds or where it comes from.
        second: String,
        /// The Rust crate name both crates would have.
        crate_ident: String,
    },
    #[error("The {first} and the {second} would both sit at `{path}`")]
    /// A member at the directory of a generated crate or of another member,
    /// whose manifest the generation would overwrite or list twice.
    CratePathClash {
        /// What the crate claimed first holds or where it comes from.
        first: String,
        /// The member claimed second.
        second: String,
        /// The directory of the member, relative to the workspace.
        path: String,
    },
    #[error(
        "The {first} and the {second} would both generate the module `{module_ident}` of the single crate"
    )]
    /// Two modules of a single crate that would share their name, as the
    /// modules of the enum types `"Mood"` and `mood`, or the module of the
    /// enum type `mood` and the module `public_mood` of the table
    /// `public_mood`.
    ModuleNameClash {
        /// The table or enum type generated first.
        first: String,
        /// The table or enum type generated second.
        second: String,
        /// The name of the module both would generate.
        module_ident: String,
    },
    #[error("Table `{table_name}` would generate `{name}` both as {first} and as {second}")]
    /// A name the key of a table, or a foreign key of it onto a key, would
    /// take while another item already takes it, as the key getter `key` of
    /// a table holding a column named `key`, or the key struct `ParentKey`
    /// of `parents` beside the model of a table named `parent_keys`.
    KeyNameClash {
        /// Name of the table generating the name.
        table_name: String,
        /// The name both items would take.
        name: String,
        /// The item already taking the name.
        first: String,
        /// The key item that would take it too.
        second: String,
    },
    #[error("The description covers {described} workspaces, but {given} SQL texts were given")]
    /// A number of SQL texts other than one for the described workspace and
    /// one for each of its bases.
    DescribedSqlCount {
        /// How many workspaces the description covers, its bases included.
        described: usize,
        /// How many SQL texts were given.
        given: usize,
    },
    #[error("A workspace written as a single crate has no sink crate")]
    /// A sink crate or a DAG sink crate prefix set together with
    /// [`SynQLBuilder::single_crate`](crate::structs::SynQLBuilder::single_crate),
    /// whose crate already holds the whole workspace.
    SinkCrateInSingleCrate,
    #[error("Function definition not found for function `{function_name}`")]
    /// Function definition not found error.
    FunctionNotFound {
        /// Name of the function whose definition was not found.
        function_name: String,
    },
    #[error("Database contains more than {0} columns, which is unsupported")]
    /// Error indicating the database has more columns than supported.
    TooManyColumns(usize),
    #[error(transparent)]
    /// The workspace cannot be built, for instance because two different
    /// external crates share a name.
    Workspace(#[from] crate::structs::WorkspaceBuilderError),
    #[error("I/O error: {0}")]
    /// I/O error.
    IO(#[from] std::io::Error),
    #[error("Invalid TOML dependency: {0}")]
    /// Invalid TOML dependency error.
    InvalidTomlDependency(String),
    #[error("Workspace member `{0}` has no path")]
    /// A workspace member was declared without a path.
    WorkspaceMemberWithoutPath(String),
    #[error("The manifest `{}` of a workspace member does not parse: {source}", path.display())]
    /// The manifest of a workspace member is not valid TOML.
    UnparsableMemberManifest {
        /// Path of the member manifest.
        path: std::path::PathBuf,
        /// The parse error.
        source: toml::de::Error,
    },
    #[error("The workspace manifest `{}` cannot be extended: {defect}", path.display())]
    /// The workspace manifest which
    /// [`SynQLBuilder::extend_workspace_toml`](crate::structs::SynQLBuilder::extend_workspace_toml)
    /// extends is missing or holds an item the extension cannot extend.
    UnextendableWorkspaceManifest {
        /// Path of the workspace manifest.
        path: std::path::PathBuf,
        /// What makes the manifest unextendable.
        #[source]
        defect: WorkspaceManifestDefect,
    },
    #[error("Schema lookup failed: {0}")]
    /// A schema object could not be resolved in the database.
    Lookup(#[from] sql_traits::errors::LookupError),
    #[error("Schema analysis failed: {0}")]
    /// The schema could not be analysed, for instance ordered into a DAG.
    Schema(#[from] sql_traits::errors::Error),
    #[error("Table grouping failed: {0}")]
    /// The tables could not be grouped into crates, for instance because the
    /// modularity resolution is invalid.
    Grouping(#[from] geometric_traits::traits::ModularityError),
    #[error("Check constraint `{check}` cannot be translated: unsupported {reason}")]
    /// A check constraint uses SQL that has no Rust translation.
    UnsupportedCheckConstraint {
        /// SQL expression of the check constraint.
        check: String,
        /// The construct that has no translation.
        reason: UnsupportedCheck,
    },
    #[error("Code generated for `{}` does not parse as a Rust file: {source}", path.display())]
    /// The code generated for a file, items returned by callbacks included,
    /// does not parse as a Rust file.
    UnparsableCode {
        /// Path of the file the code was generated for.
        path: std::path::PathBuf,
        /// The parse error.
        source: syn::Error,
    },
    #[error("Code generated for `{}` cannot be formatted by `rustfmt`: {reason}", path.display())]
    /// `rustfmt`, which
    /// [`SynQLBuilder::format_code`](crate::structs::SynQLBuilder::format_code)
    /// lays the generated code out with, cannot be run or refuses the code.
    Rustfmt {
        /// Path of the file the code was generated for.
        path: std::path::PathBuf,
        /// Why `rustfmt` cannot be run, or what it reports.
        reason: String,
    },
    #[error("The base workspace description does not parse: {0}")]
    /// A base workspace description that is not the TOML synql writes.
    InvalidBaseDescription(#[from] toml::de::Error),
    #[error(
        "Table `{0}` of the base workspace is missing from the schema, which must apply the base SQL first"
    )]
    /// A table of the base workspace that the schema does not hold, because
    /// the schema was not parsed on top of the base SQL.
    MissingBaseTable(String),
    #[error(
        "Type `{0}` of the base workspace is missing from the schema, which must apply the base SQL first"
    )]
    /// An enum type of the base workspace that the schema does not hold,
    /// because the schema was not parsed on top of the base SQL.
    MissingBaseType(String),
    #[error(
        "Table `{base_table}` of the base workspace depends on table `{generated_table}`, which its crate cannot reach"
    )]
    /// A table of the base workspace altered to depend on a table generated
    /// on top of it, which the published base crate does not know.
    BaseTableDependsOnGeneratedTable {
        /// The table of the base workspace.
        base_table: String,
        /// The table generated on top of the base workspace.
        generated_table: String,
    },
}

/// What keeps a workspace manifest from being extended by
/// [`SynQLBuilder::extend_workspace_toml`](crate::structs::SynQLBuilder::extend_workspace_toml).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceManifestDefect {
    /// The manifest does not exist.
    #[error("it does not exist")]
    Missing,
    /// The manifest is not valid TOML.
    #[error("it does not parse: {0}")]
    Unparsable(#[from] toml_edit::TomlError),
    /// The manifest has no `[workspace]` table.
    #[error("it declares no `[workspace]` table")]
    NoWorkspace,
    /// `workspace.members` is something other than an array.
    #[error("`workspace.members` is not an array")]
    MembersNotArray,
    /// `workspace.dependencies` is something other than a table.
    #[error("`workspace.dependencies` is not a table")]
    DependenciesNotTable,
    /// A workspace dependency is neither a table nor a version string.
    #[error("`workspace.dependencies.{0}` is neither a table nor a version")]
    DependencyNotTableOrVersion(String),
    /// The features of a workspace dependency are something other than an
    /// array.
    #[error("`workspace.dependencies.{0}.features` is not an array")]
    FeaturesNotArray(String),
    /// `patch` or `patch.crates-io` is something other than a table.
    #[error("`patch.crates-io` is not a table")]
    CratesIoPatchNotTable,
}

/// SQL constructs of a check constraint that have no Rust translation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UnsupportedCheck {
    /// An expression kind the translator does not handle.
    #[error("expression `{0}`")]
    Expression(String),
    /// A binary operator applied to operands it cannot combine.
    #[error("operator `{0}`")]
    Operator(String),
    /// A cast spelled with something other than `::`, or one the generated
    /// code cannot apply.
    #[error("cast `{0}`")]
    Cast(String),
    /// A number with no typed operand to take its type from.
    #[error("untyped number `{0}`")]
    UntypedNumber(String),
    /// Operands of different Rust types.
    #[error("comparison of `{left}` with `{right}`")]
    MixedTypes {
        /// The left operand.
        left: String,
        /// The right operand.
        right: String,
    },
    /// A column whose SQL type has no Rust type.
    #[error("type of column `{0}`")]
    ColumnType(String),
    /// A function with no Rust implementation registered.
    #[error("function `{0}` without a Rust implementation")]
    UnmappedFunction(String),
    /// A function argument whose SQL type has no Rust type.
    #[error("argument {index} of function `{function}`")]
    FunctionArgumentType {
        /// The function.
        function: String,
        /// Zero-based position of the argument.
        index: usize,
    },
    /// A function call clause or argument form other than plain positional
    /// arguments.
    #[error("function call `{0}`")]
    FunctionCall(String),
    /// An interval whose length depends on the calendar or the time zone, or
    /// whose spelling the translator does not read as PostgreSQL does.
    #[error("interval `{0}`")]
    Interval(String),
    /// A NaN literal, which PostgreSQL orders above every other float and
    /// equal to itself while Rust leaves it unordered.
    #[error("NaN literal `{0}`")]
    NotANumber(String),
}
