//! Test that a chain of one logical operator is emitted without nested
//! parentheses, which stay where `AND` and `OR` mix.

#[macro_use]
mod catalog;

use synql::prelude::*;

const TERMS: usize = 31;

/// Joins every flag, each written as `prefix` and its number.
fn joined(prefix: &str, operator: &str) -> String {
    (0..TERMS).map(|flag| format!("{prefix}{flag}")).collect::<Vec<_>>().join(operator)
}

/// Returns the SQL of a table of flags with the checks under test.
fn schema() -> String {
    let columns = joined("flag_", " BOOLEAN NOT NULL, ");
    let conjunction = joined("flag_", " AND ");
    let disjunction = joined("flag_", " OR ");
    format!(
        "CREATE TABLE switches (
            id INT PRIMARY KEY,
            {columns} BOOLEAN NOT NULL,
            CHECK (flag_0 OR ({conjunction})),
            CHECK ({disjunction}),
            CHECK (flag_0 OR (flag_1 OR flag_2) OR (flag_3 AND (flag_4 AND flag_5))),
            CHECK (flag_4 OR (flag_0 AND (flag_1 OR flag_2) AND flag_3)),
            CHECK (flag_4 OR (flag_0 AND CASE WHEN flag_1 AND flag_2 THEN TRUE WHEN flag_3 THEN TRUE ELSE FALSE END))
        );"
    )
}

over_both_catalogs! {
fn test_flat_logical_chains(db = &schema(), &["public"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("synql_flat_chains");

    let synql: SynQL<_> = SynQL::new(&db, &workspace_path)
        .name("synql-flat-chains")
        .generate_workspace_toml()
        .into();
    synql.generate().expect("Unable to generate workspace");

    let rs_path = workspace_path.join("synql-flat-chains-switches").join("src").join("lib.rs");
    let content = std::fs::read_to_string(&rs_path)
        .unwrap_or_else(|error| panic!("Could not read file at {rs_path:?}: {error}"));
    let normalized: String = content.chars().filter(|c| !c.is_whitespace()).collect();

    for condition in [
        format!("*flag_0||({})", joined("*flag_", "&&")),
        joined("*flag_", "||"),
        "*flag_0||*flag_1||*flag_2||(*flag_3&&*flag_4&&*flag_5)".to_owned(),
        "*flag_4||(*flag_0&&(*flag_1||*flag_2)&&*flag_3)".to_owned(),
        "*flag_4||(*flag_0&&(*flag_1&&*flag_2||*flag_3))".to_owned(),
    ] {
        assert!(
            normalized.contains(&format!("!({condition})")),
            "No check reads {condition}. Found:\n{content}"
        );
    }
}
}
