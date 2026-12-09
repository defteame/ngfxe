// SPDX-License-Identifier: MPL-2.0

//! The ISI header: the bytes before an ISI (PhoNet) message's body, as both the phone's cable and its DSP mailbox carry
//! it. An FBUS v2 frame is this header with the cable's media (`0x1E`, [`crate::fbus::FRAME_ID`]) and a trailer; the
//! MCU↔DSP mailbox carries the raw message with [`MEDIA_DSP`]. Every layer that reads the header, on the mailbox or
//! the cable, uses this module.
//!
//! | byte | what |
//! |---|---|
//! | 0 | the media ([`MEDIA_DSP`] on the DSP mailbox, `0x1E` on the cable) |
//! | 1, 2 | the receiving and the sending device ([`DEV_DSP`]: the DSP's) |
//! | 3 | the resource (an FBUS frame's type) |
//! | 4, 5 | the length that follows, big-endian ([`len`]) |
//! | 6, 7 | the receiving and the sending object |
//! | 8 | the transaction id |
//! | 9 | the message id |
//!
//! The body is what follows byte 5, the payload of an FBUS message. A PC's request opens it with [`PC_HEADER`], and the
//! message id is at [`BODY_MSG_ID`].

use alloc::vec;
use alloc::vec::Vec;

/// The media byte of the DSP mailbox.
pub const MEDIA_DSP: u8 = 0x12;
/// The DSP's device byte \[C\].
pub const DEV_DSP: u8 = 0x7C;
/// Bytes before the counted length.
pub const HDR_BYTES: usize = 6;
/// Offset of the media byte.
pub const OFF_MEDIA: usize = 0;
/// Offset of the receiving device.
pub const OFF_RECV_DEV: usize = 1;
/// Offset of the sending device.
pub const OFF_SEND_DEV: usize = 2;
/// Offset of the resource.
pub const OFF_RESOURCE: usize = 3;
/// Offset of the length's high byte.
pub const OFF_LEN_HI: usize = 4;
/// Offset of the length's low byte.
pub const OFF_LEN_LO: usize = 5;
/// Offset of the receiving object.
pub const OFF_RECV_OBJ: usize = 6;
/// Offset of the sending object.
pub const OFF_SEND_OBJ: usize = 7;
/// Offset of the transaction id.
pub const OFF_TID: usize = 8;
/// Offset of the message id.
pub const OFF_MSG_ID: usize = 9;

/// The body's first three bytes in a PC's request: the receiving object `0x00`, the sending object `0x01` and the
/// transaction `0x00` (gnokii's `FBUS_FRAME_HEADER` \[R\]).
pub const PC_HEADER: [u8; 3] = [0x00, 0x01, 0x00];
/// The message id's offset in the body (an FBUS message's payload).
pub const BODY_MSG_ID: usize = OFF_MSG_ID - HDR_BYTES;

/// A PC's request: [`PC_HEADER`], the message id `msg`, then `body`.
#[must_use]
pub fn request(msg: u8, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::from(PC_HEADER);
    v.push(msg);
    v.extend_from_slice(body);
    v
}

/// The length field of `msg` (at least [`HDR_BYTES`] long).
#[inline]
#[must_use]
pub fn len(msg: &[u8]) -> u16 {
    u16::from_be_bytes([msg[OFF_LEN_HI], msg[OFF_LEN_LO]])
}

/// The 16-bit elements a record occupies. It takes the raw length field and masks bit 15, as the firmware's function
/// at `0x01356FCC` does \[C\].
#[inline]
#[must_use]
pub const fn words(raw_len_field: u16) -> u16 {
    ((raw_len_field & 0x7FFF) + 7) >> 1
}

/// A record's header past its media byte, as [`write_header`] lays it out.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Header {
    /// The receiving device.
    pub rdev: u8,
    /// The sending device.
    pub sdev: u8,
    /// The resource.
    pub res: u8,
    /// The receiving object.
    pub robj: u8,
    /// The sending object.
    pub sobj: u8,
    /// The transaction id.
    pub tid: u8,
    /// The message id.
    pub id: u8,
}

