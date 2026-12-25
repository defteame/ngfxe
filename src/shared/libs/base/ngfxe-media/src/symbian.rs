// SPDX-License-Identifier: MPL-2.0

//! A Symbian app's installation file (`.sis`) as far as a person is told of it: the app's name. The phone's own installer
//! reads the rest, and it alone decides whether the file is for it.
//!
//! The layout is that of the releases up to Symbian OS 8, little-endian, each pointer an offset from the file's start
//! \[D: read on the files of two installation-file makers, for Series 60, 80 and 90 and UIQ\]:
//!
//! | At | Holds |
//! |---|---|
//! | `0x08` | the installer's UID, `0x10000419` |
//! | `0x12` | how many languages the file is in, two bytes |
//! | `0x24` | the options, two bytes: bit 0 set, its texts are UTF-16, else one byte a character |
//! | `0x30` | the pointer to the languages' codes, two bytes each (1 is English) |
//! | `0x40` | the pointer to the name's record: its length in bytes in each language, then a pointer to it in each |
//!
//! From version 9 on the file is of another form, its name inside a packed part: none is read there.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u16, le_u32};

/// The UID of the installer such a file is for.
const INSTALLER: u32 = 0x1000_0419;

/// English, by the language codes of the format.
const ENGLISH: u16 = 1;

/// The longest name read, bytes.
const NAME_MAX: usize = 512;

/// The name of the app the installation file `b` holds: the English one, else its first language's. `None` where the
/// file gives none that reads as a line of text, or is of the later form.
#[must_use]
pub fn app_name(b: &[u8]) -> Option<String> {
    if le_u32(b, 0x08)? != INSTALLER {
        return None;
    }
    let languages = usize::from(le_u16(b, 0x12)?);
    let utf16 = le_u16(b, 0x24)? & 1 == 1;
    let codes = pointer(b, 0x30)?;
    let english =
        (0..languages).find(|&k| k.checked_mul(2).and_then(|k| le_u16(b, codes.checked_add(k)?)) == Some(ENGLISH));
    let k = english.unwrap_or(0);
    // the lengths, one a language, then the pointers
    let record = pointer(b, 0x40)?;
    let field = |n: usize| pointer(b, n.checked_mul(4)?.checked_add(record)?);
    let len = field(k).filter(|n| *n <= NAME_MAX)?;
    let at = field(languages.checked_add(k)?)?;
    let raw = b.get(at..at.checked_add(len)?)?;
    let name = if utf16 {
        let units: Vec<u16> = (0..len / 2).filter_map(|i| le_u16(raw, i.checked_mul(2)?)).collect();
        String::from_utf16(&units).ok()?
    } else {
        raw.iter().copied().map(char::from).collect()
    };
    let name = name.trim();
    (!name.is_empty() && !name.chars().any(char::is_control)).then(|| String::from(name))
}

/// The four bytes at `at` as an offset or a length.
fn pointer(b: &[u8], at: usize) -> Option<usize> {
    usize::try_from(le_u32(b, at)?).ok()
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::vec;

    use super::*;

    /// An installation file of no files, its name `names` by language code, UTF-16 or a byte a character.
    fn file(names: &[(u16, &str)], utf16: bool) -> Vec<u8> {
        let mut b = vec![0u8; 100];
        b[4..8].copy_from_slice(&0x1000_3A12u32.to_le_bytes());
        b[8..12].copy_from_slice(&INSTALLER.to_le_bytes());
        b[0x12] = names.len() as u8;
        b[0x24] = u8::from(utf16);
        b[0x30] = 100;
        names.iter().for_each(|(code, _)| b.extend(code.to_le_bytes()));
        let texts: Vec<Vec<u8>> = names
            .iter()
            .map(|(_, n)| match utf16 {
                true => n.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                false => n.bytes().collect(),
            })
            .collect();
        b[0x40] = b.len() as u8;
        texts.iter().for_each(|t| b.extend((t.len() as u32).to_le_bytes()));
        let mut at = b.len() + 4 * texts.len();
        for t in &texts {
            b.extend((at as u32).to_le_bytes());
            at += t.len();
        }
        texts.iter().for_each(|t| b.extend(t));
        b
    }

    #[test]
    fn the_name_is_the_english_one_else_the_first() {
        let name = |names: &[(u16, &str)]| app_name(&file(names, true));
        assert_eq!(name(&[(1, "Net test")]).as_deref(), Some("Net test"));
        assert_eq!(name(&[(3, "Netztest"), (1, "Net test")]).as_deref(), Some("Net test"));
        assert_eq!(name(&[(3, " Prüfung "), (2, "Essai")]).as_deref(), Some("Prüfung"));
        assert_eq!(app_name(&file(&[(1, "Old one")], false)).as_deref(), Some("Old one"));
    }

    #[test]
    fn a_file_that_gives_no_name_has_none() {
        let good = file(&[(1, "Net test")], true);
        assert_eq!(app_name(&file(&[], true)), None);
        assert_eq!(app_name(&file(&[(1, "")], true)), None);
        assert_eq!(app_name(&file(&[(1, "two\nlines")], true)), None);
        // the later form, and any other file
        assert_eq!(app_name(b"\x7A\x1A\x20\x10\0\0\0\0\0\0\0\0\0\0\0\0"), None);
        assert_eq!(app_name(b"PK\x03\x04"), None);
        // cut short anywhere, a length or a pointer past its end
        (0..good.len()).for_each(|n| assert_eq!(app_name(&good[..n]), None, "{n} bytes"));
        for at in [0x30, 0x40] {
            let mut b = good.clone();
            b[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            let name = app_name(&b);
            assert!(name.is_none() || at == 0x30, "{name:?}");
        }
    }
}
