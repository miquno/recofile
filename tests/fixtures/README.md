# Test fixtures

recofile's tests use **synthetic data only**: small disk images created from
scratch that contain only obviously fake data.

## Rules

- **Prefer fixtures created at test time.** Tests create the images they need
  with small helpers written in Rust, in the test code itself. This keeps the
  repository free of binary files and makes every fixture reproducible.
  Examples: `crates/recofile-device/tests/image_file.rs` and
  `crates/recofile-cli/tests/cli.rs`.
- **Use Cargo's temporary directory.** Integration tests write fixtures below
  `CARGO_TARGET_TMPDIR` (inside `target/`), mark them read-only, and remove
  them afterwards.
- **No platform tools.** Do not create fixtures with `mkfs`, `hdiutil`,
  `diskpart`, or similar tools. They behave differently across platforms and
  often need elevated rights.
- **No real data.** Never commit real disk images, images derived from real
  devices, recovered files, or personal data. File names, volume labels, and
  contents in fixtures must be obviously fake (for example `FAKE.TXT` with the
  content `synthetic test data`).
- **No real devices.** Tests never open physical block devices or volume
  handles, never mount anything, and never need `sudo`, Administrator rights,
  or Full Disk Access.
- **Check that sources stay unchanged.** Tests that read a fixture compare its
  contents and modification time before and after where that is meaningful.

## Committed fixtures

There are no committed fixtures yet. If a binary fixture is ever unavoidable
(for example a structure that is hard to build in code), it must be:

- tiny (a few kilobytes at most),
- stored in this directory,
- documented in this file: what it contains, how it was created (ideally a
  script or test helper that recreates it byte for byte), and why it cannot be
  created at test time.

`.gitignore` excludes disk-image files everywhere except in this directory.
`.gitattributes` marks files in this directory as binary.
