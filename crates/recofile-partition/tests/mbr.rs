// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for MBR partition tables, including extended partitions, on
//! synthetic in-memory images.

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
    FAKE_DISK_SIGNATURE, Gpt, Image, MbrEntry, gpt_entry, mbr_entry, write_ebr, write_mbr,
};
use recofile_core::MemorySource;
use recofile_partition::{
    Inconsistency, MAX_EXTENDED_RECORDS, MbrPartition, MbrRole, Partition, PartitionError,
    PartitionKind, PartitionTable, Scheme, SectorSize,
};

const SECTOR: u64 = 512;
const LINUX: u8 = 0x83;
const NTFS: u8 = 0x07;
const EXTENDED_LBA: u8 = 0x0F;
const EXTENDED_CHS: u8 = 0x05;
const UNUSED: MbrEntry = MbrEntry {
    boot_indicator: 0,
    type_code: 0,
    start: 0,
    count: 0,
};

/// Reads the partition table of a small image through `MemorySource`.
fn read(image: &Image, sector_size: SectorSize) -> Result<PartitionTable, PartitionError> {
    PartitionTable::read(&MemorySource::new(image.to_bytes()), sector_size)
}

fn mbr(partition: &Partition) -> &MbrPartition {
    match partition.kind() {
        PartitionKind::Mbr(mbr) => mbr,
        other => panic!("not an MBR partition: {other:?}"),
    }
}

/// Number, first and last sector, and role of each partition.
fn layout(table: &PartitionTable) -> Vec<(u32, u64, u64, MbrRole)> {
    table
        .partitions()
        .iter()
        .map(|p| (p.number(), p.first_lba(), p.last_lba(), mbr(p).role()))
        .collect()
}

#[test]
fn reads_primary_partitions() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(
        &mut image,
        &[
            MbrEntry {
                boot_indicator: 0x80,
                type_code: NTFS,
                start: 2048,
                count: 1024,
            },
            mbr_entry(LINUX, 3072, 1024),
        ],
    );

    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(table.sector_size(), SectorSize::Bytes512);
    let Scheme::Mbr(disk) = table.scheme() else {
        panic!("expected an MBR");
    };
    assert_eq!(disk.disk_signature(), FAKE_DISK_SIGNATURE);
    assert_eq!(table.inconsistencies(), []);

    let partitions = table.partitions();
    assert_eq!(partitions.len(), 2);
    let first = &partitions[0];
    assert_eq!(first.number(), 1);
    assert_eq!(first.first_lba(), 2048);
    assert_eq!(first.last_lba(), 3071);
    assert_eq!(first.sector_count(), 1024);
    assert_eq!(first.byte_offset(), 2048 * SECTOR);
    assert_eq!(first.byte_len(), 1024 * SECTOR);
    assert_eq!(mbr(first).type_code(), NTFS);
    assert!(mbr(first).is_bootable());
    assert_eq!(mbr(first).role(), MbrRole::Primary);

    let second = &partitions[1];
    assert_eq!(second.number(), 2);
    assert_eq!(second.first_lba(), 3072);
    assert_eq!(second.last_lba(), 4095);
    assert_eq!(mbr(second).type_code(), LINUX);
    assert!(!mbr(second).is_bootable());
}

#[test]
fn primary_partitions_keep_the_number_of_their_entry() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(
        &mut image,
        &[
            UNUSED,
            mbr_entry(LINUX, 2048, 100),
            UNUSED,
            mbr_entry(NTFS, 3000, 100),
        ],
    );
    let table = read(&image, SectorSize::Bytes512).unwrap();
    let numbers: Vec<u32> = table.partitions().iter().map(Partition::number).collect();
    assert_eq!(numbers, [2, 4]);
}

#[test]
fn entries_with_type_zero_or_no_sectors_are_unused() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(
        &mut image,
        &[mbr_entry(0, 2048, 100), mbr_entry(LINUX, 3000, 0)],
    );
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(table.partitions(), []);
    assert_eq!(table.inconsistencies(), []);
}

