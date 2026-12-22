//! Submodule reading the text of a PostgreSQL interval into microseconds.

use sqlparser_expr_eval::sql_values::postgres::parse_interval;

const LONGEST: u64 = 5_000 * 365 * 86_400_000_000;

/// Returns the microseconds of the interval text, or `None` when the interval
/// has months or days, whose length depends on the calendar and the session
/// time zone, as the infinities do, or is too long to shift a current time by
/// within the years `jiff::Timestamp` represents.
pub(super) fn fixed_microseconds(text: &str) -> Option<i64> {
    let interval = parse_interval(text).ok()?;
    (interval.months == 0 && interval.days == 0 && interval.microseconds.unsigned_abs() <= LONGEST)
        .then_some(interval.microseconds)
}
