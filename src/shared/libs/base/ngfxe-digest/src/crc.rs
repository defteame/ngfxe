// SPDX-License-Identifier: MPL-2.0

//! CRC-32 (ISO 3309 / ITU-T V.42, the reflected polynomial `0xEDB88320`: PNG's chunks, ZIP's and gzip's members) for
//! inputs held in memory, such as a PNG chunk or a ZIP member: one byte a step through a 1 KiB table built at compile
//! time, so a web module pays a kilobyte for it. Format crates that stream large members (`ngfxe-images`,
//! `ngfxe-fmt-archive`, `ngfxe-fmt-installer`) keep `crc32fast`'s `Hasher`; `tests/fold_vectors.rs` holds the two
//! equal.
//!
//! Also the CRCs several crates take: CRC-16/X.25 ([`crc16_x25`], IrLAP's frame check sequence) and the phone's file
//! CRC ([`fman16`]).

/// The reflected table of the polynomial `0xEDB88320`.
#[allow(clippy::indexing_slicing)] // const-evaluated: `i` stays below 256, the table's length
const TABLE: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

/// One step of the table: `x` advanced by the byte `b`, `(x >> 8) ^ T[(x ^ b) & 0xFF]`, without the whole-buffer CRC's
/// pre- and post-inversion: what a cipher keyed by CRC-32 steps (ZipCrypto's key registers, `ngfxe-fmt-archive`'s
/// `zipcrypto`).
#[inline]
#[must_use]
pub fn crc32_step(x: u32, b: u8) -> u32 {
    // the index is the low eight bits: always inside the table
    let k = TABLE.get(((x ^ u32::from(b)) & 0xFF) as usize).copied().unwrap_or(0);
    k ^ (x >> 8)
}

/// The CRC-32 of `data`.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = Crc32::new();
    c.update(data);
    c.finalize()
}

/// An incremental CRC-32: the CRC of everything fed, in order (a PNG chunk's type, then its data).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crc32(u32);

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32 {
    /// An empty CRC.
    #[must_use]
    pub const fn new() -> Self {
        Crc32(0xFFFF_FFFF)
    }

    /// Feeds `data`.
    pub fn update(&mut self, data: &[u8]) {
        for &b in data {
            self.0 = crc32_step(self.0, b);
        }
    }

    /// The CRC of everything fed.
    #[must_use]
    pub const fn finalize(self) -> u32 {
        !self.0
    }
}

/// CRC-16/X.25 (the CRC catalogue's IBM-SDLC): the reflected polynomial `0x8408`, initial `0xFFFF`, the result
/// complemented. IrLAP's frame check sequence, sent least significant byte first (IrPHY's SIR frames: `ngfxe-pc`'s
/// `irda::sir`, `ngfxe-hostlink`'s link log). A frame with its FCS appended runs to `0x0F47` (the residue `0xF0B8`,
/// complemented).
#[must_use]
pub fn crc16_x25(data: &[u8]) -> u16 {
    !data.iter().fold(0xFFFF, |fcs, &b| crc16_x25_step(fcs, b))
}

/// One byte into a running CRC-16/X.25, which starts at `0xFFFF` and is complemented at its end.
#[must_use]
pub fn crc16_x25_step(fcs: u16, b: u8) -> u16 {
    (0..8).fold(fcs ^ u16::from(b), |fcs, _| {
        if fcs & 1 != 0 { (fcs >> 1) ^ 0x8408 } else { fcs >> 1 }
    })
}

