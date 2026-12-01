// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for `ImageFile`, using small synthetic image files that are created
//! at test time. See `tests/fixtures/README.md` in the repository root.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test helpers may panic on failure"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use recofile_core::{ReadOnlySource, SourceError, read_exact_at};
use recofile_device::{ImageFile, OpenError, storage_of_path};

/// Synthetic image content: a repeating byte pattern of the given length.
fn pattern(len: usize) -> Vec<u8> {
    (0..=250_u8).cycle().take(len).collect()
}

/// A synthetic image file below Cargo's temporary directory for tests.
///
/// The file is marked read-only after it is written and removed on drop.
struct Fixture {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl Fixture {
    fn create(name: &str, bytes: Vec<u8>) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("recofile-device-fixtures");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}-{}.img", std::process::id()));
        // Remove a leftover from an earlier, aborted run.
        remove_file(&path);
        fs::write(&path, &bytes).unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
        Self { path, bytes }
    }

    fn open(&self) -> ImageFile {
        ImageFile::open(&self.path).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        remove_file(&self.path);
    }
}

/// Removes a test file, also when it is read-only.
fn remove_file(path: &Path) {
    if fs::symlink_metadata(path).is_err() {
        return;
    }
    // Windows refuses to delete read-only files; Unix does not need this.
    #[cfg(windows)]
    {
        let mut permissions = fs::metadata(path).unwrap().permissions();
        #[allow(
            clippy::permissions_set_readonly_false,
            reason = "Windows only: clears the read-only attribute of a test file before deleting it"
        )]
        permissions.set_readonly(false);
        fs::set_permissions(path, permissions).unwrap();
    }
    fs::remove_file(path).unwrap();
}

/// Everything about a file that reading must not change.
#[derive(Debug, PartialEq)]
struct Snapshot {
    bytes: Vec<u8>,
    len: u64,
    modified: SystemTime,
    read_only: bool,
}

fn snapshot(path: &Path) -> Snapshot {
    let metadata = fs::metadata(path).unwrap();
    Snapshot {
        bytes: fs::read(path).unwrap(),
        len: metadata.len(),
        modified: metadata.modified().unwrap(),
        read_only: metadata.permissions().readonly(),
    }
}

#[test]
fn reads_at_offsets() {
    let fixture = Fixture::create("offsets", pattern(4096));
    let image = fixture.open();
    assert_eq!(image.len(), 4096);

    let mut buf = [0_u8; 16];
    for offset in [0_u64, 1, 511, 512, 4080] {
        read_exact_at(&image, offset, &mut buf).unwrap();
        let start = usize::try_from(offset).unwrap();
        let end = start.checked_add(16).unwrap();
        assert_eq!(buf[..], fixture.bytes[start..end]);
    }
}

#[test]
fn short_read_at_end() {
    let fixture = Fixture::create("short", pattern(100));
    let image = fixture.open();
    let mut buf = [0xAA_u8; 10];
    assert_eq!(image.read_at(97, &mut buf), Ok(3));
    assert_eq!(buf[..3], fixture.bytes[97..100]);
    assert_eq!(buf[3..], [0xAA; 7]);
}

#[test]
fn read_at_or_past_end_returns_zero() {
    let fixture = Fixture::create("past-end", pattern(100));
    let image = fixture.open();
    let mut buf = [0xAA_u8; 10];
    assert_eq!(image.read_at(100, &mut buf), Ok(0));
    assert_eq!(image.read_at(101, &mut buf), Ok(0));
    assert_eq!(image.read_at(u64::MAX, &mut buf), Ok(0));
    assert_eq!(buf, [0xAA; 10]);
}

#[test]
fn read_exact_rejects_ranges_outside_the_image() {
    let fixture = Fixture::create("out-of-range", pattern(100));
    let image = fixture.open();
    let mut buf = [0_u8; 10];
    assert_eq!(
        read_exact_at(&image, 95, &mut buf),
        Err(SourceError::OutOfBounds)
    );
    assert_eq!(
        read_exact_at(&image, u64::MAX, &mut buf),
        Err(SourceError::OutOfBounds)
    );
}

