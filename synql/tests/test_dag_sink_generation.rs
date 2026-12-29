//! Test module to verify DAG sink generation.

#[macro_use]
mod catalog;

use std::process::Command;

use synql::prelude::*;

over_both_catalogs! {
fn test_dag_sink_generation(db =
        "
		CREATE TABLE users (
		    id SERIAL PRIMARY KEY,
		    name TEXT NOT NULL
		);
        CREATE TABLE comments (
		    id SERIAL PRIMARY KEY,
		    comment TEXT NOT NULL,
            user_id INT REFERENCES users(id)
		);
        CREATE TABLE extended_comments (
            id INT PRIMARY KEY REFERENCES comments(id),
            extra_info TEXT
        );
        CREATE TABLE isolated (
            id SERIAL PRIMARY KEY,
            data TEXT
        );
",
        &["public"]
) -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("synql_dag_workspace");

    let synql: SynQL<_> = SynQL::new(&db, &workspace_path)
        .name("synql-dag-workspace")
        .generate_workspace_toml()
        .dag_sink_crate_prefix("sink_")
        .one_crate_per_table()
        .into();

    synql.generate().expect("Unable to generate workspace");

    // Verify that the sink_comments crate was created
    let sink_comments_path = workspace_path.join("sink_comments");
    assert!(sink_comments_path.exists(), "sink_comments crate should be created");

    // Verify sink_comments Cargo.toml dependencies
    let sink_comments_toml = std::fs::read_to_string(sink_comments_path.join("Cargo.toml"))?;

    // Check what is included
    assert!(
        sink_comments_toml.contains("synql-dag-workspace-comments.workspace = true"),
        "sink_comments should depend on comments"
    );
    assert!(
        sink_comments_toml.contains("synql-dag-workspace-extended_comments.workspace = true"),
        "sink_comments should depend on extended_comments"
    );
    // Users is an ancestor, not a descendant, so it might not be included if
    // logic is strictly "depends_on root"
    assert!(
        !sink_comments_toml.contains("synql-dag-workspace-users.workspace = true"),
        "sink_comments should NOT depend on users (ancestor)"
    );

    // Verify sink_comments lib.rs
    let sink_comments_lib = std::fs::read_to_string(sink_comments_path.join("src/lib.rs"))?;

    assert!(
        sink_comments_lib.contains("pub use synql_dag_workspace_comments"),
        "Should re-export comments"
    );
    assert!(
        sink_comments_lib.contains("pub use synql_dag_workspace_extended_comments"),
        "Should re-export extended_comments"
    );

    // Verify that the generated workspace can be checked
    let output = Command::new("cargo").arg("check").current_dir(&workspace_path).output()?;

    if !output.status.success() {
        eprintln!("cargo check stdout: {}", String::from_utf8_lossy(&output.stdout));
        eprintln!("cargo check stderr: {}", String::from_utf8_lossy(&output.stderr));
        panic!("cargo check failed for generated workspace");
    }

    // The sink crate documents its re-exports as links to the table crates
    // instead of rendering each model page again.
    let output = Command::new("cargo")
        .args(["doc", "--no-deps", "--package", "sink_comments"])
		// Pin the target directory so an inherited CARGO_TARGET_DIR does not
		// move the documentation away from the path asserted below.
		.env("CARGO_TARGET_DIR", workspace_path.join("target"))
        .current_dir(&workspace_path)
        .output()?;
    if !output.status.success() {
        eprintln!("cargo doc stderr: {}", String::from_utf8_lossy(&output.stderr));
        panic!("cargo doc failed for the sink crate");
    }
    let sink_comments_doc = workspace_path.join("target/doc/sink_comments");
    assert!(sink_comments_doc.join("index.html").exists(), "the sink crate should be documented");
    assert!(
        !sink_comments_doc.join("struct.Comment.html").exists(),
        "the sink crate should not render the comments model again"
    );
    assert!(
        !sink_comments_doc.join("comments").exists(),
        "the sink crate should not render the comments table module again"
    );

    Ok(())
}
}
