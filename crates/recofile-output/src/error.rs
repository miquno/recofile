// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::io;

use recofile_device::StorageError;

/// Why a destination directory was refused.
///
/// Errors never carry paths, so they are safe to show and to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DestinationError {
    /// The destination is not a directory.
    NotADirectory,
    /// The destination is a symbolic link or junction.
    IsALink,
    /// The destination can be written by other users (group or others on
    /// Unix).
    WritableByOthers,
    /// The destination is on the storage of a source.
    OnSourceStorage,
    /// The storage of the destination or of a source could not be
    /// identified.
    StorageUnknown,
    /// An operating-system I/O error. Only the error kind is kept.
    Io(io::ErrorKind),
}

impl fmt::Display for DestinationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotADirectory => f.write_str("the destination is not a directory"),
            Self::IsALink => f.write_str("the destination is a symbolic link or junction"),
            Self::WritableByOthers => f.write_str("the destination can be written by other users"),
            Self::OnSourceStorage => {
                f.write_str("the destination is on the same storage as a source")
            }
            Self::StorageUnknown => {
                f.write_str("the storage of the destination or a source could not be identified")
            }
            Self::Io(kind) => write!(f, "the destination could not be checked: {kind}"),
        }
    }
}

impl std::error::Error for DestinationError {}

impl From<io::Error> for DestinationError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

impl From<StorageError> for DestinationError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::Io(kind) => Self::Io(kind),
            _ => Self::StorageUnknown,
        }
    }
}

/// An error while creating directories or files in a destination.
///
/// Errors never carry names or paths, so they are safe to show and to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OutputError {
    /// Every candidate name for the new entry is already taken.
    NoFreeName,
    /// A directory inside the destination is missing or is no longer a real
    /// directory (for example, it was replaced by a link).
    NotADirectory,
    /// An operating-system I/O error. Only the error kind is kept.
    Io(io::ErrorKind),
}

impl fmt::Display for OutputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoFreeName => f.write_str("no free name is left for the recovered entry"),
            Self::NotADirectory => {
                f.write_str("a directory in the destination is missing or not a real directory")
            }
            Self::Io(kind) => write!(f, "writing to the destination failed: {kind}"),
        }
    }
}

impl std::error::Error for OutputError {}

impl From<io::Error> for OutputError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}
