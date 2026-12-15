// SPDX-License-Identifier: MPL-2.0

//! Regions: the bytes a ladder works over, and the encrypted-range rules.
//!
//! A [`Region`] is a flash space (a phoenix `@flash:cpu` sparse image, or a flat image) with the absolute address of
//! its first byte. Holes (never-written addresses) stay holes: a ladder reads the ciphertext with its hole map,
//! decrypts data only and fills afterwards. The 56-byte MCU hole at `+0x2C` lies below the crypt start, but the gap
//! between an MCU's end and a PPM window above it lies inside the encrypted range.
//!
//! Which bytes are ciphertext: an MCU image: `[flash_base + crypt_start, end)` of its profile; a TIKU/WD2 image:
//! the window its descriptor names. A data file (PPM, UCP, content image, NAI) is no region of a ladder: it has no key
//! of its own ([`crate::data`] deciphers it under its build's). Measured for them: a data file is encrypted whole iff
//! the same build's MCU header marks its base so: plaintext iff `+0x8C ≤ base < +0x90` of that header, a `+0x90`
//! ending in `FFFF` read inclusively, `+0x8C = FFFFFFFF` meaning "no plaintext range" (6,336 of 6,336 data files of 93
//! products; `ngfxe_fw_mcu::header::McuHeader::reads_clear`).

use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::{Extent, Source};
use ngfxe_fw_core::Error;
use ngfxe_fw_core::read::read_upto;
use ngfxe_fw_kb::ciphers::RegionRole;

/// The ciphertext region a ladder works over.
#[derive(Clone)]
pub struct Region {
    /// The bytes; offset 0 lies at flash address `base`.
    pub src: Source,
    /// The absolute flash address of offset 0.
    pub base: u32,
    /// What the region is.
    pub role: RegionRole,
}

impl core::fmt::Debug for Region {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Region")
            .field("base", &self.base)
            .field("len", &self.src.len())
            .field("role", &self.role)
            .finish_non_exhaustive()
    }
}

/// A region read into memory: its bytes (holes read as their fill) and its holes (offsets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Materialised {
    /// The bytes.
    pub bytes: Vec<u8>,
    /// The hole ranges, sorted, as offsets.
    pub holes: Vec<Range<u64>>,
    /// The hole fill.
    pub fill: u8,
}

impl Materialised {
    /// Whether `r` lies wholly in written data (no byte in a hole) and inside the bytes.
    #[must_use]
    pub fn is_data(&self, r: Range<u64>) -> bool {
        r.end <= self.bytes.len() as u64 && !self.holes.iter().any(|h| h.start < r.end && r.start < h.end)
    }

    /// Restores every hole of `bytes` to the fill (the fill comes after decryption).
    pub fn refill(&self, bytes: &mut [u8]) {
        for h in &self.holes {
            let (Ok(a), Ok(b)) = (usize::try_from(h.start), usize::try_from(h.end)) else {
                continue;
            };
            if let Some(s) = bytes.get_mut(a..b) {
                s.fill(self.fill);
            }
        }
    }
}

/// The most bytes a region is read into memory for (the largest DCT-4 flash window is 32 MiB).
pub const MAX_REGION: u64 = 64 << 20;

/// Reads `src` whole, with its hole map.
///
/// # Errors
/// [`Error::Limit`] above [`MAX_REGION`]; [`Error::NoMem`]; what the source fails with.
pub fn materialise(src: &Source) -> Result<Materialised, Error> {
    let len = src.len();
    if len > MAX_REGION {
        return Err(Error::Limit {
            what: "DCT4Crypt region bytes",
            limit: MAX_REGION,
            needed: len,
        });
    }
    let bytes = read_upto(src, 0, len)?;
    let mut holes: Vec<Range<u64>> = Vec::new();
    let mut fill = 0xFF;
    let mut off = 0u64;
    while off < len {
        let e = src.extent_at(off);
        let end = e.end().min(len);
        if end <= off {
            break; // a source that does not advance: treat the rest as data
        }
        if let Extent::Hole { fill: f, .. } = e {
            fill = f;
            holes.push(off..end);
        }
        off = end;
    }
    Ok(Materialised { bytes, holes, fill })
}

/// The ciphertext range of an MCU image of `len` bytes at flash address `base`, under a profile with `flash_base` and
/// `crypt_start`: `[flash_base + crypt_start, base + len)` as offsets. `None` when the image does not start at the
/// profile's flash base (an MCU image always does) or ends before the crypt start.
#[must_use]
pub fn mcu_crypt_range(base: u32, len: u64, flash_base: u32, crypt_start: u32) -> Option<Range<u64>> {
    (base == flash_base && len > u64::from(crypt_start)).then_some(u64::from(crypt_start)..len)
}

#[cfg(test)]
mod tests {
    use alloc::sync::Arc;
    use alloc::vec;

    use ngfxe_bytes::{Memory, Source, Sparse, SparseExtent};

    use super::{materialise, mcu_crypt_range};

    #[test]
    fn the_mcu_crypt_range() {
        assert_eq!(
            mcu_crypt_range(0x0100_0000, 0x1000, 0x0100_0000, 0x84),
            Some(0x84..0x1000)
        );
        assert_eq!(mcu_crypt_range(0x0180_0000, 0x1000, 0x0100_0000, 0x84), None);
        assert_eq!(mcu_crypt_range(0x0100_0000, 0x80, 0x0100_0000, 0x84), None);
    }

    #[test]
    fn a_sparse_region_keeps_its_holes() {
        let data: Source = Arc::new(Memory::new(vec![7u8; 0x40]));
        let ex = vec![
            SparseExtent {
                range: 0..0x10,
                src: data.clone(),
                src_off: 0,
                seg: 0,
            },
            SparseExtent {
                range: 0x20..0x40,
                src: data,
                src_off: 0,
                seg: 1,
            },
        ];
        let sp: Source = Arc::new(Sparse::new(ex, 0xFF, 0x48).unwrap());
        let m = materialise(&sp).unwrap();
        assert_eq!(m.holes, vec![0x10..0x20, 0x40..0x48]);
        assert!(m.is_data(0..0x10) && !m.is_data(0x0E..0x12) && !m.is_data(0x40..0x42));
        assert_eq!(m.bytes[0x10], 0xFF);
        let mut b = vec![0u8; 0x48];
        m.refill(&mut b);
        assert_eq!((b[0x0F], b[0x10], b[0x1F], b[0x20]), (0, 0xFF, 0xFF, 0));
    }
}
