// SPDX-License-Identifier: MPL-2.0

//! FBUS v2 frames found in a byte stream: the one receive scan of the PC's sessions and of whoever only watches a cable.
//!
//! The scan skips one byte at a time past a frame for another device, one longer than [`LEN_MAX`] and one whose checksum
//! fails, so it resynchronises on the next frame id (gnokii 0.6.31 `common/links/fbus.c`, Gammu 1.42
//! `libgammu/protocol/nokia/fbus2.c`, read for facts only).

use alloc::vec::Vec;

use crate::fbus::{CKSUM_BYTES, FRAME_ID, HDR_BYTES, SPLIT_LOADER, checksum};

/// The longest counted block the scan accepts: the loader's split.
pub const LEN_MAX: usize = SPLIT_LOADER as usize;

/// A frame the scan took.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RawFrame {
    /// The device it is for.
    pub dest: u8,
    /// The message type.
    pub typ: u8,
    /// The counted block (for a message: the payload, then frames-to-go and the sequence byte).
    pub block: Vec<u8>,
    /// The whole frame, checksums included.
    pub raw: Vec<u8>,
}

impl RawFrame {
    /// Its frames-to-go and sequence bytes; `None` for a block too short to have them.
    #[must_use]
    pub fn trailer(&self) -> Option<(u8, u8)> {
        match self.block.as_slice() {
            [.., ftg, seq] => Some((*ftg, *seq)),
            _ => None,
        }
    }
}

/// The receive scan: bytes in, frames out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    buf: Vec<u8>,
    /// The device whose frames it takes; `None`: every one's.
    only: Option<u8>,
    /// Frames dropped for a failed checksum.
    pub bad: u32,
}

impl Scan {
    /// An empty scan of the frames for `dest`.
    #[must_use]
    pub fn of(dest: u8) -> Scan {
        Scan {
            only: Some(dest),
            ..Scan::default()
        }
    }

    /// Buffers bytes that arrived.
    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// The next whole frame buffered, if there is one.
    pub fn next_frame(&mut self) -> Option<RawFrame> {
        const HDR: usize = HDR_BYTES as usize;
        loop {
            let Some(i) = self.buf.iter().position(|&b| b == FRAME_ID) else {
                self.buf.clear();
                return None;
            };
            self.buf.drain(..i);
            let &[_, dest, _, typ, hi, lo, ..] = self.buf.as_slice() else {
                return None;
            };
            let n = usize::from(u16::from_be_bytes([hi, lo]));
            let body = HDR + n + (n & 1);
            if n > LEN_MAX || self.only.is_some_and(|d| d != dest) {
                self.buf.remove(0); // not a frame for us: resynchronise
                continue;
            }
            let total = body + CKSUM_BYTES as usize;
            if self.buf.len() < total {
                return None;
            }
            if checksum(&self.buf[..body]) != (self.buf[body], self.buf[body + 1]) {
                self.bad += 1;
                self.buf.remove(0);
                continue;
            }
            let raw: Vec<u8> = self.buf.drain(..total).collect();
            return Some(RawFrame {
                dest,
                typ,
                block: raw[HDR..HDR + n].to_vec(),
                raw,
            });
        }
    }
}
