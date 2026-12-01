// SPDX-License-Identifier: GPL-3.0-or-later

//! The single output gate of recofile.
//!
//! Recovered data is written only through this crate. Nothing else in
//! recofile creates files from recovered data.
//!
//! - [`Destination::open`] validates the destination directory, including
//!   that it is not on the storage of any source.
//! - [`SafeName`] turns untrusted names from disk metadata into a single,
//!   portable file name.
//! - [`Destination::create_dir`] and [`Destination::create_file`] create
//!   directories and files without following links and without ever
//!   overwriting existing files.
//! - [`RecoveredFile`] keeps a clearly marked partial name until
//!   [`RecoveredFile::finish`] succeeds.
//!
//! Types in this crate never show names or paths in their `Debug` output,
//! and errors never contain them.

mod destination;
mod error;
mod name;

pub use destination::{Destination, OutputDir, PARTIAL_SUFFIX, RecoveredFile};
pub use error::{DestinationError, OutputError};
pub use name::{MAX_NAME_BYTES, SafeName};
