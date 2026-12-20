//! A `TIMESTAMP` column without time zone fails code generation with an error
//! naming the column.

#[macro_use]
mod catalog;

use synql::prelude::*;

/// Generates a workspace for the catalog and returns the error.
fn generation_error<Database: SynQLDatabaseLike>(database: &Database) -> Error {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let synql: SynQL<_> = SynQL::new(database, temp_dir.path()).into();
    synql.generate().expect_err("The column type is refused")
}

over_both_catalogs! {
fn timestamp_columns_are_refused(read_catalog) {
    for schema in [
        "CREATE TABLE events (id INT PRIMARY KEY, at TIMESTAMP NOT NULL);",
        "CREATE TABLE events (id INT PRIMARY KEY, at TIMESTAMP WITHOUT TIME ZONE);",
        "CREATE TABLE events (id INT PRIMARY KEY, at pg_catalog.timestamp);",
    ] {
        let db = read_catalog(schema, &["public"]);
        let error = generation_error(&db);
        assert!(
            matches!(
                &error,
                Error::TimestampWithoutTimeZone { table_name, column_name }
                    if table_name == "events" && column_name == "at"
            ),
            "{schema}: unexpected error {error:?}"
        );
        assert!(error.to_string().contains("TIMESTAMPTZ"), "{error}");
    }
}
}
