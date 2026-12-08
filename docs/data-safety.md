# Data safety

recofile reads storage that may hold other people's private data. Data
safety, privacy, and security take priority over speed, convenience,
recovery rate, and scope. This document describes the principles recofile is
built on, how they are enforced today, and how they are tested.

## Sensitive data

recofile treats every scanned medium as if it belonged to someone else. The
following is sensitive:

- the contents of scanned devices, partitions, and disk images
- recovered files, their previews, and thumbnails
- names, paths, sizes, timestamps, owners, and other metadata of existing and
  deleted files, and directory structures
- volume labels, partition layouts, device models, and serial numbers
- user and host names
- disk images, scan sessions, and indexes
- hashes of user files
- passwords, recovery keys, and key files for encrypted volumes
- anything in logs or crash reports derived from the above

## Principles

1. **Sources are read-only.** recofile never writes to a device, partition,
   volume, or image that it scans or recovers from. It never mounts sources
   read-write and never runs repair tools, journal replay, TRIM/discard, or
   anything else that changes on-disk data or metadata.
2. **Never recover onto the source.** Destination checks resolve the real
   underlying storage, including links, mounts, shared containers, volume
   managers, RAID, and loop-mounted images. When in doubt, recofile refuses.
3. **On-disk data is untrusted.** Every offset and length is bounds-checked
   with checked arithmetic, allocations are limited to validated sizes,
   cycles and deep recursion are detected, and long operations can be
   cancelled. Malformed input leads to an error, never to a crash, hang,
   unbounded resource use, or out-of-bounds access.
4. **Safe output paths.** Names and paths from disk metadata are sanitized
   before files are created. recofile never follows links inside the
   destination and never overwrites existing files silently.
5. **No leaks.** Sensitive data does not appear in default-level logs,
   terminal output, error messages, panics, `Debug` output, temporary files,
   or crash reports.
6. **Previews are safe.** Recovered files are never executed or opened in
   other applications without an explicit user action. Previews run no
   scripts or macros, load no external resources, and use bounded resources.
7. **Least privilege.** Privileged code is minimal and isolated, never
   elevates silently, and drops privileges as early as possible.
8. **Encryption is respected.** recofile never bypasses, weakens, or
   brute-forces encryption. Passwords and keys are never logged or stored.
9. **Output integrity.** Disk images are bit-exact. Unreadable ranges are
   recorded explicitly, never filled or skipped silently. Partial results are
   clearly marked.
10. **Gentle on failing hardware.** recofile keeps the load on failing drives
    low and never sends write, format, erase, or firmware commands.
11. **Offline.** No network access, telemetry, analytics, remote
    configuration, or automatic updates.
12. **Honest claims.** recofile does not promise what it cannot do, such as
    guaranteed recovery, recovery after TRIM, or recovery from encrypted
    volumes without the key.

## How the principles are enforced today

recofile is in early development: it can read disk-image files and parse
their partition tables, and the output gate for recovered data exists, but
nothing recovers files yet. The
table lists what is in place now; the remaining principles apply to
features as they are added.

| Principle | Enforcement | Tests |
|---|---|---|
| Sources are read-only | `ReadOnlySource` has no write methods. `ImageFile` opens files with read access only and never exposes its handle. | `fixture_is_unchanged_after_reading` and `info_prints_the_image_size_and_leaves_the_image_unchanged` compare contents and modification time of a read-only fixture before and after reading. A compile-fail doc test checks that `ImageFile` has no write methods. |
| No device access yet | `ImageFile` accepts regular files only and refuses device nodes, directories, and FIFOs before opening them. | `rejects_device_nodes_without_opening_them`, `rejects_directories`, `info_refuses_directories` |
| Untrusted input | `unsafe_code` is forbidden. Lints deny panicking calls, unchecked indexing, unchecked arithmetic, and lossy casts outside tests. `read_exact_at` checks ranges before reading. Release builds keep overflow checks. The partition table parser limits the GPT entry array and the chain of extended boot records, detects loops in the chain, and reports damaged tables as errors or inconsistencies. | Out-of-range, overflowing, empty, and short-read tests in `crates/recofile-core/tests/source.rs` and `crates/recofile-device/tests/image_file.rs`; truncated, damaged, and hostile tables in `crates/recofile-partition/tests/` (`truncated_tables_fail_safely`, `damaged_bytes_fail_safely`, `hostile_header_values_fail_safely`, `huge_entry_arrays_are_not_read`, `long_extended_chains_are_bounded`, `stops_at_loops_in_the_extended_chain`) |
| No leaks | Error types carry no paths or data. `Debug` output of `MemorySource` and `ImageFile` shows only the length; `Debug` output of partition tables shows no partition layout, identifiers, or names. The CLI never repeats arguments. | `debug_output_does_not_contain_data`, `debug_output_does_not_contain_the_path`, `debug_output_does_not_contain_the_layout_or_names`, `reports_missing_files_without_the_path`, `usage_errors_do_not_repeat_arguments`, `info_errors_do_not_contain_the_path` |
| Never recover onto the source | `recofile-output` is the only code that writes recovered data. `Destination::open` refuses destinations on the storage of a source: for image files, the file system that holds the image and, on Linux, file systems on loop devices backed by it. Destinations whose storage cannot be identified are refused. | `refuses_destination_on_the_storage_of_an_image`, `protected_storage_includes_the_storage_of_the_image_file` |
| Safe output paths | `SafeName` reduces untrusted names to a single portable component. New entries are created with `create_new`, which never overwrites and never follows links; collisions get a suffix. Destinations that are links, junctions, or writable by others (Unix) are refused, and every directory is checked again before use. | `crates/recofile-output/tests/name.rs`, `never_overwrites_existing_files`, `letter_case_collisions_never_overwrite`, `does_not_follow_links_to_files`, `does_not_follow_links_to_directories`, `detects_directories_replaced_by_links`, `refuses_destinations_writable_by_others` |
| Output integrity | Recovered files are written under `<name>.recofile-partial` and get their final name only after their data was synced to storage. | `unfinished_files_stay_marked_as_partial`, `a_file_is_marked_partial_while_it_is_written` |
| Offline | No dependencies at all, so no network crates. New dependencies are reviewed and checked by cargo-deny. | `dependencies` CI check |
| Synthetic test data | Fixtures are created at test time and marked read-only. | See [tests/fixtures/README.md](../tests/fixtures/README.md). |

## Known limitations

- Reading an image file can update its access time (atime) in the host file
  system, depending on mount options. The contents of the image are never
  changed.
- `ImageFile::open` inspects the path before opening it and checks the
  opened handle again. If the path is replaced by a FIFO between these two
  steps, opening can block; the handle check still refuses the result.
- Storage behind raw devices (partitions of the same disk, volumes in the
  same APFS container, LVM and RAID members) and disk images attached on
  macOS and Windows are not resolved yet. This is added together with raw
  device access. On Linux, only loop devices directly backed by the image
  are detected, not devices stacked on top of them (for example
  device-mapper).
- On Unix, storage is compared by device number. Btrfs subvolumes have
  different device numbers, so a destination in another subvolume of the
  file system that holds an image is not detected as the same storage.
- On Windows, storage is compared by the volume part of the resolved path
  (drive letter, network share, or volume GUID). A volume that is reachable
  through several drive letters or folders can get different identities.
  Access control lists of the destination are not checked.
- The output gate uses the standard library's path-based file operations.
  Another local process that can write inside the destination could swap a
  directory for a link between a check and its use. Destinations writable
  by others are therefore refused on Unix; choose a destination that only
  you can write to.
