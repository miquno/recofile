// SPDX-License-Identifier: GPL-3.0-or-later

//! The CRC-32 checksum that GPT headers and partition entry arrays use.
//!
//! CRC-32/ISO-HDLC (as in IEEE 802.3 and zlib): reflected polynomial
//! `0xEDB88320`, initial value and final XOR `0xFFFFFFFF`. It detects
//! accidental damage; it is not a cryptographic checksum.

/// The reflected CRC-32 polynomial.
const POLYNOMIAL: u32 = 0xEDB8_8320;

/// Returns the CRC-32 of `data`.
pub(crate) fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            // All ones if the lowest bit is set, otherwise zero.
            let mask = (crc & 1).wrapping_neg();
            crc = crc.wrapping_shr(1) ^ (POLYNOMIAL & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::crc32;

    #[test]
    fn matches_the_check_value() {
        // The standard check value of CRC-32/ISO-HDLC.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn empty_input() {
        assert_eq!(crc32(&[]), 0);
    }

    #[test]
    fn detects_single_bit_changes() {
        let data = *b"synthetic test data";
        let reference = crc32(&data);
        for index in 0..data.len() {
            for bit in 0..8 {
                let mut changed = data;
                changed[index] ^= 1 << bit;
                assert_ne!(crc32(&changed), reference);
            }
        }
    }
}
