//! Submodule defining and implementing the `ColumnSyn` trait, which provide
//! methods to facilitate the rust code generation starting from a SQL column
//! representation, building on top of the
//! [`ColumnLike`] trait.

use heck::{ToSnakeCase, ToUpperCamelCase};
use quote::{ToTokens, quote};
use sql_relations::traits::{
    HorizontalSameAsColumnLike, HorizontalSameAsForeignKeyLike, TriangularSameAsColumnLike,
    TriangularSameAsForeignKeyLike, VerticalSameAsColumnLike,
};
use sql_traits::{
    errors::LookupError,
    traits::{CheckConstraintLike, ColumnLike, DataTypeLike, ForeignKeyLike, TableLike},
};
use sqlparser::ast::{Expr, FunctionArguments, Value, ValueWithSpan};
use syn::Ident;

use crate::{
    structs::{ExternalTypeRef, Workspace},
    traits::{CheckConstraintSynLike, TableSynLike},
    utils::{is_reserved_diesel_keyword, is_reserved_rust_word},
};

/// Returns whether `expr` is the NULL literal, through any parentheses and
/// casts around it, as in `(NULL)` and `NULL::integer`.
fn is_null_literal(expr: &Expr) -> bool {
    match expr {
        Expr::Nested(inner) | Expr::Cast { expr: inner, .. } => is_null_literal(inner),
        Expr::Value(ValueWithSpan { value: Value::Null, .. }) => true,
        _ => false,
    }
}

/// Returns the string a literal spells, through any parentheses and casts
/// around it, as `'active'::membership_state` spells `active`.
fn string_literal(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Nested(inner) | Expr::Cast { expr: inner, .. } => string_literal(inner),
        Expr::Value(ValueWithSpan { value: Value::SingleQuotedString(string), .. }) => Some(string),
        _ => None,
    }
}

/// Returns `expr` without the parentheses and casts around it, as
/// `(-1)::smallint` is `-1`.
fn without_casts(expr: &Expr) -> &Expr {
    match expr {
        Expr::Nested(inner) | Expr::Cast { expr: inner, .. } => without_casts(inner),
        _ => expr,
    }
}

/// PostgreSQL's spellings of the start time of the current transaction, read
/// in any case.
const CURRENT_TIMESTAMP: [&str; 3] = ["now", "transaction_timestamp", "current_timestamp"];

/// Returns whether `expr` calls one of the `functions`, in any case and
/// without arguments, through any parentheses around it.
fn is_argumentless_call(expr: &Expr, functions: &[&str]) -> bool {
    match expr {
        Expr::Nested(inner) => is_argumentless_call(inner, functions),
        Expr::Function(function) => {
            let argumentless = matches!(&function.args, FunctionArguments::None)
                || matches!(&function.args, FunctionArguments::List(list) if list.args.is_empty());
            let name = function.name.to_string();
            argumentless && functions.iter().any(|candidate| name.eq_ignore_ascii_case(candidate))
        }
        _ => false,
    }
}

/// Trait implemented by types that represent SQL columns and can be used to
/// generate Rust code for them.
pub trait ColumnSynLike: ColumnLike {
    /// Returns whether this column belongs to a primary key the database
    /// assigns in full, as
    /// [`has_database_assigned_primary_key`](TableSynLike::has_database_assigned_primary_key)
    /// describes it.
    ///
    /// # Errors
    ///
    /// Returns a [`LookupError`] when the primary key or the columns the
    /// table's triggers fill cannot be resolved.
    fn is_database_assigned_key(&self, database: &Self::DB) -> Result<bool, LookupError> {
        Ok(self.is_primary_key(database)?
            && self.table(database).has_database_assigned_primary_key(database)?)
    }

