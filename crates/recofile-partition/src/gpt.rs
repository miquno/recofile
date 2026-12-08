// SPDX-License-Identifier: GPL-3.0-or-later

//! GUID partition tables: primary and backup header and partition entry
//! array.

use std::num::NonZeroUsize;

use recofile_core::{ReadOnlySource, SourceError};

use crate::bytes::{array, read_range, u32_le, u64_le};
use crate::crc32::crc32;
use crate::table::{Found, GPT_NAME_UNITS, GptDisk, GptPartition, Partition, PartitionKind};
use crate::{EntryArrayProblem, GptCopy, Guid, HeaderProblem, Inconsistency, SectorSize};

/// The largest GPT partition entry array that is read, in bytes.
///
/// This allows 8192 entries of 128 bytes. The UEFI specification requires
/// at least 16 KiB; partitioning tools create 128 entries of 128 bytes
/// (16 KiB) by default. Headers that describe a larger array are reported as
/// [`HeaderProblem::EntryArrayTooLarge`].
pub const MAX_GPT_ENTRY_ARRAY_BYTES: usize = 1_048_576;

/// The sector of the primary header.
const PRIMARY_LBA: u64 = 1;
const SIGNATURE: [u8; 8] = *b"EFI PART";
const REVISION_1_0: u32 = 0x0001_0000;
const MIN_HEADER_LEN: u32 = 92;
const MIN_ENTRY_LEN: u32 = 128;

// Offsets of the header fields.
const REVISION: usize = 8;
const HEADER_LEN: usize = 12;
const HEADER_CRC: usize = 16;
const HEADER_CRC_END: usize = 20;
const MY_LBA: usize = 24;
const ALTERNATE_LBA: usize = 32;
const FIRST_USABLE_LBA: usize = 40;
const LAST_USABLE_LBA: usize = 48;
const DISK_GUID: usize = 56;
const ENTRIES_LBA: usize = 72;
const ENTRY_COUNT: usize = 80;
const ENTRY_LEN: usize = 84;
const ENTRIES_CRC: usize = 88;

// Offsets of the fields of a partition entry.
const TYPE_GUID: usize = 0;
const UNIQUE_GUID: usize = 16;
const FIRST_LBA: usize = 32;
const LAST_LBA: usize = 40;
const ATTRIBUTES: usize = 48;
const NAME: usize = 56;
const NAME_END: usize = 128;

/// A valid GPT header.
struct Header {
    lba: u64,
    revision: u32,
    alternate_lba: u64,
    first_usable_lba: u64,
    last_usable_lba: u64,
    disk_guid: Guid,
    entries_lba: u64,
    entry_count: u32,
    entry_len: NonZeroUsize,
    /// `entry_count * entry_len`, at most [`MAX_GPT_ENTRY_ARRAY_BYTES`].
    array_len: usize,
    entries_crc: u32,
}

impl Header {
    /// Returns `true` if both headers describe the same table.
    fn matches(&self, other: &Self) -> bool {
        self.disk_guid == other.disk_guid
            && self.first_usable_lba == other.first_usable_lba
            && self.last_usable_lba == other.last_usable_lba
            && self.entry_count == other.entry_count
            && self.entry_len == other.entry_len
            && self.entries_crc == other.entries_crc
    }
}

/// A copy of the GPT whose header is valid and whose entry array lies
/// inside the source.
struct Candidate {
    copy: GptCopy,
    header: Header,
    entries: Vec<u8>,
    checksum_matches: bool,
}

/// The result of looking for a GPT.
pub(crate) enum GptRead {
    /// Neither header location holds a GPT signature.
    Absent,
    /// A GPT signature was found, but no copy is usable.
    Unusable,
    /// A usable GPT. Its partitions were added.
    Found(GptDisk),
}

/// Returns `true` if the source holds a valid GPT header for `sector_size`,
/// either the primary header in sector 1 or a backup header in the last
/// sector.
pub(crate) fn has_valid_header<S>(source: &S, sector_size: SectorSize) -> Result<bool, SourceError>
where
    S: ReadOnlySource + ?Sized,
{
    if read_header(source, sector_size, Some(PRIMARY_LBA))?.is_ok() {
        return Ok(true);
    }
    let last_lba = backup_location(sector_size.last_lba(source.len()));
    Ok(read_header(source, sector_size, last_lba)?.is_ok())
}

