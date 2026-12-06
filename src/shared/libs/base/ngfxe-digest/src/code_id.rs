// SPDX-License-Identifier: MPL-2.0

//! [`CodeId`]: the identity of a program an image carries, a SHA-256. The tools compute and count it, the phones'
//! descriptors state it and the DSP stand-in admits on it, so both tracks share the type.

use core::fmt;

use ngfxe_bytes::hex::{Hex, unhex};

/// The identity of a program as an image holds it: the SHA-256 of its bytes, delimited by the image platform's reader
/// (per image platform and slot for a DSP program: `ngfxe_fw_mcu::dsp::code::code_id` on the DCT-4 line).
///
/// Two builds with one `CodeId` in a slot run one DSP program there; the census (`ngfxe-fw-census`, its generated table
/// `ngfxe_fw_kb::census`) counts the distinct ones per product, and an HLE's admission keys on it. A digest only: it
/// says nothing of the program's content.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CodeId(pub [u8; 32]);

impl CodeId {
    /// The digest.
    #[must_use]
    pub const fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The identity `text` spells: 64 hexadecimal digits of either case (`ngfxe_bytes::hex::unhex`).
    #[must_use]
    pub const fn from_hex(text: &str) -> Option<CodeId> {
        match unhex(text) {
            Some(d) => Some(CodeId(d)),
            None => None,
        }
    }

    /// The identity a constant spells ([`CodeId::from_hex`]), such as a product file's or an HLE layout's, copied from
    /// the census: a text that is not 64 hexadecimal digits does not compile where the constant is evaluated.
    ///
    /// # Panics
    /// On a malformed text: at compile time, in a `const`.
    #[must_use]
    #[allow(clippy::panic)] // const-evaluated: a malformed literal fails the build, never a run
    pub const fn of_hex(text: &str) -> CodeId {
        match CodeId::from_hex(text) {
            Some(id) => id,
            None => panic!("a program identity is 64 hexadecimal digits"),
        }
    }
}

impl fmt::Display for CodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&Hex(&self.0), f)
    }
}

impl fmt::Debug for CodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CodeId({self})")
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::format;

    use super::CodeId;

    #[test]
    fn a_code_id_prints_as_hex_and_reads_back() {
        let mut d = [0u8; 32];
        for (i, b) in d.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(9).wrapping_add(1);
        }
        let id = CodeId(d);
        let text = format!("{id}");
        assert_eq!(text.len(), 64);
        assert!(text.starts_with("010a131c"));
        assert_eq!(CodeId::from_hex(&text), Some(id));
        assert_eq!(CodeId::from_hex(&text.to_ascii_uppercase()), Some(id));
        assert_eq!(format!("{id:?}"), format!("CodeId({text})"));
        assert_eq!(CodeId::from_hex("zz"), None);
        assert_eq!(CodeId::from_hex(&text[..62]), None);
        assert_eq!(CodeId::from_hex(&format!("{}g0", &text[..62])), None);
        const ID: CodeId = CodeId::of_hex("010a131c252e374049525b646d767f88919aa3acb5bec7d0d9e2ebf4fd060f18");
        assert_eq!(ID, id, "a constant's");
    }
}
