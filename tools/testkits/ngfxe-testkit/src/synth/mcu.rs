// SPDX-License-Identifier: MPL-2.0

//! DCT-4 MCU images, decrypted and flat: the big-endian header at the flash base with the fields a reader keys on, and
//! synthetic bytes wherever the real bytes are Nokia's (the 26-byte keying blob after its 4-byte magic, the 92-byte
//! platform blob, the FCHK value, code). Validated by: the header map was re-measured on 100 + 30 builds; the inclusive
//! checksum holds on 98/100 (the other two store `FFFF`); the end pointer is valid in 83/100 and a constant or
//! `FFFFFFFF` in the rest.
//!
//! The machine's synthetic images, for the trials that run one: only the fields it reads an MCU image by, [`stamp`]ed
//! over a filler ([`patterned`], or zeros) — the end pointer, the entry branch, the identity blocks — and the [`spin`]
//! image, which boots and spins.

use crate::reference::mcu_checksum;
use crate::rng::Rng;

/// The DCT-4 flash base.
pub const BASE: u32 = 0x0100_0000;

/// What the end pointer at `+0xFC` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndPtr {
    /// `base + len - 1` (83/100).
    Valid,
    /// The constant `0x0299C6B2` (13/100): absent, use the container length.
    Constant,
    /// `FFFFFFFF` (4/100): absent.
    Unset,
}

/// What the stored checksum at `+0x26` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredSum {
    /// The inclusive checksum.
    Correct,
    /// `FFFF`: not programmed (2002 builds).
    Unprogrammed,
    /// A wrong value (a damaged or patched image).
    Wrong,
}

/// An MCU image to build.
#[derive(Clone, Debug)]
pub struct McuSpec {
    /// Image length (even); the image covers `[BASE, BASE + len)`.
    pub len: usize,
    /// The magic's fourth byte: `0x1A` (93/100) or `0x1B` (7/100, 2007-08 builds).
    pub magic3: u8,
    /// The end pointer's form.
    pub end_ptr: EndPtr,
    /// The stored checksum's form.
    pub stored_sum: StoredSum,
    /// The entry target (the `B` at `+0x100`), within the image.
    pub entry: u32,
    /// Unencrypted range 1 `[+0x8C, +0x90)`: the PPM window base and its end.
    pub ppm_window: (u32, u32),
    /// A banner to place (with its big-endian self-pointer before it), e.g. `"V 03.10\n21-09-03\nXX-99\n(c) Nokia"`
    /// built at run time by the caller.
    pub banner: Option<(u32, String)>,
    /// The seed of the synthetic filler.
    pub seed: u64,
}

impl McuSpec {
    /// A 256 KiB image with a valid end pointer, a correct checksum and an entry at `+0x10000`.
    #[must_use]
    pub fn typical(seed: u64) -> Self {
        McuSpec {
            len: 256 * 1024,
            magic3: 0x1A,
            end_ptr: EndPtr::Valid,
            stored_sum: StoredSum::Correct,
            entry: BASE + 0x1_0000,
            ppm_window: (0x0180_0000, 0x0200_0000),
            banner: None,
            seed,
        }
    }
}