/// Reads a GPT and adds its partitions to `found`.
pub(crate) fn read<S>(
    source: &S,
    sector_size: SectorSize,
    found: &mut Found,
) -> Result<GptRead, SourceError>
where
    S: ReadOnlySource + ?Sized,
{
    let last_lba = sector_size.last_lba(source.len());
    let primary = read_header(source, sector_size, Some(PRIMARY_LBA))?;
    // A valid primary header points to the backup; otherwise the backup is
    // expected in the last sector.
    let backup_lba = match &primary {
        Ok(header) => Some(header.alternate_lba),
        Err(_) => last_lba,
    };
    let backup = read_header(source, sector_size, backup_location(backup_lba))?;

    if !has_signature(&primary) && !has_signature(&backup) {
        return Ok(GptRead::Absent);
    }

    if let (Ok(primary), Ok(backup)) = (&primary, &backup)
        && (!primary.matches(backup) || backup.alternate_lba != PRIMARY_LBA)
    {
        found.report(Inconsistency::GptHeadersDiffer);
    }
    if let Ok(backup) = &backup
        && Some(backup.lba) != last_lba
    {
        found.report(Inconsistency::GptBackupNotAtEnd);
    }

    let mut candidates = Vec::new();
    for (copy, header) in [(GptCopy::Primary, primary), (GptCopy::Backup, backup)] {
        let header = match header {
            Ok(header) => header,
            Err(problem) => {
                found.report(Inconsistency::GptHeader { copy, problem });
                continue;
            }
        };
        let Some(entries) = read_entries(source, sector_size, &header)? else {
            found.report(Inconsistency::GptEntryArray {
                copy,
                problem: EntryArrayProblem::OutsideSource,
            });
            continue;
        };
        let checksum_matches = crc32(&entries) == header.entries_crc;
        if !checksum_matches {
            found.report(Inconsistency::GptEntryArray {
                copy,
                problem: EntryArrayProblem::ChecksumMismatch,
            });
        }
        candidates.push(Candidate {
            copy,
            header,
            entries,
            checksum_matches,
        });
    }

    let chosen = match candidates.iter().position(|c| c.checksum_matches) {
        Some(index) => candidates.into_iter().nth(index),
        None => candidates.into_iter().next(),
    };
    let Some(chosen) = chosen else {
        return Ok(GptRead::Unusable);
    };
    if chosen.header.revision != REVISION_1_0 {
        found.report(Inconsistency::GptUnknownRevision);
    }
    add_partitions(&chosen, sector_size, source.len(), found);
    Ok(GptRead::Found(GptDisk {
        header: chosen.copy,
        disk_guid: chosen.header.disk_guid,
        first_usable_lba: chosen.header.first_usable_lba,
        last_usable_lba: chosen.header.last_usable_lba,
    }))
}

/// Returns `lba` if a backup header may lie there: sectors 0 and 1 hold the
/// MBR and the primary header.
fn backup_location(lba: Option<u64>) -> Option<u64> {
    lba.filter(|&lba| lba > PRIMARY_LBA)
}

/// Returns `false` if the header location holds no GPT header at all.
fn has_signature(header: &Result<Header, HeaderProblem>) -> bool {
    !matches!(
        header,
        Err(HeaderProblem::NoSignature | HeaderProblem::OutsideSource)
    )
}

/// Reads and validates the GPT header in sector `lba`; `None` stands for a
/// location that does not exist.
fn read_header<S>(
    source: &S,
    sector_size: SectorSize,
    lba: Option<u64>,
) -> Result<Result<Header, HeaderProblem>, SourceError>
where
    S: ReadOnlySource + ?Sized,
{
    let Some((lba, offset)) = lba.and_then(|lba| Some((lba, sector_size.offset_of(lba)?))) else {
        return Ok(Err(HeaderProblem::OutsideSource));
    };
    let Some(sector) = read_range(source, offset, sector_size.as_usize())? else {
        return Ok(Err(HeaderProblem::OutsideSource));
    };
    Ok(parse_header(&sector, lba, sector_size))
}

/// Validates the GPT header in `sector`, which was read from sector `lba`.
fn parse_header(sector: &[u8], lba: u64, sector_size: SectorSize) -> Result<Header, HeaderProblem> {
    if array::<8>(sector, 0) != Some(SIGNATURE) {
        return Err(HeaderProblem::NoSignature);
    }
    let header_len = u32_le(sector, HEADER_LEN).ok_or(HeaderProblem::InvalidSize)?;
    if header_len < MIN_HEADER_LEN || header_len > sector_size.bytes() {
        return Err(HeaderProblem::InvalidSize);
    }
    let header_len = usize::try_from(header_len).map_err(|_| HeaderProblem::InvalidSize)?;
    let mut header = sector
        .get(..header_len)
        .ok_or(HeaderProblem::InvalidSize)?
        .to_vec();

    // The checksum covers the header with the checksum field set to zero.
    let stored_crc = u32_le(&header, HEADER_CRC).ok_or(HeaderProblem::InvalidSize)?;
    header
        .get_mut(HEADER_CRC..HEADER_CRC_END)
        .ok_or(HeaderProblem::InvalidSize)?
        .fill(0);
    if crc32(&header) != stored_crc {
        return Err(HeaderProblem::ChecksumMismatch);
    }

    // All fields lie in the first 92 bytes, which are present.
    let u32_field = |at| u32_le(&header, at).ok_or(HeaderProblem::InvalidSize);
    let u64_field = |at| u64_le(&header, at).ok_or(HeaderProblem::InvalidSize);
    if u64_field(MY_LBA)? != lba {
        return Err(HeaderProblem::WrongLocation);
    }

    let entry_count = u32_field(ENTRY_COUNT)?;
    let entry_len = u32_field(ENTRY_LEN)?;
    if entry_len < MIN_ENTRY_LEN || !entry_len.is_power_of_two() {
        return Err(HeaderProblem::InvalidEntrySize);
    }
    let entry_len = usize::try_from(entry_len)
        .ok()
        .and_then(NonZeroUsize::new)
        .ok_or(HeaderProblem::InvalidEntrySize)?;
    let array_len = u64::from(entry_count)
        .checked_mul(u64::try_from(entry_len.get()).map_err(|_| HeaderProblem::InvalidEntrySize)?)
        .and_then(|len| usize::try_from(len).ok())
        .filter(|&len| len <= MAX_GPT_ENTRY_ARRAY_BYTES)
        .ok_or(HeaderProblem::EntryArrayTooLarge)?;

    let parsed = Header {
        lba,
        revision: u32_field(REVISION)?,
        alternate_lba: u64_field(ALTERNATE_LBA)?,
        first_usable_lba: u64_field(FIRST_USABLE_LBA)?,
        last_usable_lba: u64_field(LAST_USABLE_LBA)?,
        disk_guid: Guid::from_bytes(array(&header, DISK_GUID).ok_or(HeaderProblem::InvalidSize)?),
        entries_lba: u64_field(ENTRIES_LBA)?,
        entry_count,
        entry_len,
        array_len,
        entries_crc: u32_field(ENTRIES_CRC)?,
    };
    check_layout(&parsed, sector_size)?;
    Ok(parsed)
}

