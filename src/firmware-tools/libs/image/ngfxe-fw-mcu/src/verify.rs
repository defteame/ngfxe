// SPDX-License-Identifier: MPL-2.0

//! The image facts a decrypt's verification ladder asks for, answered from a decrypted DCT-4 MCU image or WD2 core as
//! the foundation's verdicts (`ngfxe_fw_core::Verdict`). The crypt crate cannot call these itself (it may not depend
//! on the image facts); the caller gives each of the ladder's steps, the knowledge base's `Oracle`, the fact it names.
//!
//! | oracle | verdict |
//! |---|---|
//! | end pointer | `Pass` when `BE32(+0xFC)` addresses the image's last byte (83/100 builds); `NotApplicable` for the three absent forms, the constant `0x0299C6B2` (13/100), `FFFFFFFF` (4/100) and zero (the Series 30 builds before 5.60); `Fail` for any other value (the field lies above the crypt start, so a wrong key scrambles it) |
//! | MCU checksum | the closed-interval sum ([`crate::checksum`]): `Pass` on a match; `NotApplicable` for a stored `FFFF` (never programmed, two 2002 builds); `Fail` on a mismatch or an image whose entry word is not a branch |
//! | banner | the identity block ([`crate::ident`]) over the MCU span: `Pass` when one is found; `Unverifiable` otherwise (a grammar that does not know a build's banner proves nothing either way) |
//! | ROM digest | a WD2 core's digest table ([`crate::wd2`]) over the core as the CPU reads it, the deciphered window and the plaintext above it: `Fail` when an entry the core holds matches under no map that places it (a wrong key scrambles the window the core entry covers); `Pass` when none fails and one that matches covers deciphered bytes; `NotApplicable` with no table or no map, for an entry no map places within the core, when no matching entry covers the window (a digest over plaintext alone proves nothing of the key), and for an image with no window or a base other than 0; `Unverifiable` when the core cannot be read |

use ngfxe_bytes::{IoError, ReadAt};
use ngfxe_fw_core::Verdict;

use crate::checksum::{ChecksumVerdict, mcu_checksum};
use crate::header::McuHeader;
use crate::ident::identify;
use crate::span::mcu_span;
use crate::wd2::{self, Reading};

/// The three values `+0xFC` holds on builds without an end pointer.
pub const END_POINTER_ABSENT: [u32; 3] = [0x0299_C6B2, 0xFFFF_FFFF, 0];

/// The end-pointer verdict of the decrypted image `image` whose offset 0 lies at `base`.
#[must_use]
pub fn end_pointer(image: &[u8], base: u32) -> Verdict {
    let Some(h) = McuHeader::parse(image) else {
        return Verdict::Fail;
    };
    let len = u32::try_from(image.len()).unwrap_or(u32::MAX);
    if h.end_pointer_is_last_byte(base, len) {
        Verdict::Pass
    } else if END_POINTER_ABSENT.contains(&h.end_pointer) {
        Verdict::NotApplicable
    } else {
        Verdict::Fail
    }
}

/// The MCU-checksum verdict of the decrypted image `image` whose offset 0 lies at `base`.
#[must_use]
pub fn checksum(image: &[u8], base: u32) -> Verdict {
    match mcu_checksum(image, base).map(|c| c.verdict) {
        Ok(ChecksumVerdict::Match) => Verdict::Pass,
        Ok(ChecksumVerdict::NotProgrammed) => Verdict::NotApplicable,
        Ok(ChecksumVerdict::Mismatch) | Err(_) => Verdict::Fail,
    }
}

/// The banner verdict of the decrypted image `image` whose offset 0 lies at `base` (read over its MCU span).
#[must_use]
pub fn banner(image: &[u8], base: u32) -> Verdict {
    match identify(mcu_span(image, base).slice(image), base) {
        Ok(_) => Verdict::Pass,
        Err(_) => Verdict::Unverifiable,
    }
}

/// The ROM-digest verdict of the decrypted WD2 core `image`, whose offset 0 lies at `base` (flash address 0), with
/// `above` holding the rest of the core at the same offsets: the bytes past `image`, plaintext in its container (the
/// window is a core's one enciphered range). `None`: `image` is the whole core.
#[must_use]
pub fn rom_digest(image: &[u8], base: u32, above: Option<&dyn ReadAt>) -> Verdict {
    let Some([start, end]) = crate::tiku::header::parse(image).window else {
        return Verdict::NotApplicable;
    };
    let deciphered = u64::from(start)..u64::from(end).min(image.len() as u64);
    if base != 0 || deciphered.is_empty() {
        return Verdict::NotApplicable;
    }
    let Ok(checked) = wd2::check(&CpuView { image, above }) else {
        return Verdict::Unverifiable;
    };
    if checked.iter().any(|c| c.reading == Reading::Differs) {
        return Verdict::Fail;
    }
    let proves = checked.iter().any(|c| match &c.reading {
        Reading::Matches(read) => read
            .iter()
            .any(|r| r.start < deciphered.end && deciphered.start < r.end),
        Reading::Differs | Reading::Unplaced => false,
    });
    if proves { Verdict::Pass } else { Verdict::NotApplicable }
}

/// A WD2 core as the CPU reads it: the decrypted `image`, then `above` past its end, at the same offsets.
struct CpuView<'a> {
    image: &'a [u8],
    above: Option<&'a dyn ReadAt>,
}

