// SPDX-License-Identifier: MPL-2.0

//! [`FormatId`]: `<family>.<format>[.<variant>]`, lower-case.

use core::fmt;

/// The FormatId family prefixes, each a format crate's (`ngfxe-fmt-<family>`) but `phone.`, a phone's whole flash images
/// and the volumes in them, composed by the facade from several format crates; and `raw.`: the family of images that are
/// recognised by a header line and never opened, whose one format (`raw.tdma-crypted`) fmt-phoenix registers.
pub const FAMILIES: [&str; 9] = [
    "installer",
    "archive",
    "dp",
    "phoenix",
    "ppm",
    "pm",
    "symbian",
    "phone",
    "raw",
];

/// A format's stable id, e.g. `installer.pftw4`, `phoenix.a2`, `dp.dpc`. Construct with [`FormatId::new`], which
/// checks the grammar at compile time when used in a `const`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FormatId(&'static str);

impl FormatId {
    /// Wraps `id`.
    ///
    /// # Panics
    /// When `id` is not `<family>.<name>[.<more>]` with a known family and characters `[a-z0-9.-]`; in a `const` this
    /// is a compile-time error, which is its intended use.
    #[must_use]
    pub const fn new(id: &'static str) -> Self {
        assert!(
            is_valid(id),
            "FormatId: expected `<family>.<name>` with a known family, [a-z0-9.-]"
        );
        FormatId(id)
    }

    /// The id text.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// The family prefix (`installer`, `archive`, …).
    #[must_use]
    pub fn family(self) -> &'static str {
        self.0.split('.').next().unwrap_or(self.0)
    }
}

impl fmt::Display for FormatId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl fmt::Debug for FormatId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FormatId({})", self.0)
    }
}

/// Whether `id` follows the FormatId grammar with a known family (usable in `const`).
#[must_use]
// const code cannot call `get`; every index is below its loop's `len` bound
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
pub const fn is_valid(id: &str) -> bool {
    let b = id.as_bytes();
    // the family: bytes up to the first '.'
    let mut dot = 0;
    while dot < b.len() && b[dot] != b'.' {
        dot += 1;
    }
    if dot == 0 || dot + 1 >= b.len() {
        return false;
    }
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'.' || c == b'-') {
            return false;
        }
        if c == b'.' && (i + 1 == b.len() || b[i + 1] == b'.') {
            return false;
        }
        i += 1;
    }
    let mut f = 0;
    while f < FAMILIES.len() {
        let fam = FAMILIES[f].as_bytes();
        if fam.len() == dot {
            let mut j = 0;
            let mut same = true;
            while j < dot {
                if fam[j] != b[j] {
                    same = false;
                }
                j += 1;
            }
            if same {
                return true;
            }
        }
        f += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{FormatId, is_valid};

    #[test]
    fn grammar() {
        assert!(is_valid("installer.pftw4"));
        assert!(is_valid("archive.zip.nfp"));
        assert!(is_valid("raw.tdma-crypted"));
        assert!(is_valid("dp.dpc"));
        assert!(!is_valid("installer"));
        assert!(!is_valid("installer."));
        assert!(!is_valid("Installer.pe"));
        assert!(!is_valid("bogus.pe"));
        assert!(!is_valid("mcu.bin"));
        assert!(!is_valid("archive..zip"));
        assert!(!is_valid(".zip"));
        const PE: FormatId = FormatId::new("installer.pe");
        assert_eq!(PE.family(), "installer");
        assert_eq!(PE.as_str(), "installer.pe");
        assert_eq!(alloc::format!("{PE}"), "installer.pe");
    }

    #[test]
    #[should_panic(expected = "FormatId")]
    fn a_bad_id_is_refused() {
        let id = alloc::string::String::from("nope.x");
        let _ = FormatId::new(alloc::boxed::Box::leak(id.into_boxed_str()));
    }
}
