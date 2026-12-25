// SPDX-License-Identifier: MPL-2.0

//! FBUS v2 frames as the PC's sessions write and read them.
//!
//! The framing is the FBUS codec's (`ngfxe_phonet::fbus`), and so is the receive scan ([`Scan`]); this module adds owned
//! frames ([`build_frame`]). The scripted PC (`ngfxe_emu_script::fbus::pc`) uses the codec's `FbusTx` and `FbusRx`
//! instead. Where the two differ, each choice is deliberate:
//!
//! | | this session | the codec's `FbusTx` and `FbusRx` |
//! |---|---|---|
//! | a message of no octets | one empty frame in either dialect ([`super::link::Link::send_with`]) | none under Gammu's dialect, one under gnokii's |
//! | the longest counted block read | [`LEN_MAX`], 1,024 | `MAX_BLOCK`, 1,026: the loader's split and two trailer octets |
//! | a first frame with frames-to-go 0 | a whole message | refused (`ErrSequence`) |
//! | a next frame | taken without a first frame; frames-to-go 1 (or 0) ends the message; countdown unchecked | refused (`ErrSequence`) unless a message is open and frames-to-go counts down by one |
//! | messages of two types at once | one open message per type | one at a time: another type's first frame starts over, its next frame is refused (`ErrTypeMix`, or `ErrSequence` when frames-to-go does not fit) |
//! | the type and the sequence byte of the frame before | a retransmission: ACKed again, not kept | a repeated first frame restarts its message, a repeated next frame is refused (`ErrSequence`) |
//! | frames ACKed | all but ACKs, the trace (0x00) included | all but ACKs and the trace (`type_needs_ack`) |
//! | reading | a buffer scan that resynchronises on the frame id | a byte-at-a-time state machine over fixed buffers |
//! | a checksum failure | counted; the scan resumes from the frame's second byte | counted; the frame is skipped whole (`ErrChecksum`) |
//!
//! The scan also skips one byte at a time past a frame for another device or longer than [`LEN_MAX`] (gnokii 0.6.31
//! `common/links/fbus.c`, Gammu 1.42 `libgammu/protocol/nokia/fbus2.c`, read for facts only).

use alloc::vec::Vec;

use ngfxe_phonet::fbus;
/// The codec's wire constants: the frame id, the phone's and the PC's device ids (the PC's as gnokii and Gammu
/// hard-code it), the ACK type.
pub use ngfxe_phonet::fbus::{DEV_PC, DEV_PHONE, FRAME_ID, TYPE_ACK};

/// Payload bytes per frame, both directions: the codec's normal split.
pub const BLOCK_MAX: usize = fbus::SPLIT_NORMAL as usize;
/// gnokii's `FBUS_FRAME_HEADER`: the three bytes that open most requests (the codec's ISI PC header).
pub use ngfxe_phonet::isi::PC_HEADER as HEADER;
/// The receive scan, and what it takes ([`ngfxe_phonet::scan`]); the PC's is [`pc_scan`].
pub use ngfxe_phonet::scan::{LEN_MAX, RawFrame, Scan};

/// FBUS v2's checksums: the XOR of the even-indexed bytes and the XOR of the odd-indexed ones, frame id included.
pub use ngfxe_phonet::fbus::checksum;

/// One frame from the PC to the phone: header, `block`, a pad byte when the block's length is odd, the checksums.
#[must_use]
pub fn build_frame(typ: u8, block: &[u8]) -> Vec<u8> {
    build_frame_to(typ, block, DEV_PHONE, DEV_PC)
}

/// [`build_frame`] with given addresses. A block past the codec's `MAX_BLOCK` builds nothing; a session's blocks are
/// at most [`BLOCK_MAX`] and two octets.
#[must_use]
pub fn build_frame_to(typ: u8, block: &[u8], dest: u8, src: u8) -> Vec<u8> {
    let mut f = alloc::vec![0u8; fbus::frame_bytes(u16::try_from(block.len()).unwrap_or(u16::MAX)) as usize];
    let n = fbus::encode_frame(&mut f, FRAME_ID, dest, src, typ, block);
    f.truncate(n as usize);
    f
}

/// The scan of the frames for the PC.
#[must_use]
pub fn pc_scan() -> Scan {
    Scan::of(DEV_PC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_built_byte_for_byte() {
        // GetModel (0x1B 07) as gnokii's first frame of a session: sequence 0x60 (0x40 first frame, 0x20 its one-shot)
        let f = build_frame(0x1B, &[0x00, 0x01, 0x00, 0x07, 0x01, 0x00, 0x01, 0x60]);
        assert_eq!(
            f,
            [
                0x1E, 0x00, 0x0C, 0x1B, 0x00, 0x08, 0x00, 0x01, 0x00, 0x07, 0x01, 0x00, 0x01, 0x60, 0x12, 0x75
            ]
        );
        let a = build_frame(TYPE_ACK, &[0x1B, 0x00]);
        assert_eq!(a, [0x1E, 0x00, 0x0C, 0x7F, 0x00, 0x02, 0x1B, 0x00, 0x09, 0x7D]);
        // an odd block takes a pad byte before the checksums (Gammu's model request)
        let odd = build_frame(0xD1, &[0x00, 0x01, 0x00, 0x03, 0x00, 0x01, 0x40]);
        assert_eq!(
            odd,
            [
                0x1E, 0x00, 0x0C, 0xD1, 0x00, 0x07, 0x00, 0x01, 0x00, 0x03, 0x00, 0x01, 0x40, 0x00, 0x52, 0xD5
            ]
        );
    }

    #[test]
    fn the_scan_resynchronises_and_drops_bad_frames() {
        let good = build_frame_to(0x1B, &[1, 2, 3, 0x01, 0x41], DEV_PC, DEV_PHONE);
        let mut bad = good.clone();
        let k = bad.len() - 1;
        bad[k] ^= 0xFF;
        let other = build_frame_to(0x1B, &[1, 0x01, 0x42], 0x10, DEV_PHONE);
        let mut s = pc_scan();
        s.push(&[0x55, 0x55]);
        s.push(&other);
        s.push(&bad);
        s.push(&good[..5]);
        assert_eq!(s.next_frame(), None);
        s.push(&good[5..]);
        let f = s.next_frame().expect("the good frame");
        assert_eq!((f.typ, f.block.as_slice()), (0x1B, &[1u8, 2, 3, 0x01, 0x41][..]));
        assert_eq!(f.raw, good);
        assert_eq!(s.bad, 1);
        assert_eq!(s.next_frame(), None);
    }
}
