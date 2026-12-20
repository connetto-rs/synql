//! Test module to verify horizontal same-as foreign keys wider than two
//! columns.

#[macro_use]
mod catalog;

use synql::prelude::*;

const FOUR_COLUMN_KEY: &str = "#[table_model(foreign_key((slot_id,id,model_id,role_id),(::sameas_slots::slots::id,::sameas_slots::slots::template_id,::sameas_slots::slots::model_id,::sameas_slots::slots::role_id)))]";

const SCHEMA: &str = "
CREATE TABLE templates (id INT PRIMARY KEY);
CREATE TABLE models (id INT PRIMARY KEY);
CREATE TABLE roles (id INT PRIMARY KEY);
CREATE TABLE slots (
    id INT PRIMARY KEY,
    template_id INT NOT NULL REFERENCES templates (id),
    model_id INT NOT NULL REFERENCES models (id),
    role_id INT NOT NULL REFERENCES roles (id),
    UNIQUE (id, template_id, model_id),
    UNIQUE (id, template_id, model_id, role_id)
);
CREATE TABLE disposals (
    id INT PRIMARY KEY REFERENCES templates (id),
    slot_id INT NOT NULL REFERENCES slots (id),
    model_id INT NOT NULL REFERENCES models (id),
    role_id INT NOT NULL REFERENCES roles (id),
    FOREIGN KEY (slot_id, id, model_id, role_id)
        REFERENCES slots (id, template_id, model_id, role_id)
);";

over_both_catalogs! {
fn every_host_column_of_a_four_column_key_is_same_as_its_satellite_column(db = SCHEMA, &["public"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let synql: SynQL<_> =
        SynQL::new(&db, temp_dir.path()).name("sameas").one_crate_per_table().into();
    synql.generate().expect("Unable to generate workspace");
    let source = std::fs::read_to_string(
        temp_dir.path().join("sameas-disposals").join("src").join("lib.rs"),
    )
    .expect("Unable to read the disposals crate");
    let source: String = source.chars().filter(|character| !character.is_whitespace()).collect();
    let explicit_keys = &[FOUR_COLUMN_KEY];
    for (decorator, field) in [
        ("#[same_as(sameas_slots::slots::template_id,slot_id)]", "id:i32"),
        ("#[mandatory(sameas_slots::slots)]", "slot_id:i32"),
        ("#[same_as(sameas_slots::slots::model_id,slot_id)]", "model_id:i32"),
        ("#[same_as(sameas_slots::slots::role_id,slot_id)]", "role_id:i32"),
    ] {
        assert!(
            source.contains(&format!("{decorator}{field}")),
            "Expected `{decorator}` on `{field}` in:\n{source}"
        );
        assert_eq!(
            source.matches(decorator).count(),
            1,
            "Expected one `{decorator}` in:\n{source}"
        );
    }
    assert_eq!(
        source.matches("#[mandatory(").count(),
        1,
        "Expected one mandatory key in:\n{source}"
    );
    for explicit_key in explicit_keys {
        assert!(source.contains(explicit_key), "Expected `{explicit_key}` in:\n{source}");
    }
    assert_eq!(
        source.matches("foreign_key((slot_id,").count(),
        explicit_keys.len(),
        "Unexpected explicit slot keys in:\n{source}"
    );
}

}
