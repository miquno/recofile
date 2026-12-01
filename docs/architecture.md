# Architecture

recofile is a Cargo workspace. Its structure is designed so that the core
data-safety rules ([data-safety.md](data-safety.md)) are hard to break by
accident.

## Components

```text
crates/
├── recofile-core     platform-independent types, errors, read-only source abstraction
├── recofile-device   read-only access to image files (raw devices later)
└── recofile-cli      the `recofile` binary
```

Dependencies point in one direction only:

```text
recofile-cli ──► recofile-device ──► recofile-core
recofile-cli ──────────────────────► recofile-core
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
- Raw device access will be added here later, with one backend per platform
  (Linux, macOS, Windows), each behind `ReadOnlySource`.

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
- **Output.** Writing recovered data goes through a single output crate that
  owns destination validation and path sanitization. Nothing else creates
  files from recovered data.
- **Privileges.** Raw device access needs elevated rights. Privileged code
  will run in a small, separate helper with a narrow, validated interface;
  the rest of recofile runs without elevated rights.
- **Platform code.** Platform-specific calls live in `recofile-device`, in
  one module per platform. It is the only crate that may later allow
  `unsafe` code, per item and with a `// SAFETY:` justification, when an
  issue requires it.
- **GUI and previews.** A graphical interface and a sandboxed preview path
  come later, after a separate design decision.
