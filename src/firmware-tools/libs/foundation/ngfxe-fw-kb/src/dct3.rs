// SPDX-License-Identifier: MPL-2.0

//! DCT-3 knowledge: what the tools recognise DCT-3 packages and files by. The image facts (the version window, the
//! firmware id, the flash base) are `ngfxe-fw-mcu::dct3`'s; the block grammar is `ngfxe-fmt-phoenix`'s. Nothing here
//! names a product: designators are read from the images and files, and only their prefixes are data.
//!
//! Evidence: `[C]` measured on the DCT-3 corpus (`NGFXE_DCT3_FIRMWARES`, 316 files), `[D]` stated by a cited prior
//! source.

use crate::designator::{DCT3, Designator, Prefix};

/// The longest letter suffix of a DCT-3 designator (`NSM-3D`, `NSD-1AW`): two letters \[C\].
pub const MAX_SUFFIX: usize = 2;

/// The designator prefixes the DCT-3 corpus spells (the prefix table of [`crate::designator::DCT3`]), read from the
/// version headers, PPM banners, restore INIs and installer names \[C\]. Eleven are general-grammar prefixes too
/// (`designator::PREFIXES`); each grammar lists a prefix where it was attested.
#[rustfmt::skip]
pub const PREFIXES: &[Prefix] = &[
    Prefix { id: "NSE", src: "[C] version headers, census:dct3" },
    Prefix { id: "NSM", src: "[C] version headers, census:dct3" },
    Prefix { id: "NHM", src: "[C] version headers, census:dct3" },
    Prefix { id: "NSB", src: "[C] version headers, census:dct3" },
    Prefix { id: "NSK", src: "[C] version headers, census:dct3" },
    Prefix { id: "NME", src: "[C] version headers, census:dct3" },
    Prefix { id: "NPE", src: "[C] version headers, census:dct3" },
    Prefix { id: "NAM", src: "[C] version headers, census:dct3" },
    Prefix { id: "NPM", src: "[C] version headers, census:dct3" },
    Prefix { id: "NSC", src: "[C] restore INIs, census:dct3" },
    Prefix { id: "NHE", src: "[D] prior:work" },
    Prefix { id: "NHC", src: "[C] crypted images, census:dct3" },
    Prefix { id: "NPB", src: "[C] installer titles, census:dct3" },
    Prefix { id: "RAE", src: "[C] installer names, census:dct3" },
    Prefix { id: "RPM", src: "[C] installer names, census:dct3" },
    Prefix { id: "NSD", src: "[C] installer names, census:dct3" },
    Prefix { id: "NPW", src: "[C] installer names, census:dct3" },
    Prefix { id: "NPC", src: "[C] installer names, census:dct3" },
];

/// Whether `prefix` (upper case) is a DCT-3 designator prefix of [`PREFIXES`].
#[must_use]
pub fn is_prefix(prefix: &str) -> bool {
    DCT3.is_prefix(prefix)
}

/// Normalises a DCT-3 designator as the corpus spells it, in a header (`NSM-3`), a file name (`nsm3`, `nhm5`, `nse-1`,
/// `NSM3D`) or a folder (`c:\wintesla\nsm-5`), to `PREFIX-digits[letters]`; `None` for anything else. Only
/// [`PREFIXES`], one to three digits and up to two letters ([`crate::designator::Grammar::normalise`] over DCT-3's
/// grammar).
#[must_use]
pub fn normalise(s: &str) -> Option<Designator> {
    DCT3.normalise(s)
}

/// How a DCT-3 flash file's name says what it holds \[C\]: the extension's last character is `0` for the MCU image
/// (`nsm3_5.310`, `NHM6NX04.160`) and a letter for a language pack (PPM) variant (`nsm3_5.31a`, `.16J`), the PPM's own
/// letter (`PPM\0` header, letter field); the other characters carry the version (`5.31`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileRole {
    /// `…0`: the MCU image (with the default PPM on some models).
    Mcu,
    /// `…<letter>`: a PPM (language) variant.
    Ppm(char),
}

/// The role a DCT-3 flash file's extension names, when it follows the convention: three characters, the version's two
/// digits, then `0` or a letter (`.fls`, `.exe`, `.ini` name nothing).
#[must_use]
pub fn file_role(name: &str) -> Option<FileRole> {
    let ext = name.rsplit_once('.')?.1;
    if ext.len() != 3 || !ext.bytes().take(2).all(|c| c.is_ascii_digit()) {
        return None;
    }
    match ext.chars().last()? {
        '0' => Some(FileRole::Mcu),
        c if c.is_ascii_alphabetic() => Some(FileRole::Ppm(c.to_ascii_uppercase())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    // synthetic designators only (the real spellings are tested in `tests/tables.rs`, `the_dct3_spellings_normalise`)
    use super::{FileRole, file_role, normalise};

    #[test]
    fn designators_normalise() {
        for (s, want) in [
            ("nse91", Some("NSE-91")),
            ("NSE-91", Some("NSE-91")),
            ("nse_91", Some("NSE-91")),
            ("nse91d", Some("NSE-91D")),
            ("NSE", None),
            ("XYZ-91", None),
            ("NSE-9100", None),
            ("NSE-91ABC", None),
        ] {
            assert_eq!(normalise(s).as_ref().map(|d| d.as_str()), want, "{s}");
        }
    }

    #[test]
    fn file_roles_by_extension() {
        assert_eq!(file_role("abc_9.910"), Some(FileRole::Mcu));
        assert_eq!(file_role("abc_9.91a"), Some(FileRole::Ppm('A')));
        assert_eq!(file_role("x.pp"), None);
        assert_eq!(file_role("readme"), None);
        assert_eq!(file_role("abc mcu-9.91.fls"), None, "the version's digits come first");
        assert_eq!(file_role("abc.a1b"), None);
    }
}
