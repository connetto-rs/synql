//! Submodule providing the `TranslateExpression` struct for translating SQL
//! check constraint expressions into Rust code.
//!
//! A check constraint accepts a row when its expression is TRUE or NULL and
//! rejects it when the expression is FALSE. Operands that may be NULL
//! translate to `Option` values, `None` standing for NULL, and every operator
//! propagates NULL as SQL's three-valued logic does.

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::{ToTokens, format_ident, quote};
use sql_traits::{
    errors::{LookupError, ObjectKind},
    structs::{ExpressionContext, ExpressionScope, IdentifierCase, OperandType},
    traits::{CheckConstraintLike, ColumnLike, DataTypeLike, DatabaseLike, TableLike},
    utils::normalize_postgres_type,
};
use sqlparser::ast::{
    BinaryOperator, CaseWhen, CastKind, DataType, Expr, Function, FunctionArg, FunctionArgExpr,
    FunctionArguments, Interval, UnaryOperator, Value, ValueWithSpan,
};
use sqlparser_expr_eval::{
    ComparisonOperator, builtin_type,
    predicate::{Matching, PatternMatch, listed, pattern_match, through_kept_casts, unlisted},
    sql_values::postgres::{BuiltinType, Literal},
    syntax::unnest,
};

use super::{
    integer_comparisons::integer_comparison, interval::fixed_microseconds,
    like_pattern::LikePattern, regex_pattern::RegexPattern, similar_pattern,
};
use crate::{
    Error,
    structs::{ExternalTypeRef, LiteralError, UnsupportedCheck, Workspace},
    traits::{column::ColumnSynLike, function::FunctionSynLike, table::TableSynLike},
};

/// How tightly a Rust expression binds, which decides where it needs
/// parentheses.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Binding {
    /// A literal, path, call or method chain.
    Postfix,
    /// A dereference or a negation.
    Prefix,
    /// A chain of `&&`.
    And,
    /// A chain of `||`.
    Or,
    /// Any other binary operation or a `match`.
    Loose,
    /// A block, which an `if` condition takes only as an operand.
    Block,
}

/// A SQL expression translated to a Rust expression.
struct Operand<'workspace, 'db, DB: DatabaseLike> {
    /// The Rust expression.
    tokens: TokenStream,
    /// How tightly the Rust expression binds.
    binding: Binding,
    /// Whether the expression evaluates to an `Option`, `None` standing for
    /// SQL NULL.
    nullable: bool,
    /// Whether the expression evaluates to a reference.
    by_reference: bool,
    /// The reference the expression dereferences, which borrows the value
    /// without writing `&*`, for a column read by value.
    borrowed: Option<TokenStream>,
    /// The Rust type of the value.
    ty: ExternalTypeRef<'workspace>,
    /// The columns the expression reads.
    columns: Vec<&'db DB::Column>,
}

