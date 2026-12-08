// SPDX-License-Identifier: GPL-3.0-or-later

//! Builders for synthetic disk images with MBR and GPT partition tables.
//!
//! Images are built from scratch in memory and hold only obviously fake
//! data. They are sparse: only written regions are stored, so images larger
//! than 2 TiB fit in memory. See `tests/fixtures/README.md` in the
//! repository root.

#![allow(
    dead_code,
    reason = "each test file uses a different part of the helpers"
)]

use recofile_core::{ReadOnlySource, SourceError};

/// Fake disk signature of synthetic MBRs.
pub const FAKE_DISK_SIGNATURE: u32 = 0xFA4E_D15C;
/// Fake disk GUID of synthetic GPTs.
pub const FAKE_DISK_GUID: [u8; 16] = *b"FAKE-DISK-GUID-1";
/// Fake partition type GUID for synthetic GPT entries.
pub const FAKE_TYPE_GUID: [u8; 16] = *b"FAKE-TYPE-GUID-1";

/// A sparse disk image in memory. Unwritten bytes read as zero.
#[derive(Clone)]
pub struct Image {
    len: u64,
    /// Written regions; later regions take precedence.
    regions: Vec<(u64, Vec<u8>)>,
}

impl Image {
    pub fn new(len: u64) -> Self {
        Self {
            len,
            regions: Vec::new(),
        }
    }

    /// Writes `data` at `offset`. The data must lie inside the image.
    pub fn write(&mut self, offset: u64, data: &[u8]) {
        let end = offset.checked_add(u64::try_from(data.len()).unwrap());
        assert!(end.is_some_and(|end| end <= self.len));
        self.regions.push((offset, data.to_vec()));
    }

    /// Reads `len` bytes at `offset`.
    pub fn read(&self, offset: u64, len: usize) -> Vec<u8> {
        let mut buf = vec![0_u8; len];
        self.fill(offset, &mut buf);
        buf
    }

    /// Returns the same image with a different length, as if it was
    /// truncated or enlarged.
    pub fn with_len(&self, len: u64) -> Self {
        let mut image = self.clone();
        image.len = len;
        image
    }

    /// Returns all bytes of a small image.
    pub fn to_bytes(&self) -> Vec<u8> {
        assert!(self.len <= 64 << 20, "image too large for memory");
        self.read(0, usize::try_from(self.len).unwrap())
    }

    /// Fills `buf` with the bytes at `offset`, ignoring the image length.
    fn fill(&self, offset: u64, buf: &mut [u8]) {
        buf.fill(0);
        let end = offset
            .checked_add(u64::try_from(buf.len()).unwrap())
            .unwrap();
        for (start, data) in &self.regions {
            let data_end = start + u64::try_from(data.len()).unwrap();
            let from = offset.max(*start);
            let to = end.min(data_end);
            if from < to {
                let target = index(from - offset)..index(to - offset);
                let source = index(from - start)..index(to - start);
                buf[target].copy_from_slice(&data[source]);
            }
        }
    }
}

impl ReadOnlySource for Image {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, SourceError> {
        if offset >= self.len {
            return Ok(0);
        }
        let available = self.len - offset;
        let count = buf
            .len()
            .min(usize::try_from(available).unwrap_or(usize::MAX));
        self.fill(offset, &mut buf[..count]);
        Ok(count)
    }
}

fn index(value: u64) -> usize {
    usize::try_from(value).unwrap()
}

/// An MBR or EBR partition entry.
#[derive(Clone, Copy)]
pub struct MbrEntry {
    pub boot_indicator: u8,
    pub type_code: u8,
    pub start: u32,
    pub count: u32,
}

/// A non-bootable MBR entry.
pub fn mbr_entry(type_code: u8, start: u32, count: u32) -> MbrEntry {
    MbrEntry {
        boot_indicator: 0,
        type_code,
        start,
        count,
    }
}

