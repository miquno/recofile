// SPDX-License-Identifier: GPL-3.0-or-later

//! MBR partition tables: primary partitions, extended partitions with their
//! chain of extended boot records (EBRs), and the protective MBR of a GPT.

use std::collections::BTreeSet;

use recofile_core::{ReadOnlySource, SourceError};

use crate::bytes::{array, read_range, u32_le};
use crate::table::{Found, MbrPartition, MbrRole, Partition, PartitionKind};
use crate::{Inconsistency, SectorSize};

/// The maximum number of extended boot records that are read when following
/// the chain of logical partitions.
///
/// Each record describes one logical partition in practice, so this also
/// bounds the number of logical partitions. Longer chains are cut off and
/// reported as [`Inconsistency::ExtendedChainTooLong`].
pub const MAX_EXTENDED_RECORDS: usize = 256;

/// The length of an MBR or extended boot record. With 4 KiB sectors, only
/// the first 512 bytes of the sector are used.
pub(crate) const RECORD_LEN: usize = 512;

/// Offset of the disk signature in the MBR.
const DISK_SIGNATURE: usize = 440;
/// Offset of the first of the four partition entries.
const ENTRIES: usize = 446;
/// Length of a partition entry.
const ENTRY_LEN: usize = 16;
/// Offset of the boot signature `0x55 0xAA`.
const BOOT_SIGNATURE: usize = 510;

/// Boot indicator of a bootable partition.
const BOOTABLE: u8 = 0x80;
/// Boot indicator of a partition that is not bootable.
const NOT_BOOTABLE: u8 = 0x00;
/// Partition type of the protective MBR entry of a GPT.
const PROTECTIVE: u8 = 0xEE;
/// Partition types of extended partitions: CHS (`0x05`), LBA (`0x0F`), and
/// Linux (`0x85`).
const EXTENDED: [u8; 3] = [0x05, 0x0F, 0x85];
/// The number of the first logical partition.
const FIRST_LOGICAL_NUMBER: u32 = 5;

/// A partition entry of an MBR or EBR.
#[derive(Clone, Copy, Default)]
struct Entry {
    boot_indicator: u8,
    type_code: u8,
    start: u32,
    count: u32,
}

impl Entry {
    /// Parses the entry at `at` in `record`.
    fn parse(record: &[u8], at: usize) -> Option<Self> {
        let raw: [u8; ENTRY_LEN] = array(record, at)?;
        Some(Self {
            boot_indicator: raw[0],
            type_code: raw[4],
            start: u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]),
            count: u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]),
        })
    }

    /// Unused entries have the type `0x00` or no sectors.
    fn is_unused(self) -> bool {
        self.type_code == 0 || self.count == 0
    }

    fn is_extended(self) -> bool {
        EXTENDED.contains(&self.type_code)
    }

    /// Returns the first and last sector of the entry, with its start
    /// relative to sector `base`.
    fn sectors(self, base: u64) -> Option<(u64, u64)> {
        let first = base.checked_add(u64::from(self.start))?;
        let last = first.checked_add(u64::from(self.count).checked_sub(1)?)?;
        Some((first, last))
    }

    fn kind(self, role: MbrRole) -> PartitionKind {
        PartitionKind::Mbr(MbrPartition {
            type_code: self.type_code,
            bootable: self.boot_indicator == BOOTABLE,
            role,
        })
    }
}

/// Returns the four entries of an MBR or EBR, or `None` if the record has no
/// boot signature.
fn entries(record: &[u8]) -> Option<[Entry; 4]> {
    if array::<2>(record, BOOT_SIGNATURE)? != [0x55, 0xAA] {
        return None;
    }
    let mut entries = [Entry::default(); 4];
    let mut at = ENTRIES;
    for entry in &mut entries {
        *entry = Entry::parse(record, at)?;
        at = at.checked_add(ENTRY_LEN)?;
    }
    Some(entries)
}

/// A valid MBR that is not a protective MBR.
pub(crate) struct Mbr {
    disk_signature: u32,
    entries: [Entry; 4],
}

impl Mbr {
    pub(crate) fn disk_signature(&self) -> u32 {
        self.disk_signature
    }
}

/// What the first sector of a source holds.
pub(crate) enum FirstSector {
    /// A valid MBR.
    Mbr(Mbr),
    /// A protective MBR of a GPT; `hybrid` if it also lists other
    /// partitions.
    Protective { hybrid: bool },
    /// Something else: no boot signature, or boot indicators other than
    /// `0x00` and `0x80`, as in the boot sector of a file system.
    Other,
}

