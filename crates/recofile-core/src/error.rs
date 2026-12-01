// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::io;

/// An error while reading from a [`ReadOnlySource`](crate::ReadOnlySource).
///
/// Errors never carry file names, paths, or data read from a source, so they
/// are safe to show and to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SourceError {
    /// The requested range lies partly or completely outside the source, or
    /// its end cannot be represented.
    OutOfBounds,
    /// The source returned no more data before the requested range was
    /// complete, for example because it became shorter while it was read.
    UnexpectedEnd,
    /// The source reported more bytes than were requested.
    InvalidRead,
    /// An operating-system I/O error. Only the error kind is kept.
    Io(io::ErrorKind),
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfBounds => f.write_str("the requested range is outside the source"),
            Self::UnexpectedEnd => f.write_str("the source ended before the requested range"),
            Self::InvalidRead => f.write_str("the source reported an invalid read length"),
            Self::Io(kind) => write!(f, "I/O error while reading the source: {kind}"),
        }
    }
}

impl std::error::Error for SourceError {}