/// A 512-byte MBR or EBR with `entries` in its first slots and the boot
/// signature.
pub fn mbr_record(entries: &[MbrEntry]) -> Vec<u8> {
    assert!(entries.len() <= 4);
    let mut record = vec![0_u8; 512];
    for (slot, entry) in entries.iter().enumerate() {
        let at = 446 + 16 * slot;
        record[at] = entry.boot_indicator;
        record[at + 4] = entry.type_code;
        record[at + 8..at + 12].copy_from_slice(&entry.start.to_le_bytes());
        record[at + 12..at + 16].copy_from_slice(&entry.count.to_le_bytes());
    }
    record[510] = 0x55;
    record[511] = 0xAA;
    record
}

/// Writes an MBR with a fake disk signature into sector 0.
pub fn write_mbr(image: &mut Image, entries: &[MbrEntry]) {
    let mut record = mbr_record(entries);
    record[440..444].copy_from_slice(&FAKE_DISK_SIGNATURE.to_le_bytes());
    image.write(0, &record);
}

/// Writes an EBR into sector `lba`.
pub fn write_ebr(image: &mut Image, sector: u64, lba: u64, entries: &[MbrEntry]) {
    image.write(lba * sector, &mbr_record(entries));
}

/// A GPT partition entry.
#[derive(Clone)]
pub struct GptEntry {
    pub type_guid: [u8; 16],
    pub unique_guid: [u8; 16],
    pub first_lba: u64,
    pub last_lba: u64,
    pub attributes: u64,
    pub name: Vec<u16>,
}

/// A GPT entry with a fake type, a unique GUID derived from `seed`, and a
/// fake name.
pub fn gpt_entry(seed: u8, first_lba: u64, last_lba: u64, name: &str) -> GptEntry {
    let mut unique_guid = *b"FAKE-PART-GUID-0";
    unique_guid[15] = seed;
    GptEntry {
        type_guid: FAKE_TYPE_GUID,
        unique_guid,
        first_lba,
        last_lba,
        attributes: 0,
        name: name.encode_utf16().collect(),
    }
}

/// Offsets of GPT header fields, for tests that damage headers.
pub mod field {
    pub const REVISION: usize = 8;
    pub const HEADER_LEN: usize = 12;
    pub const HEADER_CRC: usize = 16;
    pub const MY_LBA: usize = 24;
    pub const ALTERNATE_LBA: usize = 32;
    pub const FIRST_USABLE_LBA: usize = 40;
    pub const LAST_USABLE_LBA: usize = 48;
    pub const DISK_GUID: usize = 56;
    pub const ENTRIES_LBA: usize = 72;
    pub const ENTRY_COUNT: usize = 80;
    pub const ENTRY_LEN: usize = 84;
    pub const ENTRIES_CRC: usize = 88;
}

/// A description of a synthetic GPT disk.
#[derive(Clone)]
pub struct Gpt {
    pub sector: u64,
    pub total_sectors: u64,
    pub entry_count: u32,
    pub entry_len: u32,
    pub entries: Vec<(u32, GptEntry)>,
}

impl Gpt {
    /// A GPT with 128 entries of 128 bytes and no partitions.
    pub fn new(sector: u64, total_sectors: u64) -> Self {
        Self {
            sector,
            total_sectors,
            entry_count: 128,
            entry_len: 128,
            entries: Vec::new(),
        }
    }

    /// Adds `entry` at entry index `index` (partition number `index + 1`).
    pub fn with_entry(mut self, index: u32, entry: GptEntry) -> Self {
        self.entries.push((index, entry));
        self
    }

    pub fn array_len(&self) -> u64 {
        u64::from(self.entry_count) * u64::from(self.entry_len)
    }

    pub fn array_sectors(&self) -> u64 {
        self.array_len().div_ceil(self.sector)
    }

    pub fn last_lba(&self) -> u64 {
        self.total_sectors - 1
    }

    pub fn first_usable_lba(&self) -> u64 {
        2 + self.array_sectors()
    }

    pub fn last_usable_lba(&self) -> u64 {
        self.last_lba() - 1 - self.array_sectors()
    }

    pub fn backup_entries_lba(&self) -> u64 {
        self.last_lba() - self.array_sectors()
    }

