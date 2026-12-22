//! Reads a comparison of an integer with a `numeric` constant as a
//! comparison of two integers.

use sql_traits::{
    errors::LookupError,
    structs::{ExpressionContext, ExpressionScope, OperandType},
    traits::DatabaseLike,
};
use sqlparser::{
    ast::{CastKind, Expr},
    dialect::PostgreSqlDialect,
};
use sqlparser_expr_eval::{
    ComparisonOperator, Guarantees, IntegerComparison, Unresolved, builtin_type, evaluate,
    integer_comparison as integer_bound,
    sql_values::postgres::{BuiltinType, PgValue},
    syntax::unnest,
};

/// Returns `left <operator> right`, where one operand is an integer, read
/// through a cast to `numeric`, and the other a `numeric` constant, as the
/// integer, the operator and the integer PostgreSQL finds the comparison
/// TRUE for the same integers with, as `(amount)::numeric < '1.5'::numeric`
/// is `amount < 2`. `None` for any other comparison and for one every
/// integer of the type takes one outcome of.
///
/// # Errors
///
/// Returns the lookup errors typing an operand runs into.
pub(super) fn integer_comparison<'expr, DB: DatabaseLike>(
    left: &'expr Expr,
    operator: ComparisonOperator,
    right: &'expr Expr,
    table: &DB::Table,
    database: &DB,
) -> Result<Option<(&'expr Expr, ComparisonOperator, i64)>, LookupError> {
    match bounded(left, operator, right, table, database)? {
        None => bounded(right, operator.commuted(), left, table, database),
        bounded => Ok(bounded),
    }
}

/// Returns [`integer_comparison`] for `integer` on the left.
fn bounded<'expr, DB: DatabaseLike>(
    integer: &'expr Expr,
    operator: ComparisonOperator,
    constant: &Expr,
    table: &DB::Table,
    database: &DB,
) -> Result<Option<(&'expr Expr, ComparisonOperator, i64)>, LookupError> {
    let (integer, cast) = match unnest(integer) {
        Expr::Cast { kind: CastKind::DoubleColon, expr: operand, data_type, format: None }
            if builtin_type(data_type) == Some(BuiltinType::Numeric(None)) =>
        {
            (operand.as_ref(), true)
        }
        integer => (integer, false),
    };
    let Ok(evaluation) =
        evaluate(constant, &PostgreSqlDialect {}, &mut Unresolved, &Guarantees::new());
    let number = match evaluation.constant() {
        Some(PgValue::Numeric(number)) => number.clone(),
        Some(PgValue::Integer(number)) if cast => (*number).into(),
        _ => return Ok(None),
    };
    let Some((minimum, maximum)) = integer_range(integer, table, database)? else {
        return Ok(None);
    };
    Ok(match integer_bound(operator, &number, minimum, maximum) {
        Some(IntegerComparison::Bounded(operator, bound)) => Some((integer, operator, bound)),
        _ => None,
    })
}

/// Returns the least and greatest value of the integer type of `operand`,
/// or `None` for an operand of another type.
fn integer_range<DB: DatabaseLike>(
    operand: &Expr,
    table: &DB::Table,
    database: &DB,
) -> Result<Option<(i64, i64)>, LookupError> {
    let scope = ExpressionScope::Table(table);
    let context =
        ExpressionContext::for_expression(operand, &scope, database, database.identifier_case())?;
    let OperandType::Known { type_name, .. } = context.type_of(operand)? else {
        return Ok(None);
    };
    if type_name.schema() != Some("pg_catalog") {
        return Ok(None);
    }
    Ok(match BuiltinType::from_catalog_name(type_name.name()) {
        Some(BuiltinType::Smallint) => Some((i16::MIN.into(), i16::MAX.into())),
        Some(BuiltinType::Integer) => Some((i32::MIN.into(), i32::MAX.into())),
        Some(BuiltinType::Bigint) => Some((i64::MIN, i64::MAX)),
        _ => None,
    })
}
