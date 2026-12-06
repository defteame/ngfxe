// SPDX-License-Identifier: MPL-2.0

//! The scripted PC end of an FBUS link: what gnokii or Phoenix does on the far side of the cable, built on the codec's
//! `FbusTx` and `FbusRx` (`ngfxe_phonet::fbus`) alone.
//!
//! It frames messages for the phone, puts a 0x55 preamble before a burst (as gnokii does, to wake the phone's UART),
//! and acknowledges every frame the phone sends it, as both GPL tools do (G fbus2.c:220-221): an unacknowledged phone
//! retransmits, then gives up. Broadcasts (dest 0xFF, such as the phone's type-0xD0 frame once its FBUS is up) go
//! through a second decoder and are reported, never acknowledged.
//!
//! Bytes in, bytes out, one callback per message. The FBUS script ([`super::FbusDriver`]) drives it through the
//! session; the world outside the phone is never in a snapshot. `ngfxe-pc`'s `fbus::link` is the PC's other engine over
//! the codec (its `fbus::frame` says where the two differ). This one lives beside its script because the browser's
//! factory runs an FBUS script in stage A, and `cargo xtask web` refuses `ngfxe-pc` in the browser's modules.

pub use ngfxe_phonet::fbus::{DEV_PC, Dialect};

use alloc::boxed::Box;

use ngfxe_phonet::fbus::{self, FbusEvent, FbusRx, FbusTx};

/// The broadcast destination.
pub const BROADCAST: u8 = 0xFF;
/// A reassembled message, at most.
pub const MSG_MAX: usize = 4096;
/// Bytes queued for the phone, at most.
pub const OUT: usize = 8192;

/// One message from the phone, valid for the duration of the callback.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct ScriptedMsg<'a> {
    /// The FBUS message type: the PhoNet resource.
    pub ty: u8,
    /// Its source.
    pub src: u8,
    /// Its destination.
    pub dest: u8,
    /// The payload, FramesToGo and SeqNo stripped.
    pub data: &'a [u8],
    /// Broadcast (dest 0xFF): reported, not acknowledged.
    pub broadcast: bool,
}

/// The scripted PC end.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScriptedPc {
    /// The transmit side.
    pub tx: FbusTx,
    /// Frames addressed to us.
    pub rx: FbusRx,
    /// Frames broadcast by the phone.
    pub rxb: FbusRx,
    out: Box<[u8; OUT]>,
    out_head: u32,
    out_n: u32,
    /// Messages sent.
    pub n_msgs_sent: u32,
    /// Frames sent.
    pub n_frames_sent: u32,
    /// ACKs sent.
    pub n_acks_sent: u32,
    /// Messages received.
    pub n_msgs_rx: u32,
    /// Broadcasts received.
    pub n_bcast_rx: u32,
    /// ACKs received.
    pub n_acks_rx: u32,
    /// Receive errors (a frame for another device is not one).
    pub n_rx_errors: u32,
    /// The type the last ACK acknowledged.
    pub last_ack_type: u8,
    /// Its sequence.
    pub last_ack_seq: u8,
}

