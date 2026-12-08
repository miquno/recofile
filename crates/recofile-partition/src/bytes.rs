// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounds-checked access to on-disk fields and ranges.

use recofile_core::{ReadOnlySource, SourceError, read_exact_at};

/// Returns the `N` bytes of `bytes` that start at `at`, or `None` if they do
/// not all lie inside `bytes`.
pub(crate) fn array<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    let end = at.checked_add(N)?;
    bytes.get(at..end)?.try_into().ok()
}

/// Reads a little-endian `u32` at `at`.
pub(crate) fn u32_le(bytes: &[u8], at: usize) -> Option<u32> {
    array(bytes, at).map(u32::from_le_bytes)
}

/// Reads a little-endian `u64` at `at`.
pub(crate) fn u64_le(bytes: &[u8], at: usize) -> Option<u64> {
    array(bytes, at).map(u64::from_le_bytes)
}

/// Reads `len` bytes at `offset`, if the range lies completely inside the
/// source.
///
/// Returns `Ok(None)` if the range lies partly or completely outside the
/// source or its end cannot be represented, so that callers can report
/// on-disk metadata that points outside the source. Nothing is read in that
/// case.
///
/// `len` must already be limited to a validated size: it is allocated
/// before reading.
///
/// # Errors
///
/// Returns the error of [`read_exact_at`] if reading fails.
pub(crate) fn read_range<S>(
    source: &S,
    offset: u64,
    len: usize,
) -> Result<Option<Vec<u8>>, SourceError>
where
    S: ReadOnlySource + ?Sized,
{
    let Ok(wanted) = u64::try_from(len) else {
        return Ok(None);
    };
    match offset.checked_add(wanted) {
        Some(end) if end <= source.len() => {}
        _ => return Ok(None),
    }
    let mut buf = vec![0_u8; len];
    read_exact_at(source, offset, &mut buf)?;
    Ok(Some(buf))
}
