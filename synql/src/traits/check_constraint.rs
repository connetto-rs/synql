//! Submodule defining and implementing the `CheckConstraintSyn` trait, which
//! provide methods to facilitate the rust code generation starting from a SQL
//! column representation, building on top of the
//! [`CheckConstraintLike`] trait.

use std::ops::ControlFlow;

use proc_macro2::TokenStream;
use quote::quote;
use sql_traits::{
    errors::LookupError,
    structs::{ExpressionContext, ExpressionScope},
    traits::{CheckConstraintLike, ColumnLike, DatabaseLike, TableLike},
};
use sqlparser::ast::{BinaryOperator, CastKind, Expr, visit_expressions};

mod integer_comparisons;
mod interval;
mod like_pattern;
mod regex_pattern;
mod similar_pattern;
mod sub_expressions;
mod translate_expression;
use translate_expression::{Check, TranslateExpression, cast_conversion, compares_floats};

use crate::{
    structs::Workspace,
    traits::{TableSynLike, column::ColumnSynLike},
};

/// Trait implemented by types that represent SQL check constraints and can be
/// used to generate Rust code for them.
pub trait CheckConstraintSynLike: CheckConstraintLike {
    /// Returns the tokenstream representing the check constraint in Rust code.
    ///
    /// PostgreSQL cases text in `lower`, `upper` and `ILIKE` by the collation
    /// of the database, and the generated Rust cases it by the Unicode default
    /// case mappings, with `str::to_lowercase` and `str::to_uppercase` for the
    /// functions and `char::to_lowercase` on each character for `ILIKE`. The
    /// two agree except under collations with their own casing rules, such as
    /// the Turkish dotted and dotless i.
    ///
    /// Regular expressions classify characters as the builtin `C.UTF-8`
    /// locale of PostgreSQL does, by the POSIX compatible classes of Unicode
    /// Technical Standard #18, and `~*` matches each letter of the pattern
    /// with its lowercase and uppercase forms. The classes follow the Unicode
    /// tables of the `regex` crate and the case forms those of the Rust
    /// standard library compiling synql, and they agree with PostgreSQL only
    /// when those tables have the Unicode version of the server, Unicode 16
    /// for PostgreSQL 18 and Unicode 15.1 for PostgreSQL 17.
    ///
    /// # Arguments
    ///
    /// * `database` - The database connection to use to query additional
    ///   information about the check constraint if needed.
    /// * `workspace` - The workspace where the generated code will be placed.
    /// * `contextual_columns` - The columns that are in the context where the
    ///   check constraint is applied.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Lookup`](crate::Error::Lookup) when the table, columns
    /// or functions of the check constraint cannot be resolved, and
    /// [`Error::UnsupportedCheckConstraint`](crate::Error::UnsupportedCheckConstraint)
    /// when it uses SQL without a Rust translation.
    fn to_syn<'db>(
        &'db self,
        database: &'db Self::DB,
        workspace: &Workspace,
        contextual_columns: &[&'db <Self::DB as DatabaseLike>::Column],
    ) -> Result<TokenStream, crate::Error> {
        let translator: TranslateExpression<'_, 'db, <Self as CheckConstraintLike>::DB> =
            TranslateExpression::new(self.borrow(), workspace, contextual_columns, database);

        let checks = sub_expressions::sub_expressions(self.expression(database))
            .into_iter()
            .map(|sub_expression| translator.parse(&sub_expression))
            .collect::<Result<Vec<Check>, _>>()?;

        let mut relevant_optional_columns = self
            .columns(database)?
            .filter(|column| !contextual_columns.iter().any(|c| c == column))
            .collect::<Vec<_>>();
        if relevant_optional_columns.is_empty() {
            return Ok(quote! { #(#checks)* });
        }
        let table = self.table(database)?;
        let table_columns = table.columns(database)?.collect::<Vec<_>>();
        relevant_optional_columns.sort_unstable_by_key(|column| {
            table_columns.iter().position(|candidate| candidate == column)
        });

        // A check on a single column runs with that column in context, so at
        // least two columns remain to read here.
        let column_idents = relevant_optional_columns
            .iter()
            .map(ColumnSynLike::column_snake_ident)
            .collect::<Vec<_>>();
        let table_ident = table.table_snake_ident();
        let pattern = quote! { (#(Some(#column_idents)),*) };
        // An insert leaves an unset nullable column out, and the database
        // stores `NULL` when the column has no other default.
        let mut unset_values = Vec::with_capacity(relevant_optional_columns.len());
        for column in &relevant_optional_columns {
            let is_null_when_unset = column.is_nullable(database)? && column.has_null_default();
            unset_values.push(is_null_when_unset.then(|| quote! { .or(Some(&None)) }));
        }
        let values = quote! { (#(<Self as diesel_builders::MayGetColumn<#table_ident::#column_idents>>::may_get_column_ref(self) #unset_values),*) };
        Ok(match checks.as_slice() {
            // From the 2024 edition on, a single condition joins the pattern
            // in a let chain rather than nesting in its block.
            [Check::Guard { violated, error }] if workspace.edition() >= 2024 => {
                quote! {
                    if let #pattern = #values && #violated {
                        return Err(#error);
                    }
                }
            }
            _ => {
                quote! {
                    if let #pattern = #values {
                        #(#checks)*
                    }
                }
            }
        })
    }

    /// Returns the names of the crates the generated validation of the check
    /// constraint calls, `regex` to match a regular expression with a regular
    /// expression operator or `SIMILAR TO`, `serde_json` to test a text with
    /// `IS JSON`, and `sql-values` to cast a value at run time or compare
    /// floats.
    ///
    /// # Errors
    ///
    /// Returns a [`LookupError`] when the table of the check constraint or
    /// the type of a cast or compared operand cannot be resolved.
    fn validation_crates(&self, database: &Self::DB) -> Result<Vec<&'static str>, LookupError> {
        let expression = self.expression(database);
        let table = self.table(database)?;
        let scope = ExpressionScope::Table(table);
        let context = ExpressionContext::for_expression(
            expression,
            &scope,
            database,
            database.identifier_case(),
        )?;
        let mut crates = Vec::new();
        let flow = visit_expressions(expression, |expression| {
            let name = match expression {
                Expr::BinaryOp {
                    op:
                        BinaryOperator::PGRegexMatch
                        | BinaryOperator::PGRegexIMatch
                        | BinaryOperator::PGRegexNotMatch
                        | BinaryOperator::PGRegexNotIMatch,
                    ..
                }
                | Expr::SimilarTo { .. } => "regex",
                Expr::IsJson { .. } => "serde_json",
                Expr::Cast { kind: CastKind::DoubleColon, expr: operand, data_type, .. } => {
                    match cast_conversion(operand, data_type, table, database) {
                        Ok(Some(conversion)) if conversion.uses_sql_values() => "sql-values",
                        Ok(_) => return ControlFlow::Continue(()),
                        Err(error) => return ControlFlow::Break(error),
                    }
                }
                _ => {
                    match compares_floats(expression, &context) {
                        Ok(true) => "sql-values",
                        Ok(false) => return ControlFlow::Continue(()),
                        Err(error) => return ControlFlow::Break(error),
                    }
                }
            };
            crates.push(name);
            ControlFlow::Continue(())
        });
        match flow {
            ControlFlow::Continue(()) => Ok(crates),
            ControlFlow::Break(error) => Err(error),
        }
    }
}

impl<T> CheckConstraintSynLike for T where T: CheckConstraintLike {}