#[test]
fn an_mbr_without_partitions_is_an_empty_table() {
    let mut image = Image::new(64 * SECTOR);
    write_mbr(&mut image, &[]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert!(matches!(table.scheme(), Scheme::Mbr(_)));
    assert_eq!(table.partitions(), []);
    assert_eq!(table.inconsistencies(), []);
}

/// An image with a primary partition and an extended partition with three
/// logical partitions in a chain of three extended boot records.
fn image_with_logical_partitions() -> Image {
    let mut image = Image::new(8192 * SECTOR);
    write_mbr(
        &mut image,
        &[
            mbr_entry(LINUX, 4096, 4096),
            mbr_entry(EXTENDED_LBA, 2048, 2048),
        ],
    );
    // Logical partitions start relative to their EBR, links relative to the
    // extended partition.
    write_ebr(
        &mut image,
        SECTOR,
        2048,
        &[mbr_entry(LINUX, 63, 100), mbr_entry(EXTENDED_CHS, 512, 300)],
    );
    write_ebr(
        &mut image,
        SECTOR,
        2560,
        &[mbr_entry(NTFS, 1, 200), mbr_entry(EXTENDED_CHS, 1024, 600)],
    );
    write_ebr(&mut image, SECTOR, 3072, &[mbr_entry(LINUX, 2, 500)]);
    image
}

#[test]
fn reads_logical_partitions_in_an_extended_partition() {
    let table = read(&image_with_logical_partitions(), SectorSize::Bytes512).unwrap();
    assert_eq!(table.inconsistencies(), []);
    assert_eq!(
        layout(&table),
        [
            (1, 4096, 8191, MbrRole::Primary),
            (2, 2048, 4095, MbrRole::Extended),
            (5, 2111, 2210, MbrRole::Logical),
            (6, 2561, 2760, MbrRole::Logical),
            (7, 3074, 3573, MbrRole::Logical),
        ]
    );
    let logical = &table.partitions()[3];
    assert_eq!(mbr(logical).type_code(), NTFS);
    assert_eq!(logical.byte_offset(), 2561 * SECTOR);
    assert_eq!(logical.byte_len(), 200 * SECTOR);
}

#[test]
fn reads_mbr_with_4k_sectors() {
    let sector = 4096;
    let mut image = Image::new(64 * sector);
    write_mbr(
        &mut image,
        &[mbr_entry(LINUX, 1, 15), mbr_entry(EXTENDED_LBA, 16, 48)],
    );
    write_ebr(
        &mut image,
        sector,
        16,
        &[mbr_entry(NTFS, 1, 8), mbr_entry(EXTENDED_LBA, 16, 16)],
    );
    write_ebr(&mut image, sector, 32, &[mbr_entry(LINUX, 1, 8)]);

    let table = read(&image, SectorSize::Bytes4096).unwrap();
    assert_eq!(table.sector_size(), SectorSize::Bytes4096);
    assert_eq!(table.inconsistencies(), []);
    assert_eq!(
        layout(&table),
        [
            (1, 1, 15, MbrRole::Primary),
            (2, 16, 63, MbrRole::Extended),
            (5, 17, 24, MbrRole::Logical),
            (6, 33, 40, MbrRole::Logical),
        ]
    );
    let first = &table.partitions()[0];
    assert_eq!(first.byte_offset(), 4096);
    assert_eq!(first.byte_len(), 15 * 4096);
    let last = &table.partitions()[3];
    assert_eq!(last.byte_offset(), 33 * 4096);
}

#[test]
fn reads_mbr_partitions_beyond_2_tib_with_4k_sectors() {
    // 32-bit sector numbers reach 16 TiB with 4 KiB sectors.
    let sector = 4096;
    let mut image = Image::new((1 << 32) * sector);
    write_mbr(
        &mut image,
        &[
            mbr_entry(LINUX, 256, 0xEFFF_FF00),
            mbr_entry(NTFS, 0xF000_0000, 0x0FFF_FFFF),
        ],
    );
    let table = PartitionTable::read(&image, SectorSize::Bytes4096).unwrap();
    assert_eq!(table.inconsistencies(), []);
    let last = &table.partitions()[1];
    assert_eq!(last.first_lba(), 0xF000_0000);
    assert_eq!(last.last_lba(), 0xFFFF_FFFE);
    assert_eq!(last.byte_offset(), 0xF000_0000 * 4096);
    assert!(last.byte_offset() > 2 << 40);
    assert_eq!(last.byte_len(), 0x0FFF_FFFF * 4096);
}

#[test]
fn largest_mbr_values_do_not_overflow() {
    let mut image = Image::new(64 * SECTOR);
    write_mbr(&mut image, &[mbr_entry(LINUX, u32::MAX, u32::MAX)]);
    for sector_size in [SectorSize::Bytes512, SectorSize::Bytes4096] {
        let table = read(&image, sector_size).unwrap();
        let partition = &table.partitions()[0];
        assert_eq!(partition.first_lba(), u64::from(u32::MAX));
        assert_eq!(partition.last_lba(), 2 * u64::from(u32::MAX) - 1);
        assert_eq!(
            table.inconsistencies(),
            [Inconsistency::OutsideSource { number: 1 }]
        );
    }
}

#[test]
fn stops_at_loops_in_the_extended_chain() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(&mut image, &[mbr_entry(EXTENDED_LBA, 2048, 2048)]);
    write_ebr(
        &mut image,
        SECTOR,
        2048,
        &[mbr_entry(LINUX, 1, 10), mbr_entry(EXTENDED_LBA, 512, 100)],
    );
    // The second record links back to the first one.
    write_ebr(
        &mut image,
        SECTOR,
        2560,
        &[mbr_entry(LINUX, 1, 10), mbr_entry(EXTENDED_LBA, 0, 100)],
    );
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(table.inconsistencies(), [Inconsistency::ExtendedChainLoop]);
    assert_eq!(
        layout(&table),
        [
            (1, 2048, 4095, MbrRole::Extended),
            (5, 2049, 2058, MbrRole::Logical),
            (6, 2561, 2570, MbrRole::Logical),
        ]
    );
}

