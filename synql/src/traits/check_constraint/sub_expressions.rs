//! Splits a check expression into the individual top-level AND-separated
//! sub-expressions.

use std::borrow::Cow;

use sqlparser::ast::{BinaryOperator, Expr};

/// Splits the provided expression into its top-level AND-separated
/// sub-expressions.
///
/// `x BETWEEN low AND high` is `x >= low AND x <= high` in PostgreSQL, and
/// splits into those two comparisons.
///
/// # Arguments
/// * `expr` - The expression to split.
pub(super) fn sub_expressions(expr: &Expr) -> Vec<Cow<'_, Expr>> {
    match expr {
        Expr::BinaryOp { left, op: BinaryOperator::And, right } => {
            let mut expressions = sub_expressions(left);
            expressions.extend(sub_expressions(right));
            expressions
        }
        Expr::Nested(expr) => sub_expressions(expr),
        Expr::Between { expr, negated: false, low, high } => {
            vec![
                Cow::Owned(Expr::BinaryOp {
                    left: expr.clone(),
                    op: BinaryOperator::GtEq,
                    right: low.clone(),
                }),
                Cow::Owned(Expr::BinaryOp {
                    left: expr.clone(),
                    op: BinaryOperator::LtEq,
                    right: high.clone(),
                }),
            ]
        }
        _ => vec![Cow::Borrowed(expr)],
    }
}
