// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::ops::RangeInclusive;

use recofile_core::ReadOnlySource;

use crate::bytes::read_range;
use crate::gpt::{self, GptRead};
use crate::mbr::{self, FirstSector};
use crate::{GptCopy, Guid, Inconsistency, PartitionError, SectorSize};

/// A partition table read from a source.
///
/// The [`Debug`](fmt::Debug) output shows the sector size, the scheme, the
/// number of partitions, and the inconsistencies, but no partition layout.
#[derive(Clone, PartialEq, Eq)]
pub struct PartitionTable {
    sector_size: SectorSize,
    scheme: Scheme,
    partitions: Vec<Partition>,
    inconsistencies: Vec<Inconsistency>,
}

impl PartitionTable {
    /// Reads the partition table of `source`, whose logical sectors have
    /// `sector_size` bytes.
    ///
    /// The first sector decides the scheme:
    ///
    /// - A protective MBR (an entry of type `0xEE`) announces a GPT.
    /// - A valid MBR without such an entry is read as an MBR. A valid MBR has
    ///   the boot signature `0x55 0xAA` and only the boot indicators `0x00`
    ///   and `0x80`.
    /// - Otherwise, for example if the first sector was wiped, a GPT is
    ///   still read if one is found, and
    ///   [`Inconsistency::ProtectiveMbrMissing`] is reported.
    ///
    /// Of the two copies of a GPT, the first one whose header and partition
    /// entry array are both valid is used, the primary copy first. If no
    /// copy has a valid entry array checksum, the first copy with a valid
    /// header is used and the checksum mismatch is reported.
    ///
    /// # Errors
    ///
    /// - [`PartitionError::NotFound`] if the source holds neither an MBR nor
    ///   a GPT, for example a volume without partition table.
    /// - [`PartitionError::NoUsableGpt`] if a GPT is announced but no copy
    ///   of it is usable.
    /// - [`PartitionError::Read`] if reading the source fails.
    pub fn read<S>(source: &S, sector_size: SectorSize) -> Result<Self, PartitionError>
    where
        S: ReadOnlySource + ?Sized,
    {
        let Some(first_sector) = read_range(source, 0, mbr::RECORD_LEN)? else {
            return Err(PartitionError::NotFound);
        };
        let mut found = Found::default();
        let scheme = match mbr::classify(&first_sector) {
            FirstSector::Protective { hybrid } => {
                if hybrid {
                    found.report(Inconsistency::HybridMbr);
                }
                match gpt::read(source, sector_size, &mut found)? {
                    GptRead::Found(disk) => Scheme::Gpt(disk),
                    GptRead::Absent | GptRead::Unusable => {
                        return Err(PartitionError::NoUsableGpt);
                    }
                }
            }
            FirstSector::Mbr(table) => {
                mbr::read(source, sector_size, &table, &mut found)?;
                if gpt::has_valid_header(source, sector_size)? {
                    found.report(Inconsistency::GptIgnored);
                }
                Scheme::Mbr(MbrDisk {
                    disk_signature: table.disk_signature(),
                })
            }
            FirstSector::Other => match gpt::read(source, sector_size, &mut found)? {
                GptRead::Found(disk) => {
                    found.report(Inconsistency::ProtectiveMbrMissing);
                    Scheme::Gpt(disk)
                }
                GptRead::Unusable => return Err(PartitionError::NoUsableGpt),
                GptRead::Absent => return Err(PartitionError::NotFound),
            },
        };
        found.report_overlaps();
        Ok(Self {
            sector_size,
            scheme,
            partitions: found.partitions,
            inconsistencies: found.inconsistencies,
        })
    }

    /// Returns the logical sector size that the table was read with.
    pub fn sector_size(&self) -> SectorSize {
        self.sector_size
    }

    /// Returns the partitioning scheme and its disk-wide fields.
    pub fn scheme(&self) -> &Scheme {
        &self.scheme
    }

