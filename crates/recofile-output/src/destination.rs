// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use recofile_device::{StorageId, storage_of_path};

use crate::{DestinationError, OutputError, SafeName};

/// Appended to the name of a file while it is being written.
///
/// A file whose name ends with this suffix is incomplete: writing failed or
/// was cancelled.
pub const PARTIAL_SUFFIX: &str = ".recofile-partial";

/// The highest collision number tried before giving up (` (999)`).
const MAX_COLLISION_NUMBER: u32 = 999;

/// A validated destination directory for recovered data.
///
/// The [`Debug`](fmt::Debug) output does not show the path.
pub struct Destination {
    root: PathBuf,
}

/// A directory inside a [`Destination`], created by
/// [`Destination::create_dir`] or returned by [`Destination::root_dir`].
///
/// The [`Debug`](fmt::Debug) output does not show the path.
#[derive(Clone)]
pub struct OutputDir {
    components: Vec<SafeName>,
}

/// A recovered file that is being written.
///
/// While it is written, the file has the name `<name>` plus
/// [`PARTIAL_SUFFIX`], and an empty file reserves `<name>` itself.
/// [`finish`](Self::finish) gives the file its final name. If the
/// `RecoveredFile` is dropped without `finish`, for example after an error
/// or a cancellation, the reservation is removed and the clearly marked
/// partial file stays.
///
/// The [`Debug`](fmt::Debug) output does not show names or paths.
pub struct RecoveredFile {
    file: Option<File>,
    partial: PathBuf,
    target: PathBuf,
    name: SafeName,
    finished: bool,
}

impl Destination {
    /// Validates `path` as the destination for recovered data.
    ///
    /// `protected` is the storage that must never receive recovered data:
    /// the protected storage of every source, for example from
    /// [`ImageFile::protected_storage`](recofile_device::ImageFile::protected_storage).
    ///
    /// The destination is refused if
    ///
    /// - it is not an existing directory, or is itself a symbolic link or
    ///   junction,
    /// - on Unix, it can be written by the group or by others,
    /// - its storage cannot be identified, or
    /// - its storage is one of `protected`.
    ///
    /// # Errors
    ///
    /// Returns the reason why the destination was refused.
    pub fn open(path: &Path, protected: &[StorageId]) -> Result<Self, DestinationError> {
        let metadata = fs::symlink_metadata(path)?;
        if metadata.file_type().is_symlink() {
            return Err(DestinationError::IsALink);
        }
        if !metadata.is_dir() {
            return Err(DestinationError::NotADirectory);
        }

        // Resolve links and mount points in the parent path, so that the
        // storage check sees the real location.
        let root = fs::canonicalize(path)?;
        let metadata = fs::symlink_metadata(&root)?;
        if !is_real_dir(&metadata) {
            return Err(DestinationError::NotADirectory);
        }
        check_not_writable_by_others(&metadata)?;

        let storage = storage_of_path(&root)?;
        if protected.contains(&storage) {
            return Err(DestinationError::OnSourceStorage);
        }
        Ok(Self { root })
    }

    /// Returns the destination directory itself.
    pub fn root_dir(&self) -> OutputDir {
        OutputDir {
            components: Vec::new(),
        }
    }

