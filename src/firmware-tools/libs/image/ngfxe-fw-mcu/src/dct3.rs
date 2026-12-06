// SPDX-License-Identifier: MPL-2.0

//! DCT-3 flash image facts (`mcu.dct3`): which firmware a DCT-3 image is, read from the image.
//!
//! ```text
//! flash     CPU address 0x200000 = image offset 0 (the MCU's flash base; FIASCO blocks sit at address − 0x200000)
//! version   32 bytes at image offset 0x1FC: "V " version(5) "\n" date "\n" TYPE "\n" "(c) NMP." NUL
//!           version: two digits, a dot, two digits, the first possibly a space ("V  5.31", "V 05.84"), or one
//!           digit, a dot, three digits (the 1999 builds: "V 4.100"); date: DD-MM-YY, or DD-Mon-YY (the TDMA
//!           builds: "22-Apr-02")
//! fw id     FNV-1a-32 over those 32 bytes (the consumer's firmware id)
//! PPM       "PPM\0" ‖ banner[36] ‖ letter[4] at a language pack's base (the DCT-4 v0 header's layout):
//!           the banner is the same "V …\nDD-MM-YY\nTYPE\n(c) NMP." block, the letter the variant (A, B, …)
//! ```
//!
//! Raw images (a flat MCU image with flash offset 0 at byte 0, or a raw language pack with `PPM\0` at 0, in zips and
//! InstallShield sets) are identified here too: no container format claims a flat MCU image.
//!
//! Where the block is: at `0x1FC` in the images of the later DCT-3 builds (102 of the corpus's 193 MCU images \[C\]);
//! elsewhere in the older ones (the version block sits in the image's data, `0x9B5EC` in one measured MCU). So
//! [`version`] looks at `0x1FC` first and then searches the image for the grammar; the method is reported with the
//! answer ([`Found`]), and a search that finds two blocks naming different products answers nothing.
//!
//! Measured on the DCT-3 corpus: every MCU file of every installer family, the header's position, the fw ids as a
//! hash-only golden.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_digest::fnv::{FNV1A32_OFFSET, fnv1a32};

/// The CPU address of image offset 0.
pub const FLASH_BASE: u32 = 0x0020_0000;
/// Where the version block sits in the later builds' images.
pub const VERSION_OFFSET: usize = 0x1FC;
/// The version block's length (the fw id's window).
pub const VERSION_LEN: usize = 32;
/// The PPM header's magic.
pub const PPM_MAGIC: &[u8; 4] = b"PPM\0";
/// The PPM banner's offset and length in the header.
const PPM_BANNER: core::ops::Range<usize> = 4..0x28;
/// The PPM letter's offset and length in the header.
const PPM_LETTER: core::ops::Range<usize> = 0x28..0x2C;
/// The copyright line that closes a version block.
pub const COPYRIGHT: &[u8] = b"(c) NMP.";

/// How the version block was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// At `0x1FC`.
    Fixed,
    /// By searching the image (the older builds).
    Searched,
}

/// A version block, verbatim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// Where it starts in the image.
    pub offset: usize,
    /// How it was found.
    pub found: Found,
    /// The version field without `V `, as written (`05.84`, ` 5.31`, `4.100`), trimmed: `05.84`, `5.31`, `4.100`.
    pub version: String,
    /// The date field, `DD-MM-YY` (`DD-Mon-YY` in the TDMA builds).
    pub date: String,
    /// The type designator field (`NSM-3`).
    pub product: String,
    /// Whether the copyright line follows the designator.
    pub copyright: bool,
    /// The 32 bytes at `offset` (the fw id's window; zero-padded past the end of a short image).
    pub window: [u8; VERSION_LEN],
}

impl Version {
    /// The firmware id: FNV-1a-32 over the 32-byte window.
    #[must_use]
    pub fn fw_id(&self) -> u32 {
        fw_id(&self.window)
    }

    /// The version as `MM.mm` with a leading zero (`5.31` → `05.31`), the form the file names spell.
    #[must_use]
    pub fn normalised(&self) -> String {
        if self.version.len() == 4 {
            let mut s = String::from("0");
            s.push_str(&self.version);
            s
        } else {
            self.version.clone()
        }
    }
}

/// FNV-1a-32 over `window` (`ngfxe-digest`'s fold).
#[must_use]
pub fn fw_id(window: &[u8; VERSION_LEN]) -> u32 {
    fnv1a32(FNV1A32_OFFSET, window)
}

fn at(b: &[u8], i: usize) -> Option<u8> {
    b.get(i).copied()
}

