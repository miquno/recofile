// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for GUID partition tables and sector size detection, on synthetic
//! in-memory images.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "test helpers may panic on failure"
)]

mod common;

use common::{
    FAKE_DISK_GUID, FAKE_TYPE_GUID, Gpt, GptEntry, Image, edit_header, field, gpt_entry, mbr_entry,
    put_u32, put_u64, write_mbr,
};
use recofile_core::MemorySource;
use recofile_partition::{
    EntryArrayProblem, GptCopy, GptDisk, GptPartition, Guid, HeaderProblem, Inconsistency,
    MAX_GPT_ENTRY_ARRAY_BYTES, Partition, PartitionError, PartitionKind, PartitionTable, Scheme,
    SectorSize,
};

const SECTOR: u64 = 512;
const TIB: u64 = 1 << 40;

/// Reads the partition table of a small image through `MemorySource`.
fn read(image: &Image, sector_size: SectorSize) -> Result<PartitionTable, PartitionError> {
    PartitionTable::read(&MemorySource::new(image.to_bytes()), sector_size)
}

fn gpt_disk(table: &PartitionTable) -> &GptDisk {
    match table.scheme() {
        Scheme::Gpt(disk) => disk,
        other => panic!("expected a GPT: {other:?}"),
    }
}

fn gpt(partition: &Partition) -> &GptPartition {
    match partition.kind() {
        PartitionKind::Gpt(gpt) => gpt,
        other => panic!("not a GPT partition: {other:?}"),
    }
}

/// Number, first and last sector of each partition.
fn layout(table: &PartitionTable) -> Vec<(u32, u64, u64)> {
    table
        .partitions()
        .iter()
        .map(|p| (p.number(), p.first_lba(), p.last_lba()))
        .collect()
}

/// A disk of 4096 sectors of 512 bytes with three partitions in the
/// entries 0, 1, and 5. Its usable area is sectors 34 to 4062.
fn disk() -> Gpt {
    let mut efi = gpt_entry(1, 34, 1057, "FAKE-EFI");
    efi.attributes = 1 | (1 << 60);
    Gpt::new(SECTOR, 4096)
        .with_entry(0, efi)
        .with_entry(1, gpt_entry(2, 1058, 3057, "FAKE-DATA"))
        .with_entry(5, gpt_entry(6, 3058, 4062, "FAKE-LAST"))
}

const DISK_LAYOUT: [(u32, u64, u64); 3] = [(1, 34, 1057), (2, 1058, 3057), (6, 3058, 4062)];

#[test]
fn reads_gpt_with_512_byte_sectors() {
    let table = read(&disk().build(), SectorSize::Bytes512).unwrap();
    assert_eq!(table.inconsistencies(), []);
    let disk = gpt_disk(&table);
    assert_eq!(disk.header(), GptCopy::Primary);
    assert_eq!(disk.disk_guid(), Guid::from_bytes(FAKE_DISK_GUID));
    assert_eq!(disk.first_usable_lba(), 34);
    assert_eq!(disk.last_usable_lba(), 4062);
    assert_eq!(layout(&table), DISK_LAYOUT);

    let first = &table.partitions()[0];
    assert_eq!(first.sector_count(), 1024);
    assert_eq!(first.byte_offset(), 34 * SECTOR);
    assert_eq!(first.byte_len(), 1024 * SECTOR);
    let fields = gpt(first);
    assert_eq!(fields.type_guid(), Guid::from_bytes(FAKE_TYPE_GUID));
    assert_eq!(
        fields.unique_guid(),
        Guid::from_bytes(*b"FAKE-PART-GUID-\x01")
    );
    assert_eq!(fields.attributes(), 1 | (1 << 60));
    assert_eq!(fields.name(), "FAKE-EFI");
    let expected: Vec<u16> = "FAKE-EFI".encode_utf16().collect();
    assert_eq!(fields.name_utf16(), expected);

    let last = &table.partitions()[2];
    assert_eq!(gpt(last).name(), "FAKE-LAST");
    assert_eq!(last.byte_offset(), 3058 * SECTOR);
    assert_eq!(last.byte_len(), 1005 * SECTOR);
}

