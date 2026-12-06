// SPDX-License-Identifier: MPL-2.0

//! The WAP binary XML writer for the provisioning documents (WAP-192-WBXML-20010725-a): the header, tags with
//! attributes and content, inline strings. No entities or extensions; a string table only in tests (the
//! specifications' examples use one). A document is written in order and the caller closes what it opens
//! ([`Writer::end`]). Multi-byte integers (`mb_u_int32`, WAP-192 §5.1) are WSP's uintvar (WAP-230 §8.1.2,
//! `ngfxe_ipnet::wsph::put_uintvar`).

use alloc::vec::Vec;

use ngfxe_ipnet::wsph::put_uintvar;

/// Global token: change the tag or attribute code page (WAP-192 §5.8.4.7.2, Table 3).
pub const SWITCH_PAGE: u8 = 0x00;
/// Global token: end of an attribute list or of an element's content.
pub const END: u8 = 0x01;
/// Global token: a NUL-terminated inline string follows, in the document's charset.
pub const STR_I: u8 = 0x03;
/// Global token: a string table offset follows as an `mb_u_int32` (WAP-192 §5.8.4.1, Table 4).
#[cfg(test)]
const STR_T: u8 = 0x83;
/// The tag token's bit 7: the element has attributes (WAP-192 §5.8.2).
pub const HAS_ATTRS: u8 = 0x80;
/// The tag token's bit 6: the element has content.
pub const HAS_CONTENT: u8 = 0x40;
/// The charset's IANA MIBenum: UTF-8 (WAP-192 §5.6; IANA character sets).
pub const UTF8: u32 = 106;
/// The public identifier code for an unknown or missing one (WAP-192 §7.2, Table 2).
pub const PUBLIC_UNKNOWN: u32 = 0x01;

/// A WBXML document being written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Writer {
    out: Vec<u8>,
}

impl Writer {
    /// The header (WAP-192 §5.3): `version` (major version less one in the high nibble, minor in the low: `0x01` is
    /// 1.1, `0x03` 1.3), the public identifier's well-known code, the charset's MIBenum, and an empty string table
    /// (length 0).
    #[must_use]
    pub fn new(version: u8, public_id: u32, charset: u32) -> Writer {
        let mut out = Vec::with_capacity(256);
        out.push(version);
        put_uintvar(&mut out, public_id);
        put_uintvar(&mut out, charset);
        out.push(0);
        Writer { out }
    }

    /// The header with a string table (WAP-192 §5.7: length, then bytes; [`Writer::str_t`] refers into it).
    #[cfg(test)]
    pub(crate) fn with_strings(version: u8, public_id: u32, charset: u32, strtbl: &[u8]) -> Writer {
        let mut w = Writer::new(version, public_id, charset);
        w.out.pop();
        put_uintvar(&mut w.out, strtbl.len() as u32);
        w.out.extend_from_slice(strtbl);
        w
    }

    /// A tag token with its attribute and content bits (WAP-192 §5.8.2).
    pub fn tag(&mut self, token: u8, attrs: bool, content: bool) -> &mut Self {
        let mut t = token & 0x3F;
        if attrs {
            t |= HAS_ATTRS;
        }
        if content {
            t |= HAS_CONTENT;
        }
        self.out.push(t);
        self
    }

    /// One raw token: an attribute start or value token, or a global one.
    pub fn token(&mut self, t: u8) -> &mut Self {
        self.out.push(t);
        self
    }

    /// An inline string (`STR_I`, WAP-192 §5.8.4.1): the bytes in the document's charset, then a NUL.
    pub fn str_i(&mut self, s: &[u8]) -> &mut Self {
        self.out.push(STR_I);
        self.out.extend_from_slice(s);
        self.out.push(0);
        self
    }

    /// A string table reference (`STR_T`): the string at `offset` in the table.
    #[cfg(test)]
    pub(crate) fn str_t(&mut self, offset: u32) -> &mut Self {
        self.out.push(STR_T);
        put_uintvar(&mut self.out, offset);
        self
    }

    /// `END`: closes an attribute list or an element.
    pub fn end(&mut self) -> &mut Self {
        self.out.push(END);
        self
    }

    /// `SWITCH_PAGE` to code page `page`.
    pub fn page(&mut self, page: u8) -> &mut Self {
        self.out.push(SWITCH_PAGE);
        self.out.push(page);
        self
    }

    /// The document's bytes.
    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_document() {
        let mut w = Writer::new(0x01, PUBLIC_UNKNOWN, UTF8);
        w.tag(0x05, false, true)
            .tag(0x06, true, false)
            .token(0x07)
            .str_i(b"ab")
            .end()
            .end();
        assert_eq!(
            w.finish(),
            [
                0x01, 0x01, 0x6A, 0x00, 0x45, 0x86, 0x07, 0x03, b'a', b'b', 0x00, 0x01, 0x01
            ]
        );
    }
}
