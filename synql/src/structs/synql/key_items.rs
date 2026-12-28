//! Submodule generating the key struct of a table keyed by several columns,
//! and the getters, builder setters, conversions and lookups built on the
//! key structs.

use heck::ToUpperCamelCase;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use sql_traits::traits::{ColumnLike, DatabaseLike, ForeignKeyLike, TableLike};
use strum::IntoEnumIterator;
use syn::Ident;

use super::SynQL;
use crate::{
    structs::{Trait, Workspace},
    traits::{
        SynQLDatabaseLike,
        column::ColumnSynLike,
        table::{TableSynLike, foreign_key_signature, foreign_keys_by_position},
    },
};

/// A foreign key whose referenced columns are the whole primary key of a
/// table keyed by several columns, which the model of its host table reads
/// as the key of the referenced row.
struct KeyReference<'db, DB: DatabaseLike> {
    /// The foreign key.
    foreign_key: &'db DB::ForeignKey,
    /// The table whose key the foreign key references.
    referenced_table: &'db DB::Table,
    /// The host column of each column of the referenced primary key, in the
    /// order of the key.
    host_columns: Vec<&'db DB::Column>,
    /// The columns of the referenced primary key, in the order of the key.
    key_columns: Vec<&'db DB::Column>,
    /// The name of the getter on the model and of the setter on the builder.
    name: String,
}

/// Returns the name the `TableModel` derive gives the getter of `column`, as
/// it strips a raw prefix and leading underscores, up to the suffix the derive
/// adds to a name starting with a digit, which no key name ends with.
fn derived_method_name<C: ColumnSynLike>(column: &C) -> String {
    let field_name = column.model_field_ident().to_string();
    field_name.trim_start_matches("r#").trim_start_matches('_').to_owned()
}

/// Returns the name of the getter of a reference whose host columns are
/// `pairs` of host and referenced column names, named after the one prefix
/// host columns add to their referenced column, as `variable_key` for
/// `template_id, variable_id` referencing `owner_id, id`, and after
/// `referenced_singular`, as `parent_key`, when they add none or several.
fn reference_name(pairs: &[(String, String)], referenced_singular: &str) -> String {
    let mut prefixes = pairs
        .iter()
        .filter_map(|(host, referenced)| host.strip_suffix(referenced.as_str())?.strip_suffix('_'))
        .filter(|prefix| !prefix.is_empty());
    match prefixes.next() {
        Some(prefix) if prefixes.all(|other| other == prefix) => format!("{prefix}_key"),
        _ => format!("{referenced_singular}_key"),
    }
}

