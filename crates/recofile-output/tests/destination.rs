// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for `Destination`: destination checks and safe writing, in
//! synthetic temporary directories below Cargo's temporary directory.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test helpers may panic on failure"
)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use recofile_device::ImageFile;
use recofile_output::{
    Destination, DestinationError, OutputError, PARTIAL_SUFFIX, RecoveredFile, SafeName,
};

/// A fresh, empty directory for one test, removed on drop.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("recofile-output-tests")
            .join(format!("{name}-{}", std::process::id()));
        if path.exists() {
            fs::remove_dir_all(&path).unwrap();
        }
        fs::create_dir_all(&path).unwrap();
        set_private(&path);
        Self { path }
    }

    fn subdir(&self, name: &str) -> PathBuf {
        let path = self.path.join(name);
        fs::create_dir(&path).unwrap();
        set_private(&path);
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Makes a test directory writable by its owner only, independent of the
/// umask.
fn set_private(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn open(path: &Path) -> Destination {
    Destination::open(path, &[]).unwrap()
}

fn write_file(destination: &Destination, name: &str, content: &[u8]) -> SafeName {
    let mut file = destination
        .create_file(&destination.root_dir(), &SafeName::new(name))
        .unwrap();
    file.write_all(content).unwrap();
    file.finish().unwrap()
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn writes_a_file_under_its_final_name() {
    let temp = TempDir::new("write");
    let destination = open(&temp.path);
    let name = write_file(&destination, "report.txt", b"synthetic test data");
    assert_eq!(name.as_str(), "report.txt");
    assert_eq!(
        fs::read(temp.path.join("report.txt")).unwrap(),
        b"synthetic test data"
    );
    assert_eq!(entries(&temp.path), ["report.txt"]);
}

#[test]
fn writes_into_created_directories() {
    let temp = TempDir::new("dirs");
    let destination = open(&temp.path);
    let docs = destination
        .create_dir(&destination.root_dir(), &SafeName::new("docs"))
        .unwrap();
    let nested = destination
        .create_dir(&docs, &SafeName::new("nested"))
        .unwrap();
    let mut file = destination
        .create_file(&nested, &SafeName::new("a.txt"))
        .unwrap();
    file.write_all(b"fake").unwrap();
    file.finish().unwrap();
    assert_eq!(
        fs::read(temp.path.join("docs").join("nested").join("a.txt")).unwrap(),
        b"fake"
    );
}

#[test]
fn never_overwrites_existing_files() {
    let temp = TempDir::new("no-overwrite");
    fs::write(temp.path.join("report.txt"), b"original").unwrap();
    let destination = open(&temp.path);
    let name = write_file(&destination, "report.txt", b"recovered");
    assert_eq!(name.as_str(), "report (1).txt");
    assert_eq!(fs::read(temp.path.join("report.txt")).unwrap(), b"original");
    assert_eq!(
        fs::read(temp.path.join("report (1).txt")).unwrap(),
        b"recovered"
    );

    let name = write_file(&destination, "report.txt", b"again");
    assert_eq!(name.as_str(), "report (2).txt");
}

#[test]
fn collision_suffix_without_extension() {
    let temp = TempDir::new("no-extension");
    fs::write(temp.path.join("README"), b"original").unwrap();
    fs::write(temp.path.join(".profile"), b"original").unwrap();
    let destination = open(&temp.path);
    assert_eq!(
        write_file(&destination, "README", b"x").as_str(),
        "README (1)"
    );
    assert_eq!(
        write_file(&destination, ".profile", b"x").as_str(),
        ".profile (1)"
    );
}

#[test]
fn letter_case_collisions_never_overwrite() {
    let temp = TempDir::new("case");
    fs::write(temp.path.join("Photo.jpg"), b"original").unwrap();
    let destination = open(&temp.path);
    let name = write_file(&destination, "photo.jpg", b"recovered");
    // On case-insensitive file systems the name is taken, on others it is not.
    assert!(name.as_str() == "photo.jpg" || name.as_str() == "photo (1).jpg");
    assert_eq!(fs::read(temp.path.join("Photo.jpg")).unwrap(), b"original");
    assert_eq!(
        fs::read(temp.path.join(name.as_str())).unwrap(),
        b"recovered"
    );
}

#[test]
fn sanitized_names_stay_inside_the_destination() {
    let temp = TempDir::new("traversal");
    let inner = temp.subdir("destination");
    let destination = open(&inner);
    let name = write_file(&destination, "../escape.txt", b"fake");
    assert_eq!(name.as_str(), ".._escape.txt");
    assert!(inner.join(".._escape.txt").exists());
    assert!(!temp.path.join("escape.txt").exists());
}

#[test]
fn existing_directories_are_not_reused() {
    let temp = TempDir::new("dir-collision");
    fs::create_dir(temp.path.join("docs")).unwrap();
    fs::write(temp.path.join("docs").join("a.txt"), b"original").unwrap();
    let destination = open(&temp.path);
    let docs = destination
        .create_dir(&destination.root_dir(), &SafeName::new("docs"))
        .unwrap();
    let mut file = destination
        .create_file(&docs, &SafeName::new("a.txt"))
        .unwrap();
    file.write_all(b"recovered").unwrap();
    file.finish().unwrap();
    assert_eq!(
        fs::read(temp.path.join("docs").join("a.txt")).unwrap(),
        b"original"
    );
    assert_eq!(
        fs::read(temp.path.join("docs (1)").join("a.txt")).unwrap(),
        b"recovered"
    );
}

#[test]
fn unfinished_files_stay_marked_as_partial() {
    let temp = TempDir::new("partial");
    let destination = open(&temp.path);
    let mut file: RecoveredFile = destination
        .create_file(&destination.root_dir(), &SafeName::new("data.bin"))
        .unwrap();
    file.write_all(b"incomplete").unwrap();
    drop(file);
    let partial = format!("data.bin{PARTIAL_SUFFIX}");
    assert_eq!(entries(&temp.path), [partial.as_str()]);
    assert_eq!(fs::read(temp.path.join(partial)).unwrap(), b"incomplete");
}

#[test]
fn a_file_is_marked_partial_while_it_is_written() {
    let temp = TempDir::new("in-progress");
    let destination = open(&temp.path);
    let mut file = destination
        .create_file(&destination.root_dir(), &SafeName::new("data.bin"))
        .unwrap();
    file.write_all(b"half").unwrap();
    file.flush().unwrap();
    assert_eq!(
        fs::read(temp.path.join(format!("data.bin{PARTIAL_SUFFIX}"))).unwrap(),
        b"half"
    );
    // The final name is reserved by an empty file until `finish`.
    assert_eq!(fs::read(temp.path.join("data.bin")).unwrap(), b"");
    file.finish().unwrap();
    assert_eq!(entries(&temp.path), ["data.bin"]);
}

#[test]
fn leftover_partial_files_are_not_overwritten() {
    let temp = TempDir::new("leftover");
    let leftover = format!("a.txt{PARTIAL_SUFFIX}");
    fs::write(temp.path.join(&leftover), b"old").unwrap();
    let destination = open(&temp.path);
    let name = write_file(&destination, "a.txt", b"new");
    assert_eq!(name.as_str(), "a (1).txt");
    assert_eq!(fs::read(temp.path.join(&leftover)).unwrap(), b"old");
    assert_eq!(entries(&temp.path), ["a (1).txt", leftover.as_str()]);
}

#[test]
fn gives_up_when_all_collision_names_are_taken() {
    let temp = TempDir::new("exhausted");
    fs::write(temp.path.join("x"), b"").unwrap();
    for number in 1..=999 {
        fs::write(temp.path.join(format!("x ({number})")), b"").unwrap();
    }
    let destination = open(&temp.path);
    let result = destination.create_file(&destination.root_dir(), &SafeName::new("x"));
    assert_eq!(result.err(), Some(OutputError::NoFreeName));
    assert_eq!(entries(&temp.path).len(), 1000);
}

#[test]
fn refuses_missing_destinations() {
    let temp = TempDir::new("missing");
    let result = Destination::open(&temp.path.join("missing-private-name"), &[]);
    assert_eq!(
        result.err(),
        Some(DestinationError::Io(std::io::ErrorKind::NotFound))
    );
}

#[test]
fn refuses_files_as_destination() {
    let temp = TempDir::new("file");
    let file = temp.path.join("file.txt");
    fs::write(&file, b"fake").unwrap();
    assert_eq!(
        Destination::open(&file, &[]).err(),
        Some(DestinationError::NotADirectory)
    );
}

#[test]
fn refuses_destination_on_the_storage_of_an_image() {
    let temp = TempDir::new("same-storage");
    let image_path = temp.path.join("source.img");
    fs::write(&image_path, vec![0_u8; 4096]).unwrap();
    let image = ImageFile::open(&image_path).unwrap();
    let protected = image.protected_storage().unwrap();
    let inner = temp.subdir("destination");

    assert_eq!(
        Destination::open(&inner, &protected).err(),
        Some(DestinationError::OnSourceStorage)
    );
    // Nothing was created.
    assert!(entries(&inner).is_empty());
}

#[test]
fn debug_output_does_not_contain_paths_or_names() {
    let temp = TempDir::new("debug-private-name");
    let destination = open(&temp.path);
    assert_eq!(format!("{destination:?}"), "Destination { .. }");
    let dir = destination
        .create_dir(&destination.root_dir(), &SafeName::new("private-dir"))
        .unwrap();
    assert_eq!(format!("{dir:?}"), "OutputDir { depth: 1, .. }");
    let file = destination
        .create_file(&dir, &SafeName::new("private-file"))
        .unwrap();
    assert_eq!(format!("{file:?}"), "RecoveredFile { finished: false, .. }");
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    #[test]
    fn refuses_links_as_destination() {
        let temp = TempDir::new("link-destination");
        let real = temp.subdir("real");
        let link = temp.path.join("link");
        symlink(&real, &link).unwrap();
        assert_eq!(
            Destination::open(&link, &[]).err(),
            Some(DestinationError::IsALink)
        );
    }

    #[test]
    fn refuses_destinations_writable_by_others() {
        let temp = TempDir::new("shared");
        for mode in [0o777, 0o775, 0o757, 0o1777] {
            fs::set_permissions(&temp.path, fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(
                Destination::open(&temp.path, &[]).err(),
                Some(DestinationError::WritableByOthers),
                "{mode:o}"
            );
        }
        fs::set_permissions(&temp.path, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(Destination::open(&temp.path, &[]).is_ok());
    }

    #[test]
    fn does_not_follow_links_to_files() {
        let temp = TempDir::new("file-link");
        let outside = temp.subdir("outside");
        let target = outside.join("target.txt");
        fs::write(&target, b"original").unwrap();
        let inner = temp.subdir("destination");
        symlink(&target, inner.join("link.txt")).unwrap();

        let destination = open(&inner);
        let name = write_file(&destination, "link.txt", b"recovered");
        assert_eq!(name.as_str(), "link (1).txt");
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert!(
            fs::symlink_metadata(inner.join("link.txt"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn does_not_follow_dangling_links() {
        let temp = TempDir::new("dangling-link");
        let outside = temp.subdir("outside");
        let inner = temp.subdir("destination");
        symlink(outside.join("created.txt"), inner.join("new.txt")).unwrap();

        let destination = open(&inner);
        let name = write_file(&destination, "new.txt", b"recovered");
        assert_eq!(name.as_str(), "new (1).txt");
        assert!(!outside.join("created.txt").exists());
    }

    #[test]
    fn does_not_follow_links_to_directories() {
        let temp = TempDir::new("dir-link");
        let outside = temp.subdir("outside");
        let inner = temp.subdir("destination");
        symlink(&outside, inner.join("sub")).unwrap();

        let destination = open(&inner);
        let sub = destination
            .create_dir(&destination.root_dir(), &SafeName::new("sub"))
            .unwrap();
        let mut file = destination
            .create_file(&sub, &SafeName::new("a.txt"))
            .unwrap();
        file.write_all(b"recovered").unwrap();
        file.finish().unwrap();
        assert!(entries(&outside).is_empty());
        assert_eq!(
            fs::read(inner.join("sub (1)").join("a.txt")).unwrap(),
            b"recovered"
        );
    }

    #[test]
    fn detects_directories_replaced_by_links() {
        let temp = TempDir::new("replaced-dir");
        let outside = temp.subdir("outside");
        let inner = temp.subdir("destination");
        let destination = open(&inner);
        let sub = destination
            .create_dir(&destination.root_dir(), &SafeName::new("sub"))
            .unwrap();
        fs::remove_dir(inner.join("sub")).unwrap();
        symlink(&outside, inner.join("sub")).unwrap();

        let result = destination.create_file(&sub, &SafeName::new("a.txt"));
        assert_eq!(result.err(), Some(OutputError::NotADirectory));
        assert!(entries(&outside).is_empty());
    }

    #[test]
    fn recovered_files_are_not_executable() {
        let temp = TempDir::new("not-executable");
        let destination = open(&temp.path);
        let name = write_file(&destination, "script.sh", b"#!/bin/sh\n");
        let mode = fs::metadata(temp.path.join(name.as_str()))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0);
    }
}
