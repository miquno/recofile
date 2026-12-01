// SPDX-License-Identifier: GPL-3.0-or-later

//! Identities of the storage (file systems and volumes) that files live on.
//!
//! The output gate uses these identities to refuse destinations on the
//! storage that holds a source.

use std::fmt;
use std::io;
use std::path::Path;

/// Identifies the file system or volume that a file or directory lives on.
///
/// Two values are equal if they refer to the same storage, as far as the
/// platform can tell:
///
/// - Unix: the device number (`st_dev`) of the file system.
/// - Windows: the volume part of the fully resolved path (drive letter,
///   network share, or volume GUID). A volume that is reachable through
///   several drive letters or folders may get several identities; see
///   `docs/data-safety.md`.
///
/// The [`Debug`](fmt::Debug) output does not show the identity, because it
/// can contain host or share names.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct StorageId(Repr);

#[derive(Clone, PartialEq, Eq, Hash)]
enum Repr {
    #[cfg(unix)]
    Device(u64),
    #[cfg(windows)]
    Volume(String),
}

impl StorageId {
    #[cfg(unix)]
    pub(crate) fn device(dev: u64) -> Self {
        Self(Repr::Device(dev))
    }

    #[cfg(windows)]
    pub(crate) fn volume(name: String) -> Self {
        Self(Repr::Volume(name))
    }
}

impl fmt::Debug for StorageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StorageId").finish_non_exhaustive()
    }
}

/// An error while determining the storage of a file or directory.
///
/// Errors never carry paths, so they are safe to show and to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StorageError {
    /// The storage could not be identified. Callers must treat this as
    /// "possibly the same storage" and refuse.
    Unknown,
    /// An operating-system I/O error. Only the error kind is kept.
    Io(io::ErrorKind),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("the storage could not be identified"),
            Self::Io(kind) => write!(f, "the storage could not be identified: {kind}"),
        }
    }
}

impl std::error::Error for StorageError {}

impl From<io::Error> for StorageError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

/// Returns the storage that the directory or file at `path` lives on.
///
/// Symbolic links in `path` are followed.
///
/// # Errors
///
/// Returns an error if `path` cannot be inspected or its storage cannot be
/// identified.
pub fn storage_of_path(path: &Path) -> Result<StorageId, StorageError> {
    platform::storage_of_path(path)
}

#[cfg(unix)]
pub(crate) mod platform {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    use super::{StorageError, StorageId};

    pub(crate) fn storage_of_path(path: &Path) -> Result<StorageId, StorageError> {
        Ok(StorageId::device(fs::metadata(path)?.dev()))
    }
}

#[cfg(windows)]
pub(crate) mod platform {
    use std::fs;
    use std::path::{Component, Path, Prefix};

    use super::{StorageError, StorageId};

    pub(crate) fn storage_of_path(path: &Path) -> Result<StorageId, StorageError> {
        volume_of_resolved_path(&fs::canonicalize(path)?)
    }

    /// Derives the volume identity from a path returned by
    /// `fs::canonicalize`, which resolves links and returns a verbatim path.
    pub(crate) fn volume_of_resolved_path(path: &Path) -> Result<StorageId, StorageError> {
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return Err(StorageError::Unknown);
        };
        let name = match prefix.kind() {
            Prefix::VerbatimDisk(letter) | Prefix::Disk(letter) => {
                format!("{}:", char::from(letter).to_ascii_uppercase())
            }
            Prefix::VerbatimUNC(server, share) | Prefix::UNC(server, share) => format!(
                "UNC\\{}\\{}",
                server.to_string_lossy().to_uppercase(),
                share.to_string_lossy().to_uppercase()
            ),
            Prefix::Verbatim(name) => {
                let name = name.to_string_lossy().to_uppercase();
                if !name.starts_with("VOLUME{") {
                    return Err(StorageError::Unknown);
                }
                name
            }
            Prefix::DeviceNS(_) => return Err(StorageError::Unknown),
        };
        Ok(StorageId::volume(name))
    }
}

/// Loop devices on Linux whose backing file is a given image file.
#[cfg(target_os = "linux")]
pub(crate) mod linux_loop {
    use std::fs;
    use std::io;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    use super::{StorageError, StorageId};

    const SYS_BLOCK: &str = "/sys/block";

    /// Returns the storage of every loop device (and its partitions) that is
    /// backed by the file with the given device and inode numbers.
    pub(crate) fn storage_backed_by(dev: u64, ino: u64) -> Result<Vec<StorageId>, StorageError> {
        let entries = match fs::read_dir(SYS_BLOCK) {
            Ok(entries) => entries,
            // Without sysfs there are no loop devices to consider.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut found = Vec::new();
        for entry in entries {
            let entry = entry?;
            if !entry.file_name().to_string_lossy().starts_with("loop") {
                continue;
            }
            let device_dir = entry.path();
            let backing = match fs::read_to_string(device_dir.join("loop").join("backing_file")) {
                Ok(backing) => backing,
                // The loop device is not attached.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            let Ok(metadata) = fs::metadata(backing.trim_end_matches('\n')) else {
                continue;
            };
            if metadata.dev() != dev || metadata.ino() != ino {
                continue;
            }
            found.push(read_device_number(&device_dir)?);
            for child in fs::read_dir(&device_dir)? {
                let child = child?.path();
                if child.join("partition").exists() {
                    found.push(read_device_number(&child)?);
                }
            }
        }
        Ok(found)
    }

    fn read_device_number(dir: &Path) -> Result<StorageId, StorageError> {
        let text = fs::read_to_string(dir.join("dev"))?;
        let dev = parse_device_number(&text).ok_or(StorageError::Unknown)?;
        Ok(StorageId::device(dev))
    }

    /// Parses `major:minor` from sysfs into a device number in the encoding
    /// that `st_dev` uses on Linux.
    pub(crate) fn parse_device_number(text: &str) -> Option<u64> {
        let (major, minor) = text.trim().split_once(':')?;
        let major: u64 = major.parse().ok()?;
        let minor: u64 = minor.parse().ok()?;
        if major > 0xffff_ffff || minor > 0xffff_ffff {
            return None;
        }
        Some(
            ((major & 0x0000_0fff).wrapping_shl(8))
                | ((major & 0xffff_f000).wrapping_shl(32))
                | (minor & 0x0000_00ff)
                | ((minor & 0xffff_ff00).wrapping_shl(12)),
        )
    }

    #[cfg(test)]
    mod tests {
        use super::parse_device_number;

        #[test]
        fn parses_device_numbers() {
            assert_eq!(parse_device_number("7:0\n"), Some(0x700));
            assert_eq!(parse_device_number("7:3"), Some(0x703));
            assert_eq!(parse_device_number("259:1\n"), Some(0x10301));
            assert_eq!(parse_device_number("8:300"), Some(0x0010_082c));
            assert_eq!(parse_device_number("4096:0"), Some(0x0000_1000_0000_0000));
        }

        #[test]
        fn rejects_malformed_device_numbers() {
            for text in ["", "7", "7:", ":0", "a:b", "-1:0", "7:0:1", "4294967296:0"] {
                assert_eq!(parse_device_number(text), None, "{text:?}");
            }
        }
    }
}
