// SPDX-License-Identifier: GPL-3.0-or-later

use recofile_core::ReadOnlySource;

use crate::{PartitionError, gpt};

/// The logical sector size of a source.
///
/// All LBA (logical block address) values in a partition table count logical
/// sectors of this size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SectorSize {
    /// 512-byte sectors, used by most disks and disk images.
    Bytes512,
    /// 4096-byte (4 KiB) sectors, used by 4Kn disks.
    Bytes4096,
}

impl SectorSize {
    /// All supported sector sizes, smallest first.
    const ALL: [Self; 2] = [Self::Bytes512, Self::Bytes4096];

    /// Returns the sector size in bytes.
    pub const fn bytes(self) -> u32 {
        match self {
            Self::Bytes512 => 512,
            Self::Bytes4096 => 4096,
        }
    }

    /// Returns the sector size for `bytes`, or `None` if that size is not
    /// supported.
    pub const fn from_bytes(bytes: u32) -> Option<Self> {
        match bytes {
            512 => Some(Self::Bytes512),
            4096 => Some(Self::Bytes4096),
            _ => None,
        }
    }

    /// Determines the sector size of a disk image from the location of a
    /// valid GPT header.
    ///
    /// A GPT header records its own sector number, so a valid header in
    /// sector 1 (the primary header) or in the last sector (the backup
    /// header) reveals the sector size. Returns `Ok(None)` if no valid GPT
    /// header is found for any supported size, for example for a disk with
    /// only an MBR, which does not record its sector size.
    ///
    /// # Errors
    ///
    /// - [`PartitionError::AmbiguousSectorSize`] if valid GPT headers are
    ///   found for more than one sector size.
    /// - [`PartitionError::Read`] if reading the source fails.
    pub fn detect<S>(source: &S) -> Result<Option<Self>, PartitionError>
    where
        S: ReadOnlySource + ?Sized,
    {
        let mut detected = None;
        for size in Self::ALL {
            if gpt::has_valid_header(source, size)? {
                if detected.is_some() {
                    return Err(PartitionError::AmbiguousSectorSize);
                }
                detected = Some(size);
            }
        }
        Ok(detected)
    }

    /// Returns the sector size in bytes as `u64`.
    pub(crate) fn as_u64(self) -> u64 {
        u64::from(self.bytes())
    }

    /// Returns the sector size in bytes as `usize`.
    pub(crate) const fn as_usize(self) -> usize {
        match self {
            Self::Bytes512 => 512,
            Self::Bytes4096 => 4096,
        }
    }

    /// Returns the byte offset of sector `lba`, or `None` if it cannot be
    /// represented.
    pub(crate) fn offset_of(self, lba: u64) -> Option<u64> {
        lba.checked_mul(self.as_u64())
    }

    /// Returns the number of the last complete sector of a source of
    /// `source_len` bytes, or `None` if the source holds no complete sector.
    pub(crate) fn last_lba(self, source_len: u64) -> Option<u64> {
        source_len.checked_div(self.as_u64())?.checked_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::SectorSize;

    #[test]
    fn sizes_in_bytes() {
        for size in SectorSize::ALL {
            assert_eq!(SectorSize::from_bytes(size.bytes()), Some(size));
            assert_eq!(u64::from(size.bytes()), size.as_u64());
            assert_eq!(usize::try_from(size.bytes()).unwrap(), size.as_usize());
        }
        for unsupported in [0, 1, 256, 511, 513, 1024, 2048, 8192, u32::MAX] {
            assert_eq!(SectorSize::from_bytes(unsupported), None);
        }
    }

    #[test]
    fn offsets_do_not_overflow() {
        assert_eq!(SectorSize::Bytes512.offset_of(3), Some(1536));
        assert_eq!(SectorSize::Bytes4096.offset_of(3), Some(12_288));
        assert_eq!(SectorSize::Bytes512.offset_of(u64::MAX), None);
        assert_eq!(SectorSize::Bytes4096.offset_of(u64::MAX / 4096 + 1), None);
    }

    #[test]
    fn last_complete_sector() {
        assert_eq!(SectorSize::Bytes512.last_lba(0), None);
        assert_eq!(SectorSize::Bytes512.last_lba(511), None);
        assert_eq!(SectorSize::Bytes512.last_lba(512), Some(0));
        assert_eq!(SectorSize::Bytes512.last_lba(1535), Some(1));
        assert_eq!(SectorSize::Bytes4096.last_lba(8192), Some(1));
        assert_eq!(
            SectorSize::Bytes512.last_lba(u64::MAX),
            Some(u64::MAX / 512 - 1)
        );
    }
}
