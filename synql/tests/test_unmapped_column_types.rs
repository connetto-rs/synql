//! A column whose SQL type has no Rust type in the workspace fails the code
//! generation with an error naming the column and its SQL type.

#[macro_use]
mod catalog;

use sql_traits::prelude::*;
use synql::prelude::*;

over_both_catalogs! {
fn struct_fields_name_the_unmapped_type(db =
    "CREATE TABLE notes (id INT PRIMARY KEY, body TEXT NOT NULL DEFAULT 'x' CHECK (length(body) > 1));",
    &["public"]
) {
    let table = db
        .table_by_target(TargetName::new("notes", false), IdentifierCase::AsWritten)
        .expect("Unable to look up the table")
        .expect("The table exists");
    let column = table
        .column("body", &db, IdentifierCase::AsWritten)
        .expect("Unable to look up the column")
        .expect("The column exists");
    let workspace_without_types: Workspace =
        Workspace::new().name("bare").expect("A valid workspace name").into();

    let error = column.generate_struct_field(&workspace_without_types, &db)
        .expect_err("The column type has no Rust type in the workspace");
    assert!(
        matches!(
            &error,
            Error::ColumnTypeNotFound { table_name, column_name, sql_type }
                if table_name == "notes" && column_name == "body" && sql_type == "TEXT"
        ),
        "Unexpected error: {error:?}"
    );
}
}