#[test]
fn stops_at_a_record_that_links_to_itself() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(&mut image, &[mbr_entry(EXTENDED_LBA, 2048, 2048)]);
    write_ebr(
        &mut image,
        SECTOR,
        2048,
        &[mbr_entry(LINUX, 1, 10), mbr_entry(EXTENDED_LBA, 0, 2048)],
    );
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(table.inconsistencies(), [Inconsistency::ExtendedChainLoop]);
    assert_eq!(table.partitions().len(), 2);
}

#[test]
fn limits_the_length_of_the_extended_chain() {
    let records = u64::try_from(MAX_EXTENDED_RECORDS).unwrap() + 5;
    let extended_sectors = 2 * records;
    let mut image = Image::new((2048 + extended_sectors) * SECTOR);
    write_mbr(
        &mut image,
        &[mbr_entry(
            EXTENDED_LBA,
            2048,
            u32::try_from(extended_sectors).unwrap(),
        )],
    );
    // Each record describes one logical partition of one sector and links
    // to the next record two sectors further.
    for record in 0..records {
        let next = u32::try_from(2 * (record + 1)).unwrap();
        write_ebr(
            &mut image,
            SECTOR,
            2048 + 2 * record,
            &[mbr_entry(LINUX, 1, 1), mbr_entry(EXTENDED_LBA, next, 2)],
        );
    }
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::ExtendedChainTooLong]
    );
    let logical = table
        .partitions()
        .iter()
        .filter(|p| mbr(p).role() == MbrRole::Logical)
        .count();
    assert_eq!(logical, MAX_EXTENDED_RECORDS);
}

#[test]
fn reports_records_outside_the_extended_partition() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(&mut image, &[mbr_entry(EXTENDED_LBA, 2048, 100)]);
    write_ebr(
        &mut image,
        SECTOR,
        2048,
        &[mbr_entry(LINUX, 1, 10), mbr_entry(EXTENDED_LBA, 100, 10)],
    );
    // A valid record behind the end of the extended partition is not read.
    write_ebr(&mut image, SECTOR, 2148, &[mbr_entry(LINUX, 1, 10)]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::InvalidExtendedRecord]
    );
    assert_eq!(table.partitions().len(), 2);
}

