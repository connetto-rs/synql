//! The Rust value of a default that is a quoted literal, bare, cast or
//! parenthesised, is the value of the Rust type of its column that the
//! literal spells.

#[macro_use]
mod catalog;

use quote::quote;
use sql_traits::prelude::*;
use synql::prelude::*;

over_both_catalogs! {
fn quoted_uuid_defaults_generate_the_uuid(db = "CREATE TABLE t (
            id INT PRIMARY KEY,
            bare UUID NOT NULL DEFAULT 'bc3cf2e2-768c-4af9-bf86-65f23378a212',
            casted UUID NOT NULL DEFAULT 'bc3cf2e2-768c-4af9-bf86-65f23378a212'::uuid,
            nested UUID NOT NULL DEFAULT ('bc3cf2e2-768c-4af9-bf86-65f23378a212'::uuid),
            braced UUID NOT NULL DEFAULT '{BC3CF2E2-768C4AF9-BF8665F2-3378A212}'
        );", &["public"]) {
    let expected = quote! {
        ::rosetta_uuid::Uuid::from([
            0xbc, 0x3c, 0xf2, 0xe2, 0x76, 0x8c, 0x4a, 0xf9,
            0xbf, 0x86, 0x65, 0xf2, 0x33, 0x78, 0xa2, 0x12
        ])
    };
    let workspace: Workspace = Workspace::new()
        .name("literals")
        .expect("A valid workspace name")
        .core()
        .std()
        .rosetta_uuid()
        .into();
    let table = db
        .table_by_target(TargetName::new("t", false), IdentifierCase::AsWritten)
        .expect("Unable to look up the table")
        .expect("The table exists");
    let columns = table.columns(&db).expect("Unable to look up the columns");
    for column in columns.filter(|column| column.column_name() != "id") {
        let default_value = column
            .default_value(&workspace, &db)
            .expect("The column type has a Rust type")
            .expect("The column has a default");
        assert_eq!(
            default_value.to_string(),
            expected.to_string(),
            "Column `{}` got the wrong default value",
            column.column_name()
        );
    }
}

}

over_both_catalogs! {
fn unquoted_defaults_generate_the_value_postgresql_assigns(db = "CREATE TABLE t (
            id INT PRIMARY KEY,
            flag BOOLEAN NOT NULL DEFAULT true,
            negative INT NOT NULL DEFAULT -1,
            whole INT NOT NULL DEFAULT 2.0
        );", &["public"]) {
    let workspace: Workspace = Workspace::new()
        .name("literals")
        .expect("A valid workspace name")
        .core()
        .std()
        .into();
    let table = db
        .table_by_target(TargetName::new("t", false), IdentifierCase::AsWritten)
        .expect("Unable to look up the table")
        .expect("The table exists");
    let default_of = |name: &str| {
        table
            .columns(&db)
            .expect("Unable to look up the columns")
            .find(|column| column.column_name() == name)
            .expect("The column exists")
            .default_value(&workspace, &db)
            .expect("The column type has a Rust type")
            .expect("The column has a default")
            .to_string()
    };
    assert_eq!(default_of("flag"), quote! { true }.to_string());
    let (negative, whole) = (-1_i32, 2_i32);
    assert_eq!(default_of("negative"), quote! { #negative }.to_string());
    assert_eq!(default_of("whole"), quote! { #whole }.to_string());
}
}
