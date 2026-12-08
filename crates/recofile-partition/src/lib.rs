// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only parser for MBR and GPT partition tables.
//!
//! [`PartitionTable::read`] reads the partition table of a
//! [`ReadOnlySource`](recofile_core::ReadOnlySource):
//!
//! - an MBR with primary partitions and extended partitions with their
//!   chain of extended boot records (logical partitions), or
//! - a GPT with its protective MBR, primary and backup header, and partition
//!   entry array.
//!
//! The parser only reads. It works against `ReadOnlySource` and never on
//! paths or operating-system handles, so it can be tested and fuzzed with
//! in-memory images.
//!
//! ```
//! use recofile_core::MemorySource;
//! use recofile_partition::{PartitionTable, Scheme, SectorSize};
//!
//! // A synthetic image of 16 sectors with one MBR partition in sectors 1 to 15.
//! let mut image = vec![0_u8; 16 * 512];
//! image[446 + 4] = 0x83; // partition type
//! image[446 + 8] = 1; // first sector
//! image[446 + 12] = 15; // number of sectors
//! image[510] = 0x55; // boot signature
//! image[511] = 0xAA;
//!
//! let table = PartitionTable::read(&MemorySource::new(image), SectorSize::Bytes512)?;
//! assert!(matches!(table.scheme(), Scheme::Mbr(_)));
//! assert!(table.inconsistencies().is_empty());
//! let partition = &table.partitions()[0];
//! assert_eq!(partition.number(), 1);
//! assert_eq!(partition.byte_offset(), 512);
//! assert_eq!(partition.byte_len(), 15 * 512);
//! # Ok::<(), recofile_partition::PartitionError>(())
//! ```
//!
//! # Sector size
//!
//! All LBA values in a partition table count logical sectors, either 512
//! bytes or 4 KiB ([`SectorSize`]). Raw devices report their logical sector
//! size. For disk images, [`SectorSize::detect`] finds it from the location
//! of a valid GPT header. An image with only an MBR does not record its
//! sector size; 512 bytes is by far the most common.
//!
//! # Untrusted input
//!
//! Partition tables are treated as hostile input:
//!
//! - Every offset and length is checked before it is used, with checked
//!   arithmetic, so tables on devices larger than 2 TiB and with 4 KiB
//!   sectors are handled without overflow.
//! - The GPT partition entry array is limited to
//!   [`MAX_GPT_ENTRY_ARRAY_BYTES`] and the chain of extended boot records to
//!   [`MAX_EXTENDED_RECORDS`]; loops in the chain are detected. Reading a
//!   table therefore takes a bounded number of reads and a bounded amount of
//!   memory.
//! - Malformed tables lead to a [`PartitionError`] or an [`Inconsistency`],
//!   never to a panic.
//!
//! Problems that do not prevent reading a table, such as a damaged primary
//! GPT header with an intact backup, are reported through
//! [`PartitionTable::inconsistencies`] instead of being ignored. Partitions
//! with problems, for example partitions that extend past the end of a
//! truncated image, are still listed so that recovery can look at them.
//! Callers decide how to treat them.
//!
//! # Sensitive data
//!
//! Partition layouts, disk identifiers, and partition names are sensitive.
//! The `Debug` output of the types in this crate shows only partition
//! numbers, roles, counts, the sector size, and inconsistencies; it never
//! shows sector numbers, sizes, partition types, GUIDs, or names. Errors and
//! inconsistencies carry no data from the source other than partition
//! numbers.
//!
//! GPT partition names are untrusted. They can contain control characters or
//! look like paths, so they must be sanitized before they are used in file
//! names or shown.

mod bytes;
mod crc32;
mod error;
mod gpt;
mod guid;
mod inconsistency;
mod mbr;
mod sector;
mod table;

pub use error::PartitionError;
pub use gpt::MAX_GPT_ENTRY_ARRAY_BYTES;
pub use guid::Guid;
pub use inconsistency::{EntryArrayProblem, GptCopy, HeaderProblem, Inconsistency};
pub use mbr::MAX_EXTENDED_RECORDS;
pub use sector::SectorSize;
pub use table::{
    GptDisk, GptPartition, MbrDisk, MbrPartition, MbrRole, Partition, PartitionKind,
    PartitionTable, Scheme,
};
