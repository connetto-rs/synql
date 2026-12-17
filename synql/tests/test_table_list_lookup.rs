//! A root column referring to a one-column text lookup gets no default from
//! the descendants of the root.

use sql_traits::prelude::ParserDB;
use sqlparser::dialect::GenericDialect;
use synql::prelude::*;

#[test]
fn lookup_of_roles_is_not_a_table_list() -> Result<(), synql::Error> {
    let db = ParserDB::parse(
        &GenericDialect {},
        "
    CREATE TABLE roles (id TEXT PRIMARY KEY);
    INSERT INTO roles (id) VALUES ('input'), ('produced');
    CREATE TABLE root (id INT PRIMARY KEY, role_id TEXT REFERENCES roles (id));
    CREATE TABLE child (id INT PRIMARY KEY REFERENCES root (id));
",
    )?;
    let temp_dir = tempfile::tempdir()?;
    let workspace_path = temp_dir.path().join("synql_lookup");
    let synql: SynQL<ParserDB> =
        SynQL::new(&db, &workspace_path).name("synql-lookup").one_crate_per_table().into();
    synql.generate()?;
    let content = std::fs::read_to_string(workspace_path.join("synql-lookup-child/src/lib.rs"))?;
    let normalized: String = content.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        !normalized.contains("default(synql_lookup_root::root::role_id,"),
        "the child writes a default into root.role_id:\n{content}"
    );
    Ok(())
}