#[test]
fn reports_records_without_boot_signature() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(&mut image, &[mbr_entry(EXTENDED_LBA, 2048, 100)]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::InvalidExtendedRecord]
    );
    assert_eq!(layout(&table), [(1, 2048, 2147, MbrRole::Extended)]);
}

#[test]
fn reports_extended_partitions_outside_the_source() {
    let mut image = Image::new(1024 * SECTOR);
    write_mbr(
        &mut image,
        &[mbr_entry(LINUX, 1, 100), mbr_entry(EXTENDED_LBA, 2048, 100)],
    );
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(
        table.inconsistencies(),
        [
            Inconsistency::OutsideSource { number: 2 },
            Inconsistency::InvalidExtendedRecord,
        ]
    );
}

#[test]
fn reports_partitions_past_the_end_of_the_source() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(
        &mut image,
        &[mbr_entry(LINUX, 2048, 2048), mbr_entry(LINUX, 4096, 10)],
    );
    let complete = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(
        complete.inconsistencies(),
        [Inconsistency::OutsideSource { number: 2 }]
    );

    // The same table in a truncated image.
    let truncated = read(&image.with_len(3000 * SECTOR), SectorSize::Bytes512).unwrap();
    assert_eq!(
        truncated.inconsistencies(),
        [
            Inconsistency::OutsideSource { number: 1 },
            Inconsistency::OutsideSource { number: 2 },
        ]
    );
    // The partitions are still listed.
    assert_eq!(truncated.partitions().len(), 2);
}

#[test]
fn reports_partitions_in_sector_zero() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(
        &mut image,
        &[mbr_entry(LINUX, 0, 100), mbr_entry(EXTENDED_LBA, 0, 4096)],
    );
    let table = read(&image, SectorSize::Bytes512).unwrap();
    // The chain of the extended partition is not followed: its first record
    // would be the MBR itself.
    assert_eq!(
        layout(&table),
        [
            (1, 0, 99, MbrRole::Primary),
            (2, 0, 4095, MbrRole::Extended),
        ]
    );
    assert_eq!(
        table.inconsistencies(),
        [
            Inconsistency::OutsideUsableArea { number: 1 },
            Inconsistency::OutsideUsableArea { number: 2 },
            Inconsistency::Overlap {
                first: 1,
                second: 2
            },
        ]
    );
}

#[test]
fn reports_logical_partitions_outside_their_extended_partition() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(&mut image, &[mbr_entry(EXTENDED_LBA, 2048, 100)]);
    write_ebr(
        &mut image,
        SECTOR,
        2048,
        &[
            // Overlaps the record itself.
            mbr_entry(LINUX, 0, 10),
            // Ends after the extended partition.
            mbr_entry(LINUX, 50, 51),
        ],
    );
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(
        table.inconsistencies(),
        [
            Inconsistency::OutsideUsableArea { number: 5 },
            Inconsistency::OutsideUsableArea { number: 6 },
        ]
    );
}

#[test]
fn reports_overlapping_partitions() {
    let mut image = Image::new(8192 * SECTOR);
    write_mbr(
        &mut image,
        &[
            mbr_entry(LINUX, 1000, 1000),
            mbr_entry(NTFS, 1500, 100),
            mbr_entry(EXTENDED_LBA, 1900, 2000),
        ],
    );
    write_ebr(
        &mut image,
        SECTOR,
        1900,
        &[mbr_entry(LINUX, 1, 100), mbr_entry(EXTENDED_LBA, 50, 100)],
    );
    write_ebr(&mut image, SECTOR, 1950, &[mbr_entry(LINUX, 1, 10)]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    // Logical partitions inside their extended partition are no overlap.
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
            Inconsistency::Overlap {
                first: 5,
                second: 6
            },
        ]
    );
}

