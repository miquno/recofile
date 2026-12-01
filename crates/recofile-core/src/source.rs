// SPDX-License-Identifier: GPL-3.0-or-later

use crate::SourceError;

/// A storage source that recofile reads from: a disk image or, later, a raw
/// device.
///
/// The trait has read operations only. Implementations must never modify the
/// underlying storage, its data, or its metadata.
pub trait ReadOnlySource {
    /// Returns the length of the source in bytes.
    ///
    /// The length is fixed when the source is opened.
    fn len(&self) -> u64;

    /// Returns `true` if the source has a length of zero bytes.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Reads bytes starting at `offset` into `buf` and returns how many bytes
    /// were read.
    ///
    /// - Never reads more than `buf.len()` bytes and never past
    ///   [`len`](Self::len).
    /// - Returns `Ok(0)` if `buf` is empty or `offset` is at or past the end
    ///   of the source.
    /// - May return fewer bytes than requested (a short read), even before
    ///   the end of the source. Use [`read_exact_at`] to read a complete
    ///   range.
    ///
    /// # Errors
    ///
    /// Returns [`SourceError::Io`] if the underlying storage cannot be read.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, SourceError>;
}

/// Reads exactly `buf.len()` bytes starting at `offset`.
///
/// Repeats [`ReadOnlySource::read_at`] until `buf` is full, so short reads are
/// handled.
///
/// # Errors
///
/// - [`SourceError::OutOfBounds`] if the range `offset..offset + buf.len()`
///   does not lie completely inside the source or cannot be represented.
///   Nothing is read in that case.
/// - [`SourceError::UnexpectedEnd`] if the source returns no more data before
///   `buf` is full.
/// - [`SourceError::InvalidRead`] if the source reports more bytes than were
///   requested.
/// - Any error returned by [`ReadOnlySource::read_at`].
pub fn read_exact_at<S>(source: &S, offset: u64, buf: &mut [u8]) -> Result<(), SourceError>
where
    S: ReadOnlySource + ?Sized,
{
    let wanted = u64::try_from(buf.len()).map_err(|_| SourceError::OutOfBounds)?;
    let end = offset.checked_add(wanted).ok_or(SourceError::OutOfBounds)?;
    if end > source.len() {
        return Err(SourceError::OutOfBounds);
    }

    let mut filled: usize = 0;
    while let Some(rest) = buf.get_mut(filled..) {
        if rest.is_empty() {
            break;
        }
        let done = u64::try_from(filled).map_err(|_| SourceError::OutOfBounds)?;
        let position = offset.checked_add(done).ok_or(SourceError::OutOfBounds)?;
        let requested = rest.len();
        let read = source.read_at(position, rest)?;
        if read == 0 {
            return Err(SourceError::UnexpectedEnd);
        }
        if read > requested {
            return Err(SourceError::InvalidRead);
        }
        filled = filled.checked_add(read).ok_or(SourceError::InvalidRead)?;
    }
    Ok(())
}