/// Builds the flat plaintext image (index 0 = `BASE`; the 56-byte hole at `+0x2C` reads `0xFF`, as a flattened
/// sparse image fills it).
///
/// # Panics
/// On an odd length, a length below 0x200, an entry outside the image or a banner that does not fit.
#[must_use]
pub fn image(spec: &McuSpec) -> Vec<u8> {
    assert!(
        spec.len.is_multiple_of(2) && spec.len >= 0x200,
        "an MCU image has an even length of at least 0x200"
    );
    let mut r = Rng::seeded(spec.seed);
    let mut img = r.bytes(spec.len);
    let put32 = |img: &mut Vec<u8>, at: usize, v: u32| img[at..at + 4].copy_from_slice(&v.to_be_bytes());
    img[0..4].copy_from_slice(&[0xAD, 0x7E, 0xB6, spec.magic3]);
    img[0x1A..0x24].fill(0xFF);
    img[0x24..0x26].copy_from_slice(&[0xF8, 0x1F]);
    img[0x28..0x2C].copy_from_slice(b"PeaK");
    img[0x2C..0x64].fill(0xFF); // not in any .fls: per-unit data (FAID, PM-208 mirror)
    img[0x64..0x6C].fill(0xFF);
    put32(&mut img, 0x74, 0x0001_FFE0); // FCHK block count, the commonest value
    put32(&mut img, 0x78, BASE + 0x100); // FCHK start
    img[0x7C..0x84].fill(0);
    img[0x84..0x8C].fill(0xFF); // the 4-fold anchor, plaintext FFFF x4
    put32(&mut img, 0x8C, spec.ppm_window.0);
    put32(&mut img, 0x90, spec.ppm_window.1);
    put32(&mut img, 0x94, 0x0260_0000);
    put32(&mut img, 0x98, 0x0280_0000);
    put32(&mut img, 0x9C, 0xFFFF_FFFF);
    let end = match spec.end_ptr {
        EndPtr::Valid => BASE + spec.len as u32 - 1,
        EndPtr::Constant => 0x0299_C6B2,
        EndPtr::Unset => 0xFFFF_FFFF,
    };
    put32(&mut img, 0xFC, end);
    assert!(
        spec.entry >= BASE + 0x108 && spec.entry < BASE + spec.len as u32,
        "entry inside the image"
    );
    let off = (i64::from(spec.entry) - i64::from(BASE + 0x108)) >> 2;
    put32(&mut img, 0x100, 0xEA00_0000 | (off as u32 & 0x00FF_FFFF));
    img[0x104..0x106].copy_from_slice(&[0x00, 0xFE]);
    if let Some((at, text)) = &spec.banner {
        let at = *at as usize;
        assert!(
            at >= 0x200 && at + 4 + text.len() < spec.len,
            "the banner fits after the header"
        );
        put32(&mut img, at, BASE + at as u32 + 4); // BE32(banner_va - 4) == banner_va
        img[at + 4..at + 4 + text.len()].copy_from_slice(text.as_bytes());
        img[at + 4 + text.len()] = 0;
    }
    let sum = match spec.stored_sum {
        StoredSum::Correct => mcu_checksum(&img),
        StoredSum::Unprogrammed => 0xFFFF,
        StoredSum::Wrong => mcu_checksum(&img) ^ 0x5A5A,
    };
    img[0x26..0x28].copy_from_slice(&sum.to_be_bytes());
    img
}

/// The entry branch of the machine's synthetic images, at `+0x100`: `B` to `+0x1000` (`0x01000108 + (0x3BE << 2)`),
/// always.
pub const ENTRY_B: u32 = 0xEA00_03BE;

/// Where [`stamp`] writes the first identity block; each next one is `0x200` on.
pub const IDENT_AT: usize = 0x1800;

/// The synthetic images' filler, never a firmware byte: byte `i` is `(i × 131 + 7) mod 255`, so never `0xFF` (an erased
/// cell never passes for a written one).
#[must_use]
pub fn patterned(len: usize) -> Vec<u8> {
    (0..len).map(|i| ((i * 131 + 7) % 0xFF) as u8).collect()
}

/// The shape the machine reads a synthetic MCU image by, written over `img` (index 0 = [`BASE`]): the header's end
/// pointer at `+0xFC` (the image's last byte), the entry branch [`ENTRY_B`] at `+0x100`, and each of `idents` — an
/// identity block the catalogue resolves, `V <version>\n<date>\n<product>\n(test)` — NUL-ended at [`IDENT_AT`] and every
/// `0x200` after.
///
/// # Panics
/// When the image is shorter than its header's `0x104` bytes or an identity block does not fit in it.
pub fn stamp(img: &mut [u8], idents: &[&str]) {
    let end = BASE + u32::try_from(img.len()).expect("an MCU image under 4 GiB") - 1;
    img[0xFC..0x100].copy_from_slice(&end.to_be_bytes());
    img[0x100..0x104].copy_from_slice(&ENTRY_B.to_be_bytes());
    for (k, id) in idents.iter().enumerate() {
        let at = IDENT_AT + k * 0x200;
        img[at..at + id.len()].copy_from_slice(id.as_bytes());
        img[at + id.len()] = 0;
    }
}