/// Checks that the locations in a header do not contradict each other.
fn check_layout(header: &Header, sector_size: SectorSize) -> Result<(), HeaderProblem> {
    let invalid = Err(HeaderProblem::InvalidLayout);

    // The other copy is somewhere else.
    if header.alternate_lba == header.lba || header.alternate_lba == 0 {
        return invalid;
    }

    // The usable area is not empty and includes neither the MBR nor this
    // header.
    let usable = header.first_usable_lba..=header.last_usable_lba;
    if usable.is_empty() || usable.contains(&0) || usable.contains(&header.lba) {
        return invalid;
    }

    // The entry array includes neither the MBR nor this header and does not
    // overlap the usable area.
    let array_len = u64::try_from(header.array_len).map_err(|_| HeaderProblem::InvalidLayout)?;
    let array_sectors = array_len.div_ceil(sector_size.as_u64());
    if let Some(last_array_sector) = array_sectors.checked_sub(1) {
        let Some(array_last) = header.entries_lba.checked_add(last_array_sector) else {
            return invalid;
        };
        let array = header.entries_lba..=array_last;
        if array.contains(&0)
            || array.contains(&header.lba)
            || (header.entries_lba <= header.last_usable_lba
                && array_last >= header.first_usable_lba)
        {
            return invalid;
        }
    }
    Ok(())
}

/// Reads the partition entry array of `header`, or returns `None` if it lies
/// outside the source.
fn read_entries<S>(
    source: &S,
    sector_size: SectorSize,
    header: &Header,
) -> Result<Option<Vec<u8>>, SourceError>
where
    S: ReadOnlySource + ?Sized,
{
    match sector_size.offset_of(header.entries_lba) {
        Some(offset) => read_range(source, offset, header.array_len),
        None => Ok(None),
    }
}

/// The fields of a used GPT partition entry.
struct Entry {
    first_lba: u64,
    last_lba: u64,
    partition: GptPartition,
}

impl Entry {
    /// Parses a partition entry, or returns `None` for an unused entry.
    fn parse(entry: &[u8]) -> Option<Self> {
        let type_guid = Guid::from_bytes(array(entry, TYPE_GUID)?);
        if type_guid.is_nil() {
            return None;
        }
        let mut name = [0_u16; GPT_NAME_UNITS];
        let (units, _) = entry.get(NAME..NAME_END)?.as_chunks::<2>();
        for (unit, bytes) in name.iter_mut().zip(units) {
            *unit = u16::from_le_bytes(*bytes);
        }
        Some(Self {
            first_lba: u64_le(entry, FIRST_LBA)?,
            last_lba: u64_le(entry, LAST_LBA)?,
            partition: GptPartition {
                type_guid,
                unique_guid: Guid::from_bytes(array(entry, UNIQUE_GUID)?),
                attributes: u64_le(entry, ATTRIBUTES)?,
                name,
            },
        })
    }
}

/// Adds the partitions of the used entries of `candidate`.
fn add_partitions(
    candidate: &Candidate,
    sector_size: SectorSize,
    source_len: u64,
    found: &mut Found,
) {
    let header = &candidate.header;
    let usable = header.first_usable_lba..=header.last_usable_lba;
    // Entries are at least 128 bytes long, so each holds all fields.
    let entries = candidate.entries.chunks_exact(header.entry_len.get());
    for (number, entry) in (1_u32..).zip(entries) {
        let Some(entry) = Entry::parse(entry) else {
            continue;
        };
        let partition = Partition::new(
            number,
            entry.first_lba,
            entry.last_lba,
            sector_size,
            PartitionKind::Gpt(entry.partition),
        );
        found.add(number, partition, usable.clone(), source_len);
    }
}