/// The CCITT polynomial's table (x^16 + x^12 + x^5 + 1, `0x1021`, most significant bit first).
#[allow(clippy::indexing_slicing)] // const-evaluated: `i` stays below 256, the table's length
const CCITT: [u16; 256] = {
    let mut t = [0u16; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = (i as u16) << 8;
        let mut k = 0;
        while k < 8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

/// The phone's file CRC, which is the FileManager CRC: a 32-bit accumulator seeded `0x0000FFFF`; per byte the CCITT
/// table (`0x1021`, most significant bit first) indexed by the accumulator's top byte XORed with the byte, the
/// accumulator shifted left by eight and the table's word XORed in; the result the accumulator's low sixteen bits. The
/// top byte lags the data by two bytes, so this is not CRC-16/CCITT-FALSE (`0x29B1` for `123456789`; this is
/// `0xBB28`).
///
/// Measured as one algorithm in two places: the Phonet file system's answer to message `0x42` for a file (04.08 and
/// 03.10, every file written in the runs; `ngfxe-phonet`'s `fs::fs_crc16`), and the per-file CRC in a UCP content
/// list's `FMAN` chunk (1,698/1,698 RH-20 files, 63/63 RM-37 and 97/97 RH-12 \[C\]; `ngfxe-fmt-ppm`'s
/// `fman::fman_crc`).
#[must_use]
pub fn fman16(data: &[u8]) -> u16 {
    let mut acc: u32 = 0xFFFF;
    for &b in data {
        // the index is eight bits: always inside the table
        let t = CCITT.get(usize::from((acc >> 24) as u8 ^ b)).copied().unwrap_or(0);
        acc = (acc << 8) ^ u32::from(t);
    }
    acc as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_values() {
        // the CRC catalogue's check value, PNG's `IEND` and the empty string
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        assert_eq!(crc32(b""), 0);
        let mut c = Crc32::new();
        c.update(b"1234");
        c.update(b"");
        c.update(b"56789");
        assert_eq!(c.finalize(), 0xCBF4_3926, "fed in parts");
        assert_eq!(TABLE.get(1), Some(&0x7707_3096));
        assert_eq!(TABLE.get(255), Some(&0x2D02_EF8D));
    }

    #[test]
    fn the_step_is_the_crc_without_its_inversions() {
        let stepped = b"123456789".iter().fold(0xFFFF_FFFF, |x, &b| crc32_step(x, b));
        assert_eq!(!stepped, 0xCBF4_3926);
        assert_eq!(crc32_step(0, 0), 0);
        assert_eq!(crc32_step(0, 1), 0x7707_3096, "the table's entry, nothing shifted in");
        assert_eq!(
            crc32_step(0x1234_5678, 0x78),
            0x0012_3456,
            "an index of 0: the register shifted alone"
        );
    }

    #[test]
    fn x25_check_value_and_residue() {
        // the CRC catalogue's check value, the empty string's complemented seed, one NUL
        assert_eq!(crc16_x25(b"123456789"), 0x906E);
        assert_eq!(crc16_x25(b""), 0);
        assert_eq!(crc16_x25(&[0x00]), 0xF078);
        // a frame with its FCS appended, least significant byte first, runs to the residue (complemented)
        let [lo, hi] = crc16_x25(&[0xFF, 0x93, 0x01, 0x02]).to_le_bytes();
        assert_eq!(crc16_x25(&[0xFF, 0x93, 0x01, 0x02, lo, hi]), 0x0F47);
        let [lo, hi] = crc16_x25(&[0x01, 0x02, 0x03]).to_le_bytes();
        assert_eq!(crc16_x25(&[0x01, 0x02, 0x03, lo, hi]), 0x0F47);
        let [lo, hi] = crc16_x25(&[]).to_le_bytes();
        assert_eq!(crc16_x25(&[lo, hi]), 0x0F47);
    }

    #[test]
    fn the_phone_s_file_crc() {
        assert_eq!(CCITT.get(..4), Some(&[0x0000, 0x1021, 0x2042, 0x3063][..]));
        assert_eq!(CCITT.get(255), Some(&0x1EF0));
        // what 04.08 and 03.10 answered to `0x42` for files of these bytes; the seed's low half for an empty file; the
        // first byte through the low half first
        assert_eq!(fman16(b"123456789"), 0xBB28);
        let ramp: [u8; 1000] = core::array::from_fn(|i| (i as u8).wrapping_mul(7));
        assert_eq!(fman16(&ramp), 0x49C2);
        assert_eq!(fman16(&[0x01]), 0xEF21);
        assert_eq!(fman16(&[0x00]), 0xFF00);
        assert_eq!(fman16(b""), 0xFFFF);
        assert_ne!(fman16(b"123456789"), 0x29B1, "not CRC-16/CCITT-FALSE");
    }
}