#[test]
fn reads_gpt_with_4k_sectors() {
    let sector = 4096;
    let gpt_4k = Gpt::new(sector, 1024)
        .with_entry(0, gpt_entry(1, 6, 261, "FAKE-EFI"))
        .with_entry(1, gpt_entry(2, 262, 1018, "FAKE-DATA"));
    // 16 KiB of entries take 4 sectors.
    assert_eq!(gpt_4k.first_usable_lba(), 6);
    assert_eq!(gpt_4k.last_usable_lba(), 1018);

    let table = read(&gpt_4k.build(), SectorSize::Bytes4096).unwrap();
    assert_eq!(table.inconsistencies(), []);
    assert_eq!(table.sector_size(), SectorSize::Bytes4096);
    assert_eq!(layout(&table), [(1, 6, 261), (2, 262, 1018)]);
    let second = &table.partitions()[1];
    assert_eq!(second.byte_offset(), 262 * sector);
    assert_eq!(second.byte_len(), 757 * sector);

    // With the wrong sector size, no GPT header is where it is expected.
    assert_eq!(
        read(&gpt_4k.build(), SectorSize::Bytes512),
        Err(PartitionError::NoUsableGpt)
    );
}

#[test]
fn reads_gpt_on_a_disk_larger_than_2_tib() {
    let total_sectors = 3 * TIB / SECTOR;
    let large = Gpt::new(SECTOR, total_sectors);
    let last_usable = large.last_usable_lba();
    let large = large
        .with_entry(0, gpt_entry(1, 2048, (1 << 32) - 1, "FAKE-LOW"))
        .with_entry(1, gpt_entry(2, 1 << 32, last_usable, "FAKE-HIGH"));
    let image = large.build();

    let table = PartitionTable::read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(table.inconsistencies(), []);
    let high = &table.partitions()[1];
    assert_eq!(high.byte_offset(), 2 * TIB);
    assert_eq!(high.sector_count(), last_usable - (1 << 32) + 1);
    assert_eq!(high.byte_len(), high.sector_count() * SECTOR);
    assert_eq!(gpt_disk(&table).last_usable_lba(), last_usable);
    assert_eq!(
        SectorSize::detect(&image).unwrap(),
        Some(SectorSize::Bytes512)
    );
}

#[test]
fn reads_gpt_beyond_16_tib_with_4k_sectors() {
    let sector = 4096;
    let total_sectors = 20 * TIB / sector;
    let large = Gpt::new(sector, total_sectors);
    let last_usable = large.last_usable_lba();
    let large = large
        .with_entry(0, gpt_entry(1, 6, (1 << 32) - 1, "FAKE-LOW"))
        .with_entry(1, gpt_entry(2, 1 << 32, last_usable, "FAKE-HIGH"));
    let image = large.build();

    let table = PartitionTable::read(&image, SectorSize::Bytes4096).unwrap();
    assert_eq!(table.inconsistencies(), []);
    let high = &table.partitions()[1];
    assert_eq!(high.byte_offset(), 16 * TIB);
    assert_eq!(
        high.byte_offset() + high.byte_len(),
        (last_usable + 1) * sector
    );
    assert_eq!(
        SectorSize::detect(&image).unwrap(),
        Some(SectorSize::Bytes4096)
    );
}

#[test]
fn detects_the_sector_size() {
    let detect = |image: &Image| SectorSize::detect(&MemorySource::new(image.to_bytes()));
    assert_eq!(detect(&disk().build()), Ok(Some(SectorSize::Bytes512)));
    assert_eq!(
        detect(&Gpt::new(4096, 64).build()),
        Ok(Some(SectorSize::Bytes4096))
    );

    // Only the backup header is left.
    let mut damaged = disk().build();
    edit_header(&mut damaged, SECTOR, 1, false, |header| header[0] = 0);
    assert_eq!(detect(&damaged), Ok(Some(SectorSize::Bytes512)));

    // An MBR does not record its sector size.
    let mut mbr_only = Image::new(4096 * SECTOR);
    write_mbr(&mut mbr_only, &[mbr_entry(0x83, 2048, 2048)]);
    assert_eq!(detect(&mbr_only), Ok(None));
    assert_eq!(detect(&Image::new(0)), Ok(None));
    assert_eq!(detect(&Image::new(100)), Ok(None));

    // A valid header for 4 KiB sectors in addition to the 512-byte GPT.
    let mut ambiguous = disk().build();
    let other = Gpt::new(4096, 512);
    ambiguous.write(4096, &other.header(1, other.last_lba(), 2));
    assert_eq!(detect(&ambiguous), Err(PartitionError::AmbiguousSectorSize));
}

