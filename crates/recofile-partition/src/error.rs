// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use recofile_core::SourceError;

/// Why no partition table could be read.
///
/// Errors never carry data read from the source, so they are safe to show
/// and to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PartitionError {
    /// The source holds neither an MBR nor a GPT.
    NotFound,
    /// A GPT is announced by a protective MBR or by a GPT header signature,
    /// but no copy of it is usable: both headers are missing or damaged, or
    /// the partition entry arrays of the valid headers lie outside the
    /// source.
    NoUsableGpt,
    /// Valid GPT headers were found for more than one sector size, so the
    /// sector size cannot be determined from the data.
    AmbiguousSectorSize,
    /// Reading the source failed.
    Read(SourceError),
}

impl fmt::Display for PartitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("no MBR or GPT partition table was found"),
            Self::NoUsableGpt => f.write_str("a GPT was found, but no copy of it is usable"),
            Self::AmbiguousSectorSize => {
                f.write_str("GPT headers were found for more than one sector size")
            }
            Self::Read(error) => write!(f, "reading the partition table failed: {error}"),
        }
    }
}

impl std::error::Error for PartitionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(error) => Some(error),
            _ => None,
        }
    }
}

impl From<SourceError> for PartitionError {
    fn from(error: SourceError) -> Self {
        Self::Read(error)
    }
}
