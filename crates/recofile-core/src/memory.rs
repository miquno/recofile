// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use crate::{ReadOnlySource, SourceError};

/// A read-only source backed by bytes in memory.
///
/// Used for tests and, later, for fuzzing parsers. `T` can own the bytes
/// (for example `Vec<u8>`) or borrow them (`&[u8]`).
///
/// The [`Debug`](fmt::Debug) output shows only the length, never the data.
///
/// ```
/// use recofile_core::{MemorySource, ReadOnlySource, read_exact_at};
///
/// let source = MemorySource::new(vec![1_u8, 2, 3, 4]);
/// let mut buf = [0_u8; 2];
/// read_exact_at(&source, 1, &mut buf)?;
/// assert_eq!(buf, [2, 3]);
/// assert_eq!(source.len(), 4);
/// # Ok::<(), recofile_core::SourceError>(())
/// ```
pub struct MemorySource<T> {
    data: T,
}

impl<T: AsRef<[u8]>> MemorySource<T> {
    /// Creates a source that reads from `data`.
    pub fn new(data: T) -> Self {
        Self { data }
    }
}

impl<T: AsRef<[u8]>> ReadOnlySource for MemorySource<T> {
    fn len(&self) -> u64 {
        // `usize` is at most 64 bits wide on every supported platform.
        u64::try_from(self.data.as_ref().len()).unwrap_or(u64::MAX)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, SourceError> {
        let data = self.data.as_ref();
        let Ok(start) = usize::try_from(offset) else {
            // The offset cannot be an index into `data`, so it is past the end.
            return Ok(0);
        };
        let Some(available) = data.get(start..) else {
            return Ok(0);
        };
        let count = available.len().min(buf.len());
        let (Some(from), Some(to)) = (available.get(..count), buf.get_mut(..count)) else {
            return Ok(0);
        };
        to.copy_from_slice(from);
        Ok(count)
    }
}

impl<T: AsRef<[u8]>> fmt::Debug for MemorySource<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemorySource")
            .field("len", &self.len())
            .finish_non_exhaustive()
    }
}