#[test]
fn falls_back_to_the_backup_when_the_primary_header_is_damaged() {
    let mut image = disk().build();
    edit_header(&mut image, SECTOR, 1, false, |header| {
        header[field::FIRST_USABLE_LBA] ^= 1;
    });
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Backup);
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::GptHeader {
            copy: GptCopy::Primary,
            problem: HeaderProblem::ChecksumMismatch,
        }]
    );
    assert_eq!(layout(&table), DISK_LAYOUT);
}

#[test]
fn falls_back_to_the_backup_when_the_primary_header_is_missing() {
    let mut image = disk().build();
    image.write(SECTOR, &[0; 512]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Backup);
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::GptHeader {
            copy: GptCopy::Primary,
            problem: HeaderProblem::NoSignature,
        }]
    );
    assert_eq!(layout(&table), DISK_LAYOUT);
}

#[test]
fn reports_a_damaged_backup_header() {
    let gpt = disk();
    let mut image = gpt.build();
    edit_header(&mut image, SECTOR, gpt.last_lba(), false, |header| {
        header[field::DISK_GUID] ^= 1;
    });
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Primary);
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::GptHeader {
            copy: GptCopy::Backup,
            problem: HeaderProblem::ChecksumMismatch,
        }]
    );
    assert_eq!(layout(&table), DISK_LAYOUT);
}

#[test]
fn reports_a_backup_header_in_the_wrong_sector() {
    let gpt = disk();
    let mut image = gpt.build();
    edit_header(&mut image, SECTOR, gpt.last_lba(), true, |header| {
        put_u64(header, field::MY_LBA, 4000);
    });
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Primary);
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::GptHeader {
            copy: GptCopy::Backup,
            problem: HeaderProblem::WrongLocation,
        }]
    );
}

#[test]
fn reads_truncated_images_without_backup() {
    let image = disk().build().with_len(3000 * SECTOR);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Primary);
    assert_eq!(
        table.inconsistencies(),
        [
            Inconsistency::GptHeader {
                copy: GptCopy::Backup,
                problem: HeaderProblem::OutsideSource,
            },
            Inconsistency::OutsideSource { number: 2 },
            Inconsistency::OutsideSource { number: 6 },
        ]
    );
    // Partitions past the end are still listed.
    assert_eq!(layout(&table), DISK_LAYOUT);
}

#[test]
fn reports_a_backup_that_is_not_at_the_end() {
    // The image was enlarged after partitioning.
    let image = disk().build().with_len(5000 * SECTOR);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Primary);
    assert_eq!(table.inconsistencies(), [Inconsistency::GptBackupNotAtEnd]);
    assert_eq!(layout(&table), DISK_LAYOUT);
}

#[test]
fn falls_back_to_the_backup_entry_array_on_checksum_mismatch() {
    let mut image = disk().build();
    // Change the end of the first partition in the primary array only.
    image.write(2 * SECTOR + 40, &[0xFF]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Backup);
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::GptEntryArray {
            copy: GptCopy::Primary,
            problem: EntryArrayProblem::ChecksumMismatch,
        }]
    );
    assert_eq!(layout(&table), DISK_LAYOUT);
}

#[test]
fn reports_when_both_entry_arrays_mismatch_their_checksum() {
    let gpt = disk();
    let mut image = gpt.build();
    // Damage the name of an unused entry in both arrays.
    let unused_entry = 10 * 128 + 60;
    image.write(2 * SECTOR + unused_entry, &[0x41]);
    image.write(gpt.backup_entries_lba() * SECTOR + unused_entry, &[0x41]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    // The entries are still listed, from the primary copy.
    assert_eq!(gpt_disk(&table).header(), GptCopy::Primary);
    assert_eq!(
        table.inconsistencies(),
        [
            Inconsistency::GptEntryArray {
                copy: GptCopy::Primary,
                problem: EntryArrayProblem::ChecksumMismatch,
            },
            Inconsistency::GptEntryArray {
                copy: GptCopy::Backup,
                problem: EntryArrayProblem::ChecksumMismatch,
            },
        ]
    );
    assert_eq!(layout(&table), DISK_LAYOUT);
}

#[test]
fn reports_entry_arrays_outside_the_source() {
    let mut image = disk().build();
    edit_header(&mut image, SECTOR, 1, true, |header| {
        put_u64(header, field::ENTRIES_LBA, 1_000_000);
    });
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Backup);
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::GptEntryArray {
            copy: GptCopy::Primary,
            problem: EntryArrayProblem::OutsideSource,
        }]
    );
    assert_eq!(layout(&table), DISK_LAYOUT);
}

