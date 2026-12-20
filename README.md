# SynQL

[![CI](https://github.com/connetto-rs/synql/workflows/Rust%20CI/badge.svg)](https://github.com/connetto-rs/synql/actions)
[![Security Audit](https://github.com/connetto-rs/synql/workflows/Security%20Audit/badge.svg)](https://github.com/connetto-rs/synql/actions)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Codecov](https://codecov.io/gh/connetto-rs/synql/branch/main/graph/badge.svg)](https://codecov.io/gh/connetto-rs/synql)

SynQL is a library designed to generate a modular Cargo workspace from a SQL schema. SynQL generates Type Safe Rust crates for the tables in your database, grouping densely related tables into shared crates.

This architectural choice enables:

- **Parallel Compilation**: Crates are compiled following the dependency graph, allowing for maximum parallel compilation. There is no monolithic crate that becomes a bottleneck during compilation.
- **Granular Dependencies**: Consumers only import the specific table crates they need.
- **Unified Access**: Optionally generates a 'sink' crate that re-exports all table crates, allowing consumption via a single dependency in projects that need access to the entire schema.
- **Micro-crate Architecture**: Facilitates maintenance of large schemas by isolating changing components.
- **Grouped Crates**: Merges densely related tables into shared crates by default, the communities that the Leiden algorithm finds in the table dependency graph at the standard modularity resolution `1.0`, constrained so that the crates still depend on each other without cycles. Another resolution passed to `group_tables` sets their size, `one_crate_per_table` generates a crate for each table instead, and `single_crate` writes the whole workspace as one crate whose models sit behind a default `models` feature.

## Features

- **Advanced ORM Capabilities**: The generated models utilize the [diesel-builders](https://github.com/connetto-rs/diesel-builders/) crate, providing a sophisticated builder pattern, handling complex table relationships (DAGs, inheritance), and enforcing compile-time correctness for data insertion.
- **Type Safety**: Maps SQL types to Rust types with high fidelity.
- **SQL Relations**: SynQL builds upon the `sql_relations` crate, which extends standard foreign key introspection with semantic "Same As" topology. It identifies complex patterns like **Vertical Same As** (inheritance-like redundancy), **Horizontal Same As** (sibling table equivalence), and **Triangular Same As** (diamond dependency consistency), allowing the generated code to enforce deeper data integrity constraints.

## Use Cases

SynQL is versatile and powers different types of schema generation:

- **Diesel/Postgres Backend**: Generates fully typed Rust models compatible with [Diesel](https://diesel.rs/).
  - **Example**: [directus-schema-models](https://github.com/earth-metabolome-initiative/directus-schema-models)
  - This project uses SynQL to generate models from a legacy Directus database, enabling migration to a new architecture with minimal non-derived code.

- **SQL Documents & Shared Schemas**: Creates strongly typed Rust structures for defined SQL documents or shared schemas.
  - **Example**: [asset-procedure-schema](https://github.com/earth-metabolome-initiative/asset-procedure-schema)
  - This project uses SynQL to define a shared generated workspace of models that can be reused across multiple different projects.

## Generating from a Schema

SynQL generates from any catalog implementing `DatabaseLike` from `sql-traits`, such as a `ParserDB` parsed from SQL text or the catalog `pg_diesel` reads from a PostgreSQL database. This example generates the same workspace from both, the second read from a database leased from `pg_diesel`'s test cluster pool.

```rust
use pg_diesel::test_support::Pool;
use sql_traits::prelude::ParserDB;
use sqlparser::dialect::PostgreSqlDialect;
use synql::prelude::*;

const SCHEMA: &str = "CREATE TABLE users (id SERIAL PRIMARY KEY, name TEXT);";

fn generate<DB: SynQLDatabaseLike>(catalog: &DB) -> Result<(), Box<dyn std::error::Error>> {
    let output_dir = tempfile::tempdir()?;
    let synql: SynQL<DB> = SynQL::new(catalog, output_dir.path())
        .name("document_schema")
        .generate_workspace_toml()
        .into();
    synql.generate()?;
    Ok(())
}

generate(&ParserDB::parse(&PostgreSqlDialect {}, SCHEMA)?)?;

let pool = Pool::from_env(std::env::temp_dir())?;
let lease = pool.lease()?;
let database = lease.create_database()?;
database.apply(SCHEMA)?;
generate(&database.read(["public"])?)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```