#[test]
fn follows_all_extended_partitions() {
    let mut image = Image::new(8192 * SECTOR);
    write_mbr(
        &mut image,
        &[
            mbr_entry(EXTENDED_LBA, 2048, 1024),
            mbr_entry(EXTENDED_CHS, 4096, 1024),
        ],
    );
    write_ebr(&mut image, SECTOR, 2048, &[mbr_entry(LINUX, 1, 10)]);
    write_ebr(&mut image, SECTOR, 4096, &[mbr_entry(NTFS, 1, 10)]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::MultipleExtendedPartitions]
    );
    assert_eq!(
        layout(&table),
        [
            (1, 2048, 3071, MbrRole::Extended),
            (2, 4096, 5119, MbrRole::Extended),
            (5, 2049, 2058, MbrRole::Logical),
            (6, 4097, 4106, MbrRole::Logical),
        ]
    );
}

#[test]
fn follows_only_the_first_link_of_a_record() {
    let mut image = Image::new(4096 * SECTOR);
    write_mbr(&mut image, &[mbr_entry(EXTENDED_LBA, 2048, 1024)]);
    write_ebr(
        &mut image,
        SECTOR,
        2048,
        &[
            mbr_entry(LINUX, 1, 10),
            mbr_entry(EXTENDED_LBA, 100, 10),
            mbr_entry(EXTENDED_LBA, 200, 10),
        ],
    );
    write_ebr(&mut image, SECTOR, 2148, &[mbr_entry(LINUX, 1, 5)]);
    write_ebr(&mut image, SECTOR, 2248, &[mbr_entry(LINUX, 1, 5)]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert_eq!(
        table.inconsistencies(),
        [Inconsistency::MultipleExtendedLinks]
    );
    assert_eq!(
        layout(&table),
        [
            (1, 2048, 3071, MbrRole::Extended),
            (5, 2049, 2058, MbrRole::Logical),
            (6, 2149, 2153, MbrRole::Logical),
        ]
    );
}

#[test]
fn a_boot_sector_without_partition_table_is_not_an_mbr() {
    // Like the boot sector of a file system: boot signature, but the bytes
    // where partition entries would be hold no valid boot indicators.
    let mut sector = vec![0x90_u8; 512];
    sector[510] = 0x55;
    sector[511] = 0xAA;
    let mut image = Image::new(64 * SECTOR);
    image.write(0, &sector);
    assert_eq!(
        read(&image, SectorSize::Bytes512),
        Err(PartitionError::NotFound)
    );

    // A single invalid boot indicator is enough.
    let mut image = Image::new(64 * SECTOR);
    write_mbr(
        &mut image,
        &[MbrEntry {
            boot_indicator: 0x01,
            type_code: LINUX,
            start: 1,
            count: 10,
        }],
    );
    assert_eq!(
        read(&image, SectorSize::Bytes512),
        Err(PartitionError::NotFound)
    );
}

#[test]
fn sources_without_partition_table() {
    for len in [0, 1, 100, 511, 512, 4096, 64 * SECTOR] {
        let image = Image::new(len);
        for sector_size in [SectorSize::Bytes512, SectorSize::Bytes4096] {
            assert_eq!(
                read(&image, sector_size),
                Err(PartitionError::NotFound),
                "length {len}"
            );
        }
    }
    // The boot signature alone, in a source shorter than an MBR.
    let mut image = vec![0_u8; 511];
    image[510] = 0x55;
    assert_eq!(
        PartitionTable::read(&MemorySource::new(image), SectorSize::Bytes512),
        Err(PartitionError::NotFound)
    );
}

#[test]
fn reports_a_gpt_left_over_behind_an_mbr() {
    let gpt = Gpt::new(SECTOR, 4096).with_entry(0, gpt_entry(1, 34, 1000, "FAKE-OLD"));
    let mut image = gpt.build();
    write_mbr(&mut image, &[mbr_entry(LINUX, 2048, 2048)]);
    let table = read(&image, SectorSize::Bytes512).unwrap();
    assert!(matches!(table.scheme(), Scheme::Mbr(_)));
    assert_eq!(table.inconsistencies(), [Inconsistency::GptIgnored]);
    assert_eq!(layout(&table), [(1, 2048, 4095, MbrRole::Primary)]);
}
