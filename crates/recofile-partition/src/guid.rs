// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

/// A GUID as stored in a GPT.
///
/// GPTs store GUIDs in mixed-endian order: the first three fields are
/// little-endian, the last eight bytes are stored as they are.
/// [`Guid::from_fields`] takes the fields in the order of the usual text
/// form, for example `C12A7328-F81F-11D2-BA4B-00A0C93EC93B`.
///
/// The [`Debug`](fmt::Debug) output does not show the value: the disk GUID
/// and unique partition GUIDs identify a specific disk.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Guid([u8; 16]);

impl Guid {
    /// The all-zero GUID. In a GPT partition entry it marks an unused entry.
    pub const NIL: Self = Self([0; 16]);

    /// Creates a GUID from its 16 bytes in on-disk order.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// Creates a GUID from the fields of its text form
    /// `AAAAAAAA-BBBB-CCCC-DDDD-DDDDDDDDDDDD`: `a`, `b`, `c`, and the eight
    /// bytes of `d`.
    pub const fn from_fields(a: u32, b: u16, c: u16, d: [u8; 8]) -> Self {
        let a = a.to_le_bytes();
        let b = b.to_le_bytes();
        let c = c.to_le_bytes();
        Self([
            a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5],
            d[6], d[7],
        ])
    }

    /// Returns the 16 bytes of the GUID in on-disk order.
    pub const fn to_bytes(self) -> [u8; 16] {
        self.0
    }

    /// Returns `true` for the all-zero GUID.
    pub fn is_nil(self) -> bool {
        self == Self::NIL
    }
}

impl fmt::Debug for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Guid").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::Guid;

    #[test]
    fn fields_are_stored_in_mixed_endian_order() {
        // The type GUID of an EFI system partition.
        let guid = Guid::from_fields(
            0xC12A_7328,
            0xF81F,
            0x11D2,
            [0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B],
        );
        assert_eq!(
            guid.to_bytes(),
            [
                0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E,
                0xC9, 0x3B
            ]
        );
        assert_eq!(Guid::from_bytes(guid.to_bytes()), guid);
        assert!(!guid.is_nil());
    }

    #[test]
    fn nil() {
        assert!(Guid::NIL.is_nil());
        assert!(Guid::from_bytes([0; 16]).is_nil());
    }

    #[test]
    fn debug_output_does_not_contain_the_value() {
        let guid = Guid::from_bytes([0xAB; 16]);
        let debug = format!("{guid:?}");
        assert_eq!(debug, "Guid(..)");
    }
}
