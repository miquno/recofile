# recofile

recofile is a cross-platform file and data recovery tool for Linux, macOS,
and Windows. It is designed around one rule: **it never writes to a source it
reads from.**

> **Status: early development.** recofile cannot recover files yet and is not
> suitable for recovering important data. If you need to recover important
> data now, stop using the affected disk and consult a professional data
> recovery service.

## Data-safety principles

- **Read-only sources.** Disks, partitions, and disk images are opened
  read-only. recofile never repairs, formats, or mounts them read-write.
- **Never recover onto the source.** Recovered data will only be written to a
  destination on different storage. When in doubt, recofile refuses.
- **Offline.** No network access, no telemetry, no analytics, no automatic
  updates.
- **Untrusted input.** On-disk structures are treated as hostile. recofile is
  written in safe Rust, without `unsafe` code.
- **Privacy.** File names, paths, and contents stay out of logs and error
  messages.

Details: [docs/data-safety.md](docs/data-safety.md).

## What works today

| Capability | Status |
|---|---|
| Read disk-image files (read-only) | Working: `recofile info <IMAGE>` prints the size |
| Raw device access | Planned |
| Partition tables (MBR, GPT) | Library only: `recofile-partition` reads them; not yet used by the CLI |
| Listing deleted files (FAT, exFAT, NTFS, ext4, APFS, HFS+) | Planned |
| Signature-based file carving | Planned |
| Disk imaging with a bad-sector map | Planned |
| Graphical user interface | Planned |

## Platforms

| Platform | Architectures | Tested in CI on |
|---|---|---|
| Linux | x86_64, arm64 | Ubuntu 24.04 |
| macOS | arm64, x86_64 | macOS 26 (arm64), macOS 15 (x86_64) |
| Windows | x86_64, arm64 | Windows Server 2025 (x86_64), Windows 11 (arm64) |

There are no releases or prebuilt binaries yet.

## Building

You need [rustup](https://rustup.rs/) and a C linker. The toolchain version
is pinned in [rust-toolchain.toml](rust-toolchain.toml).

```sh
rustup toolchain install
cargo build --locked --workspace
cargo test --locked --workspace
cargo run --locked -p recofile-cli -- --help
```

See [docs/development.md](docs/development.md) for platform setup and all
checks.

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md)
first: every change starts with an issue, and the data-safety rules apply to
all code.

## Security

Please report vulnerabilities privately as described in
[SECURITY.md](SECURITY.md), never in public issues. Do not send real disk
images or personal data.

## License

recofile is licensed under the GNU General Public License v3.0 or later.
See [LICENSE](LICENSE).
