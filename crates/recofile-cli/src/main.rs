// SPDX-License-Identifier: GPL-3.0-or-later

//! The `recofile` command-line interface.
//!
//! Messages never repeat paths or other arguments, so that file names do not
//! end up in terminal logs or bug reports.

mod output;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use recofile_core::ReadOnlySource;
use recofile_device::ImageFile;

const HELP: &str = "\
recofile: file and data recovery (early development, no recovery features yet)

Usage:
  recofile info <IMAGE>    Print the size of a disk-image file in bytes
  recofile --help          Print this help
  recofile --version       Print the version

recofile only reads from <IMAGE> and never writes to it.";

/// Exit code for invalid command-line usage.
const USAGE_ERROR: u8 = 2;

enum Command {
    Help,
    Version,
    Info(PathBuf),
}

/// Invalid command-line usage. Deliberately carries no argument values.
enum UsageError {
    NoCommand,
    UnknownCommand,
    MissingImage,
    UnexpectedArgument,
}

impl UsageError {
    fn message(&self) -> &'static str {
        match self {
            Self::NoCommand => "no command given",
            Self::UnknownCommand => "unknown command or option",
            Self::MissingImage => "missing <IMAGE> argument",
            Self::UnexpectedArgument => "unexpected extra argument",
        }
    }
}

fn main() -> ExitCode {
    let command = match parse(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            let message = format!(
                "error: {}\nRun 'recofile --help' for usage.",
                error.message()
            );
            output::error(&message);
            return ExitCode::from(USAGE_ERROR);
        }
    };

    match command {
        Command::Help => output::report(HELP),
        Command::Version => output::report(&format!("recofile {}", env!("CARGO_PKG_VERSION"))),
        Command::Info(path) => match ImageFile::open(&path) {
            Ok(image) => output::report(&format!("size: {} bytes", image.len())),
            Err(error) => {
                output::error(&format!("error: {error}"));
                ExitCode::FAILURE
            }
        },
    }
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Command, UsageError> {
    let first = args.next().ok_or(UsageError::NoCommand)?;
    let command = match first.to_str() {
        Some("-h" | "--help" | "help") => Command::Help,
        Some("-V" | "--version") => Command::Version,
        Some("info") => {
            let mut image = args.next().ok_or(UsageError::MissingImage)?;
            match image.to_str() {
                Some("-h" | "--help") => return no_more(args, Command::Help),
                // `--` allows image paths that start with `-`.
                Some("--") => image = args.next().ok_or(UsageError::MissingImage)?,
                Some(option) if option.starts_with('-') => return Err(UsageError::UnknownCommand),
                _ => {}
            }
            Command::Info(PathBuf::from(image))
        }
        _ => return Err(UsageError::UnknownCommand),
    };
    no_more(args, command)
}

fn no_more(
    mut args: impl Iterator<Item = OsString>,
    command: Command,
) -> Result<Command, UsageError> {
    match args.next() {
        Some(_) => Err(UsageError::UnexpectedArgument),
        None => Ok(command),
    }
}