/// Classifies the first [`RECORD_LEN`] bytes of a source.
pub(crate) fn classify(record: &[u8]) -> FirstSector {
    let Some(entries) = entries(record) else {
        return FirstSector::Other;
    };
    if entries
        .iter()
        .any(|entry| !matches!(entry.boot_indicator, BOOTABLE | NOT_BOOTABLE))
    {
        return FirstSector::Other;
    }
    if entries.iter().any(|entry| entry.type_code == PROTECTIVE) {
        let hybrid = entries
            .iter()
            .any(|entry| !entry.is_unused() && entry.type_code != PROTECTIVE);
        return FirstSector::Protective { hybrid };
    }
    let Some(disk_signature) = u32_le(record, DISK_SIGNATURE) else {
        return FirstSector::Other;
    };
    FirstSector::Mbr(Mbr {
        disk_signature,
        entries,
    })
}

/// Reads the primary and extended partitions of `mbr` and the logical
/// partitions in the extended partitions.
pub(crate) fn read<S>(
    source: &S,
    sector_size: SectorSize,
    mbr: &Mbr,
    found: &mut Found,
) -> Result<(), SourceError>
where
    S: ReadOnlySource + ?Sized,
{
    let source_len = source.len();
    let mut extended = Vec::new();
    for (number, entry) in (1_u32..).zip(mbr.entries) {
        if entry.is_unused() {
            continue;
        }
        let role = if entry.is_extended() {
            MbrRole::Extended
        } else {
            MbrRole::Primary
        };
        let sectors = entry.sectors(0);
        let partition = sectors.and_then(|(first, last)| {
            Partition::new(number, first, last, sector_size, entry.kind(role))
        });
        // An extended partition in sector 0 is reported as outside the
        // usable area below; its chain is not followed, because its first
        // record would be the MBR itself.
        if role == MbrRole::Extended
            && let Some(sectors) = sectors
            && sectors.0 > 0
            && partition.is_some()
        {
            extended.push(sectors);
        }
        // Sector 0 holds the MBR itself.
        found.add(number, partition, 1..=u64::MAX, source_len);
    }
    if extended.len() > 1 {
        found.report(Inconsistency::MultipleExtendedPartitions);
    }
    let mut chain = Chain {
        visited: BTreeSet::new(),
        next_number: FIRST_LOGICAL_NUMBER,
    };
    for (first, last) in extended {
        chain.follow(source, sector_size, first..=last, found)?;
    }
    Ok(())
}

/// State shared by the chains of all extended partitions of a disk.
struct Chain {
    /// The sectors of the extended boot records read so far, to detect
    /// loops. Its size is bounded by [`MAX_EXTENDED_RECORDS`].
    visited: BTreeSet<u64>,
    next_number: u32,
}

impl Chain {
    /// Follows the chain of extended boot records in the extended partition
    /// `extended` and adds its logical partitions.
    fn follow<S>(
        &mut self,
        source: &S,
        sector_size: SectorSize,
        extended: std::ops::RangeInclusive<u64>,
        found: &mut Found,
    ) -> Result<(), SourceError>
    where
        S: ReadOnlySource + ?Sized,
    {
        let source_len = source.len();
        let extended_first = *extended.start();
        let extended_last = *extended.end();
        let mut record_lba = extended_first;
        loop {
            if self.visited.len() >= MAX_EXTENDED_RECORDS {
                found.report(Inconsistency::ExtendedChainTooLong);
                return Ok(());
            }
            if !self.visited.insert(record_lba) {
                found.report(Inconsistency::ExtendedChainLoop);
                return Ok(());
            }
            let record = match sector_size.offset_of(record_lba) {
                Some(offset) if extended.contains(&record_lba) => {
                    read_range(source, offset, RECORD_LEN)?
                }
                _ => None,
            };
            let Some(entries) = record.as_deref().and_then(entries) else {
                found.report(Inconsistency::InvalidExtendedRecord);
                return Ok(());
            };

            let mut link = None;
            for entry in entries.into_iter().filter(|entry| !entry.is_unused()) {
                if entry.is_extended() {
                    if link.is_some() {
                        found.report(Inconsistency::MultipleExtendedLinks);
                    } else {
                        link = Some(entry);
                    }
                    continue;
                }
                let number = self.next_number;
                self.next_number = number.saturating_add(1);
                // The start of a logical partition is relative to its EBR.
                let partition = entry.sectors(record_lba).and_then(|(first, last)| {
                    Partition::new(
                        number,
                        first,
                        last,
                        sector_size,
                        entry.kind(MbrRole::Logical),
                    )
                });
                let usable = record_lba.saturating_add(1)..=extended_last;
                found.add(number, partition, usable, source_len);
            }

            // The start of the next EBR is relative to the extended partition.
            let Some(link) = link else {
                return Ok(());
            };
            let Some(next) = extended_first.checked_add(u64::from(link.start)) else {
                found.report(Inconsistency::InvalidExtendedRecord);
                return Ok(());
            };
            record_lba = next;
        }
    }
}