/// Writes the DSP mailbox's media byte and `h` into `buf`'s first ten bytes (`buf` at least that long). The length
/// counts the four bytes from the objects on plus `payload_len` (its low 16 bits). Bytes past the ten are left as they
/// are.
pub fn write_header(buf: &mut [u8], h: &Header, payload_len: usize) {
    let len = 4 + payload_len;
    buf[OFF_MEDIA] = MEDIA_DSP;
    buf[OFF_RECV_DEV] = h.rdev;
    buf[OFF_SEND_DEV] = h.sdev;
    buf[OFF_RESOURCE] = h.res;
    buf[OFF_LEN_HI] = (len >> 8) as u8;
    buf[OFF_LEN_LO] = len as u8;
    buf[OFF_RECV_OBJ] = h.robj;
    buf[OFF_SEND_OBJ] = h.sobj;
    buf[OFF_TID] = h.tid;
    buf[OFF_MSG_ID] = h.id;
}

/// A whole record: `h`'s header ([`write_header`]), then `payload`.
#[must_use]
pub fn record(h: &Header, payload: &[u8]) -> Vec<u8> {
    let mut m = vec![0; OFF_MSG_ID + 1];
    write_header(&mut m, h, payload.len());
    m.extend_from_slice(payload);
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorded values: the mailbox's media and the DSP's device byte, a message's length and its elements.
    #[test]
    fn the_header_is_the_recorded_one() {
        assert_eq!((MEDIA_DSP, DEV_DSP, HDR_BYTES), (0x12, 0x7C, 6));
        let mut msg = [0u8; 12];
        msg[OFF_LEN_HI] = 0x00;
        msg[OFF_LEN_LO] = 0x06;
        assert_eq!(len(&msg), 6);
        msg[OFF_LEN_HI] = 0x81;
        assert_eq!(len(&msg), 0x8106);
        // 6 header bytes and the body, in 16-bit elements, rounded up
        assert_eq!([words(0), words(1), words(2), words(6), words(7)], [3, 4, 4, 6, 7]);
        // bit 15 masked, as the firmware does
        assert_eq!(words(0x8006), words(0x0006));
    }

    /// The body as a PC writes it: gnokii's header, and the message id after it.
    #[test]
    fn the_body_opens_with_the_pc_s_header() {
        assert_eq!((PC_HEADER, BODY_MSG_ID), ([0x00, 0x01, 0x00], 3));
        assert_eq!(BODY_MSG_ID, PC_HEADER.len());
        assert_eq!(request(0x12, &[7, 8]), [0x00, 0x01, 0x00, 0x12, 7, 8]);
    }

    /// A record is its header, then its payload; a header written in place leaves the bytes past it as they were.
    #[test]
    fn a_record_is_its_header_then_its_payload() {
        let h = Header {
            rdev: 0x00,
            sdev: DEV_DSP,
            res: 0xF0,
            robj: 0x08,
            sobj: 0x25,
            tid: 0x07,
            id: 0x8A,
        };
        let m = record(&h, &[1, 2, 3]);
        assert_eq!(m, [0x12, 0x00, 0x7C, 0xF0, 0x00, 0x07, 0x08, 0x25, 0x07, 0x8A, 1, 2, 3]);
        assert_eq!(
            (usize::from(len(&m)), usize::from(words(len(&m)))),
            (m.len() - HDR_BYTES, 7)
        );
        let mut slot = [0xEE; 12];
        write_header(&mut slot, &h, 300);
        assert_eq!(slot[..10], [0x12, 0x00, 0x7C, 0xF0, 0x01, 0x30, 0x08, 0x25, 0x07, 0x8A]);
        assert_eq!(
            slot[10..],
            [0xEE, 0xEE],
            "the slot's bytes past the header as they were"
        );
    }
}
