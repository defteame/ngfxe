// SPDX-License-Identifier: MPL-2.0

//! Enciphered TDMA and CDMA flash images (`raw.tdma-crypted`): an ASCII header line
//! `crypted V <version> -<option> <parameter byte>\n`, then ciphertext of an unknown cipher. Recognised and reported
//! `Encrypted{cipher: None}`, never decoded.
//!
//! Measured: the two NHC-1 `.90c` images (`V 0.01`, entropy 7.995 bits per byte after the header), the three `nsc*`
//! members of the corpus's NSC-1/NSC-3 self-extractors and the CDMA `.NEF` members (`V 0.02`); the header line is 20
//! bytes in every one.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource};
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad_magic, read_upto};
use ngfxe_fw_core::{Error, FormatId, KeyState, OpCtx, Outcome, Source};

/// `raw.tdma-crypted`.
pub const CRYPTED: FormatId = FormatId::new("raw.tdma-crypted");
/// The header's magic.
pub const MAGIC: &[u8] = b"crypted V ";
/// The longest header line accepted.
const LINE_MAX: usize = 64;

/// The header line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The tool version (`0.01`, `0.02`).
    pub version: String,
    /// The header's length, its `\n` included: the ciphertext starts here.
    pub len: usize,
}

/// Parses the header line at the start of `b`: the magic, a version of digits and dots, then anything up to the
/// first `\n` within 64 bytes.
#[must_use]
pub fn header(b: &[u8]) -> Option<Header> {
    let rest = b.strip_prefix(MAGIC)?;
    let v = rest.iter().take_while(|c| c.is_ascii_digit() || **c == b'.').count();
    if v == 0 || rest.get(v) != Some(&b' ') {
        return None;
    }
    let nl = b.iter().take(LINE_MAX).position(|&c| c == b'\n')?;
    Some(Header {
        version: rest.get(..v)?.iter().map(|&c| char::from(c)).collect(),
        len: nl.checked_add(1)?,
    })
}

/// An opened crypted image: no entries; the outcome says what is known.
#[derive(Debug)]
struct CryptedContainer {
    header: Header,
    len: u64,
}

impl Container for CryptedContainer {
    fn entries(&self) -> &[Entry] {
        &[]
    }

    fn open_entry(&self, _i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        Err(Error::NotFound)
    }

    fn outcome(&self) -> Outcome {
        Outcome::Encrypted {
            cipher: None,
            key: KeyState::NotApplicable,
            ranges: alloc::vec![self.header.len as u64..self.len],
        }
    }
}

/// The `raw.tdma-crypted` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct CryptedFormat;

impl Format for CryptedFormat {
    fn id(&self) -> FormatId {
        CRYPTED
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if let Some(h) = header(p.head) {
            out.push(
                Candidate::new(CRYPTED, 90, ProbeFit::Exact)
                    .because("the `crypted V <version>` header line", Some(0..h.len as u64)),
            );
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let head = read_upto(src, 0, LINE_MAX as u64)?;
        let header = header(&head).ok_or_else(|| bad_magic(CRYPTED, 0))?;
        Ok(Box::new(CryptedContainer { header, len: src.len() }))
    }
}

#[cfg(test)]
mod tests {
    use super::header;

    #[test]
    fn header_lines() {
        let h = header(b"crypted V 0.01 -b \x84\n\x09\x1e").unwrap();
        assert_eq!((h.version.as_str(), h.len), ("0.01", 20));
        assert!(header(b"crypted V x").is_none());
        assert!(header(b"crypted V 0.02 no newline within the line").is_none());
        assert!(header(b"plain").is_none());
    }
}