    /// Returns the uppercased acronym of this column.
    ///
    /// # Example
    ///
    /// ```rust
    /// #  fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// use sql_traits::prelude::*;
    /// use sqlparser::dialect::GenericDialect;
    /// use synql::prelude::*;
    /// let db = ParserDB::parse::<GenericDialect>("CREATE TABLE my_table (my_column INT);")?;
    /// let table =
    ///     db.table_by_target(TargetName::new("my_table", false), IdentifierCase::AsWritten)?.unwrap();
    /// let column = table.column("my_column", &db, IdentifierCase::AsWritten)?.unwrap();
    /// assert_eq!(column.column_acronym(), "MC");
    /// # Ok(())
    /// # }
    /// ```
    fn column_acronym(&self) -> String {
        let snake_name = self.column_snake_name();
        snake_name
            .split('_')
            .filter_map(|part| part.chars().next())
            .collect::<String>()
            .to_uppercase()
    }

    /// Returns the uppercased acronym ident of this column.
    fn column_acronym_generic(&self) -> syn::GenericParam {
        syn::GenericParam::Type(syn::TypeParam::from(Ident::new(
            &self.column_acronym(),
            proc_macro2::Span::call_site(),
        )))
    }

    /// Returns the snake-cased name of this column.
    ///
    /// # Example
    ///
    /// ```rust
    /// #  fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// use sql_traits::prelude::*;
    /// use sqlparser::dialect::GenericDialect;
    /// use synql::prelude::*;
    ///
    /// let db = ParserDB::parse::<GenericDialect>("CREATE TABLE my_table (_my__column INT);")?;
    /// let table =
    ///     db.table_by_target(TargetName::new("my_table", false), IdentifierCase::AsWritten)?.unwrap();
    /// let column = table.column("_my__column", &db, IdentifierCase::AsWritten)?.unwrap();
    /// assert_eq!(column.column_snake_name(), "my_column");
    /// # Ok(())
    /// # }
    /// ```
    fn column_snake_name(&self) -> String {
        self.column_name().to_snake_case()
    }

    /// Returns whether the column name is snake case.
    ///
    /// # Example
    ///
    /// ```rust
    /// #  fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// use sql_traits::prelude::*;
    /// use sqlparser::dialect::GenericDialect;
    /// use synql::prelude::*;
    /// let db =
    ///     ParserDB::parse::<GenericDialect>("CREATE TABLE my_table (my_column INT, MyColumn INT);")?;
    /// let table =
    ///     db.table_by_target(TargetName::new("my_table", false), IdentifierCase::AsWritten)?.unwrap();
    /// let column1 = table.column("my_column", &db, IdentifierCase::AsWritten)?.unwrap();
    /// let column2 = table.column("MyColumn", &db, IdentifierCase::AsWritten)?.unwrap();
    /// assert!(column1.has_snake_case_column_name());
    /// assert!(!column2.has_snake_case_column_name());
    /// # Ok(())
    /// # }
    /// ```
    fn has_snake_case_column_name(&self) -> bool {
        self.column_snake_name() == self.column_name()
    }

    /// Returns the snake-cased ident of this column.
    ///
    /// # Example
    ///
    /// ```rust
    /// #  fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// use sql_traits::prelude::*;
    /// use sqlparser::dialect::GenericDialect;
    /// use synql::prelude::*;
    ///
    /// let db = ParserDB::parse::<GenericDialect>("CREATE TABLE my_table (type INT);")?;
    /// let table =
    ///     db.table_by_target(TargetName::new("my_table", false), IdentifierCase::AsWritten)?.unwrap();
    /// let column = table.column("type", &db, IdentifierCase::AsWritten)?.unwrap();
    /// assert_eq!(column.column_snake_ident().to_string(), "r#type");
    /// # Ok(())
    /// # }
    /// ```
    fn column_snake_ident(&self) -> Ident {
        let snake_name = self.column_snake_name();
        if is_reserved_rust_word(&snake_name) {
            Ident::new_raw(&snake_name, proc_macro2::Span::call_site())
        } else {
            Ident::new(&snake_name, proc_macro2::Span::call_site())
        }
    }