impl<DB: DatabaseLike> Operand<'_, '_, DB> {
    /// Returns the expression ready to have a method called on it.
    fn receiver(&self) -> TokenStream {
        let tokens = &self.tokens;
        if self.binding == Binding::Postfix {
            quote! { #tokens }
        } else {
            quote! { (#tokens) }
        }
    }

    /// Returns the expression ready to be the operand of an operator.
    fn operand(&self) -> TokenStream {
        let tokens = &self.tokens;
        match self.binding {
            Binding::Postfix | Binding::Prefix => quote! { #tokens },
            Binding::And | Binding::Or | Binding::Loose | Binding::Block => quote! { (#tokens) },
        }
    }

    /// Returns the expression ready to be a term of a chain of `&&` or `||`,
    /// which takes the terms of a chain of the same operator as its own.
    fn term(&self, chain: Binding) -> TokenStream {
        if self.binding == chain { self.tokens.clone() } else { self.operand() }
    }

    /// Returns a reference to the value of the expression.
    fn reference(&self) -> TokenStream {
        if let Some(borrowed) = &self.borrowed {
            borrowed.clone()
        } else if self.by_reference {
            self.tokens.clone()
        } else {
            let operand = self.operand();
            quote! { &#operand }
        }
    }

    /// Returns the expression as an `Option`, wrapping it when it cannot be
    /// NULL.
    fn as_option(&self) -> TokenStream {
        let tokens = &self.tokens;
        if self.nullable {
            quote! { #tokens }
        } else {
            quote! { Some(#tokens) }
        }
    }

    /// Returns the expression as an `Option` ready to have a method called on
    /// it.
    fn as_option_receiver(&self) -> TokenStream {
        if self.nullable { self.receiver() } else { self.as_option() }
    }

    /// Returns the constant truth value of the expression, if it is a boolean
    /// literal.
    fn constant(&self) -> Option<bool> {
        if self.nullable {
            return None;
        }
        match self.tokens.to_string().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }
}

/// A check constraint sub-expression translated into Rust.
pub(super) enum Check {
    /// Returns `error` when `violated` holds.
    Guard {
        /// The condition under which the row violates the check.
        violated: TokenStream,
        /// The error returned for the violation.
        error: TokenStream,
    },
    /// A statement that returns the error itself.
    Statement(TokenStream),
}

impl ToTokens for Check {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            Check::Guard { violated, error } => {
                tokens.extend(quote! { if #violated { return Err(#error); } });
            }
            Check::Statement(statement) => statement.to_tokens(tokens),
        }
    }
}

/// Returns the Rust spelling of the type.
fn type_name(ty: ExternalTypeRef<'_>) -> String {
    ty.rust_type().to_token_stream().to_string()
}

/// Returns the positional and named arguments of the call, none for SQL's
/// keyword calls such as `CURRENT_TIMESTAMP`.
fn call_arguments(function: &Function) -> &[FunctionArg] {
    match &function.args {
        FunctionArguments::List(list) => &list.args,
        FunctionArguments::None | FunctionArguments::Subquery(_) => &[],
    }
}

/// Returns whether the call is to the named SQL function.
fn is_call_to(function: &Function, name: &str) -> bool {
    function.name.to_string().eq_ignore_ascii_case(name)
}

/// Returns whether the expression is a call to SQL's `now`.
fn is_now(expr: &Expr) -> bool {
    matches!(unnest(expr), Expr::Function(function) if is_call_to(function, "now"))
}

/// Returns the value of a literal, read through the casts that keep its
/// value, as PostgreSQL prints `'v'::text`.
fn literal_value(expr: &Expr) -> Option<&Value> {
    match through_kept_casts(expr) {
        Expr::Value(ValueWithSpan { value, .. }) => Some(value),
        _ => None,
    }
}

/// Returns whether the expression is NULL, written as it is or cast to
/// `boolean`, as PostgreSQL prints the missing `ELSE` of a boolean `CASE`.
fn is_null_boolean(expr: &Expr) -> bool {
    match unnest(expr) {
        Expr::Value(ValueWithSpan { value: Value::Null, .. }) => true,
        Expr::Cast { expr: inner, data_type: DataType::Boolean | DataType::Bool, .. } => {
            is_null_boolean(inner)
        }
        _ => false,
    }
}

/// Returns whether the expression is an interval, written `INTERVAL '…'` or
/// cast to `interval`.
fn is_interval(expr: &Expr) -> bool {
    matches!(
        unnest(expr),
        Expr::Interval(_) | Expr::Cast { data_type: DataType::Interval { .. }, .. }
    )
}

/// Returns the text of an interval written `INTERVAL '…'` or `'…'::interval`,
/// without fields or precision.
fn interval_text(expr: &Expr) -> Option<&str> {
    let text = match unnest(expr) {
        Expr::Interval(Interval {
            value,
            leading_field: None,
            leading_precision: None,
            last_field: None,
            fractional_seconds_precision: None,
        }) => value,
        Expr::Cast {
            kind: CastKind::DoubleColon,
            expr: text,
            data_type: DataType::Interval { fields: None, precision: None },
            format: None,
            ..
        } => text,
        _ => return None,
    };
    match text.as_ref() {
        Expr::Value(ValueWithSpan { value: Value::SingleQuotedString(text), .. }) => Some(text),
        _ => None,
    }
}

/// Splits `now() + interval`, `interval + now()` and `now() - interval` into
/// the call to `now`, the interval and whether the interval is subtracted.
fn now_shift(expr: &Expr) -> Option<(&Function, &Expr, bool)> {
    let Expr::BinaryOp { left, op, right } = unnest(expr) else {
        return None;
    };
    let (now, interval, subtracted) = match op {
        BinaryOperator::Plus if is_interval(right) => (left, right, false),
        BinaryOperator::Plus if is_interval(left) => (right, left, false),
        BinaryOperator::Minus if is_interval(right) => (left, right, true),
        _ => return None,
    };
    match unnest(now) {
        Expr::Function(function) if is_call_to(function, "now") => {
            Some((function, interval, subtracted))
        }
        _ => None,
    }
}

/// Returns a `core::time::Duration` of the microseconds, built from the
/// largest unit that holds them exactly.
fn duration(microseconds: u64) -> TokenStream {
    let (constructor, amount) = if microseconds.is_multiple_of(1_000_000) {
        ("from_secs", microseconds / 1_000_000)
    } else if microseconds.is_multiple_of(1_000) {
        ("from_millis", microseconds / 1_000)
    } else {
        ("from_micros", microseconds)
    };
    let constructor = format_ident!("{constructor}");
    let amount = proc_macro2::Literal::u64_unsuffixed(amount);
    quote! { ::core::time::Duration::#constructor(#amount) }
}

/// How a comparison reads the value of one of its operands.
#[derive(Clone, Copy)]
enum Reading {
    /// The value as it is.
    Direct,
    /// An owned `String` borrowed as a `&str`, since Rust orders a `String`
    /// only against another `String`.
    Borrowed,
    /// An `i16`, `i32` or `i64` converted into an `i128`.
    Widened,
    /// A `usize` converted into an `i128`, saturating at `i128::MAX`, which
    /// exceeds every value it is compared with as such a `usize` would.
    Saturated,
    /// An `f32` read as `sql_values::postgres::PgFloat4`, which orders NaN
    /// above every number and equal to itself as PostgreSQL does.
    Float4,
    /// An `f64` read as `sql_values::postgres::PgFloat8`, which orders NaN
    /// above every number and equal to itself as PostgreSQL does.
    Float8,
    /// An `f32` widened to an `f64` and read as
    /// `sql_values::postgres::PgFloat8`, as PostgreSQL compares a `real` with
    /// a `double precision`.
    Float4AsFloat8,
}

impl Reading {
    /// Returns how a comparison with a value of the same type reads the
    /// operand.
    fn of<DB: DatabaseLike>(operand: &Operand<'_, '_, DB>) -> Self {
        if operand.ty.is_string() && !operand.by_reference {
            Self::Borrowed
        } else {
            Self::of_float(operand.ty).unwrap_or(Self::Direct)
        }
    }

    /// Returns how a comparison reads a float of the type, or `None` for a
    /// type that is not a float.
    fn of_float(ty: ExternalTypeRef<'_>) -> Option<Self> {
        match type_name(ty).as_str() {
            "f32" => Some(Self::Float4),
            "f64" => Some(Self::Float8),
            _ => None,
        }
    }

    /// Returns how a comparison with a float of the other width reads a float
    /// of the type, or `None` for a type that is not a float.
    fn float_widening(ty: ExternalTypeRef<'_>) -> Option<Self> {
        match type_name(ty).as_str() {
            "f32" => Some(Self::Float4AsFloat8),
            "f64" => Some(Self::Float8),
            _ => None,
        }
    }

    /// Returns how a comparison with an integer of another type reads an
    /// integer of the type, which PostgreSQL compares by value, or `None`
    /// for a type that is neither a PostgreSQL integer nor a length.
    fn widening(ty: ExternalTypeRef<'_>) -> Option<Self> {
        match type_name(ty).as_str() {
            "i16" | "i32" | "i64" => Some(Self::Widened),
            "usize" => Some(Self::Saturated),
            _ => None,
        }
    }

    /// Returns the tokens reading the value of the expression.
    fn read(self, tokens: TokenStream) -> TokenStream {
        match self {
            Self::Direct => tokens,
            Self::Borrowed => quote! { #tokens.as_str() },
            Self::Widened => {
                let argument = argument(tokens);
                quote! { i128::from(#argument) }
            }
            Self::Saturated => {
                let argument = argument(tokens);
                quote! { i128::try_from(#argument).unwrap_or(i128::MAX) }
            }
            Self::Float4 => {
                let argument = argument(tokens);
                quote! { ::sql_values::postgres::PgFloat4::from(#argument) }
            }
            Self::Float8 => {
                let argument = argument(tokens);
                quote! { ::sql_values::postgres::PgFloat8::from(#argument) }
            }
            Self::Float4AsFloat8 => {
                let argument = argument(tokens);
                quote! { ::sql_values::postgres::PgFloat8::from(f64::from(#argument)) }
            }
        }
    }
}

/// The conversion of a value cast to another built-in type, as the generated
/// code applies it.
#[derive(Clone, Copy)]
pub(super) enum Conversion {
    /// The value unchanged, cast to its own type, to a wider integer type or
    /// from `character varying` to `text`.
    Unchanged,
    /// A `real` or `double precision` rounded half to even to an integer
    /// type, refusing a value beyond the type, by `sql_values` at run time.
    FloatToInteger {
        /// The `sql_values::postgres` type of the float, `PgFloat4` or
        /// `PgFloat8`.
        float: &'static str,
        /// The `sql_values::postgres::IntegerType` variant of the target.
        integer: &'static str,
    },
}

impl Conversion {
    /// Returns the conversion of a cast from `source` to `target`, or `None`
    /// for a cast the generated code does not apply.
    fn between(source: BuiltinType, target: BuiltinType) -> Option<Self> {
        let width = |ty| {
            match ty {
                BuiltinType::Smallint => Some(16),
                BuiltinType::Integer => Some(32),
                BuiltinType::Bigint => Some(64),
                _ => None,
            }
        };
        if source == target
            || width(source).zip(width(target)).is_some_and(|(source, target)| source <= target)
            || matches!((source, target), (BuiltinType::Varchar(_), BuiltinType::Text))
        {
            return Some(Self::Unchanged);
        }
        let float = match source {
            BuiltinType::Real => "PgFloat4",
            BuiltinType::DoublePrecision => "PgFloat8",
            _ => return None,
        };
        let integer = match target {
            BuiltinType::Smallint => "Smallint",
            BuiltinType::Integer => "Integer",
            BuiltinType::Bigint => "Bigint",
            _ => return None,
        };
        Some(Self::FloatToInteger { float, integer })
    }

    /// Returns whether the generated code applies the conversion through the
    /// `sql-values` crate.
    pub(super) fn uses_sql_values(self) -> bool {
        matches!(self, Self::FloatToInteger { .. })
    }
}

/// Returns the conversion of the cast of `operand` to `data_type` in a check
/// of `table`, or `None` when the generated code does not apply it.
///
/// # Errors
///
/// Returns the lookup errors typing `operand` runs into.
pub(super) fn cast_conversion<DB: DatabaseLike>(
    operand: &Expr,
    data_type: &DataType,
    table: &DB::Table,
    database: &DB,
) -> Result<Option<Conversion>, LookupError> {
    let Some(target) = builtin_type(data_type) else {
        return Ok(None);
    };
    let scope = ExpressionScope::Table(table);
    let context =
        ExpressionContext::for_expression(operand, &scope, database, database.identifier_case())?;
    let OperandType::Known { type_name, typmod } = context.type_of(operand)? else {
        return Ok(None);
    };
    if type_name.schema() != Some("pg_catalog") {
        return Ok(None);
    }
    let source = BuiltinType::from_catalog_name(type_name.name())
        .and_then(|source| typmod.map_or(Some(source), |typmod| source.with_typmod(typmod)));
    Ok(source.and_then(|source| Conversion::between(source, target)))
}

/// Returns the operand tokens as a function argument, without the
/// parentheses that bind an operand of an operator.
fn argument(tokens: TokenStream) -> TokenStream {
    let mut trees = tokens.clone().into_iter();
    match (trees.next(), trees.next()) {
        (Some(TokenTree::Group(group)), None) if group.delimiter() == Delimiter::Parenthesis => {
            group.stream()
        }
        _ => tokens,
    }
}

/// Returns whether the expression takes its type from the other operand, as
/// a literal or `now()`, shifted by an interval or not, does.
fn takes_type_hint(expr: &Expr) -> bool {
    matches!(unnest(expr), Expr::Value(_)) || is_now(expr) || now_shift(expr).is_some()
}

/// A SQL comparison operator.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Comparison {
    /// `=`
    Eq,
    /// `<>`
    NotEq,
    /// `<`
    Lt,
    /// `<=`
    LtEq,
    /// `>`
    Gt,
    /// `>=`
    GtEq,
}

impl From<Comparison> for ComparisonOperator {
    fn from(comparison: Comparison) -> Self {
        match comparison {
            Comparison::Eq => Self::Eq,
            Comparison::NotEq => Self::NotEq,
            Comparison::Lt => Self::Lt,
            Comparison::LtEq => Self::LtEq,
            Comparison::Gt => Self::Gt,
            Comparison::GtEq => Self::GtEq,
        }
    }
}

impl Comparison {
    /// Returns the comparison the SQL operator makes, if it makes one.
    fn of(op: &BinaryOperator) -> Option<Self> {
        Some(match op {
            BinaryOperator::Eq => Self::Eq,
            BinaryOperator::NotEq => Self::NotEq,
            BinaryOperator::Lt => Self::Lt,
            BinaryOperator::LtEq => Self::LtEq,
            BinaryOperator::Gt => Self::Gt,
            BinaryOperator::GtEq => Self::GtEq,
            _ => return None,
        })
    }

    /// Returns the comparison with its operands swapped.
    fn swapped(self) -> Self {
        match self {
            Self::Eq | Self::NotEq => self,
            Self::Lt => Self::Gt,
            Self::LtEq => Self::GtEq,
            Self::Gt => Self::Lt,
            Self::GtEq => Self::LtEq,
        }
    }

    /// Returns the comparison that is TRUE exactly when this one is FALSE,
    /// between values read in a total order.
    fn negated(self) -> Self {
        match self {
            Self::Eq => Self::NotEq,
            Self::NotEq => Self::Eq,
            Self::Lt => Self::GtEq,
            Self::LtEq => Self::Gt,
            Self::Gt => Self::LtEq,
            Self::GtEq => Self::Lt,
        }
    }

    /// Returns the Rust comparison operator.
    fn operator(self) -> TokenStream {
        match self {
            Self::Eq => quote! { == },
            Self::NotEq => quote! { != },
            Self::Lt => quote! { < },
            Self::LtEq => quote! { <= },
            Self::Gt => quote! { > },
            Self::GtEq => quote! { >= },
        }
    }
}

/// Returns whether `expression` is a comparison, `BETWEEN` or `IN` reading a
/// `real` or `double precision`, which the generated code orders through
/// `sql-values`.
///
/// # Errors
///
/// Returns the lookup errors typing an operand in `context` runs into.
pub(super) fn compares_floats<DB: DatabaseLike>(
    expression: &Expr,
    context: &ExpressionContext<'_, '_, DB>,
) -> Result<bool, LookupError> {
    match expression {
        Expr::BinaryOp { left, op, right } if Comparison::of(op).is_some() => {
            Ok(reads_float(left, context)? || reads_float(right, context)?)
        }
        Expr::Between { expr: value, .. } | Expr::In { expr: value, .. } => {
            reads_float(value, context)
        }
        _ => {
            match listed(expression).or_else(|| unlisted(expression)) {
                Some((value, _)) => reads_float(value, context),
                None => Ok(false),
            }
        }
    }
}

/// Returns whether the operand, or a member of the row it constructs, is a
/// `real` or `double precision`.
fn reads_float<DB: DatabaseLike>(
    operand: &Expr,
    context: &ExpressionContext<'_, '_, DB>,
) -> Result<bool, LookupError> {
    if let Expr::Tuple(members) = unnest(operand) {
        for member in members {
            if reads_float(member, context)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    Ok(matches!(
        context.type_of(operand)?,
        OperandType::Known { type_name, .. }
            if type_name.schema() == Some("pg_catalog")
                && matches!(type_name.name(), "float4" | "float8")
    ))
}

/// Returns the value of a `usize` literal of at most 255, as the translation
/// of a literal bound writes it.
fn small_usize_literal(tokens: &TokenStream) -> Option<u8> {
    tokens.to_string().strip_suffix("usize")?.parse().ok()
}

/// Returns `Some(true)` when `length <comparison> bound` is TRUE exactly when
/// the length is 0 and `Some(false)` when it is TRUE exactly when the length
/// is not 0, the bounds Rust writes through `is_empty`.
fn tests_emptiness(comparison: Comparison, bound: u8) -> Option<bool> {
    match (comparison, bound) {
        (Comparison::Eq | Comparison::LtEq, 0) | (Comparison::Lt, 1) => Some(true),
        (Comparison::NotEq | Comparison::Gt, 0) | (Comparison::GtEq, 1) => Some(false),
        _ => None,
    }
}

/// Returns whether the SQL length function, `length` or `octet_length`,
/// measures a value of the type.
fn measures(length: &Function, ty: &ExternalTypeRef<'_>) -> bool {
    ty.is_string() || (is_call_to(length, "octet_length") && ty.is_byte_vector())
}

/// Splits `=` or `<>` between an expression and a boolean literal into the
/// expression and whether the comparison is TRUE when the expression is.
fn boolean_literal_comparison<'expr>(
    left: &'expr Expr,
    op: &BinaryOperator,
    right: &'expr Expr,
) -> Option<(&'expr Expr, bool)> {
    let equal = match op {
        BinaryOperator::Eq => true,
        BinaryOperator::NotEq => false,
        _ => return None,
    };
    let (expr, literal) = match (unnest(left), unnest(right)) {
        (_, Expr::Value(ValueWithSpan { value: Value::Boolean(literal), .. })) => (left, *literal),
        (Expr::Value(ValueWithSpan { value: Value::Boolean(literal), .. }), _) => (right, *literal),
        _ => return None,
    };
    Some((expr, literal == equal))
}

/// Returns the members of both operands when both are row constructors.
fn row_operands<'expr>(
    left: &'expr Expr,
    right: &'expr Expr,
) -> Option<(&'expr [Expr], &'expr [Expr])> {
    match (unnest(left), unnest(right)) {
        (Expr::Tuple(left), Expr::Tuple(right)) => Some((left, right)),
        _ => None,
    }
}

/// Returns the Rust arithmetic operator for the SQL arithmetic operator.
fn arithmetic_operator(op: &BinaryOperator) -> Option<TokenStream> {
    Some(match op {
        BinaryOperator::Plus => quote! { + },
        BinaryOperator::Minus => quote! { - },
        BinaryOperator::Multiply => quote! { * },
        BinaryOperator::Divide => quote! { / },
        BinaryOperator::Modulo => quote! { % },
        _ => return None,
    })
}

/// An operand of a comparison as the dedicated validation errors read it.
enum Mapped<'expr, 'db, DB: DatabaseLike> {
    /// A column, written as it is or cast to a type of the same Rust type.
    Column(&'db DB::Column),
    /// A literal, with the type a numeric literal is cast to.
    Literal(&'expr Value, Option<&'expr DataType>),
    /// A call to `now()`.
    Now,
    /// A call to `length` of a column.
    Length(&'expr Function, &'db DB::Column),
    /// Any other operand.
    Other,
}

pub(super) struct TranslateExpression<'workspace, 'db, DB: DatabaseLike> {
    check_constraint: &'db DB::CheckConstraint,
    workspace: &'workspace Workspace,
    contextual_columns: &'workspace [&'db DB::Column],
    database: &'db DB,
}

impl<'workspace, 'db, DB> TranslateExpression<'workspace, 'db, DB>
where
    DB: DatabaseLike,
{
    pub(super) fn new(
        check_constraint: &'db DB::CheckConstraint,
        workspace: &'workspace Workspace,
        contextual_columns: &'workspace [&'db DB::Column],
        database: &'db DB,
    ) -> Self {
        Self { check_constraint, workspace, contextual_columns, database }
    }

    /// Returns the error reporting that the check constraint uses an
    /// untranslatable construct.
    fn unsupported(&self, reason: UnsupportedCheck) -> Error {
        Error::UnsupportedCheckConstraint {
            check: self.check_constraint.expression(self.database).to_string(),
            reason,
        }
    }

    /// Returns the table of the check constraint.
    fn table(&self) -> Result<&'db DB::Table, LookupError> {
        self.check_constraint.table(self.database)
    }

    /// Returns the tokens of the name of the table of the check constraint.
    fn table_name(&self) -> Result<TokenStream, LookupError> {
        let table_ident = self.table()?.table_snake_ident();
        Ok(quote! { <crate::#table_ident::table as ::diesel_builders::TableExt>::TABLE_NAME })
    }

    /// Returns the tokens of the names of the provided columns, each once.
    fn column_names(&self, columns: &[&'db DB::Column]) -> Result<Vec<TokenStream>, LookupError> {
        let table_ident = self.table()?.table_snake_ident();
        let mut seen: Vec<&DB::Column> = Vec::with_capacity(columns.len());
        let mut names = Vec::with_capacity(columns.len());
        for &column in columns {
            if seen.contains(&column) {
                continue;
            }
            seen.push(column);
            let column_ident = column.column_snake_ident();
            names.push(quote! { crate::#table_ident::#column_ident::NAME });
        }
        Ok(names)
    }

    /// Returns the function the call reaches, or `None` for an expression
    /// PostgreSQL's grammar writes like a call, such as `CURRENT_TIMESTAMP`.
    ///
    /// Of several overloads the call may reach, the first is returned.
    fn function(&self, call: &Function) -> Result<Option<&'db DB::Function>, LookupError> {
        Ok(self.check_constraint.functions_reached_by(call, self.database)?.next())
    }

    /// Returns the requested column of the check constraint.
    fn column(&self, name: &str) -> Result<&'db DB::Column, LookupError> {
        let column = self.check_constraint.column(self.database, name, IdentifierCase::Exact)?;
        column.ok_or_else(|| ObjectKind::Column.not_in_database(name))
    }

    /// Returns whether the column is the one being validated on its own,
    /// whose value is always present.
    fn is_contextual_column(&self, column: &DB::Column) -> bool {
        self.contextual_columns.contains(&column)
    }

    /// Returns whether the column may hold NULL where the check reads it.
    fn is_optional_column(&self, column: &DB::Column) -> Result<bool, LookupError> {
        Ok(column.is_nullable(self.database)? && !self.is_contextual_column(column))
    }

    /// Returns the Rust type of the column.
    fn column_type(&self, column: &DB::Column) -> Result<ExternalTypeRef<'workspace>, Error> {
        column.external_postgres_type(self.workspace, self.database).ok_or_else(|| {
            self.unsupported(UnsupportedCheck::ColumnType(format!(
                "{}.{}",
                column.table(self.database).table_name(),
                column.column_name()
            )))
        })
    }

    /// Translates the check constraint sub-expression into the check that
    /// returns an error when it evaluates to FALSE.
    pub(super) fn parse(&self, expr: &Expr) -> Result<Check, Error> {
        if let Some(check) = self.map_expr_to_validation_error(expr)? {
            return Ok(check);
        }
        if let Expr::Function(function) = unnest(expr) {
            return self.validation_call(function);
        }

        let operand = self.operand(expr, None)?;
        if !operand.ty.is_bool() {
            return Err(self.unsupported(UnsupportedCheck::Expression(expr.to_string())));
        }
        let violated = if operand.nullable {
            let tokens = operand.operand();
            quote! { #tokens == Some(false) }
        } else {
            self.violation(expr, &operand)?
        };
        let table_name = self.table_name()?;
        let fields = self.column_names(&operand.columns)?;
        let check = expr.to_string();
        Ok(Check::Guard {
            violated,
            error: quote! {
                ::validation_errors::ValidationError::check_violated(
                    #table_name,
                    &[#(#fields),*],
                    #check,
                )
            },
        })
    }

    /// Returns the condition under which the boolean expression, which
    /// cannot be NULL and translates to `operand`, is FALSE.
    fn violation(
        &self,
        expr: &Expr,
        operand: &Operand<'workspace, 'db, DB>,
    ) -> Result<TokenStream, Error> {
        if let Expr::UnaryOp { op: UnaryOperator::Not, expr: negated } = unnest(expr) {
            let negated = self.operand(negated, None)?;
            if negated.binding != Binding::Block {
                return Ok(negated.tokens);
            }
        }
        // `NOT BETWEEN` is FALSE when the value is neither below the lower
        // bound nor above the upper bound.
        if let Expr::Between { expr: value, negated: true, low, high } = unnest(expr) {
            let not_below = self.negated_comparison(value, Comparison::Lt, low)?;
            let not_above = self.negated_comparison(value, Comparison::Gt, high)?;
            return Ok(quote! { #not_below && #not_above });
        }
        // `IS JSON` is FALSE when `IS NOT JSON` is TRUE, and the reverse.
        if let Expr::IsJson { expr: text, kind: None, unique_keys: None, negated } = unnest(expr) {
            return Ok(self.json_test(text, !*negated)?.tokens);
        }
        if let Expr::BinaryOp { left, op, right } = unnest(expr) {
            if let Some((inner, holds_when_true)) = boolean_literal_comparison(left, op, right) {
                let inner_operand = self.operand(inner, None)?;
                return if holds_when_true {
                    self.violation(inner, &inner_operand)
                } else {
                    Ok(inner_operand.operand())
                };
            }
            if let Some((left_row, right_row)) = row_operands(left, right) {
                // No member is NULL, so the comparison is FALSE exactly when
                // its negation is TRUE.
                return Ok(self.row_comparison(expr, left_row, op, right_row, true)?.operand());
            }
            if let Some(comparison) = Comparison::of(op) {
                return self.negated_comparison(left, comparison, right);
            }
        }
        let tokens = operand.operand();
        Ok(quote! { !#tokens })
    }

    /// Translates the negation of a comparison that cannot be NULL, the
    /// comparison with the opposite operator, since its operands are read in
    /// a total order.
    fn negated_comparison(
        &self,
        left: &Expr,
        comparison: Comparison,
        right: &Expr,
    ) -> Result<TokenStream, Error> {
        if let Some((integer, comparison, bound)) =
            self.integer_comparison(left, comparison, right)?
        {
            return self.negated_comparison(integer, comparison, &bound);
        }
        let (left_operand, right_operand) = self.operand_pair(left, right, None)?;
        let (left_reading, right_reading) = self.readings(&left_operand, &right_operand)?;
        if let Some((length, empty)) =
            Self::emptiness_comparison(left, &left_operand, comparison, right, &right_operand)
        {
            return Ok(self.emptiness_operand(length, !empty)?.operand());
        }
        let opposite = comparison.negated().operator();
        let left_tokens = left_reading.read(left_operand.operand());
        let right_tokens = right_reading.read(right_operand.operand());
        Ok(quote! { #left_tokens #opposite #right_tokens })
    }

    /// Splits a comparison of a call to `length` or `octet_length` with an
    /// operand that translates to the literal 0 or 1 into the call and whether
    /// the comparison is TRUE exactly when the measured value is empty or
    /// exactly when it is not.
    fn emptiness_comparison<'expr>(
        left: &'expr Expr,
        left_operand: &Operand<'workspace, 'db, DB>,
        comparison: Comparison,
        right: &'expr Expr,
        right_operand: &Operand<'workspace, 'db, DB>,
    ) -> Option<(&'expr Function, bool)> {
        let (length, comparison, bound) = match (unnest(left), unnest(right)) {
            (Expr::Function(length), _) => (length, comparison, right_operand),
            (_, Expr::Function(length)) => (length, comparison.swapped(), left_operand),
            _ => return None,
        };
        if !is_call_to(length, "length") && !is_call_to(length, "octet_length") {
            return None;
        }
        Some((length, tests_emptiness(comparison, small_usize_literal(&bound.tokens)?)?))
    }

    /// Maps the expression to a dedicated validation error, when one exists
    /// for its shape.
    fn map_expr_to_validation_error(&self, expr: &Expr) -> Result<Option<Check>, Error> {
        let Expr::BinaryOp { left, right, op } = unnest(expr) else {
            return Ok(None);
        };
        let Some(comparison) = Comparison::of(op) else {
            return Ok(None);
        };
        if let Some((integer, comparison, bound)) =
            self.integer_comparison(left, comparison, right)?
        {
            return self.map_comparison_to_validation_error(integer, comparison, &bound);
        }
        self.map_comparison_to_validation_error(left, comparison, right)
    }

    /// Maps the comparison to a dedicated validation error, when one exists
    /// for its shape.
    fn map_comparison_to_validation_error(
        &self,
        left: &Expr,
        comparison: Comparison,
        right: &Expr,
    ) -> Result<Option<Check>, Error> {
        Ok(match (self.mapped_operand(left)?, self.mapped_operand(right)?) {
            (Mapped::Column(column), Mapped::Literal(value, cast)) => {
                self.map_value_expr_to_single_field_error(column, value, cast, comparison)?
            }
            (Mapped::Literal(value, cast), Mapped::Column(column)) => {
                self.map_value_expr_to_single_field_error(
                    column,
                    value,
                    cast,
                    comparison.swapped(),
                )?
            }
            (Mapped::Column(column), Mapped::Now) => {
                self.map_expr_to_in_the_past_error(column, comparison)?
            }
            (Mapped::Length(func, column), Mapped::Literal(value, None)) => {
                self.map_expr_to_max_length_error(func, column, value, comparison)?
            }
            (Mapped::Column(left), Mapped::Column(right)) => {
                self.map_expr_to_double_field_error(left, right, comparison)?
            }
            _ => None,
        })
    }

    /// Returns the operand as the dedicated validation errors read it.
    fn mapped_operand<'expr>(&self, expr: &'expr Expr) -> Result<Mapped<'expr, 'db, DB>, Error> {
        let expr = through_kept_casts(expr);
        match expr {
            Expr::Value(ValueWithSpan { value, .. }) => Ok(Mapped::Literal(value, None)),
            Expr::Cast { kind: CastKind::DoubleColon, expr: literal, data_type, format: None }
                if matches!(literal_value(literal), Some(Value::Number(..))) =>
            {
                Ok(literal_value(literal)
                    .map_or(Mapped::Other, |value| Mapped::Literal(value, Some(data_type))))
            }
            Expr::Function(function) if is_now(expr) && call_arguments(function).is_empty() => {
                Ok(Mapped::Now)
            }
            Expr::Function(function) if is_call_to(function, "length") => {
                let [FunctionArg::Unnamed(FunctionArgExpr::Expr(argument))] =
                    call_arguments(function)
                else {
                    return Ok(Mapped::Other);
                };
                Ok(self
                    .mapped_column(argument)?
                    .map_or(Mapped::Other, |column| Mapped::Length(function, column)))
            }
            _ => Ok(self.mapped_column(expr)?.map_or(Mapped::Other, Mapped::Column)),
        }
    }

    /// Returns the column the expression reads, written as it is or cast to
    /// a type the generated code reads it as unchanged, as PostgreSQL prints
    /// a `character varying` column it compares as `text`.
    fn mapped_column(&self, expr: &Expr) -> Result<Option<&'db DB::Column>, Error> {
        match unnest(expr) {
            Expr::Identifier(ident) => Ok(Some(self.column(&ident.value)?)),
            Expr::Cast { kind: CastKind::DoubleColon, expr: operand, data_type, format: None } => {
                let Some(column) = self.mapped_column(operand)? else {
                    return Ok(None);
                };
                let unchanged = matches!(
                    cast_conversion(operand, data_type, self.table()?, self.database)?,
                    Some(Conversion::Unchanged)
                );
                Ok((unchanged && self.cast_type(data_type) == Some(self.column_type(column)?))
                    .then_some(column))
            }
            _ => Ok(None),
        }
    }

    /// Maps `column < NOW()` and `column <= NOW()` to the in-the-past error.
    fn map_expr_to_in_the_past_error(
        &self,
        column: &'db DB::Column,
        comparison: Comparison,
    ) -> Result<Option<Check>, Error> {
        if self.is_optional_column(column)? {
            return Ok(None);
        }
        let operator = match comparison {
            Comparison::Lt => quote! { >= },
            Comparison::LtEq => quote! { > },
            _ => return Ok(None),
        };
        let column_ident = column.column_snake_ident();
        let table_ident = self.table()?.table_snake_ident();
        let table_name = self.table_name()?;
        Ok(Some(Check::Guard {
            violated: quote! { *#column_ident #operator ::rosetta_utc::TimestampUTC::now() },
            error: quote! {
                ::validation_errors::ValidationError::in_the_future(
                    #table_name,
                    crate::#table_ident::#column_ident::NAME,
                )
            },
        }))
    }

    /// Maps `length(column) <op> n` to the maximum length error.
    fn map_expr_to_max_length_error(
        &self,
        func: &Function,
        column: &'db DB::Column,
        value: &Value,
        comparison: Comparison,
    ) -> Result<Option<Check>, Error> {
        let violation = match comparison {
            Comparison::Lt => quote! { >= },
            Comparison::LtEq => quote! { > },
            _ => return Ok(None),
        };
        if self.is_optional_column(column)? {
            return Ok(None);
        }
        let column_ident = column.column_snake_ident();
        let table_ident = self.table()?.table_snake_ident();
        let table_name = self.table_name()?;
        let max_length = self.parse_value(value, Some(self.workspace.usize()))?.0;
        let violated = if let Some(empty) =
            small_usize_literal(&max_length).and_then(|bound| tests_emptiness(comparison, bound))
        {
            self.emptiness_operand(func, !empty)?.operand()
        } else {
            quote! { #column_ident.chars().count() #violation #max_length }
        };
        Ok(Some(Check::Guard {
            violated,
            error: quote! {
                ::validation_errors::ValidationError::exceeds_max_length(
                    #table_name,
                    crate::#table_ident::#column_ident::NAME,
                    #max_length
                )
            },
        }))
    }

    /// Maps a comparison between two columns to the dedicated error of its
    /// operator, reading integers of different types by value and floats in
    /// PostgreSQL's order.
    fn map_expr_to_double_field_error(
        &self,
        left_column: &'db DB::Column,
        right_column: &'db DB::Column,
        comparison: Comparison,
    ) -> Result<Option<Check>, Error> {
        let constructor = match comparison {
            Comparison::NotEq => quote! { equal },
            Comparison::LtEq => quote! { smaller_than },
            Comparison::Lt => quote! { strictly_smaller_than },
            Comparison::Gt => quote! { strictly_greater_than },
            Comparison::GtEq => quote! { greater_than },
            Comparison::Eq => return Ok(None),
        };
        let violation = comparison.negated().operator();
        let table_ident = self.table()?.table_snake_ident();
        let table_name = self.table_name()?;
        let left_ident = left_column.column_snake_ident();
        let right_ident = right_column.column_snake_ident();
        let (left_type, right_type) =
            (self.column_type(left_column)?, self.column_type(right_column)?);
        let (left_value, right_value) = if left_type == right_type {
            match Reading::of_float(left_type) {
                Some(reading) => {
                    (reading.read(quote! { *#left_ident }), reading.read(quote! { *#right_ident }))
                }
                None => (quote! { #left_ident }, quote! { #right_ident }),
            }
        } else {
            let Some((left_reading, right_reading)) =
                Reading::widening(left_type).zip(Reading::widening(right_type))
            else {
                return Ok(None);
            };
            (
                left_reading.read(quote! { *#left_ident }),
                right_reading.read(quote! { *#right_ident }),
            )
        };
        let comparison = match (
            self.is_optional_column(left_column)?,
            self.is_optional_column(right_column)?,
        ) {
            (true, true) => {
                quote! {
                    #left_ident.as_ref().is_some_and(|#left_ident|
                        #right_ident.as_ref().is_some_and(|#right_ident| #left_value #violation #right_value)
                    )
                }
            }
            (true, false) => {
                quote! {
                    #left_ident.as_ref().is_some_and(|#left_ident| #left_value #violation #right_value)
                }
            }
            (false, true) => {
                quote! {
                    #right_ident.as_ref().is_some_and(|#right_ident| #left_value #violation #right_value)
                }
            }
            (false, false) => quote! { #left_value #violation #right_value },
        };
        Ok(Some(Check::Guard {
            violated: comparison,
            error: quote! {
                ::validation_errors::ValidationError::#constructor(
                    #table_name,
                    crate::#table_ident::#left_ident::NAME,
                    crate::#table_ident::#right_ident::NAME,
                )
            },
        }))
    }

    /// Maps a comparison between a column that cannot be NULL and a literal,
    /// written as it is or cast to the type of the column, to the dedicated
    /// error of its operator.
    fn map_value_expr_to_single_field_error(
        &self,
        column: &'db DB::Column,
        value: &Value,
        cast: Option<&DataType>,
        comparison: Comparison,
    ) -> Result<Option<Check>, Error> {
        if self.is_optional_column(column)? {
            return Ok(None);
        }
        let column_ident = column.column_snake_ident();
        let table_ident = self.table()?.table_snake_ident();
        let table_name = self.table_name()?;
        if comparison == Comparison::NotEq {
            if !column.data_type(self.database).is_textual(self.database)
                || *value != Value::SingleQuotedString(String::new())
            {
                return Ok(None);
            }
            return Ok(Some(Check::Guard {
                violated: quote! { #column_ident.is_empty() },
                error: quote! {
                    ::validation_errors::ValidationError::empty(
                        #table_name,
                        crate::#table_ident::#column_ident::NAME
                    )
                },
            }));
        }
        let column_type = self.column_type(column)?;
        if !column_type.is_numeric()
            || cast.is_some_and(|data_type| self.cast_type(data_type) != Some(column_type))
        {
            return Ok(None);
        }
        let constructor = match comparison {
            Comparison::LtEq => quote! { smaller_than_value },
            Comparison::Lt => quote! { strictly_smaller_than_value },
            Comparison::Gt => quote! { strictly_greater_than_value },
            Comparison::GtEq => quote! { greater_than_value },
            Comparison::Eq | Comparison::NotEq => return Ok(None),
        };
        let violation = comparison.negated().operator();
        let column_value = self.parse_value(value, Some(column_type))?.0;
        let float_value = self.parse_value(value, Some(self.workspace.f64()))?.0;
        let violated = if let Some(reading) = Reading::of_float(column_type) {
            let column = reading.read(quote! { *#column_ident });
            let bound = reading.read(column_value);
            quote! { #column #violation #bound }
        } else {
            quote! { #column_ident #violation &#column_value }
        };
        Ok(Some(Check::Guard {
            violated,
            error: quote! {
                ::validation_errors::ValidationError::#constructor(
                    #table_name,
                    crate::#table_ident::#column_ident::NAME,
                    #float_value
                )
            },
        }))
    }

    /// Translates the literal into a Rust value of the hinted type, which a
    /// quoted literal takes as PostgreSQL types a literal of unknown type.
    fn parse_value(
        &self,
        value: &Value,
        type_hint: Option<ExternalTypeRef<'workspace>>,
    ) -> Result<(TokenStream, ExternalTypeRef<'workspace>), Error> {
        match value {
            Value::Boolean(value) => Ok((quote! { #value }, self.workspace.bool())),
            Value::Number(number, _) => {
                let ty = type_hint.ok_or_else(|| {
                    self.unsupported(UnsupportedCheck::UntypedNumber(number.clone()))
                })?;
                let tokens = ty.cast(Literal::Number(number)).map_err(|_| {
                    self.unsupported(UnsupportedCheck::MixedTypes {
                        left: type_name(ty),
                        right: number.clone(),
                    })
                })?;
                Ok((tokens, ty))
            }
            Value::SingleQuotedString(string) => {
                match type_hint {
                    Some(ty) => Ok((self.typed_string(value, string, ty)?, ty)),
                    None => Ok((quote! { #string }, self.workspace.string())),
                }
            }
            other => Err(self.unsupported(UnsupportedCheck::Expression(other.to_string()))),
        }
    }

    /// Translates the text of the quoted literal into a Rust value of the
    /// type.
    fn typed_string(
        &self,
        value: &Value,
        string: &str,
        ty: ExternalTypeRef<'workspace>,
    ) -> Result<TokenStream, Error> {
        ty.cast(Literal::Quoted(string)).map_err(|error| {
            self.unsupported(match error {
                LiteralError::NotANumber => UnsupportedCheck::NotANumber(value.to_string()),
                LiteralError::Unrepresentable => {
                    UnsupportedCheck::MixedTypes { left: type_name(ty), right: value.to_string() }
                }
            })
        })
    }

    /// Returns the comparison of an integer with a `numeric` constant as the
    /// integer, the comparison and the integer literal PostgreSQL finds it
    /// TRUE for the same integers with, or `None` for any other comparison.
    fn integer_comparison<'expr>(
        &self,
        left: &'expr Expr,
        comparison: Comparison,
        right: &'expr Expr,
    ) -> Result<Option<(&'expr Expr, Comparison, Expr)>, Error> {
        let bounded =
            integer_comparison(left, comparison.into(), right, self.table()?, self.database)?;
        Ok(bounded.and_then(|(integer, operator, bound)| {
            let comparison = Comparison::of(&operator.binary())?;
            Some((integer, comparison, Expr::value(Value::Number(bound.to_string(), false))))
        }))
    }

    /// Returns the Rust type of the SQL type a value is cast to.
    fn cast_type(&self, data_type: &DataType) -> Option<ExternalTypeRef<'workspace>> {
        self.workspace.external_postgres_type(&normalize_postgres_type(&data_type.to_string()))
    }

    /// Returns the operand of a literal translated into the tokens of a
    /// value of the type.
    fn literal_operand(
        tokens: TokenStream,
        ty: ExternalTypeRef<'workspace>,
    ) -> Operand<'workspace, 'db, DB> {
        Operand {
            tokens,
            binding: Binding::Postfix,
            nullable: false,
            by_reference: ty.is_string(),
            borrowed: None,
            ty,
            columns: Vec::new(),
        }
    }

    /// Translates the column into the value the check reads.
    fn column_operand(
        &self,
        column: &'db DB::Column,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let ty = self.column_type(column)?;
        let nullable = self.is_optional_column(column)?;
        let ident = column.column_snake_ident();
        let (tokens, binding, by_reference, borrowed) = if ty.is_string() {
            let tokens = if nullable {
                quote! { #ident.as_deref() }
            } else {
                quote! { #ident.as_str() }
            };
            (tokens, Binding::Postfix, true, None)
        } else if ty.supports_copy() {
            (quote! { *#ident }, Binding::Prefix, false, Some(quote! { #ident }))
        } else {
            let tokens = if nullable {
                quote! { #ident.as_ref() }
            } else {
                quote! { #ident }
            };
            (tokens, Binding::Postfix, true, None)
        };
        Ok(Operand { tokens, binding, nullable, by_reference, borrowed, ty, columns: vec![column] })
    }

    /// Translates both operands of a binary operator, giving a literal the
    /// type of the other operand.
    fn operand_pair(
        &self,
        left: &Expr,
        right: &Expr,
        type_hint: Option<ExternalTypeRef<'workspace>>,
    ) -> Result<(Operand<'workspace, 'db, DB>, Operand<'workspace, 'db, DB>), Error> {
        if takes_type_hint(left) && !takes_type_hint(right) {
            let right = self.operand(right, type_hint)?;
            Ok((self.operand(left, Some(right.ty))?, right))
        } else {
            let left = self.operand(left, type_hint)?;
            let right = self.operand(right, Some(left.ty))?;
            Ok((left, right))
        }
    }

    /// Returns how a comparison reads each of its operands, which have one
    /// type, are integers, which PostgreSQL compares by value whatever their
    /// types, or are a `real` and a `double precision`, which PostgreSQL
    /// compares as `double precision`.
    fn readings(
        &self,
        left: &Operand<'workspace, 'db, DB>,
        right: &Operand<'workspace, 'db, DB>,
    ) -> Result<(Reading, Reading), Error> {
        if left.ty == right.ty {
            return Ok((Reading::of(left), Reading::of(right)));
        }
        if let Some(readings) =
            Reading::float_widening(left.ty).zip(Reading::float_widening(right.ty))
        {
            return Ok(readings);
        }
        Reading::widening(left.ty)
            .zip(Reading::widening(right.ty))
            .ok_or_else(|| self.mixed_types(left.ty, right.ty))
    }

    /// Returns the error reporting operands of types the operator cannot
    /// combine.
    fn mixed_types(&self, left: ExternalTypeRef<'_>, right: ExternalTypeRef<'_>) -> Error {
        self.unsupported(UnsupportedCheck::MixedTypes {
            left: type_name(left),
            right: type_name(right),
        })
    }

    /// Combines two operands, returning NULL when either is NULL.
    fn lift(
        left: Operand<'workspace, 'db, DB>,
        right: Operand<'workspace, 'db, DB>,
        ty: ExternalTypeRef<'workspace>,
        combine: impl Fn(TokenStream, TokenStream) -> TokenStream,
    ) -> Operand<'workspace, 'db, DB> {
        let nullable = left.nullable || right.nullable;
        let (tokens, binding) = if nullable {
            let (left_option, right_option) = (left.as_option_receiver(), right.as_option());
            let combined = combine(quote! { left }, quote! { right });
            (
                quote! { #left_option.zip(#right_option).map(|(left, right)| #combined) },
                Binding::Postfix,
            )
        } else {
            (combine(left.operand(), right.operand()), Binding::Loose)
        };
        let mut columns = left.columns;
        columns.extend(right.columns);
        Operand { tokens, binding, nullable, by_reference: false, borrowed: None, ty, columns }
    }

    /// Negates a boolean operand, NULL when it is NULL.
    fn not(operand: Operand<'workspace, 'db, DB>) -> Operand<'workspace, 'db, DB> {
        let (tokens, binding) = if operand.nullable {
            let receiver = operand.receiver();
            (quote! { #receiver.map(|value| !value) }, Binding::Postfix)
        } else {
            let negated = operand.operand();
            (quote! { !#negated }, Binding::Prefix)
        };
        Operand { tokens, binding, by_reference: false, borrowed: None, ..operand }
    }

    /// Combines two boolean operands with SQL's AND or OR.
    fn logical(
        &self,
        op: &BinaryOperator,
        left: Operand<'workspace, 'db, DB>,
        right: Operand<'workspace, 'db, DB>,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        if !left.ty.is_bool() || !right.ty.is_bool() {
            return Err(self.unsupported(UnsupportedCheck::Operator(op.to_string())));
        }
        let is_and = *op == BinaryOperator::And;
        // FALSE decides an AND and TRUE decides an OR, whatever the other
        // operand, while the other literal leaves the other operand's value.
        let absorbing = !is_and;
        let mut columns = left.columns.clone();
        columns.extend(right.columns.iter().copied());
        let bool_type = self.workspace.bool();
        if left.constant() == Some(absorbing) || right.constant() == Some(absorbing) {
            return Ok(Operand {
                tokens: quote! { #absorbing },
                binding: Binding::Postfix,
                nullable: false,
                by_reference: false,
                borrowed: None,
                ty: bool_type,
                columns,
            });
        }
        if left.constant().is_some() {
            return Ok(Operand { columns, ..right });
        }
        if right.constant().is_some() {
            return Ok(Operand { columns, ..left });
        }
        let nullable = left.nullable || right.nullable;
        let (tokens, binding) = if nullable {
            let (left_option, right_option) = (left.as_option(), right.as_option());
            let tokens = quote! {
                match (#left_option, #right_option) {
                    (Some(#absorbing), _) | (_, Some(#absorbing)) => Some(#absorbing),
                    (Some(_), Some(_)) => Some(!#absorbing),
                    _ => None,
                }
            };
            (tokens, Binding::Loose)
        } else if is_and {
            let (left, right) = (left.term(Binding::And), right.term(Binding::And));
            (quote! { #left && #right }, Binding::And)
        } else {
            let (left, right) = (left.term(Binding::Or), right.term(Binding::Or));
            (quote! { #left || #right }, Binding::Or)
        };
        Ok(Operand {
            tokens,
            binding,
            nullable,
            by_reference: false,
            borrowed: None,
            ty: bool_type,
            columns,
        })
    }

    /// Translates a searched `CASE` between booleans into an `if` chain, which
    /// evaluates the conditions in order up to the first that is TRUE and then
    /// its result alone, NULL when none is TRUE and there is no `ELSE`.
    fn searched_case(
        &self,
        case: &Expr,
        conditions: &[CaseWhen],
        else_result: Option<&Expr>,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let boolean = |expr: &Expr| {
            let operand = self.operand(expr, None)?;
            if operand.ty.is_bool() {
                Ok(operand)
            } else {
                Err(self.unsupported(UnsupportedCheck::Expression(case.to_string())))
            }
        };
        let result = |expr: Option<&Expr>| {
            match expr {
                Some(expr) if !is_null_boolean(expr) => boolean(expr),
                _ => {
                    Ok(Operand {
                        nullable: true,
                        ..Self::literal_operand(quote! { None::<bool> }, self.workspace.bool())
                    })
                }
            }
        };

        let mut columns = Vec::new();
        let mut branches = Vec::with_capacity(conditions.len());
        let mut default = None;
        for CaseWhen { condition, result: chosen } in conditions {
            let condition = boolean(condition)?;
            columns.extend(condition.columns.iter().copied());
            // A condition that is always FALSE never chooses its result, and
            // one that is always TRUE leaves the rest of the `CASE` unread.
            match condition.constant() {
                Some(false) => {}
                Some(true) => {
                    default = Some(result(Some(chosen))?);
                    break;
                }
                None => {
                    let chosen = result(Some(chosen))?;
                    columns.extend(chosen.columns.iter().copied());
                    branches.push((condition, chosen));
                }
            }
        }
        let default = match default {
            Some(default) => default,
            None => result(else_result)?,
        };
        columns.extend(default.columns.iter().copied());
        if branches.is_empty() {
            return Ok(Operand { columns, ..default });
        }
        Ok(Operand { columns, ..Self::if_chain(branches, default) })
    }

    /// Joins boolean results, each chosen by the condition it is paired with,
    /// and the default into an `if` chain.
    fn if_chain(
        branches: Vec<(Operand<'workspace, 'db, DB>, Operand<'workspace, 'db, DB>)>,
        default: Operand<'workspace, 'db, DB>,
    ) -> Operand<'workspace, 'db, DB> {
        let nullable = default.nullable || branches.iter().any(|(_, chosen)| chosen.nullable);
        let value = |operand: Operand<'workspace, 'db, DB>| {
            if nullable { operand.as_option() } else { operand.tokens }
        };
        let mut conditions: Vec<TokenStream> = Vec::with_capacity(branches.len());
        let mut results: Vec<TokenStream> = Vec::with_capacity(branches.len());
        for (condition, chosen) in branches {
            // An `if` does not take a block as its condition.
            let condition = if condition.nullable || condition.binding == Binding::Block {
                let condition = condition.as_option_receiver();
                quote! { #condition == Some(true) }
            } else {
                condition.tokens
            };
            let chosen = value(chosen);
            match (conditions.last_mut(), results.last()) {
                (Some(previous), Some(result)) if result.to_string() == chosen.to_string() => {
                    previous.extend(quote! { || #condition });
                }
                _ => {
                    conditions.push(condition);
                    results.push(chosen);
                }
            }
        }
        let ty = default.ty;
        let mut otherwise = value(default);
        // A last condition choosing between the two boolean literals is itself
        // the result, or its negation.
        let negated = match (results.last(), otherwise.to_string().as_str()) {
            (Some(result), "false") if result.to_string() == "true" => Some(false),
            (Some(result), "true") if result.to_string() == "false" => Some(true),
            _ => None,
        };
        if let Some(negated) = negated
            && let Some(condition) = conditions.pop()
        {
            results.pop();
            otherwise = if negated {
                quote! { !(#condition) }
            } else {
                condition
            };
        }
        let (tokens, binding) = if conditions.is_empty() {
            (otherwise, Binding::Loose)
        } else {
            (quote! { #(if #conditions { #results } else)* { #otherwise } }, Binding::Block)
        };
        Operand {
            tokens,
            binding,
            nullable,
            by_reference: false,
            borrowed: None,
            ty,
            columns: Vec::new(),
        }
    }

    /// Translates `IS NULL` or `IS NOT NULL`, which is never NULL itself.
    fn null_test(&self, expr: &Expr, is_null: bool) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let operand = self.operand(expr, None)?;
        let tokens = match (operand.nullable, is_null) {
            (true, true) => {
                let tokens = operand.receiver();
                quote! { #tokens.is_none() }
            }
            (true, false) => {
                let tokens = operand.receiver();
                quote! { #tokens.is_some() }
            }
            (false, is_null) => {
                let never_null = !is_null;
                quote! { #never_null }
            }
        };
        Ok(Operand {
            tokens,
            binding: Binding::Postfix,
            nullable: false,
            by_reference: false,
            borrowed: None,
            ty: self.workspace.bool(),
            columns: operand.columns,
        })
    }

    /// Translates the expression into the Rust value it evaluates to.
    #[expect(clippy::too_many_lines, reason = "one arm per translated kind of SQL expression")]
    fn operand(
        &self,
        expr: &Expr,
        type_hint: Option<ExternalTypeRef<'workspace>>,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        if let Some(matched) = pattern_match(expr) {
            return self.pattern_operand(expr, matched, false);
        }
        if let Some((needle, list)) = listed(expr) {
            return self.in_list(needle, list, false);
        }
        if let Some((needle, list)) = unlisted(expr) {
            return self.in_list(needle, list, true);
        }
        match expr {
            Expr::Nested(inner) => self.operand(inner, type_hint),
            Expr::Cast { kind, expr: inner, data_type, format: None, .. }
                if *kind == CastKind::DoubleColon =>
            {
                if let Expr::Value(ValueWithSpan {
                    value: value @ Value::SingleQuotedString(string),
                    ..
                }) = unnest(inner)
                {
                    return match self.cast_type(data_type) {
                        Some(ty) => {
                            Ok(Self::literal_operand(self.typed_string(value, string, ty)?, ty))
                        }
                        None => self.operand(inner, type_hint),
                    };
                }
                if let Expr::Value(ValueWithSpan { value: Value::Null, .. }) = unnest(inner) {
                    return self.operand(inner, type_hint);
                }
                self.cast(expr, inner, data_type, type_hint)
            }
            Expr::Cast { .. } => Err(self.unsupported(UnsupportedCheck::Cast(expr.to_string()))),
            Expr::Identifier(ident) => self.column_operand(self.column(&ident.value)?),
            Expr::Value(ValueWithSpan { value, .. }) => {
                let (tokens, ty) = self.parse_value(value, type_hint)?;
                Ok(Self::literal_operand(tokens, ty))
            }
            Expr::IsNull { expr: inner, .. } => self.null_test(inner, true),
            Expr::IsNotNull { expr: inner, .. } => self.null_test(inner, false),
            Expr::Function(function) if is_call_to(function, "length") => {
                self.unary_builtin_operand(
                    function,
                    |ty| measures(function, ty),
                    self.workspace.usize(),
                    |text| quote! { #text.chars().count() },
                )
            }
            Expr::Function(function) if is_call_to(function, "octet_length") => {
                self.unary_builtin_operand(
                    function,
                    |ty| measures(function, ty),
                    self.workspace.usize(),
                    |value| quote! { #value.len() },
                )
            }
            Expr::Function(function) if is_call_to(function, "lower") => {
                self.unary_builtin_operand(
                    function,
                    ExternalTypeRef::is_string,
                    self.workspace.string(),
                    |text| quote! { #text.to_lowercase() },
                )
            }
            Expr::Function(function) if is_call_to(function, "upper") => {
                self.unary_builtin_operand(
                    function,
                    ExternalTypeRef::is_string,
                    self.workspace.string(),
                    |text| quote! { #text.to_uppercase() },
                )
            }
            Expr::Function(function)
                if is_call_to(function, "jsonb_typeof") || is_call_to(function, "json_typeof") =>
            {
                self.json_typeof_operand(function)
            }
            Expr::Function(function) if is_now(expr) => self.now_operand(function, type_hint),
            Expr::Function(function) => self.function_operand(function),
            Expr::BinaryOp {
                left: text,
                op:
                    op @ (BinaryOperator::PGRegexMatch
                    | BinaryOperator::PGRegexIMatch
                    | BinaryOperator::PGRegexNotMatch
                    | BinaryOperator::PGRegexNotIMatch),
                right: pattern,
            } => self.regex_operand(text, op, pattern),
            Expr::IsJson { expr: text, kind: None, unique_keys: None, negated } => {
                self.json_test(text, *negated)
            }
            Expr::BinaryOp { left, op: op @ (BinaryOperator::And | BinaryOperator::Or), right } => {
                let left = self.operand(left, None)?;
                let right = self.operand(right, None)?;
                self.logical(op, left, right)
            }
            Expr::UnaryOp { op: UnaryOperator::Not, expr: negated } => self.negation(negated),
            Expr::Case { operand: None, conditions, else_result, .. } => {
                self.searched_case(expr, conditions, else_result.as_deref())
            }
            Expr::Between { expr: value, negated, low, high } => {
                self.between(value, low, high, *negated)
            }
            Expr::BinaryOp { left, op, right } => {
                if let Some((left_row, right_row)) = row_operands(left, right) {
                    return self.row_comparison(expr, left_row, op, right_row, false);
                }
                if let Some((inner, holds_when_true)) = boolean_literal_comparison(left, op, right)
                {
                    let inner = self.operand(inner, None)?;
                    return Ok(if holds_when_true { inner } else { Self::not(inner) });
                }
                if let Some(comparison) = Comparison::of(op) {
                    return self.comparison(left, comparison, right);
                }
                if let Some((now, interval, subtracted)) = now_shift(expr) {
                    return self.shifted_now_operand(now, interval, subtracted, type_hint);
                }
                let Some(operator) = arithmetic_operator(op) else {
                    return Err(self.unsupported(UnsupportedCheck::Operator(op.to_string())));
                };
                let (left, right) = self.operand_pair(left, right, type_hint)?;
                if left.ty != right.ty {
                    return Err(self.mixed_types(left.ty, right.ty));
                }
                if !left.ty.is_numeric() {
                    return Err(self.unsupported(UnsupportedCheck::Operator(op.to_string())));
                }
                let ty = left.ty;
                Ok(Self::lift(left, right, ty, |left, right| quote! { #left #operator #right }))
            }
            _ => Err(self.unsupported(UnsupportedCheck::Expression(expr.to_string()))),
        }
    }

    /// Translates `cast`, the cast of `operand` to `data_type`, applying the
    /// conversion PostgreSQL applies, NULL when the operand is NULL.
    ///
    /// A conversion that fails returns its error from the generated
    /// validation, as PostgreSQL raises it.
    fn cast(
        &self,
        cast: &Expr,
        operand: &Expr,
        data_type: &DataType,
        type_hint: Option<ExternalTypeRef<'workspace>>,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let unsupported = || self.unsupported(UnsupportedCheck::Cast(cast.to_string()));
        let Some(conversion) = cast_conversion(operand, data_type, self.table()?, self.database)?
        else {
            return self.cast_number(operand, data_type).unwrap_or_else(|| Err(unsupported()));
        };
        let Conversion::FloatToInteger { float, integer } = conversion else {
            return self.operand(operand, type_hint);
        };
        let ty = self.cast_type(data_type).ok_or_else(unsupported)?;
        let value = self.operand(operand, None)?;
        let table_name = self.table_name()?;
        let fields = self.column_names(&value.columns)?;
        let narrowed = (integer != "Bigint").then(|| {
            let rust_type = ty.rust_type();
            quote! {
                .map(|rounded| #rust_type::try_from(rounded).expect("sql-values rounds within the integer type"))
            }
        });
        let (float, integer) = (format_ident!("{float}"), format_ident!("{integer}"));
        let convert = |float_value: &TokenStream| {
            quote! {
                ::sql_values::postgres::#float::from(#float_value)
                    .to_integer(::sql_values::postgres::IntegerType::#integer)
                    #narrowed
                    .map_err(|error| ::validation_errors::ValidationError::generic(
                        #table_name,
                        vec![#(#fields),*],
                        Box::new(error),
                    ))
            }
        };
        let tokens = if value.nullable {
            let receiver = value.receiver();
            let converted = convert(&quote! { value });
            quote! { #receiver.map(|value| #converted).transpose()? }
        } else {
            let converted = convert(&value.tokens);
            quote! { #converted? }
        };
        Ok(Operand {
            tokens,
            binding: Binding::Postfix,
            nullable: value.nullable,
            by_reference: false,
            borrowed: None,
            ty,
            columns: value.columns,
        })
    }

    /// Translates a numeric literal cast to a type it does not convert to
    /// unchanged, as PostgreSQL prints `(0.5)::double precision` for a
    /// `numeric` literal it compares with a `double precision`, into a literal
    /// of that type, or `None` for another operand or a type without a Rust
    /// type.
    fn cast_number(
        &self,
        operand: &Expr,
        data_type: &DataType,
    ) -> Option<Result<Operand<'workspace, 'db, DB>, Error>> {
        let Expr::Value(ValueWithSpan { value: value @ Value::Number(..), .. }) = unnest(operand)
        else {
            return None;
        };
        let ty = self.cast_type(data_type)?;
        Some(
            self.parse_value(value, Some(ty)).map(|(tokens, ty)| Self::literal_operand(tokens, ty)),
        )
    }

    /// Translates the comparison of two expressions, NULL when either is
    /// NULL, comparing a `String` computed by a function as `&str` and
    /// integers of different types by value.
    fn comparison(
        &self,
        left: &Expr,
        comparison: Comparison,
        right: &Expr,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        if let Some((integer, comparison, bound)) =
            self.integer_comparison(left, comparison, right)?
        {
            return self.comparison(integer, comparison, &bound);
        }
        let (left_operand, right_operand) = self.operand_pair(left, right, None)?;
        let (left_reading, right_reading) = self.readings(&left_operand, &right_operand)?;
        if let Some((length, empty)) =
            Self::emptiness_comparison(left, &left_operand, comparison, right, &right_operand)
        {
            return self.emptiness_operand(length, empty);
        }
        let operator = comparison.operator();
        Ok(Self::lift(left_operand, right_operand, self.workspace.bool(), |left, right| {
            let left = left_reading.read(left);
            let right = right_reading.read(right);
            quote! { #left #operator #right }
        }))
    }

    /// Translates SQL's NOT of the expression, NULL when it is NULL.
    ///
    /// The negation of `LIKE`, `ILIKE` and `IS JSON` is `NOT LIKE`, `NOT ILIKE`
    /// and `IS NOT JSON`, and the negation of a negation is its operand.
    fn negation(&self, expr: &Expr) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let expr = unnest(expr);
        if let Some(matched) = pattern_match(expr)
            && matched.matching != Matching::SimilarTo
        {
            return self.pattern_operand(expr, matched, true);
        }
        match expr {
            Expr::UnaryOp { op: UnaryOperator::Not, expr: negated } => {
                self.negation_operand(negated)
            }
            Expr::IsJson { expr: text, kind: None, unique_keys: None, negated } => {
                self.json_test(text, !*negated)
            }
            _ => Ok(Self::not(self.negation_operand(expr)?)),
        }
    }

    /// Translates the operand of SQL's NOT, which must be a boolean.
    fn negation_operand(&self, expr: &Expr) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let operand = self.operand(expr, None)?;
        if !operand.ty.is_bool() {
            return Err(
                self.unsupported(UnsupportedCheck::Operator(UnaryOperator::Not.to_string()))
            );
        }
        Ok(operand)
    }

    /// Translates `=` or `<>` between two row constructors, or its negation
    /// when `negated`, as PostgreSQL compares rows, `=` being the AND of the
    /// equalities of their members and `<>` the OR of their inequalities.
    fn row_comparison(
        &self,
        comparison: &Expr,
        left: &[Expr],
        op: &BinaryOperator,
        right: &[Expr],
        negated: bool,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let equal = match op {
            BinaryOperator::Eq => true,
            BinaryOperator::NotEq => false,
            _ => return Err(self.unsupported(UnsupportedCheck::Operator(op.to_string()))),
        };
        let (member_comparison, junction) = if equal == negated {
            (Comparison::NotEq, BinaryOperator::Or)
        } else {
            (Comparison::Eq, BinaryOperator::And)
        };
        let unsupported = || self.unsupported(UnsupportedCheck::Expression(comparison.to_string()));
        if left.len() != right.len() {
            return Err(unsupported());
        }
        self.joined_comparisons(left.iter().zip(right), member_comparison, &junction, unsupported)
    }

    /// Joins with `junction` the comparisons of each pair of expressions,
    /// returning the `empty` error when there is no pair.
    fn joined_comparisons<'expr>(
        &self,
        mut pairs: impl Iterator<Item = (&'expr Expr, &'expr Expr)>,
        comparison: Comparison,
        junction: &BinaryOperator,
        empty: impl FnOnce() -> Error,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let (first_left, first_right) = pairs.next().ok_or_else(empty)?;
        let mut translated = self.comparison(first_left, comparison, first_right)?;
        for (left, right) in pairs {
            let pair = self.comparison(left, comparison, right)?;
            translated = self.logical(junction, translated, pair)?;
        }
        Ok(translated)
    }

    /// Translates `IN` as the OR of the equalities of the needle with each
    /// item, and `NOT IN` as the AND of the inequalities, as PostgreSQL
    /// defines them.
    fn in_list(
        &self,
        needle: &Expr,
        list: &[Expr],
        negated: bool,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let (comparison, junction) = if negated {
            (Comparison::NotEq, BinaryOperator::And)
        } else {
            (Comparison::Eq, BinaryOperator::Or)
        };
        self.joined_comparisons(
            list.iter().map(|item| (needle, item)),
            comparison,
            &junction,
            || self.unsupported(UnsupportedCheck::Expression(format!("{needle} IN ()"))),
        )
    }

    /// Translates `BETWEEN` as the AND of the value being at least the lower
    /// bound and at most the upper bound, and `NOT BETWEEN` as the OR of the
    /// value being below the lower bound or above the upper bound, as
    /// PostgreSQL defines them.
    fn between(
        &self,
        value: &Expr,
        low: &Expr,
        high: &Expr,
        negated: bool,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let (low_comparison, high_comparison, junction) = if negated {
            (Comparison::Lt, Comparison::Gt, BinaryOperator::Or)
        } else {
            (Comparison::GtEq, Comparison::LtEq, BinaryOperator::And)
        };
        let low = self.comparison(value, low_comparison, low)?;
        let high = self.comparison(value, high_comparison, high)?;
        self.logical(&junction, low, high)
    }

    /// Translates SQL's `now()` compared with a timestamp.
    fn now_operand(
        &self,
        function: &Function,
        type_hint: Option<ExternalTypeRef<'workspace>>,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let without_arguments = call_arguments(function).is_empty();
        let Some(ty) = type_hint
            .filter(|ty| without_arguments && type_name(*ty) == ":: rosetta_utc :: TimestampUTC")
        else {
            return Err(self.unsupported(UnsupportedCheck::FunctionCall(function.to_string())));
        };
        Ok(Operand {
            tokens: quote! { ::rosetta_utc::TimestampUTC::now() },
            binding: Binding::Postfix,
            nullable: false,
            by_reference: false,
            borrowed: None,
            ty,
            columns: Vec::new(),
        })
    }

    /// Translates SQL's `now()` shifted by an interval of fixed length and
    /// compared with a timestamp.
    fn shifted_now_operand(
        &self,
        now: &Function,
        interval: &Expr,
        subtracted: bool,
        type_hint: Option<ExternalTypeRef<'workspace>>,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let now = self.now_operand(now, type_hint)?;
        let microseconds = interval_text(interval)
            .and_then(fixed_microseconds)
            .ok_or_else(|| self.unsupported(UnsupportedCheck::Interval(interval.to_string())))?;
        let operator = if subtracted == (microseconds < 0) {
            quote! { + }
        } else {
            quote! { - }
        };
        let duration = duration(microseconds.unsigned_abs());
        let now_tokens = &now.tokens;
        Ok(Operand {
            tokens: quote! {
                ::rosetta_utc::TimestampUTC::from(*#now_tokens #operator #duration)
            },
            ..now
        })
    }

    /// Translates the pattern match `expr` reads as, or its negation when
    /// `negate`, refusing a `LIKE` or `ILIKE` with an escape.
    fn pattern_operand(
        &self,
        expr: &Expr,
        matched: PatternMatch<'_>,
        negate: bool,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let PatternMatch { subject, matching, negated, pattern, escape } = matched;
        let negated = negated != negate;
        match (matching, escape) {
            (Matching::Like, None) => self.like_operand(subject, pattern, negated, false),
            (Matching::ILike, None) => self.like_operand(subject, pattern, negated, true),
            (Matching::SimilarTo, escape) => {
                self.similar_operand(subject, pattern, escape, negated)
            }
            (Matching::Like | Matching::ILike, Some(_)) => {
                Err(self.unsupported(UnsupportedCheck::Expression(expr.to_string())))
            }
        }
    }

    /// Translates `LIKE` against a literal pattern, or `ILIKE` when
    /// `case_insensitive`, NULL when the text is NULL.
    fn like_operand(
        &self,
        text: &Expr,
        pattern: &Expr,
        negated: bool,
        case_insensitive: bool,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let operator = if case_insensitive { "ILIKE" } else { "LIKE" };
        let text = self.text_operand(text, operator)?;
        let literal = self.pattern_literal(pattern)?;
        let like = LikePattern::parse(literal, case_insensitive)
            .ok_or_else(|| self.unsupported_pattern(pattern))?;
        let characters = if case_insensitive {
            quote! { text.chars().flat_map(char::to_lowercase) }
        } else {
            quote! { text.chars() }
        };
        let matcher = like.matcher(&characters);
        let matcher = if negated {
            quote! { !(#matcher) }
        } else {
            matcher
        };
        let receiver = text.receiver();
        let (tokens, binding) = if text.nullable {
            (quote! { #receiver.map(|text| #matcher) }, Binding::Postfix)
        } else {
            (quote! {{ let text = #receiver; #matcher }}, Binding::Block)
        };
        Ok(Operand {
            tokens,
            binding,
            nullable: text.nullable,
            by_reference: false,
            borrowed: None,
            ty: self.workspace.bool(),
            columns: text.columns,
        })
    }

    /// Translates PostgreSQL's `~`, `~*`, `!~` or `!~*` against a literal
    /// pattern, NULL when the text is NULL.
    fn regex_operand(
        &self,
        text: &Expr,
        op: &BinaryOperator,
        pattern: &Expr,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let text = self.text_operand(text, &op.to_string())?;
        let case_insensitive =
            matches!(op, BinaryOperator::PGRegexIMatch | BinaryOperator::PGRegexNotIMatch);
        let regex = RegexPattern::parse(self.pattern_literal(pattern)?, case_insensitive)
            .ok_or_else(|| self.unsupported_pattern(pattern))?;
        let negated =
            matches!(op, BinaryOperator::PGRegexNotMatch | BinaryOperator::PGRegexNotIMatch);
        Ok(self.regex_match(text, &regex, negated))
    }

    /// Translates `SIMILAR TO` against a literal pattern and escape, or `NOT
    /// SIMILAR TO` when `negated`, NULL when the text is NULL.
    ///
    /// PostgreSQL matches the text with the regular expression
    /// `similar_to_escape` makes of the pattern, whose escape character is a
    /// backslash without an `ESCAPE` clause and none with an empty one.
    fn similar_operand(
        &self,
        text: &Expr,
        pattern: &Expr,
        escape: Option<&Expr>,
        negated: bool,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let text = self.text_operand(text, "SIMILAR TO")?;
        let regex = RegexPattern::parse(&self.similar_expression(pattern, escape)?, false)
            .ok_or_else(|| self.unsupported_pattern(pattern))?;
        Ok(self.regex_match(text, &regex, negated))
    }

    /// Returns the regular expression PostgreSQL's `similar_to_escape` makes
    /// of a literal pattern and escape, whose escape character is a backslash
    /// without an escape and none with an empty one.
    fn similar_expression(&self, pattern: &Expr, escape: Option<&Expr>) -> Result<String, Error> {
        let escape = match escape {
            None => Some('\\'),
            Some(escape_literal) => {
                let mut characters = self.pattern_literal(escape_literal)?.chars();
                match (characters.next(), characters.next()) {
                    (None, _) => None,
                    (Some(escape), None) => Some(escape),
                    (Some(_), Some(_)) => return Err(self.unsupported_pattern(escape_literal)),
                }
            }
        };
        similar_pattern::regular_expression(self.pattern_literal(pattern)?, escape)
            .ok_or_else(|| self.unsupported_pattern(pattern))
    }

    /// Translates `IS JSON`, or `IS NOT JSON` when `negated`, NULL when the
    /// text is NULL.
    ///
    /// The generated code deserializes the text into `serde::de::IgnoredAny`,
    /// for which `serde_json` checks the syntax alone without a limit on
    /// nesting, so it takes what PostgreSQL takes, numbers beyond the range of
    /// `f64`, unpaired surrogates and repeated keys among them.
    fn json_test(&self, text: &Expr, negated: bool) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let operator = if negated { "IS NOT JSON" } else { "IS JSON" };
        let text = self.text_operand(text, operator)?;
        let outcome = if negated {
            quote! { is_err }
        } else {
            quote! { is_ok }
        };
        let reading = Reading::of(&text);
        let parse = |json: TokenStream| {
            quote! { ::serde_json::from_str::<::serde::de::IgnoredAny>(#json).#outcome() }
        };
        let tokens = if text.nullable {
            let receiver = text.receiver();
            let parsed = parse(reading.read(quote! { text }));
            quote! { #receiver.map(|text| #parsed) }
        } else {
            parse(reading.read(text.receiver()))
        };
        Ok(Operand {
            tokens,
            binding: Binding::Postfix,
            nullable: text.nullable,
            by_reference: false,
            borrowed: None,
            ty: self.workspace.bool(),
            columns: text.columns,
        })
    }

    /// Returns the text operand of an operator on text, refusing as an
    /// unsupported `operator` a text that is not a Rust string.
    fn text_operand(
        &self,
        text: &Expr,
        operator: &str,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let text = self.operand(text, Some(self.workspace.string()))?;
        if !text.ty.is_string() {
            return Err(self.unsupported(UnsupportedCheck::Operator(operator.to_owned())));
        }
        Ok(text)
    }

    /// Returns whether `text` matches `regex`, or does not when `negated`,
    /// NULL when the text is NULL.
    ///
    /// The generated code compiles the pattern with the `regex` crate once,
    /// on its first match.
    fn regex_match(
        &self,
        text: Operand<'workspace, 'db, DB>,
        regex: &RegexPattern,
        negated: bool,
    ) -> Operand<'workspace, 'db, DB> {
        let negation = negated.then(|| quote! { ! });
        let reading = Reading::of(&text);
        let matches = if text.nullable {
            let receiver = text.receiver();
            let haystack = reading.read(quote! { text });
            quote! { #receiver.map(|text| #negation PATTERN.is_match(#haystack)) }
        } else {
            let haystack = reading.read(text.receiver());
            quote! { #negation PATTERN.is_match(#haystack) }
        };
        let syntax = regex.as_str();
        Operand {
            tokens: quote! {{
                static PATTERN: ::std::sync::LazyLock<::regex::Regex> =
                    ::std::sync::LazyLock::new(|| {
                        ::regex::Regex::new(#syntax)
                            .expect("synql compiled the pattern when generating this crate")
                    });
                #matches
            }},
            binding: Binding::Block,
            nullable: text.nullable,
            by_reference: false,
            borrowed: None,
            ty: self.workspace.bool(),
            columns: text.columns,
        }
    }

    /// Returns the text of the literal pattern of `LIKE`, `ILIKE`, a regular
    /// expression match or `SIMILAR TO`, or of the escape of `SIMILAR TO`,
    /// read through the casts that keep its value.
    fn pattern_literal<'pattern>(&self, pattern: &'pattern Expr) -> Result<&'pattern str, Error> {
        match literal_value(pattern) {
            Some(Value::SingleQuotedString(literal)) => Ok(literal),
            _ => Err(self.unsupported_pattern(pattern)),
        }
    }

    /// Returns the error for a pattern without a Rust translation.
    fn unsupported_pattern(&self, pattern: &Expr) -> Error {
        self.unsupported(UnsupportedCheck::Expression(pattern.to_string()))
    }

    /// Translates the argument of a call to a built-in function of one
    /// argument that `accepts` the argument's type.
    fn builtin_argument(
        &self,
        function: &Function,
        accepts: impl Fn(&ExternalTypeRef<'workspace>) -> bool,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let unsupported = || self.unsupported(UnsupportedCheck::FunctionCall(function.to_string()));
        let [FunctionArg::Unnamed(FunctionArgExpr::Expr(argument))] = call_arguments(function)
        else {
            return Err(unsupported());
        };
        let argument = self.operand(argument, Some(self.workspace.string()))?;
        if !accepts(&argument.ty) {
            return Err(unsupported());
        }
        Ok(argument)
    }

    /// Translates a call to a built-in function of one argument that
    /// `accepts` the argument's type, applying `apply` to the argument's
    /// value, NULL when the argument is NULL.
    fn unary_builtin_operand(
        &self,
        function: &Function,
        accepts: impl Fn(&ExternalTypeRef<'workspace>) -> bool,
        ty: ExternalTypeRef<'workspace>,
        apply: impl Fn(&TokenStream) -> TokenStream,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let argument = self.builtin_argument(function, accepts)?;
        let receiver = argument.receiver();
        let tokens = if argument.nullable {
            let applied = apply(&quote! { value });
            quote! { #receiver.map(|value| #applied) }
        } else {
            apply(&receiver)
        };
        Ok(Operand {
            tokens,
            binding: Binding::Postfix,
            nullable: argument.nullable,
            by_reference: false,
            borrowed: None,
            ty,
            columns: argument.columns,
        })
    }

    /// Translates `jsonb_typeof` or `json_typeof` into the name PostgreSQL
    /// gives the kind of the JSON value, NULL when the value is NULL.
    fn json_typeof_operand(
        &self,
        function: &Function,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let argument = self.builtin_argument(function, ExternalTypeRef::is_json_value)?;
        let kind = |value: &TokenStream| {
            quote! {
                match #value {
                    ::serde_json::Value::Null => "null",
                    ::serde_json::Value::Bool(_) => "boolean",
                    ::serde_json::Value::Number(_) => "number",
                    ::serde_json::Value::String(_) => "string",
                    ::serde_json::Value::Array(_) => "array",
                    ::serde_json::Value::Object(_) => "object",
                }
            }
        };
        let (tokens, binding) = if argument.nullable {
            let receiver = argument.receiver();
            let kind = kind(&quote! { value });
            (quote! { #receiver.map(|value| #kind) }, Binding::Postfix)
        } else {
            (kind(&argument.reference()), Binding::Loose)
        };
        Ok(Operand {
            tokens,
            binding,
            nullable: argument.nullable,
            by_reference: true,
            borrowed: None,
            ty: self.workspace.string(),
            columns: argument.columns,
        })
    }

    /// Translates whether the value the call measures is empty, when
    /// `empty`, or not empty, NULL when the value is NULL.
    fn emptiness_operand(
        &self,
        length: &Function,
        empty: bool,
    ) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let argument = self.builtin_argument(length, |ty| measures(length, ty))?;
        let receiver = argument.receiver();
        let negation = (!empty).then(|| quote! { ! });
        let (tokens, binding) = if argument.nullable {
            (quote! { #receiver.map(|value| #negation value.is_empty()) }, Binding::Postfix)
        } else if empty {
            (quote! { #receiver.is_empty() }, Binding::Postfix)
        } else {
            (quote! { !#receiver.is_empty() }, Binding::Prefix)
        };
        Ok(Operand {
            tokens,
            binding,
            nullable: argument.nullable,
            by_reference: false,
            borrowed: None,
            ty: self.workspace.bool(),
            columns: argument.columns,
        })
    }

    /// Resolves the Rust function of a SQL function call and translates its
    /// arguments.
    fn function_call(
        &self,
        function: &Function,
    ) -> Result<(TokenStream, Vec<Operand<'workspace, 'db, DB>>), Error> {
        let Function {
            name,
            uses_odbc_syntax,
            parameters,
            args,
            filter,
            null_treatment,
            over,
            within_group,
            keep,
        } = function;
        let has_argument_clauses = matches!(
            args,
            FunctionArguments::List(list)
                if list.duplicate_treatment.is_some() || !list.clauses.is_empty()
        );
        if has_argument_clauses
            || *uses_odbc_syntax
            || !matches!(parameters, FunctionArguments::None)
            || filter.is_some()
            || null_treatment.is_some()
            || over.is_some()
            || !within_group.is_empty()
            || keep.is_some()
        {
            return Err(self.unsupported(UnsupportedCheck::FunctionCall(function.to_string())));
        }
        let arguments = call_arguments(function);
        let name = name.to_string();
        let unmapped = || self.unsupported(UnsupportedCheck::UnmappedFunction(name.clone()));
        let sql_function = self.function(function)?.ok_or_else(unmapped)?;
        let path =
            sql_function.external_function_ref(self.workspace).ok_or_else(unmapped)?.path().clone();
        let argument_types =
            sql_function.argument_types(self.workspace, self.database).collect::<Vec<_>>();
        if argument_types.len() != arguments.len() {
            return Err(self.unsupported(UnsupportedCheck::FunctionCall(function.to_string())));
        }
        let mut operands = Vec::with_capacity(arguments.len());
        for (index, (argument, argument_type)) in arguments.iter().zip(argument_types).enumerate() {
            let FunctionArg::Unnamed(FunctionArgExpr::Expr(argument)) = argument else {
                return Err(self.unsupported(UnsupportedCheck::FunctionCall(function.to_string())));
            };
            let argument_type = argument_type.ok_or_else(|| {
                self.unsupported(UnsupportedCheck::FunctionArgumentType {
                    function: name.clone(),
                    index,
                })
            })?;
            operands.push(self.operand(argument, Some(argument_type))?);
        }
        Ok((quote! { #path }, operands))
    }

    /// Builds an expression applying `body` to the call of the function on
    /// its arguments, mapped over the arguments when any may be NULL.
    ///
    /// Every argument is evaluated before the mapping, so the error of an
    /// argument that cannot be NULL is returned even when another is NULL,
    /// as PostgreSQL evaluates every argument before the call.
    ///
    /// Returns the expression and whether it is mapped over an `Option`.
    fn map_call(
        path: &TokenStream,
        arguments: &[Operand<'workspace, 'db, DB>],
        body: impl Fn(TokenStream) -> TokenStream,
    ) -> (TokenStream, bool) {
        let mapped = arguments.iter().any(|argument| argument.nullable);
        let mut call_arguments = Vec::with_capacity(arguments.len());
        let mut zipped: Option<(TokenStream, TokenStream)> = None;
        for (index, argument) in arguments.iter().enumerate() {
            if !mapped {
                call_arguments.push(argument.reference());
                continue;
            }
            let binding = format_ident!("argument{index}");
            let option = if argument.nullable {
                if zipped.is_none() { argument.receiver() } else { argument.tokens.clone() }
            } else {
                let reference = argument.reference();
                quote! { Some(#reference) }
            };
            zipped = Some(match zipped {
                None => (quote! { #binding }, option),
                Some((pattern, previous)) => {
                    (quote! { (#pattern, #binding) }, quote! { #previous.zip(#option) })
                }
            });
            call_arguments.push(if argument.nullable && !argument.by_reference {
                quote! { &#binding }
            } else {
                quote! { #binding }
            });
        }
        let call = body(quote! { #path(#(#call_arguments),*) });
        match zipped {
            None => (call, false),
            Some((pattern, option)) => (quote! { #option.map(|#pattern| #call) }, true),
        }
    }

    /// Translates a call to a validation function used as a boolean, which is
    /// TRUE when the function accepts its arguments.
    fn function_operand(&self, function: &Function) -> Result<Operand<'workspace, 'db, DB>, Error> {
        let (path, arguments) = self.function_call(function)?;
        let (tokens, nullable) = Self::map_call(&path, &arguments, |call| quote! { #call.is_ok() });
        let columns = arguments.into_iter().flat_map(|argument| argument.columns).collect();
        Ok(Operand {
            tokens,
            binding: Binding::Postfix,
            nullable,
            by_reference: false,
            borrowed: None,
            ty: self.workspace.bool(),
            columns,
        })
    }

    /// Translates a check that is a single call to a validation function,
    /// returning the function's own error.
    fn validation_call(&self, function: &Function) -> Result<Check, Error> {
        let (path, arguments) = self.function_call(function)?;
        let columns = arguments
            .iter()
            .flat_map(|argument| argument.columns.iter().copied())
            .collect::<Vec<_>>();
        let table_name = self.table_name()?;
        let fields = self.column_names(&columns)?;
        let (call, nullable) = Self::map_call(&path, &arguments, |call| {
            quote! {
                #call.map_err(|error| ::validation_errors::ValidationError::generic(
                    #table_name,
                    vec![#(#fields),*],
                    Box::new(error),
                ))
            }
        });
        Ok(Check::Statement(if nullable {
            quote! { #call.transpose()?; }
        } else {
            quote! { #call?; }
        }))
    }
}