#[test]
fn fails_when_no_copy_is_usable() {
    let gpt = disk();
    let mut image = gpt.build();
    edit_header(&mut image, SECTOR, 1, false, |header| {
        header[field::LAST_USABLE_LBA] ^= 1;
    });
    // With the primary header damaged, the backup is expected in the last
    // sector.
    image.write(gpt.last_lba() * SECTOR, &[0; 512]);
    assert_eq!(
        read(&image, SectorSize::Bytes512),
        Err(PartitionError::NoUsableGpt)
    );

    // The same without protective MBR: the damaged header still shows that
    // there was a GPT.
    image.write(0, &[0; 512]);
    assert_eq!(
        read(&image, SectorSize::Bytes512),
        Err(PartitionError::NoUsableGpt)
    );
}

#[test]
fn fails_when_a_protective_mbr_has_no_gpt() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(&mut image, &[mbr_entry(0xEE, 1, 4095)]);
    assert_eq!(
        read(&image, SectorSize::Bytes512),
        Err(PartitionError::NoUsableGpt)
    );
}

/// Damages the primary header with `change` and a valid checksum, and checks
/// that the problem is reported and the backup is used.
fn assert_primary_header_problem(change: impl FnOnce(&mut [u8]), expected: HeaderProblem) {
    let mut image = disk().build();
    edit_header(&mut image, SECTOR, 1, true, change);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Backup, "{expected:?}");
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::GptHeader {
            copy: GptCopy::Primary,
            problem: expected,
        }],
        "{expected:?}"
    );
    assert_eq!(layout(&table), DISK_LAYOUT, "{expected:?}");
}

#[test]
fn validates_the_header_size() {
    for size in [0, 91, 513, u32::MAX] {
        assert_primary_header_problem(
            |header| put_u32(header, field::HEADER_LEN, size),
            HeaderProblem::InvalidSize,
        );
    }
}

#[test]
fn accepts_headers_up_to_the_sector_size() {
    let mut image = disk().build();
    edit_header(&mut image, SECTOR, 1, true, |header| {
        put_u32(header, field::HEADER_LEN, 512);
    });
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Primary);
    assert_eq!(table.inconsistencies(), []);
}

#[test]
fn validates_the_signature_and_location() {
    assert_primary_header_problem(|header| header[7] = b'X', HeaderProblem::NoSignature);
    assert_primary_header_problem(
        |header| put_u64(header, field::MY_LBA, 2),
        HeaderProblem::WrongLocation,
    );
}

#[test]
fn validates_the_entry_size() {
    for entry_len in [0, 64, 100, 127, 129, 192, 384] {
        assert_primary_header_problem(
            |header| put_u32(header, field::ENTRY_LEN, entry_len),
            HeaderProblem::InvalidEntrySize,
        );
    }
}

#[test]
fn limits_the_size_of_the_entry_array() {
    let too_many = u32::try_from(MAX_GPT_ENTRY_ARRAY_BYTES / 128).unwrap() + 1;
    for (count, entry_len) in [(too_many, 128), (u32::MAX, 128), (2, 1 << 31)] {
        assert_primary_header_problem(
            |header| {
                put_u32(header, field::ENTRY_COUNT, count);
                put_u32(header, field::ENTRY_LEN, entry_len);
            },
            HeaderProblem::EntryArrayTooLarge,
        );
    }
}

