//! Test that the foreign keys of a table and the columns a check reads are
//! emitted by column position, whatever order the catalog lists them in.

#[macro_use]
mod catalog;

use synql::prelude::*;

over_both_catalogs! {
fn test_emission_order(db = "
    CREATE TABLE alpha (alpha_key INT PRIMARY KEY);
    CREATE TABLE zeta (zeta_key INT PRIMARY KEY);
    CREATE TABLE child (
        id INT PRIMARY KEY,
        first_ref INT NOT NULL,
        second_ref INT NOT NULL,
        low INT,
        high INT,
        FOREIGN KEY (second_ref) REFERENCES alpha (alpha_key),
        FOREIGN KEY (first_ref) REFERENCES zeta (zeta_key),
        FOREIGN KEY (first_ref) REFERENCES alpha (alpha_key),
        CHECK (high > low)
    );
", &["public"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("synql_emission_order");

    let synql: SynQL<_> = SynQL::new(&db, &workspace_path)
        .name("synql-emission-order")
        .generate_workspace_toml()
        .into();
    synql.generate().expect("Unable to generate workspace");

    let rs_path = workspace_path.join("synql-emission-order-child").join("src").join("lib.rs");
    let content = std::fs::read_to_string(&rs_path)
        .unwrap_or_else(|error| panic!("Could not read file at {rs_path:?}: {error}"));
    let normalized: String = content.chars().filter(|c| !c.is_whitespace()).collect();

    let foreign_keys: Vec<(&str, &str)> = normalized
        .split("foreign_key(")
        .skip(1)
        .map(|key| {
            let (host, referenced) =
                key.split_once("),(").unwrap_or_else(|| panic!("Unexpected foreign key {key}"));
            let referenced = &referenced[..referenced.find(')').expect("A closed column list")];
            (host.trim_start_matches('('), referenced.rsplit("::").next().expect("A column"))
        })
        .collect();
    assert_eq!(
        foreign_keys,
        [("first_ref", "alpha_key"), ("first_ref", "zeta_key"), ("second_ref", "alpha_key")],
        "Foreign keys out of order. Found:\n{content}"
    );

    assert!(
        normalized.contains("Some(low),Some(high)"),
        "Check columns out of position order. Found:\n{content}"
    );
}
}