    /// The partition entry array.
    pub fn entry_array(&self) -> Vec<u8> {
        let mut array = vec![0_u8; index(self.array_len())];
        let entry_len = index(u64::from(self.entry_len));
        for (entry_index, entry) in &self.entries {
            let at = index(u64::from(*entry_index)) * entry_len;
            let raw = &mut array[at..at + 128];
            raw[0..16].copy_from_slice(&entry.type_guid);
            raw[16..32].copy_from_slice(&entry.unique_guid);
            raw[32..40].copy_from_slice(&entry.first_lba.to_le_bytes());
            raw[40..48].copy_from_slice(&entry.last_lba.to_le_bytes());
            raw[48..56].copy_from_slice(&entry.attributes.to_le_bytes());
            assert!(entry.name.len() <= 36);
            for (unit_index, unit) in entry.name.iter().enumerate() {
                let unit_at = 56 + 2 * unit_index;
                raw[unit_at..unit_at + 2].copy_from_slice(&unit.to_le_bytes());
            }
        }
        array
    }

    /// A header sector with a valid checksum.
    pub fn header(&self, my_lba: u64, alternate_lba: u64, entries_lba: u64) -> Vec<u8> {
        let mut header = vec![0_u8; index(self.sector)];
        header[0..8].copy_from_slice(b"EFI PART");
        put_u32(&mut header, field::REVISION, 0x0001_0000);
        put_u32(&mut header, field::HEADER_LEN, 92);
        put_u64(&mut header, field::MY_LBA, my_lba);
        put_u64(&mut header, field::ALTERNATE_LBA, alternate_lba);
        put_u64(
            &mut header,
            field::FIRST_USABLE_LBA,
            self.first_usable_lba(),
        );
        put_u64(&mut header, field::LAST_USABLE_LBA, self.last_usable_lba());
        header[field::DISK_GUID..field::DISK_GUID + 16].copy_from_slice(&FAKE_DISK_GUID);
        put_u64(&mut header, field::ENTRIES_LBA, entries_lba);
        put_u32(&mut header, field::ENTRY_COUNT, self.entry_count);
        put_u32(&mut header, field::ENTRY_LEN, self.entry_len);
        put_u32(&mut header, field::ENTRIES_CRC, crc32(&self.entry_array()));
        fix_crc(&mut header);
        header
    }

    /// Builds the image: protective MBR, primary header and entry array,
    /// backup entry array and backup header.
    pub fn build(&self) -> Image {
        let mut image = Image::new(self.total_sectors * self.sector);
        let protective_len = u32::try_from(self.total_sectors - 1).unwrap_or(u32::MAX);
        write_mbr(&mut image, &[mbr_entry(0xEE, 1, protective_len)]);
        let array = self.entry_array();
        image.write(self.sector, &self.header(1, self.last_lba(), 2));
        image.write(2 * self.sector, &array);
        image.write(self.backup_entries_lba() * self.sector, &array);
        image.write(
            self.last_lba() * self.sector,
            &self.header(self.last_lba(), 1, self.backup_entries_lba()),
        );
        image
    }
}

pub fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn put_u64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

/// Recomputes the checksum of a header sector after a change.
pub fn fix_crc(header: &mut [u8]) {
    let header_len = u32::from_le_bytes(header[12..16].try_into().unwrap());
    let header_len = index(u64::from(header_len)).min(header.len());
    header[16..20].fill(0);
    let crc = crc32(&header[..header_len]);
    put_u32(header, field::HEADER_CRC, crc);
}

/// Changes the header in sector `lba` with `change` and, if `fix` is set,
/// recomputes its checksum.
pub fn edit_header(
    image: &mut Image,
    sector: u64,
    lba: u64,
    fix: bool,
    change: impl FnOnce(&mut [u8]),
) {
    let mut header = image.read(lba * sector, index(sector));
    change(&mut header);
    if fix {
        fix_crc(&mut header);
    }
    image.write(lba * sector, &header);
}

/// CRC-32/ISO-HDLC, implemented independently of the parser.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