#[test]
fn reads_an_entry_array_of_the_maximum_size() {
    let mut large = Gpt::new(SECTOR, 8192);
    large.entry_count = u32::try_from(MAX_GPT_ENTRY_ARRAY_BYTES / 128).unwrap();
    let first = large.first_usable_lba();
    let last = large.last_usable_lba();
    let large = large.with_entry(8191, gpt_entry(1, first, last, "FAKE-LAST-ENTRY"));
    let table = read(&large.build(), SectorSize::Bytes512).unwrap();
    assert_eq!(table.inconsistencies(), []);
    assert_eq!(layout(&table), [(8192, first, last)]);
}

#[test]
fn reads_larger_entries() {
    let mut wide = Gpt::new(SECTOR, 4096)
        .with_entry(0, gpt_entry(1, 34, 1000, "FAKE-ONE"))
        .with_entry(3, gpt_entry(4, 1001, 2000, "FAKE-FOUR"));
    wide.entry_len = 256;
    wide.entry_count = 64;
    let table = read(&wide.build(), SectorSize::Bytes512).unwrap();
    assert_eq!(table.inconsistencies(), []);
    assert_eq!(layout(&table), [(1, 34, 1000), (4, 1001, 2000)]);
    assert_eq!(gpt(&table.partitions()[1]).name(), "FAKE-FOUR");
}

#[test]
fn reads_an_empty_entry_array() {
    let mut empty = Gpt::new(SECTOR, 64);
    empty.entry_count = 0;
    let table = read(&empty.build(), SectorSize::Bytes512).unwrap();
    assert_eq!(table.inconsistencies(), []);
    assert_eq!(table.partitions(), []);
}

#[test]
fn validates_the_layout() {
    let cases: [(usize, u64); 9] = [
        // The usable area is empty, or includes the MBR or the header.
        (field::FIRST_USABLE_LBA, 4063),
        (field::FIRST_USABLE_LBA, 0),
        (field::FIRST_USABLE_LBA, 1),
        // The entry array includes the MBR or the header, overlaps the
        // usable area, or cannot be represented.
        (field::ENTRIES_LBA, 0),
        (field::ENTRIES_LBA, 1),
        (field::ENTRIES_LBA, 100),
        (field::ENTRIES_LBA, u64::MAX),
        // The header points to itself or to the MBR as the other copy.
        (field::ALTERNATE_LBA, 1),
        (field::ALTERNATE_LBA, 0),
    ];
    for (at, value) in cases {
        assert_primary_header_problem(
            |header| put_u64(header, at, value),
            HeaderProblem::InvalidLayout,
        );
    }
}

#[test]
fn reports_headers_that_differ() {
    let gpt = disk();
    for (at, value) in [(field::DISK_GUID, 7), (field::ALTERNATE_LBA, 2)] {
        let mut image = gpt.build();
        edit_header(&mut image, SECTOR, gpt.last_lba(), true, |header| {
            put_u64(header, at, value);
        });
        let table = read(&image, SectorSize::Bytes512).unwrap();
        assert_eq!(gpt_disk(&table).header(), GptCopy::Primary);
        assert_eq!(table.inconsistencies(), [Inconsistency::GptHeadersDiffer]);
    }
}

#[test]
fn reports_unknown_revisions() {
    let mut image = disk().build();
    edit_header(&mut image, SECTOR, 1, true, |header| {
        put_u32(header, field::REVISION, 0x0002_0000);
    });
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(gpt_disk(&table).header(), GptCopy::Primary);
    assert_eq!(table.inconsistencies(), [Inconsistency::GptUnknownRevision]);
}

#[test]
fn reads_gpt_without_protective_mbr() {
    let mut image = disk().build();
    image.write(0, &[0; 512]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::ProtectiveMbrMissing]
    );
    assert_eq!(layout(&table), DISK_LAYOUT);
}

#[test]
fn reports_hybrid_mbrs() {
    let mut image = disk().build();
    write_mbr(
        &mut image,
        &[mbr_entry(0xEE, 1, 33), mbr_entry(0x07, 1058, 2000)],
    );
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert!(matches!(table.scheme(), Scheme::Gpt(_)));
    assert_eq!(table.inconsistencies(), [Inconsistency::HybridMbr]);
    assert_eq!(layout(&table), DISK_LAYOUT);
}