impl ScriptedPc {
    /// A PC end with device id `pc_dev` ([`fbus::DEV_PC`] for gnokii and Gammu, [`fbus::DEV_PC_PHONET`] for Phoenix).
    #[must_use]
    pub fn new(pc_dev: u8, dialect: Dialect) -> ScriptedPc {
        ScriptedPc {
            tx: FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, pc_dev, dialect),
            rx: FbusRx::new(fbus::FRAME_ID, pc_dev, MSG_MAX),
            rxb: FbusRx::new(fbus::FRAME_ID, BROADCAST, MSG_MAX),
            out: Box::new([0; OUT]),
            out_head: 0,
            out_n: 0,
            n_msgs_sent: 0,
            n_frames_sent: 0,
            n_acks_sent: 0,
            n_msgs_rx: 0,
            n_bcast_rx: 0,
            n_acks_rx: 0,
            n_rx_errors: 0,
            last_ack_type: 0,
            last_ack_seq: 0,
        }
    }

    /// Bytes queued for the phone.
    #[must_use]
    pub const fn queued(&self) -> u32 {
        self.out_n
    }

    /// Appends to the outgoing queue, all or nothing, compacting it first when the free space is at the far end.
    fn out_put(&mut self, p: &[u8]) -> bool {
        let n = p.len();
        let (head, len) = (self.out_head as usize, self.out_n as usize);
        if head != 0 && head + len + n > OUT {
            self.out.copy_within(head..head + len, 0);
            self.out_head = 0;
        }
        let (head, len) = (self.out_head as usize, self.out_n as usize);
        if head + len + n > OUT {
            return false;
        }
        self.out[head + len..head + len + n].copy_from_slice(p);
        self.out_n += n as u32;
        true
    }

    /// Frames one message for the phone, `preamble` 0x55 bytes first; false, with nothing queued or counted, when it
    /// does not fit.
    pub fn send(&mut self, ty: u8, msg: &[u8], preamble: u32) -> bool {
        let mut frames = [0u8; OUT];
        let save = self.tx;
        let (n, nf) = self.tx.encode_message(&mut frames, ty, msg);
        if n == 0 || u64::from(self.out_n) + u64::from(preamble) + u64::from(n) > OUT as u64 {
            self.tx = save; // nothing sent, nothing counted
            return false;
        }
        for _ in 0..preamble {
            let _ = self.out_put(&[fbus::SYNC_BYTE]);
        }
        if !self.out_put(&frames[..n as usize]) {
            self.tx = save;
            return false;
        }
        self.n_msgs_sent = self.n_msgs_sent.wrapping_add(1);
        self.n_frames_sent = self.n_frames_sent.wrapping_add(nf);
        true
    }

    /// Takes bytes the phone transmitted: completed messages reach `on_msg`, every frame addressed to us is
    /// acknowledged into the outgoing queue, and broadcasts are reported, never acknowledged.
    pub fn from_phone(&mut self, p: &[u8], on_msg: &mut dyn FnMut(&ScriptedMsg<'_>)) {
        for &b in p {
            let ev = self.rx.byte(b);
            match ev {
                FbusEvent::Ack => {
                    let blk = self.rx.block();
                    self.last_ack_type = blk[0];
                    self.last_ack_seq = blk[1];
                    self.n_acks_rx = self.n_acks_rx.wrapping_add(1);
                }
                FbusEvent::Fragment | FbusEvent::Message => {
                    let mut ack = [0u8; 16];
                    let k = self.rx.encode_ack_for(&mut ack);
                    if k != 0 && self.out_put(&ack[..k as usize]) {
                        self.n_acks_sent = self.n_acks_sent.wrapping_add(1);
                    }
                    if ev == FbusEvent::Message {
                        self.n_msgs_rx = self.n_msgs_rx.wrapping_add(1);
                        on_msg(&deliver(&self.rx, false));
                    }
                }
                FbusEvent::None | FbusEvent::ErrDest => {} // a frame for another device
                _ => self.n_rx_errors = self.n_rx_errors.wrapping_add(1),
            }
            if self.rxb.byte(b) == FbusEvent::Message {
                self.n_bcast_rx = self.n_bcast_rx.wrapping_add(1);
                on_msg(&deliver(&self.rxb, true));
            }
        }
    }

    /// Moves up to `p.len()` bytes queued for the phone into `p`; returns how many.
    pub fn to_phone(&mut self, p: &mut [u8]) -> u32 {
        let k = (self.out_n as usize).min(p.len());
        let head = self.out_head as usize;
        p[..k].copy_from_slice(&self.out[head..head + k]);
        self.out_head += k as u32;
        self.out_n -= k as u32;
        if self.out_n == 0 {
            self.out_head = 0;
        }
        k as u32
    }
}

/// The message a receiver just completed: its type, addresses and payload.
fn deliver(rx: &FbusRx, broadcast: bool) -> ScriptedMsg<'_> {
    ScriptedMsg {
        ty: rx.msg_type,
        src: rx.src,
        dest: rx.dest,
        data: rx.msg(),
        broadcast,
    }
}