    /// Returns the camel-cased name of this column.
    ///
    /// # Example
    ///
    /// ```rust
    /// #  fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// use sql_traits::prelude::*;
    /// use sqlparser::dialect::GenericDialect;
    /// use synql::prelude::*;
    ///
    /// let db = ParserDB::parse::<GenericDialect>("CREATE TABLE my_table (my_column INT);")?;
    /// let table =
    ///     db.table_by_target(TargetName::new("my_table", false), IdentifierCase::AsWritten)?.unwrap();
    /// let column = table.column("my_column", &db, IdentifierCase::AsWritten)?.unwrap();
    /// assert_eq!(column.column_camel_name(), "MyColumn");
    /// # Ok(())
    /// # }
    /// ```
    fn column_camel_name(&self) -> String {
        self.column_name().to_upper_camel_case()
    }

    /// Returns the camel-cased ident of this column.
    ///
    /// # Example
    ///
    /// ```rust
    /// #  fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// use sql_traits::prelude::*;
    /// use sqlparser::dialect::GenericDialect;
    /// use synql::prelude::*;
    /// let db = ParserDB::parse::<GenericDialect>("CREATE TABLE my_table (struct INT);")?;
    /// let table =
    ///     db.table_by_target(TargetName::new("my_table", false), IdentifierCase::AsWritten)?.unwrap();
    /// let column = table.column("struct", &db, IdentifierCase::AsWritten)?.unwrap();
    /// assert_eq!(column.column_camel_ident().to_string(), "Struct");
    /// # Ok(())
    /// # }
    /// ```
    fn column_camel_ident(&self) -> Ident {
        Ident::new(&self.column_camel_name(), proc_macro2::Span::call_site())
    }