#[test]
fn empty_image() {
    let fixture = Fixture::create("empty", Vec::new());
    let image = fixture.open();
    assert_eq!(image.len(), 0);
    assert!(image.is_empty());
    let mut buf = [0_u8; 1];
    assert_eq!(image.read_at(0, &mut buf), Ok(0));
    assert_eq!(read_exact_at(&image, 0, &mut []), Ok(()));
    assert_eq!(
        read_exact_at(&image, 0, &mut buf),
        Err(SourceError::OutOfBounds)
    );
}

#[test]
fn whole_image_reads_back_identical() {
    // Not a multiple of the chunk size, to cover a short final chunk.
    let fixture = Fixture::create("whole", pattern(65_537));
    let image = fixture.open();
    let mut copy = Vec::new();
    let mut chunk = [0_u8; 4096];
    let mut offset = 0_u64;
    loop {
        let read = image.read_at(offset, &mut chunk).unwrap();
        if read == 0 {
            break;
        }
        copy.extend_from_slice(&chunk[..read]);
        offset = offset.checked_add(u64::try_from(read).unwrap()).unwrap();
    }
    assert_eq!(copy, fixture.bytes);
}

#[test]
fn fixture_is_unchanged_after_reading() {
    let fixture = Fixture::create("unchanged", pattern(8192));
    let before = snapshot(&fixture.path);
    assert!(before.read_only);

    {
        let image = fixture.open();
        let mut buf = vec![0_u8; 8192];
        read_exact_at(&image, 0, &mut buf).unwrap();
        assert_eq!(buf, fixture.bytes);
        let mut small = [0_u8; 7];
        for offset in (0..8192).step_by(509) {
            let _ = image.read_at(offset, &mut small).unwrap();
        }
    }

    let after = snapshot(&fixture.path);
    assert_eq!(before, after);
}

#[test]
fn rejects_directories() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    assert_eq!(ImageFile::open(dir).err(), Some(OpenError::NotARegularFile));
}

#[test]
fn reports_missing_files_without_the_path() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("does-not-exist-private-name.img");
    let error = ImageFile::open(&path).err().unwrap();
    assert_eq!(error, OpenError::Io(std::io::ErrorKind::NotFound));
    let message = error.to_string();
    assert!(!message.contains("private-name"));
    assert!(!format!("{error:?}").contains("private-name"));
}

#[cfg(unix)]
#[test]
fn rejects_device_nodes_without_opening_them() {
    // `/dev/null` is a character device. It is only inspected, never opened.
    assert_eq!(
        ImageFile::open(Path::new("/dev/null")).err(),
        Some(OpenError::NotARegularFile)
    );
}

#[test]
fn debug_output_does_not_contain_the_path() {
    let fixture = Fixture::create("debug-private-name", pattern(10));
    let image = fixture.open();
    let debug = format!("{image:?}");
    assert_eq!(debug, "ImageFile { len: 10, .. }");
}

#[test]
fn protected_storage_includes_the_storage_of_the_image_file() {
    let fixture = Fixture::create("protected", pattern(512));
    let image = fixture.open();
    let protected = image.protected_storage().unwrap();
    assert!(protected.contains(&storage_of_path(&fixture.path).unwrap()));
    assert!(protected.contains(&storage_of_path(fixture.path.parent().unwrap()).unwrap()));
}

#[test]
fn storage_debug_output_is_redacted() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let storage = storage_of_path(dir).unwrap();
    assert_eq!(format!("{storage:?}"), "StorageId { .. }");
}

#[test]
fn storage_of_missing_path_is_an_error() {
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("missing-private-name");
    let error = storage_of_path(&missing).err().unwrap();
    assert_eq!(
        error,
        recofile_device::StorageError::Io(std::io::ErrorKind::NotFound)
    );
    assert!(!error.to_string().contains("private-name"));
}
