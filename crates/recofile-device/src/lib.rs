// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only access to the storage that recofile scans.
//!
//! Currently this crate opens disk-image files only ([`ImageFile`]). Read-only
//! access to raw devices will be added here later, with one backend per
//! platform.
//!
//! Everything in this crate is exposed through
//! [`ReadOnlySource`](recofile_core::ReadOnlySource), which has no write
//! operations.
//!
//! The crate also identifies the storage that files live on
//! ([`StorageId`]), so that the output gate can refuse destinations on the
//! storage of a source.

mod image_file;
mod storage;

pub use image_file::{ImageFile, OpenError};
pub use storage::{StorageError, StorageId, storage_of_path};
