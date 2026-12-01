// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for `ReadOnlySource`, `read_exact_at`, and `MemorySource`.

use std::cell::Cell;

use recofile_core::{MemorySource, ReadOnlySource, SourceError, read_exact_at};

/// Synthetic test data: a repeating, recognizable byte pattern.
fn pattern(len: u8) -> Vec<u8> {
    (0..len)
        .map(|i| i.wrapping_mul(7).wrapping_add(3))
        .collect()
}

#[test]
fn reads_at_offsets() {
    let data = pattern(16);
    let source = MemorySource::new(data.clone());
    assert_eq!(source.len(), 16);
    assert!(!source.is_empty());

    let mut buf = [0_u8; 4];
    assert_eq!(source.read_at(0, &mut buf), Ok(4));
    assert_eq!(buf, data[0..4]);
    assert_eq!(source.read_at(5, &mut buf), Ok(4));
    assert_eq!(buf, data[5..9]);
    assert_eq!(source.read_at(12, &mut buf), Ok(4));
    assert_eq!(buf, data[12..16]);
}

#[test]
fn short_read_at_end() {
    let data = pattern(10);
    let source = MemorySource::new(data.clone());
    let mut buf = [0xAA_u8; 8];
    assert_eq!(source.read_at(7, &mut buf), Ok(3));
    assert_eq!(buf[..3], data[7..10]);
    // Bytes after the short read stay untouched.
    assert_eq!(buf[3..], [0xAA; 5]);
}

#[test]
fn read_at_or_past_end_returns_zero() {
    let source = MemorySource::new(pattern(10));
    let mut buf = [0xAA_u8; 4];
    assert_eq!(source.read_at(10, &mut buf), Ok(0));
    assert_eq!(source.read_at(11, &mut buf), Ok(0));
    assert_eq!(source.read_at(u64::MAX, &mut buf), Ok(0));
    assert_eq!(buf, [0xAA; 4]);
}

#[test]
fn empty_buffer_reads_nothing() {
    let source = MemorySource::new(pattern(10));
    assert_eq!(source.read_at(0, &mut []), Ok(0));
    assert_eq!(read_exact_at(&source, 10, &mut []), Ok(()));
}

#[test]
fn empty_source() {
    let source = MemorySource::new(Vec::new());
    assert_eq!(source.len(), 0);
    assert!(source.is_empty());
    let mut buf = [0_u8; 1];
    assert_eq!(source.read_at(0, &mut buf), Ok(0));
    assert_eq!(read_exact_at(&source, 0, &mut []), Ok(()));
    assert_eq!(
        read_exact_at(&source, 0, &mut buf),
        Err(SourceError::OutOfBounds)
    );
}

#[test]
fn borrowed_bytes() {
    let data = pattern(8);
    let source = MemorySource::new(data.as_slice());
    let mut buf = [0_u8; 8];
    assert_eq!(read_exact_at(&source, 0, &mut buf), Ok(()));
    assert_eq!(buf[..], data[..]);
}

#[test]
fn read_exact_reads_complete_range() {
    let data = pattern(32);
    let source = MemorySource::new(data.clone());
    let mut buf = [0_u8; 10];
    assert_eq!(read_exact_at(&source, 22, &mut buf), Ok(()));
    assert_eq!(buf[..], data[22..32]);
}

#[test]
fn read_exact_rejects_ranges_outside_the_source() {
    let source = MemorySource::new(pattern(10));
    let mut buf = [0xAA_u8; 4];
    assert_eq!(
        read_exact_at(&source, 7, &mut buf),
        Err(SourceError::OutOfBounds)
    );
    assert_eq!(
        read_exact_at(&source, 10, &mut buf),
        Err(SourceError::OutOfBounds)
    );
    // The end of the range overflows `u64`.
    assert_eq!(
        read_exact_at(&source, u64::MAX, &mut buf),
        Err(SourceError::OutOfBounds)
    );
    // Nothing is read when the range is rejected.
    assert_eq!(buf, [0xAA; 4]);
}

/// A source that returns at most one byte per call, to exercise short reads.
struct OneByteAtATime(MemorySource<Vec<u8>>);

impl ReadOnlySource for OneByteAtATime {
    fn len(&self) -> u64 {
        self.0.len()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, SourceError> {
        let end = buf.len().min(1);
        match buf.get_mut(..end) {
            Some(part) => self.0.read_at(offset, part),
            None => Ok(0),
        }
    }
}

#[test]
fn read_exact_handles_short_reads() {
    let data = pattern(12);
    let source = OneByteAtATime(MemorySource::new(data.clone()));
    let mut buf = [0_u8; 9];
    assert_eq!(read_exact_at(&source, 2, &mut buf), Ok(()));
    assert_eq!(buf[..], data[2..11]);
}

/// A source that claims a length but runs out of data early, as if it
/// became shorter while it was read.
struct Truncated {
    claimed_len: u64,
    inner: MemorySource<Vec<u8>>,
}

impl ReadOnlySource for Truncated {
    fn len(&self) -> u64 {
        self.claimed_len
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, SourceError> {
        self.inner.read_at(offset, buf)
    }
}

#[test]
fn read_exact_reports_unexpected_end() {
    let source = Truncated {
        claimed_len: 16,
        inner: MemorySource::new(pattern(8)),
    };
    let mut buf = [0_u8; 12];
    assert_eq!(
        read_exact_at(&source, 0, &mut buf),
        Err(SourceError::UnexpectedEnd)
    );
}

/// A faulty source that reports more bytes than it was asked for.
struct Overreporting;

impl ReadOnlySource for Overreporting {
    fn len(&self) -> u64 {
        16
    }

    fn read_at(&self, _offset: u64, buf: &mut [u8]) -> Result<usize, SourceError> {
        Ok(buf.len().saturating_add(1))
    }
}

#[test]
fn read_exact_rejects_invalid_read_lengths() {
    let mut buf = [0_u8; 4];
    assert_eq!(
        read_exact_at(&Overreporting, 0, &mut buf),
        Err(SourceError::InvalidRead)
    );
}

/// A source whose reads fail with an I/O error.
struct Failing {
    calls: Cell<u32>,
}

impl ReadOnlySource for Failing {
    fn len(&self) -> u64 {
        16
    }

    fn read_at(&self, _offset: u64, _buf: &mut [u8]) -> Result<usize, SourceError> {
        self.calls.set(self.calls.get().saturating_add(1));
        Err(SourceError::Io(std::io::ErrorKind::Other))
    }
}

#[test]
fn read_exact_passes_io_errors_through() {
    let source = Failing {
        calls: Cell::new(0),
    };
    let mut buf = [0_u8; 4];
    assert_eq!(
        read_exact_at(&source, 0, &mut buf),
        Err(SourceError::Io(std::io::ErrorKind::Other))
    );
    assert_eq!(source.calls.get(), 1);
}

#[test]
fn debug_output_does_not_contain_data() {
    let source = MemorySource::new(b"private-file-content".to_vec());
    let debug = format!("{source:?}");
    assert_eq!(debug, "MemorySource { len: 20, .. }");
}

#[test]
fn error_messages_are_generic() {
    for error in [
        SourceError::OutOfBounds,
        SourceError::UnexpectedEnd,
        SourceError::InvalidRead,
        SourceError::Io(std::io::ErrorKind::NotFound),
    ] {
        assert!(!error.to_string().is_empty());
    }
}
