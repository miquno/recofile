# Development

## Setup

recofile is written in Rust. The exact toolchain version is pinned in
[rust-toolchain.toml](../rust-toolchain.toml), together with `rustfmt` and
`clippy`. You need [rustup](https://rustup.rs/) and a C linker for your
platform; rustup installs the pinned toolchain for you.

None of the steps below needs `sudo` or Administrator rights for working on
recofile itself, and the tests never touch real disks.

### Linux

1. Install a C toolchain, for example `build-essential` (Debian, Ubuntu) or
   `gcc` (Fedora), with your package manager.
2. Install rustup from your distribution's package manager or from
   <https://rustup.rs/>.

### macOS

1. Install the Xcode Command Line Tools: `xcode-select --install`.
2. Install rustup from <https://rustup.rs/>, or with Homebrew
   (`brew install rustup`; the Homebrew package is not linked into your
   `PATH` automatically, follow the instructions it prints).

### Windows

1. Install the Visual Studio Build Tools with the "Desktop development with
   C++" workload (on arm64, include the ARM64 build tools).
2. Install rustup with `rustup-init.exe` from <https://rustup.rs/>.

### Pinned toolchain

In the repository root, install the pinned toolchain:

```sh
rustup toolchain install
```

## Commands

Run these from the repository root. CI runs the same checks on Linux, macOS,
and Windows.

```sh
# Formatting
cargo fmt --all --check

# Lints; warnings are errors
cargo clippy --locked --workspace --all-targets -- -D warnings

# Build and test
cargo build --locked --workspace --all-targets
cargo test --locked --workspace

# API documentation (CI also treats documentation warnings as errors)
cargo doc --locked --workspace --no-deps
```

Run the command-line interface:

```sh
cargo run --locked -p recofile-cli -- --help
```

`cargo run --locked -p recofile-cli -- info <IMAGE>` prints the size of a
disk-image file. Use a synthetic image, never a real disk or a personal file.

### Dependency checks

CI checks advisories, licenses, bans, and sources with
[cargo-deny](https://github.com/EmbarkStudios/cargo-deny), configured in
[deny.toml](../deny.toml). To run it locally, install the version that CI
uses and run the check:

```sh
cargo install --locked cargo-deny@0.22.2
cargo deny --locked check
```

### Workflow checks

If you change files in `.github/workflows/`, check them with
[actionlint](https://github.com/rhysd/actionlint) if you have it installed:

```sh
actionlint
```

## Test fixtures

Tests use synthetic data only. Fixtures are created at test time by helpers
written in Rust, below Cargo's temporary directory, and marked read-only.
Never use real disk images, real devices, or personal files in tests. The
full rules are in [tests/fixtures/README.md](../tests/fixtures/README.md).

## Project layout

See [architecture.md](architecture.md) for the crates and their boundaries,
and [data-safety.md](data-safety.md) for the rules that every change must
follow.
