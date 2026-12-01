// SPDX-License-Identifier: GPL-3.0-or-later

//! The only place where recofile writes to the terminal.
//!
//! Output goes through `writeln!` instead of `println!`, so a closed pipe
//! leads to an error exit code instead of a panic.

use std::io::{self, Write};
use std::process::ExitCode;

/// Writes `text` to standard output.
///
/// Returns [`ExitCode::SUCCESS`], or [`ExitCode::FAILURE`] if the output
/// could not be written.
pub(crate) fn report(text: &str) -> ExitCode {
    match writeln!(io::stdout().lock(), "{text}") {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// Writes `text` to standard error.
///
/// Errors while writing are ignored: there is no other place to report them.
pub(crate) fn error(text: &str) {
    let _ = writeln!(io::stderr().lock(), "{text}");
}