    /// Returns the partitions.
    ///
    /// GPT partitions are listed in the order of their entries. MBR
    /// partitions are listed with the primary and extended partitions
    /// first, in the order of their entries, followed by the logical
    /// partitions in the order of the chain of extended boot records.
    pub fn partitions(&self) -> &[Partition] {
        &self.partitions
    }

    /// Returns the problems found while reading the table.
    pub fn inconsistencies(&self) -> &[Inconsistency] {
        &self.inconsistencies
    }
}

impl fmt::Debug for PartitionTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PartitionTable")
            .field("sector_size", &self.sector_size)
            .field("scheme", &self.scheme)
            .field("partitions", &self.partitions.len())
            .field("inconsistencies", &self.inconsistencies)
            .finish()
    }
}

/// The partitioning scheme of a [`PartitionTable`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Scheme {
    /// A classic MBR partition table.
    Mbr(MbrDisk),
    /// A GUID partition table.
    Gpt(GptDisk),
}

/// The disk-wide fields of an MBR.
///
/// The [`Debug`](fmt::Debug) output does not show the disk signature.
#[derive(Clone, PartialEq, Eq)]
pub struct MbrDisk {
    disk_signature: u32,
}

impl MbrDisk {
    /// Returns the disk signature, an identifier of the disk.
    pub fn disk_signature(&self) -> u32 {
        self.disk_signature
    }
}

impl fmt::Debug for MbrDisk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MbrDisk").finish_non_exhaustive()
    }
}

/// The disk-wide fields of a GPT, from the header that was used.
///
/// The [`Debug`](fmt::Debug) output shows only which header was used.
#[derive(Clone, PartialEq, Eq)]
pub struct GptDisk {
    pub(crate) header: GptCopy,
    pub(crate) disk_guid: Guid,
    pub(crate) first_usable_lba: u64,
    pub(crate) last_usable_lba: u64,
}

impl GptDisk {
    /// Returns which copy of the GPT was used.
    pub fn header(&self) -> GptCopy {
        self.header
    }

    /// Returns the disk GUID, an identifier of the disk.
    pub fn disk_guid(&self) -> Guid {
        self.disk_guid
    }

    /// Returns the first sector that partitions may use.
    pub fn first_usable_lba(&self) -> u64 {
        self.first_usable_lba
    }

    /// Returns the last sector that partitions may use.
    pub fn last_usable_lba(&self) -> u64 {
        self.last_usable_lba
    }
}

impl fmt::Debug for GptDisk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GptDisk")
            .field("header", &self.header)
            .finish_non_exhaustive()
    }
}

/// A partition: a range of sectors with scheme-specific fields.
///
/// The byte range is checked to be representable when the partition is
/// read, but it may extend past the end of the source; that is reported as
/// [`Inconsistency::OutsideSource`].
///
/// The [`Debug`](fmt::Debug) output shows only the partition number and, for
/// MBR partitions, the role.
#[derive(Clone, PartialEq, Eq)]
pub struct Partition {
    number: u32,
    first_lba: u64,
    last_lba: u64,
    sector_count: u64,
    byte_offset: u64,
    byte_len: u64,
    kind: PartitionKind,
}

impl Partition {
    /// Creates a partition in the sectors `first_lba..=last_lba`, or returns
    /// `None` if the range is empty or its byte range cannot be represented.
    pub(crate) fn new(
        number: u32,
        first_lba: u64,
        last_lba: u64,
        sector_size: SectorSize,
        kind: PartitionKind,
    ) -> Option<Self> {
        let sector_count = last_lba.checked_sub(first_lba)?.checked_add(1)?;
        let byte_offset = sector_size.offset_of(first_lba)?;
        let byte_len = sector_size.offset_of(sector_count)?;
        byte_offset.checked_add(byte_len)?;
        Some(Self {
            number,
            first_lba,
            last_lba,
            sector_count,
            byte_offset,
            byte_len,
            kind,
        })
    }

