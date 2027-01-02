//! Tests for generating a schema on top of an already generated base
//! workspace, which describes itself in its description crate.

#[macro_use]
mod catalog;
mod common;

use std::path::Path;

use common::{crate_directories, run};
use synql::prelude::*;

const BASE_SQL: &str = "
CREATE TYPE mood AS ENUM ('happy', 'sad');
CREATE TABLE users (id UUID PRIMARY KEY, name TEXT NOT NULL, mood mood NOT NULL);
CREATE TABLE resources (id UUID PRIMARY KEY, owner_id UUID NOT NULL REFERENCES users (id));
";

const DOWNSTREAM_SQL: &str = "
CREATE TABLE notes (
    id UUID PRIMARY KEY,
    resource_id UUID NOT NULL REFERENCES resources (id),
    mood mood NOT NULL,
    body TEXT NOT NULL
);
CREATE TABLE documents (id UUID PRIMARY KEY REFERENCES resources (id), title TEXT NOT NULL);
CREATE TABLE labels (resource_id UUID PRIMARY KEY REFERENCES resources (id), label TEXT NOT NULL);
";

/// Generates the workspace `name` of `sql` at `path` on top of `base`, and
/// returns the base description it writes.
fn generate<DB: SynQLDatabaseLike>(
    read_catalog: impl Fn(&str, &[&str]) -> DB,
    name: &str,
    sql: &str,
    base: Option<BaseWorkspace>,
    path: &Path,
) -> BaseWorkspace {
    let base_sql = base.as_ref().map(BaseWorkspace::sql);
    let full_sql = base_sql.clone().unwrap_or_default() + sql;
    let database = read_catalog(&full_sql, &["public"]);
    let mut builder = SynQL::new(&database, path)
        .name(name)
        .sql(sql)
        .generate_workspace_toml()
        .sink_crate(&format!("{name}-sink"));
    if let Some(base) = base {
        builder = builder.base(base);
    }
    let synql: SynQL<_> = builder.into();
    synql.generate().expect("Unable to generate the workspace");

    let crate_path = path.join(format!("{name}-synql"));
    assert_eq!(
        std::fs::read_to_string(crate_path.join("synql.sql"))
            .expect("The description crate carries its SQL"),
        sql
    );
    let description = std::fs::read_to_string(crate_path.join("synql.toml"))
        .expect("The workspace writes its description crate");
    assert!(!description.contains("CREATE"), "{description}");
    let sqls: Vec<&str> = base_sql.as_deref().into_iter().chain([sql]).collect();
    assert!(matches!(
        BaseWorkspace::from_description(&description, &sqls[1..]),
        Err(synql::Error::DescribedSqlCount { .. })
    ));
    let described =
        BaseWorkspace::from_description(&description, &sqls).expect("The description parses");
    assert_eq!(described.sql(), full_sql);
    described
}

over_both_catalogs! {
fn a_downstream_workspace_builds_on_the_crates_of_its_base(read_catalog) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let base_path = temp_dir.path().join("base");
    let base = generate(read_catalog, "base", BASE_SQL, None, &base_path);
    assert_eq!(base.sql(), BASE_SQL);

    run("git", &["init", "--quiet"], &base_path);
    run("git", &["add", "."], &base_path);
    run(
        "git",
        &[
            "-c",
            "user.name=synql",
            "-c",
            "user.email=synql@example.com",
            "commit",
            "--quiet",
            "-m",
            "base",
        ],
        &base_path,
    );
    let revision = run("git", &["rev-parse", "HEAD"], &base_path);
    let url = format!("file://{}", base_path.display());

    let downstream_path = temp_dir.path().join("downstream");
    generate(
        read_catalog,
        "downstream",
        DOWNSTREAM_SQL,
        Some(base.git(&url, revision.trim())),
        &downstream_path,
    );

    assert_eq!(
        crate_directories(&downstream_path),
        [
            "downstream-documents",
            "downstream-labels",
            "downstream-notes",
            "downstream-sink",
            "downstream-synql"
        ]
    );
    let manifest = std::fs::read_to_string(downstream_path.join("Cargo.toml"))
        .expect("Unable to read the workspace manifest");
    assert!(
        manifest.contains(&format!(
            "base-public-mood = {{ version = \"=0.1.0\", git = \"{url}\", rev = \"{}\", features = [\"sqlite\"] }}",
            revision.trim()
        )),
        "{manifest}"
    );
    run("cargo", &["check", "--workspace", "--all-targets", "--quiet"], &downstream_path);
}
}
