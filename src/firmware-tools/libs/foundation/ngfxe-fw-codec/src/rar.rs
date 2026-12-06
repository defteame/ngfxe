// SPDX-License-Identifier: MPL-2.0

//! RAR's two coders, decoding only: RAR 2.9's ([`unpack29`]: its LZ77 coder, the PPMd blocks it switches into and the
//! RarVM's standard filters, run natively) and RAR 5's ([`unpack5`]: its LZ77 coder and filters). A decoder is kept
//! across one solid run: it decodes a member's whole packed bytes to the size its header states, the members of a run
//! in order, each continuing the run's history or starting it again.
//!
//! Bounded as the other codecs are: a member's output is the size its caller states (the archive reader holds that to
//! its node and expansion limits), a PPMd model at most the memory its caller allows, and every buffer of a member's
//! size or a model's is reserved fallibly. A stream that does not decode is refused in words ([`DecodeError`]); the
//! archive reader places the failure in its member.
//!
//! Where it comes from: ports of libarchive's two RAR readers (BSD-2-Clause, their notices kept in the files ported
//! from them) and of the public-domain PPMd var.H (`ppmd7`); RARLAB's UnRAR source is not read, not ported and not
//! linked (the licensing note; `LICENSING.md`). No encoder is here, and none is in the tests. The RAR container (its
//! headers, its listing and its runs) is `ngfxe-fmt-archive`'s.

mod huff;
mod ppmd7;
pub mod unpack29;
pub mod unpack5;

/// Why a member's bytes do not decode, in words.
///
/// The RAR coders' own error, not a [`CodecError`](crate::CodecError): they keep no input offset or output count to
/// report (a member is decoded whole, into memory), and the archive reader reports the member that fails, not these
/// words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The stream does not decode.
    Data(&'static str),
    /// A check inside the stream disagrees.
    Check(&'static str),
    /// A limit refused.
    Limit(&'static str),
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::DecodeError;
    use super::huff::{Bits, Table};
    use super::{unpack5, unpack29};

    /// A code's lengths that over-subscribe it are refused; a complete code decodes its symbols in canonical order.
    #[test]
    fn a_huffman_code_is_refused_or_read() {
        assert_eq!(
            Table::new(&[1, 1, 1], 7).err(),
            Some(DecodeError::Data("an over-subscribed Huffman code"))
        );
        // lengths 1, 2, 2: codewords 0, 10, 11
        let t = Table::new(&[1, 2, 2], 7).unwrap_or_else(|e| unreachable!("{e:?}"));
        let bytes = [0b0101_1000];
        let mut b = Bits::new(&bytes);
        let got: Vec<u16> = (0..3).map(|_| t.symbol(&mut b).unwrap_or(99)).collect();
        assert_eq!(got, vec![0, 1, 2]);
    }

    /// The decoders refuse damage in words, never decode it.
    #[test]
    fn the_decoders_refuse_in_words() {
        // RAR 5: a block header whose check byte disagrees
        let mut d5 = unpack5::Decoder::new();
        assert_eq!(
            d5.member(&[0xC0, 0x00, 0x05, 1, 2, 3, 4, 5], 5, false, 1 << 17).err(),
            Some(DecodeError::Check("a block header's checksum"))
        );
        // RAR 2.9: a stream of nothing runs past its end
        let mut d29 = unpack29::Decoder::new(1 << 20);
        assert!(matches!(d29.member(&[], 10, false), Err(DecodeError::Data(_))));
        // a solid member with no run before it has no tables
        let mut d5 = unpack5::Decoder::new();
        let flags = 0x40u8; // the last block, no table
        let block = [flags, 0x5A ^ flags ^ 1, 1, 0];
        assert_eq!(
            d5.member(&block, 1, true, 1 << 17).err(),
            Some(DecodeError::Data("a block without tables before any"))
        );
    }
}
