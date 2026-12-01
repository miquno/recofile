// SPDX-License-Identifier: GPL-3.0-or-later

//! End-to-end tests for the `recofile` binary, using small synthetic image
//! files that are created at test time. See `tests/fixtures/README.md` in the
//! repository root.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test helpers may panic on failure"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn recofile(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_recofile"))
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// A synthetic, read-only image file, removed on drop.
struct Fixture {
    path: PathBuf,
}

impl Fixture {
    fn create(name: &str, len: usize) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("recofile-cli-fixtures");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}-{}.img", std::process::id()));
        remove_file(&path);
        let bytes: Vec<u8> = (0..=250_u8).cycle().take(len).collect();
        fs::write(&path, bytes).unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
        Self { path }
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

#[test]
fn prints_version() {
    let output = recofile(&["--version".as_ref()]);
    assert!(output.status.success());
    assert_eq!(
        text(&output.stdout).trim_end(),
        format!("recofile {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn prints_help() {
    for flag in ["--help", "-h", "help"] {
        let output = recofile(&[flag.as_ref()]);
        assert!(output.status.success());
        assert!(text(&output.stdout).contains("Usage:"));
    }
}

#[test]
fn usage_errors_exit_with_code_2() {
    let cases: [&[&str]; 4] = [
        &[],
        &["no-such-command"],
        &["info"],
        &["--version", "extra"],
    ];
    for args in cases {
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|arg| arg.as_ref()).collect();
        let output = recofile(&args);
        assert_eq!(output.status.code(), Some(2));
        assert!(text(&output.stderr).starts_with("error: "));
    }
}

#[test]
fn usage_errors_do_not_repeat_arguments() {
    let output = recofile(&["private-argument".as_ref()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(!text(&output.stderr).contains("private-argument"));
}

#[test]
fn info_prints_the_image_size_and_leaves_the_image_unchanged() {
    let fixture = Fixture::create("info", 5000);
    let before = fs::read(&fixture.path).unwrap();
    let modified_before = fs::metadata(&fixture.path).unwrap().modified().unwrap();

    let output = recofile(&["info".as_ref(), fixture.path.as_os_str()]);
    assert!(output.status.success());
    assert_eq!(text(&output.stdout).trim_end(), "size: 5000 bytes");
    assert!(!text(&output.stdout).contains("info-"));

    assert_eq!(fs::read(&fixture.path).unwrap(), before);
    assert_eq!(
        fs::metadata(&fixture.path).unwrap().modified().unwrap(),
        modified_before
    );
}

#[test]
fn info_accepts_double_dash_before_the_image() {
    let fixture = Fixture::create("double-dash", 12);
    let output = recofile(&["info".as_ref(), "--".as_ref(), fixture.path.as_os_str()]);
    assert!(output.status.success());
    assert_eq!(text(&output.stdout).trim_end(), "size: 12 bytes");
}

#[test]
fn info_errors_do_not_contain_the_path() {
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("missing-private-name.img");
    let output = recofile(&["info".as_ref(), missing.as_os_str()]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = text(&output.stderr);
    assert!(stderr.starts_with("error: "));
    assert!(!stderr.contains("private-name"));
}

#[test]
fn info_refuses_directories() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let output = recofile(&["info".as_ref(), dir.as_os_str()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("not refer to a regular file"));
}
