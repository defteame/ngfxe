// SPDX-License-Identifier: MPL-2.0

//! PKWARE traditional encryption ("ZipCrypto", APPNOTE.TXT §6.1), decryption only: the CDMA NFP packages' cipher. The
//! key is user-held (secret): this module never sees where it came from, holds only the three 32-bit key registers
//! derived from it, never prints them (no `Debug` of values) and zeroes them on drop.
//!
//! ```text
//! keys     k0 = 0x12345678, k1 = 0x23456789, k2 = 0x34567890, then update(b) for every password byte
//! update   k0 = crc32(k0, b); k1 = (k1 + (k0 & 0xFF)) * 134775813 + 1; k2 = crc32(k2, k1 >> 24)
//! stream   t = (k2 | 2) & 0xFFFF; byte = (t * (t ^ 1)) >> 8
//! decrypt  p = c ^ byte; update(p)
//! header   12 encrypted bytes before the data; its last plaintext byte is the check byte: the CRC-32's high
//!          byte when general-purpose bit 3 is clear, the DOS time's high byte when set (the NFP packages clear it,
//!          so both writer classes check the CRC byte)
//! ```
//!
//! `crc32(x, b)` is one step of the reflected CRC-32 table (`(x >> 8) ^ T[(x ^ b) & 0xFF]`), without the pre- and
//! post-inversion of a whole-buffer CRC: `ngfxe_digest::crc::crc32_step`, the shared table's.
//!
//! The cipher lives beside its only user, this container, rather than in the crypt crate.

use ngfxe_digest::crc::crc32_step;

/// The encryption header's length.
pub const HEADER_LEN: usize = 12;

/// The three key registers (derived key material: never printed, zeroed on drop).
#[derive(Clone)]
pub struct Keys {
    k: [u32; 3],
}

impl core::fmt::Debug for Keys {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Keys(<zipcrypto, withheld>)")
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.k);
    }
}

impl Keys {
    /// The registers after the password.
    #[must_use]
    pub fn new(password: &[u8]) -> Keys {
        let mut k = Keys {
            k: [0x1234_5678, 0x2345_6789, 0x3456_7890],
        };
        for &b in password {
            k.update(b);
        }
        k
    }

    fn update(&mut self, b: u8) {
        let [k0, k1, k2] = &mut self.k;
        *k0 = crc32_step(*k0, b);
        *k1 = k1.wrapping_add(*k0 & 0xFF).wrapping_mul(134_775_813).wrapping_add(1);
        *k2 = crc32_step(*k2, (*k1 >> 24) as u8);
    }

    fn stream_byte(&self) -> u8 {
        let t = (self.k[2] | 2) & 0xFFFF;
        (t.wrapping_mul(t ^ 1) >> 8) as u8
    }

    /// Decrypts `buf` in place, advancing the registers.
    pub fn decrypt(&mut self, buf: &mut [u8]) {
        for c in buf {
            let p = *c ^ self.stream_byte();
            self.update(p);
            *c = p;
        }
    }

    /// The check byte of an encryption header (its twelfth plaintext byte), without advancing these registers.
    #[must_use]
    pub fn check_byte(&self, header: &[u8; HEADER_LEN]) -> u8 {
        let mut k = self.clone();
        let mut h = *header;
        k.decrypt(&mut h);
        h[HEADER_LEN - 1]
    }
}

/// What a member's check byte must be: the CRC-32's high byte (general-purpose bit 3 clear) or the DOS time's high
/// byte (bit 3 set).
#[must_use]
pub fn expected_check(flags: u16, crc32: u32, dos_time: u16) -> u8 {
    if flags & 0x0008 != 0 {
        (dos_time >> 8) as u8
    } else {
        (crc32 >> 24) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::{Keys, crc32_step, expected_check};

    #[test]
    fn the_table_step_is_the_crc32() {
        // a whole-buffer CRC-32 is the table steps between the inversions
        let data = b"123456789";
        let mut x = 0xFFFF_FFFFu32;
        for &b in data {
            x = crc32_step(x, b);
        }
        assert_eq!(!x, 0xCBF4_3926);
        assert_eq!(expected_check(0, 0xAB00_0000, 0x1200), 0xAB);
        assert_eq!(expected_check(8, 0xAB00_0000, 0x1200), 0x12);
    }

    #[test]
    fn decryption_inverts_the_textbook_encryption() {
        // encrypt with the textbook loop (c = p ^ byte; update(p)) and decrypt back
        let mut enc = Keys::new(b"synthetic-pw");
        let plain = *b"a synthetic plaintext, not a key";
        let mut buf = plain;
        for b in &mut buf {
            let p = *b;
            *b = p ^ enc.stream_byte();
            enc.update(p);
        }
        assert_ne!(buf, plain);
        let mut dec = Keys::new(b"synthetic-pw");
        dec.decrypt(&mut buf);
        assert_eq!(buf, plain);
        assert_eq!(alloc::format!("{dec:?}"), "Keys(<zipcrypto, withheld>)");
    }
}