    /// Returns the partition number.
    ///
    /// GPT partitions are numbered by their entry, starting at 1, so
    /// numbers can have gaps. MBR primary and extended partitions are
    /// numbered 1 to 4 by their entry; logical partitions are numbered from
    /// 5 in the order of the chain of extended boot records.
    pub fn number(&self) -> u32 {
        self.number
    }

    /// Returns the first sector of the partition.
    pub fn first_lba(&self) -> u64 {
        self.first_lba
    }

    /// Returns the last sector of the partition (inclusive).
    pub fn last_lba(&self) -> u64 {
        self.last_lba
    }

    /// Returns the number of sectors of the partition (at least 1).
    pub fn sector_count(&self) -> u64 {
        self.sector_count
    }

    /// Returns the offset of the partition from the start of the source in
    /// bytes.
    pub fn byte_offset(&self) -> u64 {
        self.byte_offset
    }

    /// Returns the length of the partition in bytes.
    pub fn byte_len(&self) -> u64 {
        self.byte_len
    }

    /// Returns the scheme-specific fields of the partition.
    pub fn kind(&self) -> &PartitionKind {
        &self.kind
    }

    /// Returns the end of the byte range (exclusive). It is checked to be
    /// representable in [`Partition::new`].
    fn byte_end(&self) -> u64 {
        self.byte_offset.saturating_add(self.byte_len)
    }

    /// Returns `true` for logical partitions, which lie inside an extended
    /// partition by design.
    fn is_logical(&self) -> bool {
        matches!(
            &self.kind,
            PartitionKind::Mbr(MbrPartition {
                role: MbrRole::Logical,
                ..
            })
        )
    }
}

impl fmt::Debug for Partition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Partition")
            .field("number", &self.number)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// The scheme-specific fields of a [`Partition`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PartitionKind {
    /// A partition from an MBR or an extended boot record.
    Mbr(MbrPartition),
    /// A partition from a GPT partition entry.
    Gpt(GptPartition),
}

/// The fields of an MBR partition.
///
/// The [`Debug`](fmt::Debug) output shows only the role.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MbrPartition {
    pub(crate) type_code: u8,
    pub(crate) bootable: bool,
    pub(crate) role: MbrRole,
}

impl MbrPartition {
    /// Returns the partition type, for example `0x07` or `0x83`.
    pub fn type_code(&self) -> u8 {
        self.type_code
    }

    /// Returns `true` if the boot indicator is `0x80`.
    pub fn is_bootable(&self) -> bool {
        self.bootable
    }

    /// Returns whether the partition is a primary, extended, or logical
    /// partition.
    pub fn role(&self) -> MbrRole {
        self.role
    }
}

impl fmt::Debug for MbrPartition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MbrPartition")
            .field("role", &self.role)
            .finish_non_exhaustive()
    }
}

/// The role of an MBR partition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MbrRole {
    /// A primary partition, listed in the MBR.
    Primary,
    /// An extended partition (type `0x05`, `0x0F`, or `0x85`), listed in the
    /// MBR. It contains the logical partitions and holds no file system of
    /// its own.
    Extended,
    /// A logical partition, listed in an extended boot record inside an
    /// extended partition.
    Logical,
}

/// The number of UTF-16 code units in a GPT partition name.
pub(crate) const GPT_NAME_UNITS: usize = 36;

/// The fields of a GPT partition entry.
///
/// The [`Debug`](fmt::Debug) output shows none of them.
#[derive(Clone, PartialEq, Eq)]
pub struct GptPartition {
    pub(crate) type_guid: Guid,
    pub(crate) unique_guid: Guid,
    pub(crate) attributes: u64,
    pub(crate) name: [u16; GPT_NAME_UNITS],
}

impl GptPartition {
    /// Returns the partition type GUID.
    pub fn type_guid(&self) -> Guid {
        self.type_guid
    }