/// Gives every reference sharing its name with another one the name `rename`
/// returns for it.
fn rename_shared<DB: DatabaseLike>(
    references: &mut [KeyReference<'_, DB>],
    rename: impl Fn(&KeyReference<'_, DB>) -> String,
) {
    let shared: Vec<_> = references
        .iter()
        .map(|reference| references.iter().filter(|other| other.name == reference.name).count() > 1)
        .collect();
    for (reference, shared) in references.iter_mut().zip(shared) {
        if shared {
            reference.name = rename(reference);
        }
    }
}

/// The setters of a key on a builder, through one trait setting it in full
/// and, for a table whose hierarchy checks its values, one checking it.
struct KeySetter<'name> {
    /// The name of the setter, `key` for the key of the table itself.
    name: &'name str,
    /// The model and the setter in camel case, which the trait names follow.
    trait_name: String,
    /// The path to the key struct the setter takes.
    key_path: TokenStream,
    /// The column the setter writes for each field of the key.
    column_paths: Vec<TokenStream>,
    /// The value each column takes, a field of the key.
    values: Vec<TokenStream>,
    /// The bound restricting the setter to the builder of the table, for
    /// the key of the table itself.
    table_bound: Option<TokenStream>,
    /// What the setter sets, for the documentation of its traits.
    subject: String,
    /// The columns the setter writes, for the documentation of its methods.
    assigned: String,
}

impl KeySetter<'_> {
    /// Returns the trait setting the key on every builder whose columns
    /// accept it without checks, with its blanket implementation.
    fn set_tokens(&self) -> TokenStream {
        let Self { name, trait_name, key_path, column_paths, values, table_bound, .. } = self;
        let set_trait = format_ident!("Set{trait_name}");
        let setter = format_ident!("{name}");
        let setter_ref = format_ident!("{name}_ref");
        let trait_documentation = format!("Sets {} from one key on its builder.", self.subject);
        let documentation = format!("Sets {} from `key`.", self.assigned);
        quote! {
            #[doc = #trait_documentation]
            pub trait #set_trait: Sized {
                #[doc = #documentation]
                fn #setter_ref(&mut self, key: #key_path) -> &mut Self;
                #[doc = #documentation]
                #[inline]
                #[must_use]
                fn #setter(mut self, key: #key_path) -> Self {
                    self.#setter_ref(key);
                    self
                }
            }
            impl<T> #set_trait for T
            where
                T: #table_bound #(::diesel_builders::SetColumn<#column_paths>)+*,
            {
                #[inline]
                fn #setter_ref(&mut self, key: #key_path) -> &mut Self {
                    #(::diesel_builders::SetColumn::<#column_paths>::set_column(self, #values);)*
                    self
                }
            }
        }
    }

    /// Returns the trait checking and setting the key on every builder
    /// whose columns accept it, with its blanket implementation.
    fn try_set_tokens(&self) -> TokenStream {
        let Self { name, trait_name, key_path, column_paths, values, table_bound, .. } = self;
        let try_set_trait = format_ident!("TrySet{trait_name}");
        let try_setter = format_ident!("try_{name}");
        let try_setter_ref = format_ident!("try_{name}_ref");
        let trait_documentation =
            format!("Checks and sets {} from one key on its builder.", self.subject);
        let documentation = format!("Checks and sets {} from `key`.", self.assigned);
        quote! {
            #[doc = #trait_documentation]
            pub trait #try_set_trait: Sized {
                #[doc = #documentation]
                #[doc = ""]
                #[doc = "# Errors"]
                #[doc = ""]
                #[doc = "Returns a validation error if a column or a propagated value is rejected."]
                fn #try_setter_ref(
                    &mut self,
                    key: #key_path,
                ) -> Result<&mut Self, ::validation_errors::ValidationError>;
                #[doc = #documentation]
                #[doc = ""]
                #[doc = "# Errors"]
                #[doc = ""]
                #[doc = "Returns a validation error if a column or a propagated value is rejected."]
                #[inline]
                fn #try_setter(
                    mut self,
                    key: #key_path,
                ) -> Result<Self, ::validation_errors::ValidationError> {
                    self.#try_setter_ref(key)?;
                    Ok(self)
                }
            }
            impl<T> #try_set_trait for T
            where
                T: #table_bound #(::diesel_builders::TrySetColumn<#column_paths>)+*,
                #(::validation_errors::ValidationError:
                    From<<T as ::diesel_builders::ValidateColumn<#column_paths>>::Error>,)*
            {
                #[inline]
                fn #try_setter_ref(
                    &mut self,
                    key: #key_path,
                ) -> Result<&mut Self, ::validation_errors::ValidationError> {
                    #(::diesel_builders::TrySetColumn::<#column_paths>::try_set_column(self, #values)?;)*
                    Ok(self)
                }
            }
        }
    }
}