/// The version block's grammar at `p` of `b`: `(version, date, product, copyright)` when it matches.
fn block_at(b: &[u8], p: usize) -> Option<(String, String, String, bool)> {
    let text =
        |r: core::ops::Range<usize>| -> Option<String> { Some(b.get(r)?.iter().map(|&c| char::from(c)).collect()) };
    if b.get(p..p.checked_add(2)?)? != b"V " {
        return None;
    }
    // version: [ 0-9][0-9] . [0-9][0-9] or [0-9] . [0-9][0-9][0-9], then \n
    let v = p.checked_add(2)?;
    let d = |i: usize| at(b, i).is_some_and(|c| c.is_ascii_digit());
    let two_two = (d(v) || at(b, v) == Some(b' '))
        && d(v.checked_add(1)?)
        && at(b, v.checked_add(2)?) == Some(b'.')
        && d(v.checked_add(3)?)
        && d(v.checked_add(4)?);
    let one_three = d(v)
        && at(b, v.checked_add(1)?) == Some(b'.')
        && d(v.checked_add(2)?)
        && d(v.checked_add(3)?)
        && d(v.checked_add(4)?);
    if !(two_two || one_three) || at(b, v.checked_add(5)?) != Some(b'\n') {
        return None;
    }
    // date: DD-MM-YY or DD-Mon-YY, then \n
    let dt = v.checked_add(6)?;
    let shape = |pattern: &[u8]| -> bool {
        pattern.iter().enumerate().all(|(k, want)| {
            dt.checked_add(k).and_then(|i| at(b, i)).is_some_and(|c| match want {
                b'9' => c.is_ascii_digit(),
                b'A' => c.is_ascii_uppercase(),
                b'a' => c.is_ascii_lowercase(),
                w => c == *w,
            })
        })
    };
    let date_len = if shape(b"99-99-99\n") {
        8
    } else if shape(b"99-Aaa-99\n") {
        9
    } else {
        return None;
    };
    // product: 2..=4 capitals, '-', 1..=3 digits, up to 2 capitals, then \n
    let pr = dt.checked_add(date_len)?.checked_add(1)?;
    let mut i = pr;
    let caps = |i: &mut usize, max: usize| {
        let mut n = 0usize;
        while n < max && at(b, *i).is_some_and(|c| c.is_ascii_uppercase()) {
            *i = i.saturating_add(1);
            n = n.saturating_add(1);
        }
        n
    };
    let letters = caps(&mut i, 4);
    if letters < 2 || at(b, i) != Some(b'-') {
        return None;
    }
    i = i.checked_add(1)?;
    let mut digits = 0usize;
    while digits < 3 && at(b, i).is_some_and(|c| c.is_ascii_digit()) {
        i = i.checked_add(1)?;
        digits = digits.saturating_add(1);
    }
    if digits == 0 {
        return None;
    }
    let _ = caps(&mut i, 2);
    if at(b, i) != Some(b'\n') {
        return None;
    }
    let copyright = b.get(i.checked_add(1)?..i.checked_add(1)?.checked_add(COPYRIGHT.len())?) == Some(COPYRIGHT);
    Some((
        String::from(text(v..v.checked_add(5)?)?.trim_start()),
        text(dt..dt.checked_add(date_len)?)?,
        text(pr..i)?,
        copyright,
    ))
}

fn window_at(b: &[u8], p: usize) -> [u8; VERSION_LEN] {
    let mut w = [0u8; VERSION_LEN];
    let have = b.get(p..).unwrap_or_default();
    let n = have.len().min(VERSION_LEN);
    if let (Some(dst), Some(src)) = (w.get_mut(..n), have.get(..n)) {
        dst.copy_from_slice(src);
    }
    w
}

/// Whether the block at `p` is a language pack's banner (right after `PPM\0`), not an MCU image's version block.
fn is_banner(image: &[u8], p: usize) -> bool {
    p.checked_sub(PPM_MAGIC.len())
        .and_then(|s| image.get(s..p))
        .is_some_and(|m| m == PPM_MAGIC)
}

/// The version block of a DCT-3 image (`image[0]` = flash offset 0): at `0x1FC`, else the one block the image
/// holds (a search; blocks that name different products answer `None`). A language pack's banner (the block right
/// after `PPM\0`) is not a version block: [`ppm_header`] reads it.
#[must_use]
pub fn version(image: &[u8]) -> Option<Version> {
    let make = |p: usize, found: Found, (version, date, product, copyright): (String, String, String, bool)| Version {
        offset: p,
        found,
        version,
        date,
        product,
        copyright,
        window: window_at(image, p),
    };
    if let Some(f) = block_at(image, VERSION_OFFSET).filter(|_| !is_banner(image, VERSION_OFFSET)) {
        return Some(make(VERSION_OFFSET, Found::Fixed, f));
    }
    let mut first: Option<Version> = None;
    let mut p = 0usize;
    while let Some(rel) = image.get(p..).and_then(|r| r.windows(2).position(|w| w == b"V ")) {
        let q = p.checked_add(rel)?;
        if let Some(f) = block_at(image, q).filter(|_| !is_banner(image, q)) {
            let v = make(q, Found::Searched, f);
            match &first {
                None => first = Some(v),
                Some(a) if a.product != v.product => return None,
                Some(_) => {}
            }
        }
        p = q.checked_add(1)?;
    }
    first
}

