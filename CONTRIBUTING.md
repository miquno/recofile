# Contributing to recofile

Thank you for your interest in recofile. recofile handles storage that may
hold other people's private data, so data safety, privacy, and security take
priority over speed, convenience, recovery rate, and scope. When two options
are otherwise equal, choose the more conservative one.

Please read this guide, [docs/data-safety.md](docs/data-safety.md), and
[docs/architecture.md](docs/architecture.md) before you start.

**Security problems are never reported in public issues or pull requests.**
See [SECURITY.md](SECURITY.md).

## Workflow

1. **Issue first.** Every change starts with an issue: a bug report, a
   feature request, or a task. Discuss the approach there before you write a
   larger change.
2. **Branch** from `main`, named after the issue:
   - `fix/<issue>-<short-description>` for bugs
   - `feature/<issue>-<short-description>` for features
   - `chore/`, `refactor/`, `docs/`, `ci/`, `build/`, `test/`, `perf/` with
     the same pattern for everything else

   Example: `fix/42-gpt-header-crc`.
3. **Commit** using [Conventional Commits](https://www.conventionalcommits.org/)
   in English, in the imperative mood, with a scope where useful:
   `fix(ntfs): …`, `feat(carving): …`, `test(device): …`, `ci: …`.
4. **Open a pull request** against `main`:
   - The title is a Conventional Commit message. It becomes the commit
     message on `main`.
   - Fill in the pull request template completely, including the data-safety
     and security checklist.
   - Link the issue with `Fixes #<n>` for bugs or `Closes #<n>` for features
     and tasks.
5. **CI must pass** on Linux, macOS, and Windows before a pull request can be
   merged.

Every change to `main` goes through a pull request. Pull requests are merged
with squash merge only, so `main` has a linear history. Head branches are
deleted after the merge.

## Code rules

These rules put the principles from [docs/data-safety.md](docs/data-safety.md)
into practice. A pull request that breaks one of them is not merged.

### Sources are read-only

- recofile never writes to a device, partition, volume, or image that it
  scans or recovers from. Sources are accessed only through
  `ReadOnlySource`, which has no write operations. Do not add write methods
  to source types and do not expose their file handles.
- Open sources read-only. Never mount them read-write, and never run repair
  tools, journal replay, TRIM/discard, or anything else that changes on-disk
  data or metadata.
- Never send write, format, secure-erase, firmware, or vendor-specific
  commands to a device. Status queries such as S.M.A.R.T. must be read-only.

### Never recover onto the source

- Recovered data will be written only through a single output module that
  owns destination validation. Nothing else creates files from recovered
  data.
- Destination checks must resolve the real underlying storage, including
  symbolic links, junctions, bind mounts, mount points, volumes in the same
  APFS container, LVM and RAID members, and loop-mounted images. When in
  doubt, refuse.

### Treat all on-disk data as untrusted

Partition tables, file system metadata, journals, file signatures, image
containers, RAID metadata, and recovered file contents may be crafted by an
attacker.

- Bounds-check every offset and length. Use checked arithmetic for sector,
  cluster, and size calculations (devices larger than 2 TiB, 512-byte and
  4 KiB sectors).
- Limit allocations to validated sizes. Detect cycles in linked structures
  (cluster chains, inode and MFT references, B-trees, directory loops) and
  limit recursion depth. Keep long operations cancellable.
- Malformed input must fail with an error: no panic, hang, unbounded memory
  or disk use, or out-of-bounds access.
- Parsers work only against `ReadOnlySource`, never on paths or OS handles.

### No `unsafe` code

`unsafe_code` is forbidden in the whole workspace. Only `recofile-device` may
later allow it, for platform calls that an issue requires, with
`#[allow(unsafe_code)]` on the individual item and a `// SAFETY:` comment
that explains why the code is sound. Parsing code never uses `unsafe`.

### No panics in production code

`unwrap`, `expect`, `panic!`, `unreachable!`, `todo!`, `unimplemented!`,
indexing and slicing that can panic, unchecked arithmetic, and lossy integer
casts are denied by the workspace lints. Use `get`, `checked_*`, and
`try_from`, and return errors instead. Tests may relax the panicking lints.

### No sensitive data in output

Sensitive data includes file and directory names, paths, contents, sizes,
timestamps, owners, volume labels, device serial numbers, user and host
names, hashes of user files, and passwords or keys. See
[docs/data-safety.md](docs/data-safety.md) for the full list.

- Never put sensitive data into default-level logs, terminal output,
  assertions, panic or error messages, `Debug` or `Display` output of types,
  temporary files, snapshot tests, or pull request text.
- Error types carry no paths or contents. Types that hold user data
  implement `Debug` by hand and redact it.
- Only the CLI writes to the terminal; `print!`-style macros are denied
  everywhere else.

### Paths from disk metadata are untrusted

When recovered files are written (later), names and paths from disk metadata
are sanitized first: no path traversal, absolute paths, drive letters,
reserved device names (`CON`, `NUL`, `COM1`, …), alternate data streams,
control characters, or invalid encodings. Respect platform length limits and
case-insensitive collisions, never follow links inside the destination, and
never overwrite existing files silently.

### Previews and recovered content

Never execute, open, or hand recovered files to other applications without
an explicit user action. Previews must not run scripts or macros, load
external resources, or access the network, and they use bounded resources.

### Least privilege

Raw device access needs elevated rights. Privileged code is kept minimal and
isolated, validates all input that crosses into it, never elevates silently,
and drops privileges as early as possible. Files created while elevated
belong to the invoking user. Do not add setuid binaries, services, daemons,
launch agents, drivers, kernel or system extensions, udev rules, polkit
policies, entitlements, or elevated manifest execution levels without an
approved issue.

### Encryption and secrets

Never bypass, weaken, or brute-force encryption. Passwords, recovery keys,
and key files are never logged or stored and are kept in memory only as long
as needed. No custom cryptography.

### Output integrity

Disk images are bit-exact copies. Unreadable ranges are recorded explicitly,
never silently filled or skipped. Partial or failed recoveries are clearly
marked.

### Offline

recofile works offline. No network access, telemetry, analytics,
crash-reporting services, remote configuration, or automatic updates. Network
crates are not accepted without an approved issue, and any such feature must
be opt-in.

### Honest claims

User-facing text and documentation must not promise what recofile cannot do,
for example guaranteed recovery, recovery after TRIM, recovery from
encrypted volumes without the key, or secure erasure of SSDs or flash media.

## Dependencies

recofile currently has no external crate dependencies, and new ones need a
strong reason. A pull request that adds a dependency must explain:

- why it is needed and which alternatives were considered,
- its license (it must be allowed in [deny.toml](deny.toml)) and maintenance
  status,
- for parsers and decoders, that the implementation is memory-safe.

Dependencies come from crates.io only, with no git sources and no build
steps that download code. `Cargo.lock` is committed and updated only through
Cargo. CI checks advisories, licenses, bans, and sources with
[cargo-deny](https://github.com/EmbarkStudios/cargo-deny).

## Tests

- **Synthetic data only.** Tests use small images that are created from
  scratch and contain only obviously fake data. Never commit real disk
  images, images derived from real devices, or personal data.
- **Create fixtures at test time** with helpers written in Rust, not with
  platform tools such as `mkfs`, `hdiutil`, or `diskpart`. Committed fixtures
  must be tiny and documented. See
  [tests/fixtures/README.md](tests/fixtures/README.md).
- **No real devices.** Tests never open physical block devices or volume
  handles, never mount anything, and never need `sudo`, Administrator
  rights, or Full Disk Access.
- Every bug fix comes with a test that fails without the fix.
- Tests that read a fixture also check that it is unchanged afterwards where
  that is meaningful.

## Local checks

Run these before you open a pull request. CI runs the same checks on Linux,
macOS, and Windows. See [docs/development.md](docs/development.md) for setup.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo build --locked --workspace --all-targets
cargo test --locked --workspace
cargo doc --locked --workspace --no-deps
cargo deny --locked check
```

In the pull request, list only the checks you actually ran, with the
platform, and state what you could not test.

## Review and merge

- The maintainer reviews every pull request (see
  [.github/CODEOWNERS](.github/CODEOWNERS)).
- A pull request is merged when CI is green on all platforms, all review
  conversations are resolved, and the checklist in the template is complete.
- Changes that affect data safety, privileges, encryption, or dependencies
  get extra scrutiny and may need a design discussion in the issue first.

## License

recofile is licensed under the GNU General Public License v3.0 or later. By
contributing, you agree that your contributions are licensed under the same
terms.