    /// Returns the unique partition GUID, an identifier of the partition.
    pub fn unique_guid(&self) -> Guid {
        self.unique_guid
    }

    /// Returns the attribute flags.
    pub fn attributes(&self) -> u64 {
        self.attributes
    }

    /// Returns the partition name as UTF-16 code units, up to the first NUL.
    ///
    /// The name is untrusted and may contain invalid UTF-16.
    pub fn name_utf16(&self) -> &[u16] {
        let end = self
            .name
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(GPT_NAME_UNITS);
        self.name.get(..end).unwrap_or_default()
    }

    /// Returns the partition name, with invalid UTF-16 replaced by U+FFFD.
    ///
    /// The name is untrusted and sensitive: it can contain control
    /// characters or look like a path. Sanitize it before using it in file
    /// names or showing it.
    pub fn name(&self) -> String {
        char::decode_utf16(self.name_utf16().iter().copied())
            .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    }
}

impl fmt::Debug for GptPartition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GptPartition").finish_non_exhaustive()
    }
}

/// Partitions and inconsistencies collected while reading a table.
#[derive(Default)]
pub(crate) struct Found {
    partitions: Vec<Partition>,
    inconsistencies: Vec<Inconsistency>,
}

impl Found {
    /// Reports an inconsistency.
    pub(crate) fn report(&mut self, inconsistency: Inconsistency) {
        self.inconsistencies.push(inconsistency);
    }

    /// Adds the partition with `number`, or reports
    /// [`Inconsistency::InvalidEntry`] if its entry did not describe a valid
    /// range (`None`).
    ///
    /// Also reports if the partition lies outside `usable`, the sectors that
    /// the table reserves for it, or extends past the end of a source of
    /// `source_len` bytes.
    pub(crate) fn add(
        &mut self,
        number: u32,
        partition: Option<Partition>,
        usable: RangeInclusive<u64>,
        source_len: u64,
    ) {
        let Some(partition) = partition else {
            self.report(Inconsistency::InvalidEntry { number });
            return;
        };
        if !usable.contains(&partition.first_lba) || !usable.contains(&partition.last_lba) {
            self.report(Inconsistency::OutsideUsableArea { number });
        }
        if partition.byte_end() > source_len {
            self.report(Inconsistency::OutsideSource { number });
        }
        self.partitions.push(partition);
    }

    /// Reports overlapping partitions.
    ///
    /// Logical partitions lie inside their extended partition by design, so
    /// they are only compared with each other. All other partitions,
    /// including extended partitions, are compared with each other.
    fn report_overlaps(&mut self) {
        let (logical, other): (Vec<&Partition>, Vec<&Partition>) =
            self.partitions.iter().partition(|p| p.is_logical());
        let mut overlaps = overlaps_of(&other);
        overlaps.extend(overlaps_of(&logical));
        self.inconsistencies.extend(overlaps);
    }
}

/// Returns overlaps among `partitions`, at most one per partition, so that
/// the number of reports is bounded by the number of partitions.
///
/// Each partition is compared with the partition that reaches furthest
/// among those that start before it.
fn overlaps_of(partitions: &[&Partition]) -> Vec<Inconsistency> {
    let mut spans: Vec<(u64, u64, u32)> = partitions
        .iter()
        .map(|p| (p.first_lba, p.last_lba, p.number))
        .collect();
    spans.sort_unstable();
    let mut reports = Vec::new();
    let mut furthest: Option<(u64, u32)> = None;
    for (first_lba, last_lba, number) in spans {
        match furthest {
            Some((furthest_last, furthest_number)) => {
                if first_lba <= furthest_last {
                    reports.push(Inconsistency::Overlap {
                        first: furthest_number.min(number),
                        second: furthest_number.max(number),
                    });
                }
                if last_lba > furthest_last {
                    furthest = Some((last_lba, number));
                }
            }
            None => furthest = Some((last_lba, number)),
        }
    }
    reports
}