/// A DCT-3 language pack's header (`PPM\0`, banner, letter).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PpmHeader {
    /// The banner's version field, trimmed (`5.31`).
    pub version: String,
    /// The banner's date.
    pub date: String,
    /// The banner's designator.
    pub product: String,
    /// The letter (`A`), cut at the first NUL or `0xFF`.
    pub letter: String,
}

/// The PPM header at the start of `window` (a language pack's base).
#[must_use]
pub fn ppm_header(window: &[u8]) -> Option<PpmHeader> {
    if window.get(..4)? != PPM_MAGIC {
        return None;
    }
    let banner = window.get(PPM_BANNER)?;
    // the banner is the version block without its leading position: parse it in place
    let mut b: Vec<u8> = banner.to_vec();
    b.extend_from_slice(&[0u8; 4]);
    let (version, date, product, _) = block_at(&b, 0)?;
    let letter: String = window
        .get(PPM_LETTER)?
        .iter()
        .take_while(|&&c| c != 0 && c != 0xFF)
        .map(|&c| char::from(c))
        .collect();
    Some(PpmHeader {
        version,
        date,
        product,
        letter,
    })
}

/// What a DCT-3 image or language pack says it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Identity {
    /// An MCU image with its version block.
    Mcu(Version),
    /// A language pack (the header at `offset` of the image).
    Ppm {
        /// Where the header is.
        offset: usize,
        /// The header.
        header: PpmHeader,
    },
}

/// Identifies a DCT-3 flash image (`image[0]` = flash offset 0): its version block, else a language pack's header
/// at `ppm_at` (the pack's own base; `0` for a pack's window).
#[must_use]
pub fn identify(image: &[u8], ppm_at: usize) -> Option<Identity> {
    if let Some(h) = image.get(ppm_at..).and_then(ppm_header) {
        return Some(Identity::Ppm {
            offset: ppm_at,
            header: h,
        });
    }
    version(image).map(Identity::Mcu)
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::{Found, VERSION_OFFSET, fw_id, identify, ppm_header, version};

    fn image_with(at: usize, block: &[u8], len: usize) -> alloc::vec::Vec<u8> {
        let mut img = alloc::vec![0xA5u8; len];
        img[at..at + block.len()].copy_from_slice(block);
        img
    }

    #[test]
    fn the_block_at_its_fixed_offset_and_by_search() {
        let block = b"V 12.34\n01-02-03\nABC-91\n(c) NMP.\0";
        let img = image_with(VERSION_OFFSET, &block[..32], 0x400);
        let v = version(&img).unwrap();
        assert_eq!(
            (
                v.found,
                v.version.as_str(),
                v.date.as_str(),
                v.product.as_str(),
                v.copyright
            ),
            (Found::Fixed, "12.34", "01-02-03", "ABC-91", true)
        );
        assert_eq!(v.fw_id(), fw_id(&v.window));
        let deep = image_with(0x9000, block, 0xA000);
        let v = version(&deep).unwrap();
        assert_eq!((v.found, v.offset), (Found::Searched, 0x9000));
        // a space-padded version field normalises with a leading zero
        let padded = image_with(VERSION_OFFSET, b"V  5.31\n08-03-02\nABC-91\n(c) NMP.", 0x400);
        let v = version(&padded).unwrap();
        assert_eq!((v.version.as_str(), v.normalised().as_str()), ("5.31", "05.31"));
        // two blocks naming different products: no answer
        let mut two = image_with(0x1000, block, 0x3000);
        two[0x2000..0x2000 + 24].copy_from_slice(b"V 12.34\n01-02-03\nXYZ-92\n");
        assert!(version(&two).is_none());
        assert!(version(&[0u8; 0x300]).is_none());
    }

    #[test]
    fn language_pack_headers() {
        let mut w = b"PPM\0V  5.31\n08-03-02\nABC-91\n(c) NMP.\0\xff\xff\xffA\0\xff\xff".to_vec();
        w.resize(0x40, 0xFF);
        let h = ppm_header(&w).unwrap();
        assert_eq!(
            (
                h.version.as_str(),
                h.date.as_str(),
                h.product.as_str(),
                h.letter.as_str()
            ),
            ("5.31", "08-03-02", "ABC-91", "A")
        );
        assert!(matches!(identify(&w, 0), Some(super::Identity::Ppm { offset: 0, .. })));
        assert!(ppm_header(b"PPM\0garbage").is_none());
    }
}