/// Returns `expression` reading a field of `column`, copied when its Rust
/// type is `Copy` and cloned otherwise.
fn owned<C: ColumnSynLike>(
    column: &C,
    expression: &TokenStream,
    workspace: &Workspace,
    database: &C::DB,
) -> TokenStream {
    if column.supports_copy(database, workspace) {
        expression.clone()
    } else {
        quote! { #expression.clone() }
    }
}

impl<DB: SynQLDatabaseLike> SynQL<'_, DB> {
    /// Returns the ident of the key struct of `table`, named after its model
    /// with a `Key` suffix.
    fn key_ident(table: &DB::Table) -> Ident {
        format_ident!("{}Key", table.table_singular_camel_name())
    }

    /// Returns the path to the key struct of `table` from the module of
    /// `host`, the bare ident when both are the same table.
    fn key_path(table: &DB::Table, host: &DB::Table, workspace: &Workspace) -> TokenStream {
        let key_ident = Self::key_ident(table);
        if table == host {
            quote! { #key_ident }
        } else {
            let crate_ident = table.crate_ident(workspace);
            quote! { ::#crate_ident::#key_ident }
        }
    }

    /// Returns the primary key columns of `table` when there are several,
    /// and an empty vector when the table has no key struct.
    fn composite_key_columns<'db>(
        &self,
        table: &'db DB::Table,
    ) -> Result<Vec<&'db DB::Column>, crate::Error>
    where
        Self: 'db,
    {
        let columns: Vec<_> = table.primary_key_columns(self.database)?.collect();
        Ok(if columns.len() > 1 { columns } else { Vec::new() })
    }

    /// Returns the foreign keys of `table` referencing the whole primary key
    /// of a table keyed by several columns, other than its extension keys,
    /// whose referenced keys its own key converts into. References sharing a
    /// name are named after their referenced tables, and those still sharing
    /// one after all their host columns.
    fn key_references<'db>(
        &'db self,
        table: &'db DB::Table,
    ) -> Result<Vec<KeyReference<'db, DB>>, crate::Error> {
        let database = self.database;
        let mut references = Vec::new();
        'foreign_keys: for foreign_key in foreign_keys_by_position(table, database)? {
            if foreign_key.is_extension_foreign_key(database)? {
                continue;
            }
            let referenced_table = foreign_key.referenced_table(database)?;
            let key_columns = self.composite_key_columns(referenced_table)?;
            let pairs: Vec<_> = foreign_key
                .host_columns(database)?
                .zip(foreign_key.referenced_columns(database)?)
                .collect();
            if key_columns.is_empty() || pairs.len() != key_columns.len() {
                continue;
            }
            let mut host_columns = Vec::with_capacity(key_columns.len());
            let mut names = Vec::with_capacity(key_columns.len());
            for key_column in &key_columns {
                let Some((host_column, _)) =
                    pairs.iter().find(|(_, referenced_column)| referenced_column == key_column)
                else {
                    continue 'foreign_keys;
                };
                host_columns.push(*host_column);
                names.push((host_column.column_snake_name(), key_column.column_snake_name()));
            }
            let name = reference_name(&names, &referenced_table.table_singular_snake_name());
            references.push(KeyReference {
                foreign_key,
                referenced_table,
                host_columns,
                key_columns,
                name,
            });
        }
        rename_shared(&mut references, |reference: &KeyReference<'_, DB>| {
            format!("{}_key", reference.referenced_table.table_singular_snake_name())
        });
        rename_shared(&mut references, |reference: &KeyReference<'_, DB>| {
            let mut name = String::new();
            for column in &reference.host_columns {
                name.push_str(&column.column_snake_name());
                name.push('_');
            }
            name.push_str("key");
            name
        });
        Ok(references)
    }

    /// Refuses a name the key items of `table` would share with another
    /// item, so that no key getter silently shadows the getter of a column
    /// and no key struct collides with a model.
    fn check_key_names(
        &self,
        table: &DB::Table,
        composite: bool,
        references: &[KeyReference<'_, DB>],
    ) -> Result<(), crate::Error> {
        let database = self.database;
        let clash = |name: &str, first: String, second: String| {
            crate::Error::KeyNameClash {
                table_name: table.table_name().to_owned(),
                name: name.to_owned(),
                first,
                second,
            }
        };
        let mut taken: Vec<(String, String)> = Vec::new();
        for column in table.columns(database)? {
            taken.push((
                derived_method_name(column),
                format!("the getter of column `{}`", column.column_name()),
            ));
        }
        let mut key_names = Vec::with_capacity(references.len() + 1);
        if composite {
            key_names.push(("key".to_owned(), "the getter of the primary key".to_owned()));
        }
        for reference in references {
            key_names.push((
                reference.name.clone(),
                format!(
                    "the getter of foreign key `{}`",
                    foreign_key_signature(reference.foreign_key, database)?
                ),
            ));
        }
        for (name, description) in key_names {
            if let Some((_, first)) = taken.iter().find(|(taken_name, _)| *taken_name == name) {
                return Err(clash(&name, first.clone(), description));
            }
            taken.push((name, description));
        }
        if composite {
            let key_name = Self::key_ident(table).to_string();
            for other in database.tables() {
                if other.table_singular_camel_name() == key_name {
                    return Err(clash(
                        &key_name,
                        format!("the model of table `{}`", other.table_name()),
                        "the key struct".to_owned(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Returns the key struct of `table` with its getter, setters,
    /// conversions and lookup, and the getters and setters of its foreign
    /// keys onto keys.
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::KeyNameClash`] when a key item would take the
    /// name of another item, and a lookup error when the keys, the foreign
    /// keys or the ancestors of `table` cannot be resolved.
    pub(super) fn key_items(
        &self,
        table: &DB::Table,
        workspace: &Workspace,
    ) -> Result<TokenStream, crate::Error> {
        let key_columns = self.composite_key_columns(table)?;
        let references = self.key_references(table)?;
        let composite = !key_columns.is_empty();
        self.check_key_names(table, composite, &references)?;
        if !composite && references.is_empty() {
            return Ok(TokenStream::new());
        }

        let model_ident = table.table_singular_camel_ident();
        let mut getters = Vec::new();
        let mut items = Vec::new();
        if composite {
            let (struct_tokens, getter) = self.key_struct(table, &key_columns, workspace)?;
            items.push(struct_tokens);
            getters.push(getter);
            items.push(self.key_setters(table, &key_columns, None, workspace)?);
            items.push(self.key_conversions(table, &key_columns, workspace)?);
            items.push(self.key_lookup(table, &key_columns, workspace)?);
        }
        for reference in &references {
            getters.push(self.reference_getter(table, reference, workspace)?);
            items.push(self.key_setters(table, &key_columns, Some(reference), workspace)?);
        }
        Ok(quote! {
            impl #model_ident {
                #(#getters)*
            }
            #(#items)*
        })
    }

    /// Returns the key struct of `table`, keyed by `key_columns`, with the
    /// getter of its key on the model.
    fn key_struct(
        &self,
        table: &DB::Table,
        key_columns: &[&DB::Column],
        workspace: &Workspace,
    ) -> Result<(TokenStream, TokenStream), crate::Error> {
        let database = self.database;
        let key_ident = Self::key_ident(table);
        let table_name = table.table_name();
        // A default key names no row.
        let derives = Trait::iter()
            .filter(|core_trait| {
                *core_trait != Trait::Default
                    && key_columns
                        .iter()
                        .all(|column| column.supports(*core_trait, workspace, database))
            })
            .map(|core_trait| core_trait.path());
        let mut fields = Vec::with_capacity(key_columns.len());
        let mut values = Vec::with_capacity(key_columns.len());
        for column in key_columns {
            let field_ident = column.column_snake_ident();
            let model_field_ident = column.model_field_ident();
            let rust_type = column.rust_type(workspace, database)?;
            let documentation = format!("The `{}` column of the key.", column.column_name());
            fields.push(quote! {
                #[doc = #documentation]
                pub #field_ident: #rust_type
            });
            let value = owned(*column, &quote! { self.#model_field_ident }, workspace, database);
            values.push(quote! { #field_ident: #value });
        }
        let struct_documentation = format!("The primary key of a row of `{table_name}`.");
        let struct_tokens = quote! {
            #[doc = #struct_documentation]
            #[derive(#(#derives),*)]
            #[derive(::serde::Serialize, ::serde::Deserialize)]
            pub struct #key_ident {
                #(#fields),*
            }
        };
        let getter = quote! {
            /// Returns the primary key of this row.
            #[inline]
            #[must_use]
            pub fn key(&self) -> #key_ident {
                #key_ident { #(#values),* }
            }
        };
        Ok((struct_tokens, getter))
    }

    /// Returns the getter on the model of `table` of the key `reference`
    /// references. A getter of a reference with a nullable host column
    /// returns an `Option`, `None` while any host column is null.
    fn reference_getter(
        &self,
        table: &DB::Table,
        reference: &KeyReference<'_, DB>,
        workspace: &Workspace,
    ) -> Result<TokenStream, crate::Error> {
        let database = self.database;
        let key_path = Self::key_path(reference.referenced_table, table, workspace);
        let getter_ident = format_ident!("{}", reference.name);
        let mut nullable = false;
        let mut values = Vec::with_capacity(reference.host_columns.len());
        for (host_column, key_column) in reference.host_columns.iter().zip(&reference.key_columns) {
            let field_ident = key_column.column_snake_ident();
            let model_field_ident = host_column.model_field_ident();
            let mut value =
                owned(*host_column, &quote! { self.#model_field_ident }, workspace, database);
            if host_column.is_nullable(database)? {
                nullable = true;
                value = quote! { #value? };
            }
            values.push(quote! { #field_ident: #value });
        }
        let mut documentation = format!(
            "Returns the key of the `{}` row that foreign key `{}` references",
            reference.referenced_table.table_name(),
            foreign_key_signature(reference.foreign_key, database)?
        );
        documentation.push_str(if nullable {
            ", or `None` while one of its columns is null."
        } else {
            "."
        });
        Ok(if nullable {
            quote! {
                #[doc = #documentation]
                #[inline]
                #[must_use]
                pub fn #getter_ident(&self) -> Option<#key_path> {
                    Some(#key_path { #(#values),* })
                }
            }
        } else {
            quote! {
                #[doc = #documentation]
                #[inline]
                #[must_use]
                pub fn #getter_ident(&self) -> #key_path {
                    #key_path { #(#values),* }
                }
            }
        })
    }

    /// Returns the traits setting the key of `table`, or the host columns of
    /// `reference`, from one key, and none when the database fills one of
    /// the columns. The own key binds only the builder of `table`, so that
    /// descendants' builders have one `key` setter, and also writes the key
    /// of every extended table, whose rows are inserted first.
    fn key_setters(
        &self,
        table: &DB::Table,
        key_columns: &[&DB::Column],
        reference: Option<&KeyReference<'_, DB>>,
        workspace: &Workspace,
    ) -> Result<TokenStream, crate::Error> {
        let database = self.database;
        let own_key = reference.is_none();
        let table_ident = table.table_ident();
        let (host_columns, key_columns, name, key_path) = match reference {
            Some(reference) => {
                (
                    reference.host_columns.as_slice(),
                    reference.key_columns.as_slice(),
                    reference.name.as_str(),
                    Self::key_path(reference.referenced_table, table, workspace),
                )
            }
            None => (key_columns, key_columns, "key", Self::key_path(table, table, workspace)),
        };
        let mut written = Vec::with_capacity(host_columns.len());
        for (index, column) in host_columns.iter().enumerate() {
            let column_ident = column.model_field_ident();
            written.push((*column, quote! { #table_ident::#column_ident }, index));
        }
        if own_key {
            for ancestor in table.ancestral_extended_tables(database)? {
                let ancestor_crate = ancestor.crate_ident(workspace);
                let ancestor_ident = ancestor.table_ident();
                for (index, column) in ancestor.primary_key_columns(database)?.enumerate() {
                    let column_ident = column.model_field_ident();
                    written.push((
                        column,
                        quote! { ::#ancestor_crate::#ancestor_ident::#column_ident },
                        index,
                    ));
                }
            }
        }
        let mut last_writes = vec![0; key_columns.len()];
        for (position, (_, _, index)) in written.iter().enumerate() {
            last_writes[*index] = position;
        }
        let mut column_paths = Vec::with_capacity(written.len());
        let mut values = Vec::with_capacity(written.len());
        for (position, (column, path, index)) in written.into_iter().enumerate() {
            if column.is_filled_on_insert(database)? {
                return Ok(TokenStream::new());
            }
            let key_column = key_columns[index];
            let field = key_column.column_snake_ident();
            let moved = quote! { key.#field };
            // The last write of a field moves it out of the key.
            values.push(if position == last_writes[index] {
                moved
            } else {
                owned(key_column, &moved, workspace, database)
            });
            column_paths.push(path);
        }
        let (subject, assigned) = if own_key {
            (
                format!("the primary key of a `{}` row", table.table_name()),
                "every column of the primary key".to_owned(),
            )
        } else {
            let columns: Vec<_> = host_columns.iter().map(ColumnLike::column_name).collect();
            (
                format!("the `{}` columns of a `{}` row", columns.join(", "), table.table_name()),
                format!("`{}`", columns.join("`, `")),
            )
        };
        let setter = KeySetter {
            trait_name: format!(
                "{}{}",
                table.table_singular_camel_name(),
                name.to_upper_camel_case()
            ),
            name,
            key_path,
            column_paths,
            values,
            table_bound: own_key.then(|| {
                quote! { ::diesel::associations::HasTable<Table = #table_ident::table> + }
            }),
            subject,
            assigned,
        };
        let mut tokens = setter.set_tokens();
        if table.has_non_tautological_check_constraints_in_hierarchy(database)? {
            tokens.extend(setter.try_set_tokens());
        }
        Ok(tokens)
    }

    /// Returns the conversions of the key of `table` into the key of every
    /// table it extends, directly or not, field by field in key order.
    fn key_conversions(
        &self,
        table: &DB::Table,
        key_columns: &[&DB::Column],
        workspace: &Workspace,
    ) -> Result<TokenStream, crate::Error> {
        let key_ident = Self::key_ident(table);
        let mut conversions = Vec::new();
        for ancestor in table.ancestral_extended_tables(self.database)? {
            let ancestor_key_columns = self.composite_key_columns(ancestor)?;
            let ancestor_key_path = Self::key_path(ancestor, table, workspace);
            let fields =
                ancestor_key_columns.iter().zip(key_columns).map(|(ancestor_column, column)| {
                    let ancestor_field = ancestor_column.column_snake_ident();
                    let field = column.column_snake_ident();
                    quote! { #ancestor_field: key.#field }
                });
            conversions.push(quote! {
                impl From<#key_ident> for #ancestor_key_path {
                    #[inline]
                    fn from(key: #key_ident) -> Self {
                        Self { #(#fields),* }
                    }
                }
            });
        }
        Ok(quote! { #(#conversions)* })
    }

    /// Returns the comparison of the primary key columns of `table` with a
    /// key, through which `find` looks a row up by its key.
    fn key_lookup(
        &self,
        table: &DB::Table,
        key_columns: &[&DB::Column],
        workspace: &Workspace,
    ) -> Result<TokenStream, crate::Error> {
        let table_ident = table.table_ident();
        let key_ident = Self::key_ident(table);
        let column_paths = key_columns.iter().map(|column| {
            let column_ident = column.model_field_ident();
            quote! { #table_ident::#column_ident }
        });
        let columns = quote! { (#(#column_paths,)*) };
        let mut rust_types = Vec::with_capacity(key_columns.len());
        for column in key_columns {
            rust_types.push(column.rust_type(workspace, self.database)?);
        }
        let fields = key_columns.iter().map(ColumnSynLike::column_snake_ident);
        Ok(quote! {
            impl ::diesel::expression_methods::EqAll<#key_ident> for #columns {
                type Output =
                    <#columns as ::diesel::expression_methods::EqAll<(#(#rust_types,)*)>>::Output;

                #[inline]
                fn eq_all(self, key: #key_ident) -> Self::Output {
                    ::diesel::expression_methods::EqAll::eq_all(self, (#(key.#fields,)*))
                }
            }
        })
    }
}