impl ReadAt for CpuView<'_> {
    fn len(&self) -> u64 {
        let own = self.image.len() as u64;
        self.above.map_or(own, |a| a.len().max(own))
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let mut done = 0usize;
        if let Some(from) = usize::try_from(off).ok().and_then(|o| self.image.get(o..)) {
            let n = from.len().min(buf.len());
            if let (Some(to), Some(from)) = (buf.get_mut(..n), from.get(..n)) {
                to.copy_from_slice(from);
                done = n;
            }
        }
        if let Some(a) = self.above
            && let Some(rest) = buf.get_mut(done..)
            && !rest.is_empty()
        {
            done = done.saturating_add(a.read_at(off.saturating_add(done as u64), rest)?);
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use ngfxe_bytes::{Memory, ReadAt};
    use ngfxe_fw_core::Verdict;

    use super::{banner, checksum, end_pointer, rom_digest};
    use crate::wd2::tests::{core, put_entry, reading};

    const BASE: u32 = 0x0100_0000;

    fn image(end: u32, stored: u16) -> vec::Vec<u8> {
        let mut img = vec![0u8; 0x200];
        img[..4].copy_from_slice(&[0xAD, 0x7E, 0xB6, 0x1A]);
        img[0x24..0x26].copy_from_slice(&[0xF8, 0x1F]);
        img[0x28..0x2C].copy_from_slice(b"PeaK");
        img[0xFC..0x100].copy_from_slice(&end.to_be_bytes());
        img[0x100..0x104].copy_from_slice(&0xEA00_0000u32.to_be_bytes());
        img[0x26..0x28].copy_from_slice(&stored.to_be_bytes());
        img
    }

    #[test]
    fn end_pointer_answers() {
        assert_eq!(end_pointer(&image(BASE + 0x1FF, 0), BASE), Verdict::Pass);
        assert_eq!(end_pointer(&image(0x0299_C6B2, 0), BASE), Verdict::NotApplicable);
        assert_eq!(end_pointer(&image(0xFFFF_FFFF, 0), BASE), Verdict::NotApplicable);
        assert_eq!(end_pointer(&image(0, 0), BASE), Verdict::NotApplicable);
        assert_eq!(end_pointer(&image(0x1234_5678, 0), BASE), Verdict::Fail);
        assert_eq!(end_pointer(&[0u8; 16], BASE), Verdict::Fail);
    }

    #[test]
    fn checksum_answers() {
        // the entry word is summed from 0x100: 0xEA00 + 0x0000 over the closed interval
        assert_eq!(checksum(&image(BASE + 0x1FF, 0xEA00), BASE), Verdict::Pass);
        assert_eq!(checksum(&image(BASE + 0x1FF, 0xFFFF), BASE), Verdict::NotApplicable);
        assert_eq!(checksum(&image(BASE + 0x1FF, 0x1234), BASE), Verdict::Fail);
        let mut cipher = image(BASE + 0x1FF, 0xEA00);
        cipher[0x100] = 0x12;
        assert_eq!(checksum(&cipher, BASE), Verdict::Fail, "not decrypted");
        assert_eq!(banner(&image(BASE + 0x1FF, 0), BASE), Verdict::Unverifiable);
    }

    #[test]
    fn rom_digest_answers() {
        let c = core();
        let whole = Memory::new(c.clone());
        let whole: &dyn ReadAt = &whole;
        // the decrypted region ends at the window's end; the rest of the core is read past it
        let end = 0x2_8000;
        assert_eq!(rom_digest(&c[..end], 0, Some(whole)), Verdict::Pass);
        assert_eq!(rom_digest(&c, 0, None), Verdict::Pass, "a whole core alone");
        assert_eq!(
            rom_digest(&c[..end], 0, None),
            Verdict::NotApplicable,
            "the rest of the core missing: no map places the core entry"
        );
        assert_eq!(
            rom_digest(&c, 0x0100_0000, None),
            Verdict::NotApplicable,
            "not at flash 0"
        );
        // a deciphered byte wrong, as a wrong key leaves every one
        let mut wrong = c.clone();
        wrong[0xB000] ^= 0x40;
        assert_eq!(rom_digest(&wrong[..end], 0, Some(whole)), Verdict::Fail);
        // a byte past the region wrong
        let mut past = c.clone();
        past[0x3_0000] ^= 1;
        let past = Memory::new(past);
        assert_eq!(rom_digest(&c[..end], 0, Some(&past)), Verdict::Fail);
        // no table
        let mut none = c.clone();
        none[0x8F18..0x8F30].fill(0xFF);
        assert_eq!(rom_digest(&none, 0, None), Verdict::NotApplicable);
        // an entry over plaintext alone (virtual 0x50020000..=0x5002FFFF reads flash 0x30000..0x40000, past the
        // window) matches and proves nothing of the key
        let mut plain_only = none;
        let md5 = ngfxe_digest::md5(&plain_only[0x3_0000..0x4_0000]);
        put_entry(&mut plain_only, 0, 0x5002_0000, 0x5002_FFFF, md5);
        assert_eq!(rom_digest(&plain_only, 0, None), Verdict::NotApplicable);
        // the core entry beside it: both match, the window is covered
        let mut both = plain_only;
        let md5 = ngfxe_digest::md5(&reading(&both));
        put_entry(&mut both, 1, 0x5000_9000, 0x5003_FFFF, md5);
        assert_eq!(rom_digest(&both, 0, None), Verdict::Pass);
        // no window named
        let mut no_window = c;
        no_window[0x174..0x17C].fill(0);
        assert_eq!(rom_digest(&no_window, 0, None), Verdict::NotApplicable);
    }
}