    /// Creates a new directory named `name` in `parent`.
    ///
    /// Existing entries are never reused or replaced: if `name` is taken
    /// (also by an entry that differs only in letter case on
    /// case-insensitive file systems), the directory gets a collision
    /// suffix such as ` (1)`.
    ///
    /// # Errors
    ///
    /// - [`OutputError::NotADirectory`] if `parent` is no longer a real
    ///   directory.
    /// - [`OutputError::NoFreeName`] if `name` and all suffixes up to ` (999)`
    ///   are taken.
    /// - [`OutputError::Io`] for other I/O errors.
    pub fn create_dir(
        &self,
        parent: &OutputDir,
        name: &SafeName,
    ) -> Result<OutputDir, OutputError> {
        let base = self.resolve(parent)?;
        for number in 0..=MAX_COLLISION_NUMBER {
            let candidate = name.with_collision_number(number);
            match fs::create_dir(base.join(candidate.as_str())) {
                Ok(()) => {
                    let mut components = parent.components.clone();
                    components.push(candidate);
                    return Ok(OutputDir { components });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(OutputError::NoFreeName)
    }

    /// Creates a new file named `name` in `dir` and returns it for writing.
    ///
    /// Existing entries are never overwritten and links are never followed:
    /// if `name` or its partial name is taken (also by an entry that differs
    /// only in letter case on case-insensitive file systems), the file gets
    /// a collision suffix such as ` (1)`.
    ///
    /// # Errors
    ///
    /// - [`OutputError::NotADirectory`] if `dir` is no longer a real
    ///   directory.
    /// - [`OutputError::NoFreeName`] if `name` and all suffixes up to ` (999)`
    ///   are taken.
    /// - [`OutputError::Io`] for other I/O errors.
    pub fn create_file(
        &self,
        dir: &OutputDir,
        name: &SafeName,
    ) -> Result<RecoveredFile, OutputError> {
        let base = self.resolve(dir)?;
        for number in 0..=MAX_COLLISION_NUMBER {
            let candidate = name.with_collision_number(number);
            let target = base.join(candidate.as_str());
            // Reserve the final name first. `create_new` fails if anything,
            // including a link, already exists under that name.
            match create_new(&target) {
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
            let partial = base.join(format!("{}{PARTIAL_SUFFIX}", candidate.as_str()));
            match create_new(&partial) {
                Ok(file) => {
                    return Ok(RecoveredFile {
                        file: Some(file),
                        partial,
                        target,
                        name: candidate,
                        finished: false,
                    });
                }
                Err(error) => {
                    remove_reservation(&target);
                    if error.kind() != io::ErrorKind::AlreadyExists {
                        return Err(error.into());
                    }
                }
            }
        }
        Err(OutputError::NoFreeName)
    }

    /// Returns the path of `dir` after checking that the destination and
    /// every directory below it are still real directories.
    fn resolve(&self, dir: &OutputDir) -> Result<PathBuf, OutputError> {
        let mut path = self.root.clone();
        check_real_dir(&path)?;
        for component in &dir.components {
            path.push(component.as_str());
            check_real_dir(&path)?;
        }
        Ok(path)
    }
}

impl RecoveredFile {
    /// Writes all data to storage and gives the file its final name.
    ///
    /// Returns the final name, which can differ from the requested name by a
    /// collision suffix.
    ///
    /// # Errors
    ///
    /// Returns [`OutputError::Io`] if the data cannot be written to storage
    /// or the file cannot be renamed. The file then keeps its partial name.
    pub fn finish(mut self) -> Result<SafeName, OutputError> {
        if let Some(mut file) = self.file.take() {
            file.flush()?;
            file.sync_all()?;
        }
        // Replaces the empty reservation created by `create_file`.
        fs::rename(&self.partial, &self.target)?;
        self.finished = true;
        Ok(self.name.clone())
    }
}

impl Write for RecoveredFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.open_file()?.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.open_file()?.flush()
    }
}

impl RecoveredFile {
    fn open_file(&mut self) -> io::Result<&mut File> {
        self.file
            .as_mut()
            .ok_or_else(|| io::Error::other("the recovered file is already closed"))
    }
}

impl Drop for RecoveredFile {
    fn drop(&mut self) {
        if !self.finished {
            // Close the partial file, then remove the reservation so that
            // only the clearly marked partial file remains.
            self.file = None;
            remove_reservation(&self.target);
        }
    }
}

impl fmt::Debug for Destination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Destination").finish_non_exhaustive()
    }
}

impl fmt::Debug for OutputDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutputDir")
            .field("depth", &self.components.len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for RecoveredFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecoveredFile")
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

/// Creates a new, empty file for writing. Fails if anything exists under
/// `path`, including a link, so links are never followed.
fn create_new(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Removes the empty file that reserved a final name, if it is still an
/// empty regular file.
fn remove_reservation(path: &Path) {
    if let Ok(metadata) = fs::symlink_metadata(path)
        && metadata.file_type().is_file()
        && metadata.len() == 0
    {
        // Best effort: a leftover empty reservation is harmless.
        let _ = fs::remove_file(path);
    }
}

fn is_real_dir(metadata: &fs::Metadata) -> bool {
    metadata.is_dir() && !metadata.file_type().is_symlink()
}

fn check_real_dir(path: &Path) -> Result<(), OutputError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if is_real_dir(&metadata) => Ok(()),
        Ok(_) => Err(OutputError::NotADirectory),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(OutputError::NotADirectory),
        Err(error) => Err(error.into()),
    }
}

#[cfg(unix)]
fn check_not_writable_by_others(metadata: &fs::Metadata) -> Result<(), DestinationError> {
    use std::os::unix::fs::PermissionsExt;
    if metadata.permissions().mode() & 0o022 != 0 {
        return Err(DestinationError::WritableByOthers);
    }
    Ok(())
}

#[cfg(windows)]
fn check_not_writable_by_others(_metadata: &fs::Metadata) -> Result<(), DestinationError> {
    // Windows access control lists cannot be inspected with the standard
    // library; see docs/data-safety.md.
    Ok(())
}