/// Reads a GPT with the given entries in a disk of 4096 sectors.
fn read_entries(entries: Vec<(u32, GptEntry)>) -> PartitionTable {
    let mut gpt = Gpt::new(SECTOR, 4096);
    gpt.entries = entries;
    read(&gpt.build(), SectorSize::Bytes512).unwrap()
}

#[test]
fn skips_entries_that_end_before_they_start() {
    let table = read_entries(vec![
        (0, gpt_entry(1, 2000, 1000, "FAKE-BACKWARDS")),
        (1, gpt_entry(2, 100, 100, "FAKE-ONE-SECTOR")),
    ]);
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::InvalidEntry { number: 1 }]
    );
    assert_eq!(layout(&table), [(2, 100, 100)]);
}

#[test]
fn skips_entries_whose_byte_range_cannot_be_represented() {
    let table = read_entries(vec![
        (0, gpt_entry(1, u64::MAX / 2, u64::MAX / 2, "FAKE-FAR")),
        (1, gpt_entry(2, 0, u64::MAX, "FAKE-HUGE")),
    ]);
    assert_eq!(
        table.inconsistencies(),
        [
            Inconsistency::InvalidEntry { number: 1 },
            Inconsistency::InvalidEntry { number: 2 },
        ]
    );
    assert_eq!(table.partitions(), []);
}

#[test]
fn reports_entries_outside_the_usable_area() {
    let table = read_entries(vec![
        (0, gpt_entry(1, 10, 100, "FAKE-EARLY")),
        (1, gpt_entry(2, 4000, 4094, "FAKE-LATE")),
        (2, gpt_entry(3, 5000, 6000, "FAKE-OUTSIDE")),
    ]);
    assert_eq!(
        table.inconsistencies(),
        [
            Inconsistency::OutsideUsableArea { number: 1 },
            Inconsistency::OutsideUsableArea { number: 2 },
            Inconsistency::OutsideUsableArea { number: 3 },
            Inconsistency::OutsideSource { number: 3 },
        ]
    );
    assert_eq!(table.partitions().len(), 3);
}

#[test]
fn reports_overlapping_entries() {
    let table = read_entries(vec![
        (0, gpt_entry(1, 100, 1000, "FAKE-WIDE")),
        (1, gpt_entry(2, 200, 300, "FAKE-INSIDE")),
        (2, gpt_entry(3, 1000, 1100, "FAKE-TOUCHING")),
        (3, gpt_entry(4, 1101, 1200, "FAKE-AFTER")),
    ]);
    assert_eq!(
        table.inconsistencies(),
        [
            Inconsistency::Overlap {
                first: 1,
                second: 2
            },
            Inconsistency::Overlap {
                first: 1,
                second: 3
            },
        ]
    );
}

#[test]
fn reports_each_overlapping_partition_once() {
    // Many partitions on the same sectors give one report per partition,
    // not one per pair.
    let entries = (0..100)
        .map(|index| (index, gpt_entry(1, 100, 200, "FAKE-SAME")))
        .collect();
    let table = read_entries(entries);
    assert_eq!(table.partitions().len(), 100);
    assert_eq!(table.inconsistencies().len(), 99);
}

#[test]
fn decodes_partition_names() {
    let mut control = gpt_entry(1, 100, 200, "");
    control.name = "FAKE\u{7}/../x".encode_utf16().collect();
    let mut invalid = gpt_entry(2, 201, 300, "");
    invalid.name = vec![u16::from(b'A'), 0xD800, u16::from(b'B')];
    let mut full = gpt_entry(3, 301, 400, "");
    full.name = vec![u16::from(b'F'); 36];
    let mut after_nul = gpt_entry(4, 401, 500, "");
    after_nul.name = vec![u16::from(b'A'), 0, u16::from(b'B')];

    let table = read_entries(vec![(0, control), (1, invalid), (2, full), (3, after_nul)]);
    let names: Vec<String> = table.partitions().iter().map(|p| gpt(p).name()).collect();
    // Names are returned as they are; callers sanitize them.
    assert_eq!(names[0], "FAKE\u{7}/../x");
    assert_eq!(names[1], "A\u{FFFD}B");
    assert_eq!(names[2], "F".repeat(36));
    assert_eq!(names[3], "A");
    assert_eq!(
        gpt(&table.partitions()[1]).name_utf16(),
        [0x41, 0xD800, 0x42]
    );
}
