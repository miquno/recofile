// SPDX-License-Identifier: GPL-3.0-or-later

//! Platform-independent core of recofile.
//!
//! Everything recofile scans, such as disk-image files now and raw devices
//! later, is accessed through [`ReadOnlySource`]. The trait offers read
//! operations only: no source type in recofile has a write method.
//!
//! Parsers work against [`ReadOnlySource`] and never on paths or
//! operating-system handles. That keeps them testable with in-memory images
//! ([`MemorySource`]) and suitable for fuzzing.
//!
//! This crate contains no operating-system calls and no file I/O.

mod error;
mod memory;
mod source;

pub use error::SourceError;
pub use memory::MemorySource;
pub use source::{ReadOnlySource, read_exact_at};
