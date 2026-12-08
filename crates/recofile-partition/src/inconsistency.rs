// SPDX-License-Identifier: GPL-3.0-or-later

/// A problem in a partition table that did not prevent reading it.
///
/// Inconsistencies are reported through
/// [`PartitionTable::inconsistencies`](crate::PartitionTable::inconsistencies)
/// instead of being ignored. They carry partition numbers only, never sector
/// numbers, GUIDs, or names, so they are safe to show and to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Inconsistency {
    /// The source holds a GPT, but the first sector is not a protective MBR:
    /// the boot signature is missing, or the MBR has no entry of type
    /// `0xEE`.
    ProtectiveMbrMissing,
    /// The protective MBR also lists other partitions (a hybrid MBR). Only
    /// the GPT is used.
    HybridMbr,
    /// The MBR is not a protective MBR, but the source also holds a valid
    /// GPT header, for example one left over from an earlier partitioning.
    /// Only the MBR is used.
    GptIgnored,
    /// A GPT header is missing or invalid.
    GptHeader {
        /// The copy of the header.
        copy: GptCopy,
        /// What is wrong with it.
        problem: HeaderProblem,
    },
    /// The partition entry array of a valid GPT header lies outside the
    /// source or does not match its checksum.
    GptEntryArray {
        /// The copy of the GPT that the array belongs to.
        copy: GptCopy,
        /// What is wrong with it.
        problem: EntryArrayProblem,
    },
    /// The primary and backup GPT headers are both valid but describe
    /// different tables, or do not point to each other.
    GptHeadersDiffer,
    /// The backup GPT header is not in the last sector of the source, for
    /// example because a disk image was enlarged.
    GptBackupNotAtEnd,
    /// The GPT header has a revision other than 1.0.
    GptUnknownRevision,
    /// The MBR holds more than one extended partition. The chains of all of
    /// them are followed.
    MultipleExtendedPartitions,
    /// An extended boot record links to more than one next record. Only the
    /// first link is followed.
    MultipleExtendedLinks,
    /// An extended boot record lies outside its extended partition or the
    /// source, or has no boot signature. The chain of logical partitions
    /// ends before it.
    InvalidExtendedRecord,
    /// The chain of extended boot records loops. The chain ends where it
    /// would repeat.
    ExtendedChainLoop,
    /// The chain of extended boot records is longer than
    /// [`MAX_EXTENDED_RECORDS`](crate::MAX_EXTENDED_RECORDS). The chain ends
    /// at the limit.
    ExtendedChainTooLong,
    /// A partition entry does not describe a valid range of sectors: it
    /// ends before it starts, or its byte range cannot be represented. The
    /// entry is skipped.
    InvalidEntry {
        /// The number of the partition entry.
        number: u32,
    },
    /// A partition lies partly or completely outside the area that the
    /// table reserves for partitions: the usable area of a GPT, the sectors
    /// after the MBR, or, for a logical partition, the sectors of its
    /// extended partition after its extended boot record.
    OutsideUsableArea {
        /// The number of the partition.
        number: u32,
    },
    /// A partition extends past the end of the source, for example in a
    /// truncated image.
    OutsideSource {
        /// The number of the partition.
        number: u32,
    },
    /// Two partitions overlap.
    Overlap {
        /// The lower partition number.
        first: u32,
        /// The higher partition number.
        second: u32,
    },
}

/// One of the two copies of a GPT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GptCopy {
    /// The primary GPT: header in sector 1, followed by the partition entry
    /// array.
    Primary,
    /// The backup GPT at the end of the disk.
    Backup,
}

/// Why a GPT header is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeaderProblem {
    /// The header location lies outside the source.
    OutsideSource,
    /// The sector does not start with the `EFI PART` signature.
    NoSignature,
    /// The header size is smaller than 92 bytes or larger than a sector.
    InvalidSize,
    /// The header checksum does not match.
    ChecksumMismatch,
    /// The header does not record the sector it was read from.
    WrongLocation,
    /// The header fields contradict each other: the usable area is empty or
    /// includes the MBR or the header, the partition entry array overlaps
    /// the usable area, the MBR, or the header, or the header points to
    /// itself as the other copy.
    InvalidLayout,
    /// The partition entry size is not 128 × 2ⁿ bytes.
    InvalidEntrySize,
    /// The partition entry array is larger than
    /// [`MAX_GPT_ENTRY_ARRAY_BYTES`](crate::MAX_GPT_ENTRY_ARRAY_BYTES).
    EntryArrayTooLarge,
}

/// Why a GPT partition entry array is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EntryArrayProblem {
    /// The array lies partly or completely outside the source.
    OutsideSource,
    /// The array does not match the checksum in its header.
    ChecksumMismatch,
}
