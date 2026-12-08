// SPDX-License-Identifier: GPL-3.0-or-later

//! Robustness, resource, and data-safety tests: truncated and damaged
//! tables, bounded reads, read errors, unchanged sources, and `Debug` output
//! without sensitive data.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "test helpers may panic on failure"
)]

mod common;

use std::cell::Cell;
use std::io::ErrorKind;

use common::{Gpt, Image, edit_header, field, gpt_entry, mbr_entry, put_u32, write_ebr, write_mbr};
use recofile_core::{MemorySource, ReadOnlySource, SourceError};
use recofile_partition::{MAX_EXTENDED_RECORDS, PartitionError, PartitionTable, SectorSize};

const SECTOR: u64 = 512;
const SIZES: [SectorSize; 2] = [SectorSize::Bytes512, SectorSize::Bytes4096];

/// A small GPT disk: 64 sectors, 4 entries in one sector.
fn small_gpt() -> Gpt {
    let mut gpt = Gpt::new(SECTOR, 64)
        .with_entry(0, gpt_entry(1, 3, 20, "FAKE-ONE"))
        .with_entry(2, gpt_entry(3, 21, 61, "FAKE-THREE"));
    gpt.entry_count = 4;
    gpt
}

/// A small MBR disk with a primary partition and two logical partitions.
fn small_mbr() -> Image {
    let mut image = Image::new(64 * SECTOR);
    write_mbr(
        &mut image,
        &[mbr_entry(0x83, 1, 15), mbr_entry(0x0F, 16, 48)],
    );
    write_ebr(
        &mut image,
        SECTOR,
        16,
        &[mbr_entry(0x83, 1, 8), mbr_entry(0x05, 16, 16)],
    );
    write_ebr(&mut image, SECTOR, 32, &[mbr_entry(0x07, 1, 8)]);
    image
}

/// Reads `bytes` with every sector size and with sector size detection;
/// the result does not matter, only that it returns.
fn read_all_ways(bytes: &[u8]) {
    let source = MemorySource::new(bytes);
    for sector_size in SIZES {
        let _ = PartitionTable::read(&source, sector_size);
    }
    let _ = SectorSize::detect(&source);
}

#[test]
fn truncated_tables_fail_safely() {
    for image in [small_gpt().build(), small_mbr()] {
        let bytes = image.to_bytes();
        for len in 0..=bytes.len() {
            read_all_ways(&bytes[..len]);
        }
    }
}

#[test]
fn damaged_bytes_fail_safely() {
    let gpt = small_gpt();
    let gpt_bytes = gpt.build().to_bytes();
    let mbr_bytes = small_mbr().to_bytes();
    let last = usize::try_from(gpt.last_lba() * SECTOR).unwrap();
    // MBR, primary header and entry array, backup entry array and header.
    let gpt_ranges = [0..3 * 512, last - 512..last + 512];
    // MBR and both extended boot records.
    let mbr_ranges = [0..512, 16 * 512..17 * 512, 32 * 512..33 * 512];

    for (bytes, ranges) in [(gpt_bytes, &gpt_ranges[..]), (mbr_bytes, &mbr_ranges[..])] {
        let mut bytes = bytes;
        for range in ranges {
            for index in range.clone() {
                let original = bytes[index];
                for value in [0x00, 0xFF, original ^ 0x01, original ^ 0x80] {
                    bytes[index] = value;
                    read_all_ways(&bytes);
                }
                bytes[index] = original;
            }
        }
    }
}

#[test]
fn hostile_header_values_fail_safely() {
    let gpt = small_gpt();
    let values: [u64; 6] = [0, 1, 2, u64::from(u32::MAX), u64::MAX / 512, u64::MAX];
    let fields = [
        field::MY_LBA,
        field::ALTERNATE_LBA,
        field::FIRST_USABLE_LBA,
        field::LAST_USABLE_LBA,
        field::ENTRIES_LBA,
    ];
    for at in fields {
        for value in values {
            for lba in [1, gpt.last_lba()] {
                let mut image = gpt.build();
                edit_header(&mut image, SECTOR, lba, true, |header| {
                    header[at..at + 8].copy_from_slice(&value.to_le_bytes());
                });
                read_all_ways(&image.to_bytes());
            }
        }
    }
}

