//! Test module to verify that a generation leaves alone the files which
//! already hold what it writes, as Cargo rebuilds what depends on the others.

#[macro_use]
mod catalog;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime},
};

use synql::prelude::*;

const SCHEMA: &str = "
CREATE TYPE mood AS ENUM ('happy', 'sad');
CREATE TABLE users (
    id INT PRIMARY KEY,
    name TEXT NOT NULL CHECK (name <> ''),
    current_mood mood NOT NULL,
    CHECK (id > 0 AND length(name) < 100)
);
CREATE TABLE comments (id INT PRIMARY KEY, user_id INT NOT NULL REFERENCES users (id));";

/// Generates at `path` the workspace of `db` as `configure` completes it.
fn generate<'db, DB: SynQLDatabaseLike>(
    db: &'db DB,
    path: &'db Path,
    configure: impl FnOnce(SynQLBuilder<'db, DB>) -> SynQLBuilder<'db, DB>,
) -> Result<(), synql::Error> {
    let synql: SynQL<_> = configure(
        SynQL::new(db, path).name("demo").sql(SCHEMA).generate_workspace_toml().generate_rustfmt(),
    )
    .into();
    synql.generate().map(|_| ())
}

/// Returns the content of every file under `directory`.
fn contents(directory: &Path) -> BTreeMap<PathBuf, String> {
    let mut files = BTreeMap::new();
    let mut directories = vec![directory.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(directory).expect("Unable to list a directory") {
            let path = entry.expect("Unable to read a directory entry").path();
            if path.is_dir() {
                directories.push(path);
            } else {
                let content = std::fs::read_to_string(&path).expect("Unable to read a file");
                files.insert(path, content);
            }
        }
    }
    files
}

/// Dates every file under `directory` an hour back, runs `action` and returns
/// the files it wrote.
fn written_by(directory: &Path, action: impl FnOnce()) -> Vec<PathBuf> {
    let past = SystemTime::now() - Duration::from_secs(3600);
    for path in contents(directory).into_keys() {
        std::fs::File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(past))
            .expect("Unable to date a file");
    }
    action();
    contents(directory)
        .into_keys()
        .filter(|path| {
            let modified = path.metadata().and_then(|metadata| metadata.modified());
            modified.expect("A modification time") > past + Duration::from_secs(60)
        })
        .collect()
}

over_both_catalogs! {
fn formatted_code_is_what_cargo_fmt_writes_and_is_written_once(db = SCHEMA, &["public"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path().join("workspace");
    generate(&db, &path, |builder| builder.format_code().sink_crate("demo-sink"))
        .expect("Unable to generate workspace");

    let formatted = written_by(&path, || {
        let status = Command::new("cargo").arg("fmt").current_dir(&path).status();
        assert!(status.expect("Unable to run cargo fmt").success());
    });
    assert!(formatted.is_empty(), "cargo fmt changed {formatted:?}");

    let written = written_by(&path, || {
        generate(&db, &path, |builder| builder.format_code().sink_crate("demo-sink"))
            .expect("Unable to generate workspace");
    });
    assert!(written.is_empty(), "The second generation wrote {written:?}");
}
}

over_both_catalogs! {
fn unformatted_and_single_crate_files_are_written_once(db = SCHEMA, &["public"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path().join("workspace");
    generate(&db, &path, SynQLBuilder::single_crate).expect("Unable to generate workspace");
    let written = written_by(&path, || {
        generate(&db, &path, SynQLBuilder::single_crate).expect("Unable to generate workspace");
    });
    assert!(written.is_empty(), "The second generation wrote {written:?}");
}
}

over_both_catalogs! {
fn only_the_files_differing_from_the_generation_are_restored(db = SCHEMA, &["public"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path().join("workspace");
    let regenerate = || {
        generate(&db, &path, SynQLBuilder::format_code).expect("Unable to generate workspace");
    };
    regenerate();
    let generated = contents(&path);

    let library = path.join("demo-users/src/lib.rs");
    std::fs::write(&library, format!("{}\n// edited\n", generated[&library]))
        .expect("Unable to edit a library");
    let written = written_by(&path, regenerate);
    assert_eq!(written, [library]);
    assert_eq!(contents(&path), generated);
}
}

over_both_catalogs! {
fn a_manifest_is_restored_unless_only_its_layout_changed(db = SCHEMA, &["public"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path().join("workspace");
    let regenerate = || {
        generate(&db, &path, SynQLBuilder::format_code).expect("Unable to generate workspace");
    };
    regenerate();
    let manifest_path = path.join("Cargo.toml");
    let generated = std::fs::read_to_string(&manifest_path).expect("A workspace manifest");
    let (before, rest) = generated.split_once("members = [").expect("Workspace members");
    let (members, after) = rest.split_once("]\n").expect("The end of the members");
    let members: Vec<&str> = members.split(", ").collect();
    assert!(members.len() > 1, "{generated}");
    let with_members = |members: &str| format!("{before}members = [{members}]\n{after}");

    // As `taplo fmt` lays out a long array.
    let laid_out = with_members(&format!("\n  {},\n", members.join(",\n  ")));
    std::fs::write(&manifest_path, &laid_out).expect("Unable to write the manifest");
    let written = written_by(&path, regenerate);
    assert!(written.is_empty(), "The generation wrote {written:?}");

    let reversed: Vec<&str> = members.iter().rev().copied().collect();
    for edited in [
        with_members(&reversed.join(", ")),
        with_members(&members[1..].join(", ")),
        format!("# edited\n{generated}"),
        generated.replacen("resolver = \"2\"\n", "resolver = \"2\" ", 1),
    ] {
        assert_ne!(edited, generated);
        std::fs::write(&manifest_path, &edited).expect("Unable to write the manifest");
        let written = written_by(&path, regenerate);
        assert_eq!(written, std::slice::from_ref(&manifest_path), "{edited}");
        let restored = std::fs::read_to_string(&manifest_path).expect("A workspace manifest");
        assert_eq!(restored, generated);
    }
}
}

over_both_catalogs! {
fn a_failing_rustfmt_names_the_file(db = SCHEMA, &["public"]) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let path = temp_dir.path().join("workspace");
    let library = path.join("demo-users/src/lib.rs");
    // The configuration `rustfmt` finds first for the file.
    let configuration = path.join("demo-users/src/rustfmt.toml");
    std::fs::create_dir_all(configuration.parent().expect("A parent directory"))
        .and_then(|()| std::fs::write(&configuration, "max_width = \"wide\"\n"))
        .expect("Unable to write the configuration");
    let error = generate(&db, &path, SynQLBuilder::format_code)
        .expect_err("rustfmt refuses its configuration");
    let synql::Error::Rustfmt { path: refused, reason } = &error else {
        panic!("Unexpected error {error}");
    };
    assert_eq!(*refused, library);
    assert!(reason.contains("max_width"), "{reason}");
    assert!(!library.exists(), "A library was written without its layout");
}
}
