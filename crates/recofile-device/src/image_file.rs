// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

use recofile_core::{ReadOnlySource, SourceError};

use crate::storage::{StorageError, StorageId};

/// A disk-image file, opened read-only.
///
/// - Only regular files are accepted. Directories, device nodes, FIFOs, and
///   other special files are refused before they are opened.
/// - The file is opened with read access only, on every platform.
/// - The length is fixed when the file is opened. Reads never go past it,
///   even if the file grows later.
/// - There is no way to write through an `ImageFile`, and the underlying
///   file handle is never exposed.
/// - The [`Debug`](fmt::Debug) output shows only the length, never the path.
///
/// Reading can update the access time (atime) of the image file in the host
/// file system, depending on its mount options. The contents of the image
/// are never changed.
///
/// `ImageFile` has no write methods:
///
/// ```compile_fail,E0599
/// # fn demo(image: &mut recofile_device::ImageFile) {
/// use std::io::Write;
/// image.write_all(b"data");
/// # }
/// ```
pub struct ImageFile {
    file: File,
    len: u64,
    host: HostStorage,
}

/// Where the image file itself is stored, recorded when it is opened.
#[cfg(unix)]
struct HostStorage {
    dev: u64,
    ino: u64,
}

/// Where the image file itself is stored, recorded when it is opened.
#[cfg(windows)]
struct HostStorage {
    volume: Result<StorageId, StorageError>,
}

impl ImageFile {
    /// Opens the disk-image file at `path` for reading.
    ///
    /// # Errors
    ///
    /// - [`OpenError::NotARegularFile`] if `path` does not refer to a regular
    ///   file.
    /// - [`OpenError::Io`] if the file cannot be inspected or opened.
    pub fn open(path: &Path) -> Result<Self, OpenError> {
        // Check before opening, so that device nodes, FIFOs, and directories
        // are never opened at all.
        let before = fs::metadata(path).map_err(OpenError::from_io)?;
        if !before.is_file() {
            return Err(OpenError::NotARegularFile);
        }

        let file = OpenOptions::new()
            .read(true)
            .open(path)
            .map_err(OpenError::from_io)?;

        // Check again on the opened handle, in case the path was replaced in
        // between.
        let metadata = file.metadata().map_err(OpenError::from_io)?;
        if !metadata.is_file() {
            return Err(OpenError::NotARegularFile);
        }

        Ok(Self {
            file,
            len: metadata.len(),
            host: host_storage(path, &metadata),
        })
    }

    /// Returns the storage that must never receive data recovered from this
    /// image:
    ///
    /// - the file system or volume that holds the image file, and
    /// - on Linux, the file systems on loop devices that are backed by the
    ///   image file (for example when the image is mounted).
    ///
    /// # Errors
    ///
    /// Returns an error if the storage cannot be determined. Callers must
    /// then refuse any destination.
    pub fn protected_storage(&self) -> Result<Vec<StorageId>, StorageError> {
        protected_storage(&self.host)
    }
}

#[cfg(unix)]
fn host_storage(_path: &Path, metadata: &fs::Metadata) -> HostStorage {
    use std::os::unix::fs::MetadataExt;
    HostStorage {
        dev: metadata.dev(),
        ino: metadata.ino(),
    }
}

#[cfg(windows)]
fn host_storage(path: &Path, _metadata: &fs::Metadata) -> HostStorage {
    HostStorage {
        volume: crate::storage::storage_of_path(path),
    }
}

#[cfg(target_os = "linux")]
fn protected_storage(host: &HostStorage) -> Result<Vec<StorageId>, StorageError> {
    let mut storage = vec![StorageId::device(host.dev)];
    storage.extend(crate::storage::linux_loop::storage_backed_by(
        host.dev, host.ino,
    )?);
    Ok(storage)
}

#[cfg(all(unix, not(target_os = "linux")))]
fn protected_storage(host: &HostStorage) -> Result<Vec<StorageId>, StorageError> {
    // `ino` is only needed to find loop devices on Linux.
    let _ = host.ino;
    Ok(vec![StorageId::device(host.dev)])
}

#[cfg(windows)]
fn protected_storage(host: &HostStorage) -> Result<Vec<StorageId>, StorageError> {
    host.volume.clone().map(|volume| vec![volume])
}

impl ReadOnlySource for ImageFile {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, SourceError> {
        let Some(remaining) = self.len.checked_sub(offset) else {
            return Ok(0);
        };
        let limit = usize::try_from(remaining).unwrap_or(usize::MAX);
        let count = buf.len().min(limit);
        let Some(target) = buf.get_mut(..count) else {
            return Ok(0);
        };
        if target.is_empty() {
            return Ok(0);
        }
        loop {
            match positional_read(&self.file, target, offset) {
                Ok(read) => return Ok(read),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(SourceError::Io(error.kind())),
            }
        }
    }
}

impl fmt::Debug for ImageFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `File`'s own `Debug` output can include the path, so it is left out.
        f.debug_struct("ImageFile")
            .field("len", &self.len)
            .finish_non_exhaustive()
    }
}

/// Reads at an absolute offset without a separate seek.
#[cfg(unix)]
fn positional_read(file: &File, buf: &mut [u8], offset: u64) -> io::Result<usize> {
    use std::os::unix::fs::FileExt;
    file.read_at(buf, offset)
}

/// Reads at an absolute offset without a separate seek.
#[cfg(windows)]
fn positional_read(file: &File, buf: &mut [u8], offset: u64) -> io::Result<usize> {
    use std::os::windows::fs::FileExt;
    file.seek_read(buf, offset)
}

/// An error while opening an [`ImageFile`].
///
/// Errors never carry the path, so they are safe to show and to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpenError {
    /// The path does not refer to a regular file.
    NotARegularFile,
    /// An operating-system I/O error. Only the error kind is kept.
    Io(io::ErrorKind),
}

impl OpenError {
    fn from_io(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotARegularFile => f.write_str("the path does not refer to a regular file"),
            Self::Io(kind) => write!(f, "the image file could not be opened: {kind}"),
        }
    }
}

impl std::error::Error for OpenError {}