/// A source that counts the bytes requested from it.
struct Counting<S> {
    inner: S,
    reads: Cell<u64>,
    bytes: Cell<u64>,
    largest: Cell<usize>,
}

impl<S> Counting<S> {
    fn new(inner: S) -> Self {
        Self {
            inner,
            reads: Cell::new(0),
            bytes: Cell::new(0),
            largest: Cell::new(0),
        }
    }
}

impl<S: ReadOnlySource> ReadOnlySource for Counting<S> {
    fn len(&self) -> u64 {
        self.inner.len()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, SourceError> {
        self.reads.set(self.reads.get() + 1);
        self.bytes
            .set(self.bytes.get() + u64::try_from(buf.len()).unwrap());
        self.largest.set(self.largest.get().max(buf.len()));
        self.inner.read_at(offset, buf)
    }
}

#[test]
fn huge_entry_arrays_are_not_read() {
    let gpt = small_gpt();
    let mut image = gpt.build();
    for lba in [1, gpt.last_lba()] {
        edit_header(&mut image, SECTOR, lba, true, |header| {
            put_u32(header, field::ENTRY_COUNT, u32::MAX);
        });
    }
    let source = Counting::new(MemorySource::new(image.to_bytes()));
    assert_eq!(
        PartitionTable::read(&source, SectorSize::Bytes512),
        Err(PartitionError::NoUsableGpt)
    );
    // The MBR and the two headers, nothing else.
    assert_eq!(source.reads.get(), 3);
    assert_eq!(source.largest.get(), 512);
}

#[test]
fn reads_of_large_disks_are_bounded() {
    // A 3 TiB disk: only the table itself is read.
    let gpt =
        Gpt::new(SECTOR, 3 * (1 << 40) / SECTOR).with_entry(0, gpt_entry(1, 34, 1000, "FAKE"));
    let source = Counting::new(gpt.build());
    PartitionTable::read(&source, SectorSize::Bytes512).unwrap();
    // MBR, two headers, two entry arrays of 16 KiB.
    assert_eq!(source.reads.get(), 5);
    assert_eq!(source.bytes.get(), 3 * 512 + 2 * 16_384);
}

#[test]
fn long_extended_chains_are_bounded() {
    // A chain that would go on far beyond the limit.
    let records: u64 = 10_000;
    let mut image = Image::new((1 + 2 * records) * SECTOR);
    write_mbr(
        &mut image,
        &[mbr_entry(0x0F, 1, u32::try_from(2 * records).unwrap())],
    );
    for record in 0..records {
        let next = u32::try_from(2 * (record + 1)).unwrap();
        write_ebr(
            &mut image,
            SECTOR,
            1 + 2 * record,
            &[mbr_entry(0x83, 1, 1), mbr_entry(0x05, next, 2)],
        );
    }
    let source = Counting::new(image);
    let table = PartitionTable::read(&source, SectorSize::Bytes512).unwrap();
    let limit = u64::try_from(MAX_EXTENDED_RECORDS).unwrap();
    // The MBR, the records up to the limit, and the check for a GPT header
    // in sector 1 and in the last sector.
    assert_eq!(source.reads.get(), 1 + limit + 2);
    assert_eq!(table.partitions().len(), 1 + MAX_EXTENDED_RECORDS);
}

/// A source whose reads fail after `ok_reads` successful reads.
struct FailingAfter<S> {
    inner: S,
    ok_reads: Cell<u32>,
}

impl<S: ReadOnlySource> ReadOnlySource for FailingAfter<S> {
    fn len(&self) -> u64 {
        self.inner.len()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, SourceError> {
        match self.ok_reads.get().checked_sub(1) {
            Some(left) => {
                self.ok_reads.set(left);
                self.inner.read_at(offset, buf)
            }
            None => Err(SourceError::Io(ErrorKind::Other)),
        }
    }
}

#[test]
fn read_errors_are_returned_not_ignored() {
    let io_error = Err(PartitionError::Read(SourceError::Io(ErrorKind::Other)));
    for image in [small_gpt().build(), small_mbr()] {
        let bytes = image.to_bytes();
        // Count the reads of an undisturbed run.
        let counting = Counting::new(MemorySource::new(bytes.as_slice()));
        PartitionTable::read(&counting, SectorSize::Bytes512).unwrap();
        let reads = u32::try_from(counting.reads.get()).unwrap();

        // Every read that fails makes the whole read fail.
        for ok_reads in 0..reads {
            let failing = FailingAfter {
                inner: MemorySource::new(bytes.as_slice()),
                ok_reads: Cell::new(ok_reads),
            };
            assert_eq!(
                PartitionTable::read(&failing, SectorSize::Bytes512),
                io_error,
                "after {ok_reads} reads"
            );
        }
        let failing = FailingAfter {
            inner: MemorySource::new(bytes.as_slice()),
            ok_reads: Cell::new(0),
        };
        assert_eq!(
            SectorSize::detect(&failing),
            Err(PartitionError::Read(SourceError::Io(ErrorKind::Other)))
        );
    }
}

#[test]
fn the_source_is_unchanged() {
    for image in [small_gpt().build(), small_mbr()] {
        let bytes = image.to_bytes();
        let before = bytes.clone();
        let source = MemorySource::new(bytes.as_slice());
        PartitionTable::read(&source, SectorSize::Bytes512).unwrap();
        SectorSize::detect(&source).unwrap();
        assert_eq!(bytes, before);
    }
}

#[test]
fn debug_output_does_not_contain_the_layout_or_names() {
    // Distinctive values that must not show up.
    let first_lba = 1_234_567;
    let gpt = Gpt::new(SECTOR, 2_000_000)
        .with_entry(0, gpt_entry(0x5A, first_lba, 1_765_432, "FAKE-SECRET-NAME"));
    let table = PartitionTable::read(&gpt.build(), SectorSize::Bytes512).unwrap();
    let debug = format!("{table:?} {:?} {:?}", table.scheme(), table.partitions());
    for hidden in [
        "1234567",
        "1765432",
        "632098304",
        "FAKE",
        "SECRET",
        "70, 65",
    ] {
        assert!(!debug.contains(hidden), "{hidden} in {debug}");
    }
    assert_eq!(
        format!("{table:?}"),
        "PartitionTable { sector_size: Bytes512, scheme: Gpt(GptDisk { header: Primary, .. }), \
         partitions: 1, inconsistencies: [] }"
    );
    assert_eq!(
        format!("{:?}", table.partitions()[0]),
        "Partition { number: 1, kind: Gpt(GptPartition { .. }), .. }"
    );

    let table = PartitionTable::read(
        &MemorySource::new(small_mbr().to_bytes()),
        SectorSize::Bytes512,
    )
    .unwrap();
    let debug = format!("{table:?} {:?}", table.partitions());
    // The disk signature and partition types do not show up.
    for hidden in ["4199469404", "FA4ED15C", "fa4ed15c", "131", "0x83"] {
        assert!(!debug.contains(hidden), "{hidden} in {debug}");
    }
    assert_eq!(
        format!("{:?}", table.partitions()[2]),
        "Partition { number: 5, kind: Mbr(MbrPartition { role: Logical, .. }), .. }"
    );
}

#[test]
fn error_messages_are_generic() {
    for error in [
        PartitionError::NotFound,
        PartitionError::NoUsableGpt,
        PartitionError::AmbiguousSectorSize,
        PartitionError::Read(SourceError::Io(ErrorKind::NotFound)),
    ] {
        assert!(!error.to_string().is_empty());
    }
    let error = PartitionError::Read(SourceError::OutOfBounds);
    assert!(std::error::Error::source(&error).is_some());
    assert!(std::error::Error::source(&PartitionError::NotFound).is_none());
}
