//! Submodule writing the generated files, which leaves alone those already on
//! disk, since Cargo rebuilds what depends on a file written again.

use std::{
    ffi::OsString,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

use toml_edit::DocumentMut;
use toml_parser::{Source, lexer::TokenKind};

/// Writes `content` to the file at `path`, unless the file already holds it.
///
/// # Errors
///
/// Returns an error if the file cannot be written.
pub(crate) fn write_file(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if std::fs::read(path).is_ok_and(|written| written == content) {
        return Ok(());
    }
    std::fs::write(path, content)
}

/// Writes the TOML `content` to the manifest at `path`, unless the manifest
/// already holds the same TOML, laid out by a formatter or not.
///
/// # Errors
///
/// Returns an error if the manifest cannot be written.
pub(crate) fn write_manifest(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if std::fs::read(path).is_ok_and(|written| written == content || same_toml(&written, content)) {
        return Ok(());
    }
    std::fs::write(path, content)
}

/// Returns whether `written` is valid TOML differing from `generated` at most
/// in whitespace, line breaks and trailing commas.
fn same_toml(written: &[u8], generated: &[u8]) -> bool {
    let (Ok(written), Ok(generated)) = (str::from_utf8(written), str::from_utf8(generated)) else {
        return false;
    };
    toml_tokens(written) == toml_tokens(generated) && written.parse::<DocumentMut>().is_ok()
}

/// Returns the tokens of `toml`, comments included, without its whitespace,
/// line breaks and trailing commas.
fn toml_tokens(toml: &str) -> Vec<(TokenKind, &str)> {
    let mut tokens: Vec<(TokenKind, &str)> = Vec::new();
    for token in Source::new(toml).lex() {
        let kind = token.kind();
        match kind {
            TokenKind::Whitespace | TokenKind::Newline => continue,
            TokenKind::RightSquareBracket | TokenKind::RightCurlyBracket => {
                tokens.pop_if(|(previous, _)| *previous == TokenKind::Comma);
            }
            _ => {}
        }
        let span = token.span();
        tokens.push((kind, &toml[span.start()..span.end()]));
    }
    tokens
}

/// Returns `code`, generated for the file at `path`, as `cargo fmt` lays it
/// out in a package of the given `edition`.
///
/// Runs the `rustfmt` the `RUSTFMT` environment variable names, or the one in
/// `PATH`, in the directory of the file, whose configuration it finds.
///
/// # Errors
///
/// Returns [`Error::Rustfmt`](crate::Error::Rustfmt) when `rustfmt` cannot be
/// run or refuses the code.
pub(crate) fn rustfmt(path: &Path, edition: u16, code: &str) -> Result<Vec<u8>, crate::Error> {
    let failure = |reason: String| crate::Error::Rustfmt { path: path.to_path_buf(), reason };
    let program = std::env::var_os("RUSTFMT").unwrap_or_else(|| OsString::from("rustfmt"));
    let mut command = Command::new(program);
    command
        .args(["--edition", &edition.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(directory) = path.parent() {
        command.current_dir(directory);
    }
    let mut child = command.spawn().map_err(|error| failure(error.to_string()))?;
    let mut stdin = child.stdin.take().expect("The standard input is piped");
    // Written from a thread, since `rustfmt` may fill its output pipes before
    // it has read the whole code.
    let (written, output) = std::thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.write_all(code.as_bytes()));
        let output = child.wait_with_output();
        (writer.join().expect("Writing to a pipe does not panic"), output)
    });
    let output = output.map_err(|error| failure(error.to_string()))?;
    if !output.status.success() {
        return Err(failure(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    written.map_err(|error| failure(error.to_string()))?;
    Ok(output.stdout)
}
