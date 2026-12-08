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
- `recofile-partition`, a read-only parser for MBR partition tables
  (including extended partitions and the protective MBR) and GPTs (primary
  and backup header, partition entry array) with 512-byte and 4 KiB
  sectors and on disks larger than 2 TiB. GPT header fields and CRC-32
  checksums are validated, and inconsistencies are reported. The parser is
  not used by the command-line interface yet.