    /// Returns the type ref curresponding to the postgres type of this column.
    ///
    /// # Arguments
    ///
    /// * `workspace` - The workspace where the column is defined.
    fn external_postgres_type<'workspace>(
        &self,
        workspace: &'workspace Workspace,
        database: &Self::DB,
    ) -> Option<ExternalTypeRef<'workspace>> {
        workspace.external_postgres_type(&self.data_type(database).normalized_name(database))
    }

    /// Returns whether the column type supports the `Copy` trait in Rust.
    ///
    /// # Arguments
    ///
    /// * `database` - The database connection to use to query the column type.
    /// * `workspace` - The workspace where the column is defined.
    fn supports_copy(&self, database: &Self::DB, workspace: &Workspace) -> bool {
        match self.external_postgres_type(workspace, database) {
            Some(external_type) => external_type.supports_copy(),
            None => false,
        }
    }

    /// Returns whether the column type supports the given core trait in Rust.
    ///
    /// # Arguments
    ///
    /// * `core_trait` - The core trait to check support for.
    /// * `database` - The database connection to use to query the column type.
    fn supports(
        &self,
        core_trait: crate::structs::Trait,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> bool {
        match self.external_postgres_type(workspace, database) {
            Some(external_type) => external_type.supports_trait(core_trait),
            None => false,
        }
    }

    /// Generates the vertical same-as decorators for this column.
    ///
    /// # Errors
    ///
    /// Returns a [`LookupError`] when the vertical same-as columns cannot be
    /// resolved.
    fn generate_vertical_same_as_decorators(
        &self,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> Result<Vec<proc_macro2::TokenStream>, LookupError> {
        let mut vertical_same_as_decorators = vec![];
        for same_as in self.dominant_vertical_same_as_columns(database)? {
            let parent_table = same_as.table(database);
            let parent_table_ident = parent_table.table_snake_ident();
            let parent_column_ident = same_as.column_snake_ident();
            let parent_table_crate = parent_table.crate_ident(workspace);
            vertical_same_as_decorators.push(quote! {
                #[same_as(#parent_table_crate::#parent_table_ident::#parent_column_ident)]
            });
        }
        Ok(vertical_same_as_decorators)
    }

    /// Generates the horizontal same-as decorators for this column.
    ///
    /// # Errors
    ///
    /// Returns a [`LookupError`] when the horizontal same-as foreign keys or
    /// their tables and columns cannot be resolved.
    fn generate_horizontal_same_as_decorators(
        &self,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> Result<Vec<proc_macro2::TokenStream>, LookupError> {
        // Several composite keys sharing a key column mirror the same columns,
        // and one attribute lists every key tying this column to a referenced
        // column.
        let mut same_as_columns: Vec<(_, Vec<_>)> = Vec::new();
        for same_as in self.horizontal_same_as_foreign_keys(database)? {
            if !same_as.is_horizontal_same_as_of_triangular(database)? {
                continue;
            }
            let Some((key, pairs)) = same_as.horizontal_same_as_column_pairs(database)? else {
                continue;
            };
            // The key carries the mandatory or discretionary decorator instead.
            let Some((_, referenced_column)) =
                pairs.into_iter().find(|(host_column, _)| host_column == &self.borrow())
            else {
                continue;
            };
            match same_as_columns.iter_mut().find(|(column, _)| *column == referenced_column) {
                Some((_, keys)) if keys.contains(&key) => {}
                Some((_, keys)) => keys.push(key),
                None => same_as_columns.push((referenced_column, vec![key])),
            }
        }
        Ok(same_as_columns
            .into_iter()
            .map(|(referenced_column, keys)| {
                let satellite_table = referenced_column.table(database);
                let satellite_table_ident = satellite_table.table_snake_ident();
                let satellite_table_crate = satellite_table.crate_ident(workspace);
                let referenced_column_ident = referenced_column.column_snake_ident();
                let keys = if let [key] = keys.as_slice() {
                    key.column_snake_ident().into_token_stream()
                } else {
                    let key_idents = keys.into_iter().map(ColumnSynLike::column_snake_ident);
                    quote! { (#(#key_idents),*) }
                };
                quote! {
                    #[same_as(#satellite_table_crate::#satellite_table_ident::#referenced_column_ident, #keys)]
                }
            })
            .collect())
    }

    /// Generates the triangular same-as decorators for this column.
    ///
    /// # Errors
    ///
    /// Returns a [`LookupError`] when the triangular same-as foreign keys or
    /// their tables cannot be resolved.
    fn generate_triangular_same_as_decorators(
        &self,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> Result<Vec<proc_macro2::TokenStream>, LookupError> {
        let mut triangular_same_as_decorators = vec![];
        for foreign_key in self.triangular_same_as_foreign_keys(database)? {
            let Some(triangular) = foreign_key.triangular_same_as(database)? else {
                continue;
            };

            let referenced_table = foreign_key.referenced_table(database)?;
            let referenced_table_ident = referenced_table.table_snake_ident();
            let referenced_table_crate = referenced_table.crate_ident(workspace);
            let referenced_table_path = quote! { #referenced_table_crate::#referenced_table_ident };

            triangular_same_as_decorators.push(if triangular.is_mandatory() {
                quote! {
                    #[mandatory(#referenced_table_path)]
                }
            } else {
                quote! {
                    #[discretionary(#referenced_table_path)]
                }
            });
        }
        Ok(triangular_same_as_decorators)
    }

    /// Generates the default decorator for this column.
    ///
    /// A column without a SQL default, or whose default is `NULL`, and a key
    /// the database assigns get none. A column the builder must hold a value
    /// for, a primary key column or one a `mandatory` or `discretionary`
    /// decorator ties to another builder, gets
    /// `#[table_model(default = ...)]` with [the Rust value of its
    /// default](Self::default_value). Every other column gets
    /// `#[table_model(database_default)]`, so an insert whose caller never
    /// sets it leaves the column out and the database applies its default.
    ///
    /// # Arguments
    ///
    /// * `workspace` - The workspace where the column is defined.
    /// * `database` - The database connection to use to query the column type.
    ///
    /// # Errors
    ///
    /// * Returns the errors of [`default_value`](Self::default_value) for a
    ///   column getting `#[table_model(default = ...)]`, and a lookup error
    ///   when its keys cannot be resolved.
    ///
    /// # Panics
    ///
    /// * Panics if the default of a primary key column, or of a column tied to
    ///   another builder, cannot be casted to the corresponding Rust type.
    fn generate_default_decorator(
        &self,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> Result<proc_macro2::TokenStream, crate::Error> {
        if self.is_database_assigned_key(database)?
            || self.default_expression().is_none_or(is_null_literal)
        {
            return Ok(quote! {});
        }
        if !self.is_primary_key(database)?
            && self.generate_triangular_same_as_decorators(workspace, database)?.is_empty()
        {
            return Ok(quote! {
                #[table_model(database_default)]
            });
        }
        Ok(self.default_value(workspace, database)?.map_or_else(
            proc_macro2::TokenStream::new,
            |default_value| quote! { #[table_model(default = #default_value)] },
        ))
    }

    /// Returns the value of the Rust type of this column that its SQL
    /// default spells, or `None` when the column has no default or its
    /// default is `NULL`.
    ///
    /// # Arguments
    ///
    /// * `workspace` - The workspace where the column is defined.
    /// * `database` - The database connection to use to query the column type.
    ///
    /// # Errors
    ///
    /// * Returns `crate::Error::ColumnTypeNotFound` if the column type cannot
    ///   be found.
    /// * Returns `crate::Error::UnsupportedDefault` if the default of an enum
    ///   column is no label of the enum.
    ///
    /// # Panics
    ///
    /// * Panics if the default value cannot be casted to the corresponding Rust
    ///   type.
    fn default_value(
        &self,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> Result<Option<proc_macro2::TokenStream>, crate::Error> {
        let Some(default_expression) =
            self.default_expression().filter(|expression| !is_null_literal(expression))
        else {
            return Ok(None);
        };
        let default_value = default_expression.to_string();
        let Some(external_postgres_type) = self.external_postgres_type(workspace, database) else {
            return Err(crate::Error::ColumnTypeNotFound {
                table_name: self.table(database).table_name().to_string(),
                column_name: self.column_name().to_string(),
                sql_type: self.data_type(database).name(database).into_owned(),
            });
        };

        let rust_type = external_postgres_type.rust_type().to_token_stream().to_string();
        let casted_default_value = match default_value.as_str() {
            _ if external_postgres_type.is_enum() => {
                string_literal(default_expression)
                    .and_then(|label| external_postgres_type.cast(label).ok())
                    .ok_or_else(|| {
                        crate::Error::UnsupportedDefault {
                            table_name: self.table(database).table_name().to_string(),
                            column_name: self.column_name().to_string(),
                            default: default_expression.to_string(),
                        }
                    })?
            }
            candidate if external_postgres_type.is_string() => {
                let stripped_value =
                    candidate.trim_end_matches("::character varying").trim_matches('\'');
                quote! { #stripped_value }
            }
            "gen_random_uuid()" | "uuidv4()" if external_postgres_type.is_uuid() => {
                quote! { ::uuid::Uuid::new_v4() }
            }
            "gen_random_uuid()" | "uuidv4()" if external_postgres_type.is_rosetta_uuid() => {
                quote! { ::rosetta_uuid::Uuid::new_v4() }
            }
            "uuidv7()" if external_postgres_type.is_rosetta_uuid() => {
                quote! {
                    ::rosetta_uuid::Uuid::utc_v7()
                }
            }
            _ if is_argumentless_call(default_expression, &CURRENT_TIMESTAMP)
                && external_postgres_type.crate_name() == "rosetta-utc" =>
            {
                quote! { ::rosetta_utc::TimestampUTC::now() }
            }
            _ if is_argumentless_call(default_expression, &["current_date"])
                && rust_type == ":: rosetta_time :: Date" =>
            {
                quote! { ::rosetta_time::Date::today_utc() }
            }
            _ if is_argumentless_call(default_expression, &["localtime"])
                && rust_type == ":: rosetta_time :: Time" =>
            {
                quote! { ::rosetta_time::Time::now_utc() }
            }
            _ => {
                let Some(casted_default_value) =
                    self.constant_value(default_expression, workspace, database)
                else {
                    unimplemented!(
                        "Default value `{}` for column `{}` in table `{}` with SQL type `{}` cannot be casted to the corresponding Rust type `{}` from crate `{}`. Please implement the `cast` method for the `ExternalTypeRef` corresponding to this SQL type.",
                        default_value,
                        self.column_name(),
                        self.table(database).table_name(),
                        self.data_type(database).name(database),
                        rust_type,
                        external_postgres_type.crate_name(),
                    );
                };
                casted_default_value
            }
        };

        Ok(Some(casted_default_value))
    }

    /// Returns the value of the Rust type of this column that the SQL literal
    /// `constant` spells, as `'ownable'::resource_kind` spells
    /// `ResourceKind::Ownable`, or `None` when the type has no such value.
    ///
    /// # Arguments
    ///
    /// * `constant` - The literal, under any parentheses and casts.
    /// * `workspace` - The workspace where the column is defined.
    /// * `database` - The database where the column is defined.
    fn constant_value(
        &self,
        constant: &Expr,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> Option<proc_macro2::TokenStream> {
        let external_postgres_type = self.external_postgres_type(workspace, database)?;
        let spelling = string_literal(constant)
            .map_or_else(|| without_casts(constant).to_string(), ToOwned::to_owned);
        external_postgres_type.cast(&spelling).ok()
    }

    /// Returns whether a non-tautological check constraint of this column
    /// involves this column alone.
    ///
    /// # Errors
    ///
    /// Returns an error if the check constraints cannot be resolved.
    fn has_single_column_check_constraints(
        &self,
        database: &Self::DB,
    ) -> Result<bool, crate::Error> {
        for check_constraint in self.non_tautological_check_constraints(database)? {
            if check_constraint.number_of_columns(database)? <= 1 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Generates the context-less validations for this column.
    ///
    /// # Errors
    ///
    /// Returns an error if validation generation fails.
    fn generate_context_less_validations(
        &self,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> Result<Vec<proc_macro2::TokenStream>, crate::Error> {
        let mut validations = vec![];
        for check_constraint in self.non_tautological_check_constraints(database)? {
            if check_constraint.number_of_columns(database)? > 1 {
                continue;
            }
            validations.push(check_constraint.to_syn(database, workspace, &[self.borrow()])?);
        }
        Ok(validations)
    }

    /// Generates the validation impl for this column.
    ///
    /// # Arguments
    ///
    /// * `workspace` - The workspace where the column is defined.
    /// * `database` - The database connection to use to query the column type.
    ///
    /// # Errors
    fn generate_validation_impl(
        &self,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> Result<proc_macro2::TokenStream, crate::Error> {
        let table_ident = self.table(database).table_snake_ident();
        let column_ident = self.column_snake_ident();
        let external_postgres_type =
            self.external_postgres_type(workspace, database).ok_or_else(|| {
                crate::Error::ColumnTypeNotFound {
                    table_name: self.table(database).table_name().to_string(),
                    column_name: self.column_name().to_string(),
                    sql_type: self.data_type(database).name(database).into_owned(),
                }
            })?;
        let rust_type = external_postgres_type.rust_type();

        let context_less_validations =
            self.generate_context_less_validations(workspace, database)?;

        let context_less_validation = if context_less_validations.is_empty() {
            None
        } else {
            Some(quote! {
                #[inline]
                fn validate_column(#column_ident: &#rust_type) -> Result<(), Self::Error> {
                    use diesel::Column;
                    #(#context_less_validations)*
                    Ok(())
                }
            })
        };

        Ok(quote! {
            impl ::diesel_builders::ValidateColumn<#table_ident::#column_ident>
                for <#table_ident::table as ::diesel_builders::TableExt>::NewValues
            {
                type Error = ::validation_errors::ValidationError;

                #context_less_validation
            }
        })
    }

    /// Returns the ident of the field of the table model holding this column,
    /// which is also the ident of its Diesel column. A column named after a
    /// reserved Diesel keyword, as `columns`, gets a `__` prefix.
    fn model_field_ident(&self) -> Ident {
        if is_reserved_diesel_keyword(self.column_name()) {
            Ident::new(&format!("__{}", self.column_snake_name()), proc_macro2::Span::call_site())
        } else {
            self.column_snake_ident()
        }
    }

    /// Returns the Rust type of the field of the table model holding this
    /// column, an `Option` when the column is nullable.
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::ColumnTypeNotFound`] when the SQL type of the
    /// column has no Rust type, and a lookup error when its nullability
    /// cannot be resolved.
    fn rust_type(
        &self,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> Result<syn::Type, crate::Error> {
        let external_postgres_type =
            self.external_postgres_type(workspace, database).ok_or_else(|| {
                crate::Error::ColumnTypeNotFound {
                    table_name: self.table(database).table_name().to_string(),
                    column_name: self.column_name().to_string(),
                    sql_type: self.data_type(database).name(database).into_owned(),
                }
            })?;
        let rust_type = external_postgres_type.rust_type();
        Ok(if self.is_nullable(database)? {
            syn::parse_quote!(Option<#rust_type>)
        } else {
            rust_type.clone()
        })
    }

    /// Generates the struct field tokens for this column.
    ///
    /// # Errors
    ///
    /// Returns an error if struct field generation fails.
    fn generate_struct_field(
        &self,
        workspace: &Workspace,
        database: &Self::DB,
    ) -> Result<proc_macro2::TokenStream, crate::Error> {
        let column_name = self.column_name();
        let table = self.table(database);
        let column_ident = self.model_field_ident();
        let sql_name_decorator = is_reserved_diesel_keyword(column_name)
            .then(|| quote! {#[table_model(sql_name = #column_name)]});

        let rust_type = self.rust_type(workspace, database)?;
        let documentation = self.column_doc(database)?.map(|doc| quote! { #[doc = #doc] });
        let mut sql_type_decorator = None;
        if let Some(external_postgres_type) = self.external_postgres_type(workspace, database)
            && !["std", "core"].contains(&external_postgres_type.crate_name())
        {
            let diesel_type = external_postgres_type.diesel_type();
            sql_type_decorator = Some(quote! {
                #[diesel(sql_type = #diesel_type)]
            });
        }

        // `surrogate_key` on the table already covers a key the database
        // assigns in full. A column generated as a constant holds a value
        // known before the insert, so the builder still knows the whole key.
        if self.is_filled_on_insert(database)? && !self.is_database_assigned_key(database)? {
            let generated_value = if self.is_primary_key(database)? {
                let Some(value) = self
                    .generated_constant()
                    .and_then(|constant| self.constant_value(constant, workspace, database))
                else {
                    return Err(crate::Error::FilledKeyColumn {
                        table_name: table.table_name().to_string(),
                        column_name: column_name.to_string(),
                    });
                };
                Some(quote! { = #value })
            } else {
                None
            };
            return Ok(quote! {
                #documentation
                #[table_model(generated #generated_value)]
                #sql_type_decorator
                #sql_name_decorator
                #column_ident: #rust_type
            });
        }

        // If the column has vertical same-as constraint, we add the
        // ` #[same_as(parent::parent_column)]` decorators
        let vertical_same_as_decorators =
            self.generate_vertical_same_as_decorators(workspace, database)?;

        // If the column has horizontal same-as constraint, we add the
        // ` #[same_as(satellite::table::column, key)]` decorators
        let horizontal_same_as_decorators =
            self.generate_horizontal_same_as_decorators(workspace, database)?;

        // If the handle has foreign keys which define discretionary/mandatory
        // same-as constraints, we add the corresponding decorators
        let triangular_same_as_decorators =
            self.generate_triangular_same_as_decorators(workspace, database)?;

        // Generate the default decorator if the column has a default value
        let default_decorator = self.generate_default_decorator(workspace, database)?;

        // A column without single-column check constraints never fails its own
        // validation, since the record validates the multi-column ones.
        let infallible_decorator = if !self.has_single_column_check_constraints(database)?
            && table.has_non_tautological_check_constraints_in_hierarchy(database)?
            && !self.is_database_assigned_key(database)?
        {
            Some(quote! {
                #[infallible]
            })
        } else {
            None
        };

        Ok(quote! {
            #documentation
            #(#vertical_same_as_decorators)*
            #(#horizontal_same_as_decorators)*
            #(#triangular_same_as_decorators)*
            #default_decorator
            #infallible_decorator
            #sql_type_decorator
            #sql_name_decorator
            #column_ident: #rust_type
        })
    }
}

impl<T: ColumnLike> ColumnSynLike for T {}
