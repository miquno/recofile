# Architecture

recofile is a Cargo workspace. Its structure is designed so that the core
data-safety rules ([data-safety.md](data-safety.md)) are hard to break by
accident.

## Components

```text
crates/
├── recofile-core       platform-independent types, errors, read-only source abstraction
├── recofile-device     read-only access to image files (raw devices later), storage identity
├── recofile-output     the single output gate for recovered data
├── recofile-partition  read-only parser for MBR and GPT partition tables
└── recofile-cli        the `recofile` binary
```

Dependencies point in one direction only:

```text
recofile-cli ──► recofile-device ──► recofile-core
recofile-cli ──────────────────────► recofile-core
recofile-output ──► recofile-device
recofile-partition ────────────────► recofile-core
```

### recofile-core

Contains no operating-system calls and no file I/O.

- `ReadOnlySource` is the trait through which everything recofile scans is
  accessed. It has two required methods:
  - `len()` returns the size of the source in bytes, fixed when the source is
    opened.
  - `read_at(offset, buf)` reads up to `buf.len()` bytes at an absolute
    offset. It returns `Ok(0)` at or past the end and may return fewer bytes
    than requested.

  There are no write methods.
- `read_exact_at(source, offset, buf)` reads a complete range. It checks the
  range with checked arithmetic before reading anything and handles short
  reads.
- `MemorySource` is an in-memory source over owned or borrowed bytes, for
  tests and fuzzing.
- `SourceError` describes read errors without paths or data.

### recofile-device

- `ImageFile` opens a regular disk-image file read-only. It refuses
  directories, device nodes, FIFOs, and other special files before opening
  them, and checks the opened handle again. It reads with positional reads
  from the standard library (`FileExt::read_at` on Unix, `seek_read` on
  Windows) and never reads past the length recorded at open time.
- `StorageId` identifies the file system or volume that a file lives on
  (`storage_of_path`). `ImageFile::protected_storage` returns the storage
  that must never receive data recovered from an image: the file system
  that holds the image file and, on Linux, the file systems on loop devices
  backed by it. Platform-specific code lives in this crate.
- Raw device access will be added here later, with one backend per platform
  (Linux, macOS, Windows), each behind `ReadOnlySource`.

### recofile-output

The single output gate: recovered data is written only through this crate.

- `Destination::open(path, protected)` validates the destination directory:
  it must be an existing, real directory (not a link or junction), on Unix
  not writable by the group or others, and not on any of the `protected`
  storage of the sources. If any storage cannot be identified, the
  destination is refused.
- `SafeName::new` turns an untrusted name from disk metadata into a single,
  portable path component, with the same rules on every platform.
- `Destination::create_dir` and `Destination::create_file` create new
  entries only. They never overwrite or reuse existing entries, never follow
  links, and pick a collision suffix such as ` (1)` instead. Before each
  operation, every directory from the destination root down is checked
  again to be a real directory.
- `RecoveredFile` is written under `<name>.recofile-partial` while an empty
  file reserves `<name>`. `finish` syncs the data and renames the file to
  its final name; dropping it without `finish` leaves only the clearly
  marked partial file.

### recofile-partition

The first parser crate. It depends only on `recofile-core` and reads
partition tables through `ReadOnlySource`, so it is tested with in-memory
images.

- `PartitionTable::read(source, sector_size)` reads an MBR (primary,
  extended, and logical partitions) or a GPT (protective MBR, primary and
  backup header, partition entry array) with 512-byte or 4 KiB logical
  sectors. `SectorSize::detect` finds the sector size of an image from the
  location of a valid GPT header.
- GPT headers are validated field by field, including the CRC-32 checksums
  of the header and of the partition entry array. If one copy is damaged,
  the other one is used.
- Problems that do not prevent reading the table, such as a damaged backup
  header, a partition past the end of a truncated image, overlapping
  partitions, or a loop in the chain of extended boot records, are reported
  as `Inconsistency` values instead of being ignored.
- All offsets are computed with checked arithmetic. The GPT entry array is
  limited to `MAX_GPT_ENTRY_ARRAY_BYTES` (1 MiB) and the chain of extended
  boot records to `MAX_EXTENDED_RECORDS` (256), so reading a table needs a
  bounded number of reads and a bounded amount of memory.
- `Debug` output shows no sector numbers, sizes, partition types, GUIDs, or
  names; errors and inconsistencies carry partition numbers at most.

### recofile-cli

The `recofile` binary. It parses its few arguments without external crates
and is the only crate that writes to the terminal. Its messages never repeat
paths or other arguments.

Commands today:

- `recofile --help`, `recofile --version`
- `recofile info <IMAGE>` prints the size of a disk-image file in bytes.

## Rules that the structure enforces

- **Read-only by type.** Sources are only reachable through
  `ReadOnlySource`. `ImageFile` keeps its file handle private and opens it
  with read access only.
- **No `unsafe` code.** `unsafe_code = "forbid"` applies to the whole
  workspace.
- **No panics on untrusted input.** Workspace lints deny `unwrap`, `expect`,
  `panic!`, unchecked indexing and slicing, unchecked arithmetic, and lossy
  integer casts outside tests.
- **No leaks by design.** Error types carry no paths or contents, and types
  that hold user data implement `Debug` by hand without that data. `File`'s
  own `Debug` output can include its path, so `ImageFile` does not use it.
- **No logging framework and no network crates.**

## Planned boundaries

These parts do not exist yet. They are added through their own issues and
follow these boundaries:

- **Parsers** (partition tables, file systems, carving) live in their own
  crates and depend only on `recofile-core`. They work against
  `ReadOnlySource`, never on paths or OS handles, so they can be tested with
  in-memory images and fuzzed.
- **Output.** Writing recovered data goes through `recofile-output` only.
  Destination checks for storage behind raw devices (partitions of the same
  disk, volumes in the same APFS container, LVM and RAID members, disk
  images attached on macOS and Windows) are added together with raw device
  access.
- **Privileges.** Raw device access needs elevated rights. Privileged code
  will run in a small, separate helper with a narrow, validated interface;
  the rest of recofile runs without elevated rights.
- **Platform code.** Platform-specific calls live in `recofile-device`, in
  one module per platform. It is the only crate that may later allow
  `unsafe` code, per item and with a `// SAFETY:` justification, when an
  issue requires it.
- **GUI and previews.** A graphical interface and a sandboxed preview path
  come later, after a separate design decision.
