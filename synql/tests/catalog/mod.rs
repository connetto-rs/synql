//! Reads the catalog of a schema through `ParserDB` and through a PostgreSQL
//! 18 database leased from the test cluster pool, so every test runs its
//! body over both.

use pg_diesel::{PgDieselDatabase, test_support::Pool};
use sql_traits::prelude::ParserDB;
use sqlparser::dialect::PostgreSqlDialect;

/// Parses `sql` into a `ParserDB`.
pub fn parse(sql: &str) -> ParserDB {
    ParserDB::parse(&PostgreSqlDialect {}, sql).expect("ParserDB parses the schema")
}

/// Applies `sql` to a fresh database of a leased PostgreSQL 18 cluster and
/// returns what `pg_diesel` reads back of `schemas`.
pub fn read(sql: &str, schemas: &[&str]) -> PgDieselDatabase {
    let pool = Pool::from_env(env!("CARGO_TARGET_TMPDIR")).expect("A test cluster pool");
    let lease = pool.lease().expect("A leased test cluster");
    let database = lease.create_database().expect("A test database");
    database.apply(sql).expect("PostgreSQL applies the schema");
    database.read(schemas.iter().copied()).expect("pg_diesel reads the schema")
}

/// Expands a test into a module of two tests, `parser_db` binding
/// `$database` to the `ParserDB` of `$sql` and `pg_diesel` binding it to the
/// catalog PostgreSQL holds of `$schemas` after applying `$sql`.
///
/// Without `= $sql, $schemas`, `$database` is bound to a closure taking
/// `(sql, schemas)` and returning the catalog of either test, for tests
/// reading several schemas.
macro_rules! over_both_catalogs {
    ($(#[$attribute:meta])* fn $name:ident($database:ident $(= $sql:expr, $schemas:expr)?) $(-> $output:ty)? $body:block) => {
        mod $name {
            use super::*;

            #[test]
            $(#[$attribute])*
            fn parser_db() $(-> $output)? {
                let $database = |sql: &str, _schemas: &[&str]| $crate::catalog::parse(sql);
                $(let $database = $database($sql, $schemas);)?
                $body
            }

            #[test]
            $(#[$attribute])*
            fn pg_diesel() $(-> $output)? {
                let $database = $crate::catalog::read;
                $(let $database = $database($sql, $schemas);)?
                $body
            }
        }
    };
}