/// The spin image: `size` zero bytes in [`stamp`]'s shape, no identity, and `B .` at `+0x1000`, where the entry lands —
/// a machine that boots and spins there.
///
/// # Panics
/// When `size` leaves no room for the spin at `+0x1000`.
#[must_use]
pub fn spin(size: usize) -> Vec<u8> {
    let mut img = vec![0u8; size];
    stamp(&mut img, &[]);
    img[0x1000..0x1004].copy_from_slice(&0xEAFF_FFFEu32.to_be_bytes());
    img
}

/// The entry target encoded at `+0x100` (`0x01000108 + (sign_extend24(word) << 2)`).
#[must_use]
pub fn entry_of(img: &[u8]) -> u32 {
    let w = u32::from_be_bytes([img[0x100], img[0x101], img[0x102], img[0x103]]);
    let imm = ((w & 0x00FF_FFFF) << 8) as i32 >> 8;
    (i64::from(BASE + 0x108) + (i64::from(imm) << 2)) as u32
}

#[cfg(test)]
mod tests {
    use super::{BASE, EndPtr, IDENT_AT, McuSpec, StoredSum, entry_of, image, patterned, spin, stamp};
    use crate::reference::mcu_checksum;

    #[test]
    fn a_stamped_image_has_its_end_its_entry_and_its_identities() {
        let mut img = patterned(0x2000);
        assert_eq!(&img[..4], &[7, 138, 14, 145]);
        assert!(!img.contains(&0xFF));
        stamp(&mut img, &["V t0.01\n23-09-26\nRH-20\n(test)", "V t0.02"]);
        assert_eq!(&img[0xFC..0x104], &[0x01, 0x00, 0x1F, 0xFF, 0xEA, 0x00, 0x03, 0xBE]);
        assert_eq!(entry_of(&img), BASE + 0x1000);
        assert_eq!(&img[IDENT_AT..IDENT_AT + 30], b"V t0.01\n23-09-26\nRH-20\n(test)\0");
        assert_eq!(&img[IDENT_AT + 0x200..IDENT_AT + 0x208], b"V t0.02\0");
        let s = spin(0x2000);
        assert_eq!(&s[0xFC..0x104], &img[0xFC..0x104]);
        assert_eq!(&s[0x1000..0x1004], &[0xEA, 0xFF, 0xFF, 0xFE]);
        assert_eq!(s.iter().filter(|b| **b != 0).count(), 10);
    }

    #[test]
    fn header_fields_checksum_and_entry() {
        let spec = McuSpec {
            banner: Some((0x2000, "V 01.02\n03-04-05\nZZ-1\n(c) Test".into())),
            ..McuSpec::typical(3)
        };
        let img = image(&spec);
        assert_eq!(&img[0x28..0x2C], b"PeaK");
        assert_eq!(u16::from_be_bytes([img[0x26], img[0x27]]), mcu_checksum(&img));
        assert_eq!(entry_of(&img), BASE + 0x1_0000);
        let end = u32::from_be_bytes(img[0xFC..0x100].try_into().unwrap());
        assert_eq!(end, BASE + img.len() as u32 - 1);
        assert!(img[0x2C..0x64].iter().all(|b| *b == 0xFF));
        let unset = image(&McuSpec {
            end_ptr: EndPtr::Unset,
            stored_sum: StoredSum::Unprogrammed,
            ..McuSpec::typical(3)
        });
        assert_eq!(&unset[0xFC..0x100], &[0xFF; 4]);
        assert_eq!(&unset[0x26..0x28], &[0xFF, 0xFF]);
    }
}
