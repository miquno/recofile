# Changelog

All notable changes to recofile are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project intends to follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html) once it has
releases.

## [Unreleased]

### Added

- Project structure, contribution rules, and cross-platform CI.
- `ReadOnlySource`, a source abstraction with read operations only, and
  `MemorySource` for in-memory images.
- `ImageFile`, read-only access to regular disk-image files.
- `recofile` command-line interface with `--help`, `--version`, and
  `info <IMAGE>`, which prints the size of a disk-image file.
- `recofile-output`, the single output gate for recovered data: destination
  validation (refuses destinations on the storage of a source, links, and
  directories writable by others), portable name sanitization, collision
  handling without overwriting, and clearly marked partial files.
- `StorageId` and `ImageFile::protected_storage` to identify the storage of
  files and images.
