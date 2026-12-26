// SPDX-License-Identifier: MPL-2.0

//! One session on the cable, sans-IO: frames out with the tool's sequence numbers, frames in checked and ACKed,
//! multi-frame messages put together.
//!
//! Every frame but an ACK is ACKed as it is read, before its message is complete, in both dialects, though gnokii
//! leaves RLP (0xF1) unACKed and Gammu the trace (0x00) (Gammu's `fbus2.c`, gnokii's `fbus.c`). A frame with the type
//! and the sequence byte of the one before it is a retransmission: ACKed again, not kept. A frame with 0x40 in its
//! sequence starts a message; frames-to-go 1 (or 0) ends it.
//!
//! The phone keeps a frame at the head of its list until it is ACKed: with no ACK it sends it three times, half a second
//! apart, and nothing else between (the 6220 06.34, the 1100 08.11, the 6610i 04.40 \[C:run\]). Its counter has eight
//! values for all types together, so the same type and sequence byte after other frames is a new frame.
//!
//! **The waits are the tools'.** [`Link::wait`] reads in slices of at most 200 ms, one read of the wire per slice
//! ([`Link::pump`]); the virtual PC is polled at the same moments of guest time.
//!
//! **On USB** ([`Link::on_usb`]) the same session sends and takes whole messages ([`Packets`]). It has no frames, no
//! opening that is said again and no last frame, and the bus's own word that a message was taken stands for its ACK.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::vec::Vec;
use core::time::Duration;

use super::Error;
use ngfxe_bytes::hex::HexSpaced;
use ngfxe_phonet::fbus::{LAST_FRAME, SEQ_ACK_MASK, SEQ_COUNTER_MASK, SEQ_FIRST_FRAME, SEQ_INIT_GNOKII};
use ngfxe_phonet::isi::BODY_MSG_ID;

use super::frame::{BLOCK_MAX, Scan, TYPE_ACK, build_frame, pc_scan};
use super::packets::{Packets, message};
use crate::io::{Io, Waiting, Wake};

/// What one read waits at most while a sequence waits for an answer.
pub const PUMP_SLICE: Duration = Duration::from_millis(200);
/// A request's patience, unless the sequence says otherwise.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// What a closing frame asks, in case a phone acts on it: no indications for the PC (an empty subscription, which has
/// no answer).
pub(super) const NO_INDICATIONS: (u8, [u8; 5]) = (0x10, [0x00, 0x01, 0x00, 0x10, 0x00]);

/// The frame that ends a session: the phone expects sequence number 0 from the next one.
///
/// A phone keeps the number it expects when the PC leaves. gnokii sets it at its start (bit 0x20); Gammu starts at 0
/// and never sets it, and RH-20 06.34, NPL-5 03.17 and RH-37 06.22 leave a frame with another number unanswered. This
/// frame carries bit 0x20 with the number 7: the phone goes back to expecting 0, refuses the 7 (an ACK with bit 7) and
/// acts on nothing, whatever it expected before. \[C:run\] on RH-20 04.08 and 06.34, RM-37 04.40, NHL-4JX 05.41, RH-37
/// 06.22 and NPL-5 03.17, after one, three and six frames.
#[must_use]
pub fn closing_frame() -> Vec<u8> {
    let (typ, payload) = NO_INDICATIONS;
    let mut block = payload.to_vec();
    block.push(LAST_FRAME);
    block.push(SEQ_FIRST_FRAME | SEQ_INIT_GNOKII | SEQ_COUNTER_MASK);
    build_frame(typ, &block)
}

/// The line that takes the cable back from a serial port to FBUS.
///
/// A PC may ask the phone to make its cable a serial port, as Nokia PC Suite does; the phone then answers as a modem, and
/// an FBUS frame gets its own bytes back and no answer. PC Suite leaves the phone like that when its serial connection is
/// switched off. The line ends whatever the modem had of a line before it. A phone that speaks FBUS takes no notice.
pub const TO_FBUS: &[u8] = b"\rAT*NOKIAFBUS\r";
/// How long a session's opening may go without a sound from the phone before [`TO_FBUS`] is tried: a phone that speaks
/// FBUS ACKs within a few hundredths of a second.
const QUIET: Duration = Duration::from_millis(1_500);
/// How long the phone takes to change over: it speaks FBUS again about 0.2 s after the line.
const CHANGE_OVER: Duration = Duration::from_millis(600);

/// Whose session: gnokii 0.6.31 sets bit 0x20 in its first frame's sequence byte, Gammu 1.42 does not. Nothing else
/// in a session depends on it (a message of no octets is a frame under either; see `frame`'s table).
pub use ngfxe_phonet::fbus::Dialect;

/// A frame the phone sent (not an ACK).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Frame {
    /// Its message type.
    pub typ: u8,
    /// Its counted block: the payload, frames-to-go and the sequence byte.
    pub block: Vec<u8>,
    /// When it arrived.
    pub t: Duration,
}

impl Frame {
    /// Frames to go, this one included.
    #[must_use]
    pub fn ftg(&self) -> u8 {
        self.block[self.block.len() - 2]
    }

    /// The sequence byte.
    #[must_use]
    pub fn seq(&self) -> u8 {
        self.block[self.block.len() - 1]
    }
}

/// A message the phone sent, put together from its frames.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    /// Its type: the PhoNet resource.
    pub typ: u8,
    /// The payload of every frame, frames-to-go and sequence bytes stripped.
    pub payload: Vec<u8>,
    /// The frames it came in; none on USB.
    pub frames: Vec<Frame>,
    /// When its first frame arrived.
    pub t: Duration,
}

impl Message {
    /// The message id: payload byte 3 (the ISI body's, `isi::BODY_MSG_ID`), if there is one.
    #[must_use]
    pub fn msgid(&self) -> Option<u8> {
        self.payload.get(BODY_MSG_ID).copied()
    }
}

/// An ACK the phone sent.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ack {
    /// The type it acknowledges.
    pub typ: u8,
    /// The sequence it acknowledges (bit 7 set: the phone did not act on the frame).
    pub seq: u8,
    /// When it arrived.
    pub t: Duration,
}

/// The session's trace (`--trace`): every frame both ways, in hex.
pub use crate::trace::Log as Trace;

/// One session on the cable.
pub struct Link {
    io: Io,
    scan: Scan,
    /// The 0..7 counter of the next frame.
    pub seq: u8,
    /// gnokii's one-shot: the next frame is the session's first.
    pub first: bool,
    parts: BTreeMap<u8, Message>,
    /// The type and the sequence byte of the phone's last frame, ACKs aside.
    last: Option<(u8, u8)>,
    /// Messages received and not yet taken by a wait.
    pub messages: Vec<Message>,
    /// Every ACK the phone sent (a sequence that counts ACKs clears it first).
    pub acks: Vec<Ack>,
    /// Every frame the phone sent, ACKs aside.
    pub frames: Vec<Frame>,
    /// The messages sent while the phone has not made a sound: its opening, said again after [`TO_FBUS`]. `None` once it
    /// was heard, or the line was sent.
    opening: Option<Vec<(u8, Vec<u8>)>>,
    /// The phone's function on USB, where the session is not on the FBUS cable.
    usb: Option<Packets>,
    /// Why nothing more comes over USB.
    lost: Option<crate::error::Error>,
    dialect: Dialect,
    trace: Option<Trace>,
}

impl core::fmt::Debug for Link {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Link")
            .field("seq", &self.seq)
            .field("first", &self.first)
            .field("messages", &self.messages.len())
            .field("acks", &self.acks.len())
            .field("frames", &self.frames.len())
            .field("bad", &self.scan.bad)
            .finish_non_exhaustive()
    }
}

impl Link {
    /// A session of `dialect` on the port `io`.
    #[must_use]
    pub fn new(io: Io, dialect: Dialect) -> Link {
        Link {
            io,
            scan: pc_scan(),
            seq: 0,
            first: dialect == Dialect::Gnokii,
            parts: BTreeMap::new(),
            last: None,
            messages: Vec::new(),
            acks: Vec::new(),
            frames: Vec::new(),
            opening: Some(Vec::new()),
            usb: None,
            lost: None,
            dialect,
            trace: None,
        }
    }

    /// A session over USB, on the phone's function `usb` at the port `io`.
    #[must_use]
    pub fn on_usb(io: Io, usb: Packets) -> Link {
        Link {
            opening: None,
            usb: Some(usb),
            ..Link::new(io, Dialect::Gnokii)
        }
    }

    /// Ends a session over USB: its function closed, unless the phone went; then why it did.
    ///
    /// # Errors
    ///
    /// The phone went, or refused.
    pub fn close(self) -> Waiting<'static, Result<(), crate::error::Error>> {
        Box::pin(async move {
            match (self.lost, self.usb) {
                (Some(e), _) => Err(e),
                (None, Some(u)) => u.close().await.map(|_| ()),
                (None, None) => Ok(()),
            }
        })
    }

    /// Traces every frame both ways to `trace`.
    #[must_use]
    pub fn with_trace(mut self, trace: Trace) -> Link {
        self.trace = Some(trace);
        self
    }

    /// The port.
    #[must_use]
    pub fn io(&self) -> &Io {
        &self.io
    }

    /// The clock.
    #[must_use]
    pub fn now(&self) -> Duration {
        self.io.now()
    }

    /// Waits `d` (the wire is not read meanwhile).
    pub async fn sleep(&mut self, d: Duration) {
        let t = self.io.now() + d;
        self.io.until(t).await;
    }

    /// Frames dropped for a failed checksum.
    #[must_use]
    pub fn bad(&self) -> u32 {
        self.scan.bad
    }

    // --- out ---------------------------------------------------------------------------------------------------------

    /// The next sequence byte: 0x40 (a message's first frame) with the counter, plus 0x20 on a gnokii session's first
    /// frame.
    pub fn next_seq(&mut self) -> u8 {
        let mut s = SEQ_FIRST_FRAME | self.seq;
        self.seq = (self.seq + 1) & SEQ_COUNTER_MASK;
        if self.first {
            s |= SEQ_INIT_GNOKII;
            self.first = false;
        }
        s
    }

    /// Bytes onto the cable as they are.
    pub fn send_raw(&mut self, b: &[u8]) {
        if let Some(t) = self.trace.as_mut() {
            t(&format!(">> {}", HexSpaced(b)));
        }
        self.io.send(b);
    }

    /// Sends one message as gnokii's `fbus_send_message` does: split at 120 bytes, frames-to-go counting down, the
    /// first frame with the next sequence byte (0x40 set). Returns that byte.
    pub fn send(&mut self, typ: u8, payload: &[u8]) -> u8 {
        if let Some(o) = self.opening.as_mut() {
            o.push((typ, payload.to_vec()));
        }
        let seq = self.next_seq();
        self.send_with(typ, payload, seq);
        seq
    }

    /// [`Link::send`] with the first frame's sequence byte given.
    pub fn send_with(&mut self, typ: u8, payload: &[u8], seq: u8) {
        if let Some(u) = self.usb.as_mut() {
            if let Some(t) = self.trace.as_mut() {
                t(&format!(">> {}", HexSpaced(&message(typ, payload))));
            }
            match u.send(typ, payload) {
                Ok(()) => self.acks.push(Ack {
                    typ,
                    seq: seq & SEQ_ACK_MASK,
                    t: self.io.now(),
                }),
                Err(e) => self.lost = Some(e),
            }
            return;
        }
        let chunks: Vec<&[u8]> = if payload.is_empty() {
            alloc::vec![&[][..]]
        } else {
            payload.chunks(BLOCK_MAX).collect()
        };
        let n = chunks.len();
        for (k, c) in chunks.into_iter().enumerate() {
            let s = if k == 0 {
                seq
            } else {
                self.next_seq() & SEQ_COUNTER_MASK
            };
            let mut block = c.to_vec();
            block.push((n - k) as u8);
            block.push(s);
            let f = build_frame(typ, &block);
            self.send_raw(&f);
        }
    }

    /// The ACK of a frame of type `typ` with sequence byte `seq`.
    pub fn ack(&mut self, typ: u8, seq: u8) {
        let f = build_frame(TYPE_ACK, &[typ, seq & SEQ_ACK_MASK]);
        self.send_raw(&f);
    }

    /// Ends the session: the phone expects the next one to start at 0 ([`closing_frame`]). Nothing is waited for, and
    /// nothing is said on USB.
    pub fn finish(&mut self) {
        if self.usb.is_none() {
            self.send_raw(&closing_frame());
        }
        self.seq = 0;
    }

    // --- in ----------------------------------------------------------------------------------------------------------

    /// Takes what has arrived: scans the frames, ACKs them, puts messages together.
    pub fn take(&mut self) {
        let data = self.io.take();
        if data.is_empty() {
            return;
        }
        self.scan.push(&data);
        while let Some(f) = self.scan.next_frame() {
            if let Some(t) = self.trace.as_mut() {
                t(&format!("<< {}", HexSpaced(&f.raw)));
            }
            self.frame(f.typ, f.block);
        }
    }

    /// One read of the wire: waits up to `timeout` for bytes and takes them; false when the phone's end closed.
    pub async fn pump(&mut self, timeout: Duration) -> bool {
        let deadline = self.io.now() + timeout;
        if let Some(u) = self.usb.as_mut() {
            if self.lost.is_some() {
                return false;
            }
            match u.receive(deadline).await {
                Ok(Some((typ, payload))) => self.whole(typ, payload),
                Ok(None) => {}
                Err(e) => self.lost = Some(e),
            }
            return self.lost.is_none();
        }
        match self.io.readable(deadline).await {
            Wake::Bytes => {
                self.take();
                true
            }
            Wake::Time => true,
            Wake::Closed => false,
        }
    }

    /// Asks the phone to speak FBUS on its cable ([`TO_FBUS`]), and gives it the time to change over.
    pub fn to_fbus(&mut self) -> Waiting<'_, ()> {
        Box::pin(async move {
            if self.usb.is_some() {
                return; // its modem is a function of its own there
            }
            self.send_raw(TO_FBUS);
            let t = self.io.now() + CHANGE_OVER;
            while self.io.now() < t {
                if !self.pump(t - self.io.now()).await {
                    return;
                }
            }
        })
    }

    /// The phone has not made a sound since the session began: its cable may be a serial port. Once a session, the line
    /// that ends that, and the opening again from its start.
    async fn open_again(&mut self) {
        let Some(said) = self.opening.take() else { return };
        self.to_fbus().await;
        self.seq = 0;
        self.first = self.dialect == Dialect::Gnokii;
        for (typ, payload) in said {
            self.send(typ, &payload);
        }
    }

    /// A message for the PC over USB.
    fn whole(&mut self, typ: u8, payload: Vec<u8>) {
        if let Some(t) = self.trace.as_mut() {
            t(&format!("<< {typ:02X} {}", HexSpaced(&payload)));
        }
        self.messages.push(Message {
            typ,
            payload,
            frames: Vec::new(),
            t: self.io.now(),
        });
    }

    /// A frame for the PC.
    fn frame(&mut self, typ: u8, block: Vec<u8>) {
        self.opening = None; // the phone speaks FBUS
        let now = self.io.now();
        if typ == TYPE_ACK {
            if block.len() >= 2 {
                self.acks.push(Ack {
                    typ: block[0],
                    seq: block[1],
                    t: now,
                });
            }
            return;
        }
        if block.len() < 2 {
            return;
        }
        let f = Frame { typ, block, t: now };
        self.frames.push(f.clone());
        self.ack(typ, f.seq());
        if self.last.replace((typ, f.seq())) == Some((typ, f.seq())) {
            return; // a retransmission: ACKed again, not kept
        }
        if f.seq() & SEQ_FIRST_FRAME != 0 || !self.parts.contains_key(&typ) {
            self.parts.insert(
                typ,
                Message {
                    typ,
                    payload: Vec::new(),
                    frames: Vec::new(),
                    t: now,
                },
            );
        }
        let last = f.ftg() <= LAST_FRAME;
        if let Some(m) = self.parts.get_mut(&typ) {
            m.payload.extend_from_slice(&f.block[..f.block.len() - 2]);
            m.frames.push(f);
        }
        if last && let Some(m) = self.parts.remove(&typ) {
            self.messages.push(m);
        }
    }

    // --- request and answer -----------------------------------------------------------------------------------------

    /// The first message received, earlier ones included, that `pred` accepts, waiting up to `timeout`; `None` when
    /// none came or the phone's end closed.
    pub fn wait<'a>(
        &'a mut self,
        pred: impl Fn(&Message) -> bool + 'a,
        timeout: Duration,
    ) -> Waiting<'a, Option<Message>> {
        Box::pin(async move {
            let mut deadline = self.io.now() + timeout;
            let quiet = self.io.now() + QUIET;
            loop {
                if let Some(k) = self.messages.iter().position(&pred) {
                    return Some(self.messages.remove(k));
                }
                if self.opening.as_ref().is_some_and(|o| !o.is_empty()) && self.io.now() >= quiet {
                    let t = self.io.now();
                    self.open_again().await;
                    deadline += self.io.now() - t + QUIET; // the opening's own patience, from its second start
                }
                let now = self.io.now();
                if now >= deadline {
                    return None;
                }
                if !self.pump((deadline - now).min(PUMP_SLICE)).await {
                    return None;
                }
            }
        })
    }

    /// The phone's next ACK of a frame of type `typ`, waiting up to `timeout`; earlier ACKs are dropped by the caller
    /// (`acks.clear()`) before it sends.
    pub fn acked(&mut self, typ: u8, timeout: Duration) -> Waiting<'_, Option<Ack>> {
        Box::pin(async move {
            let deadline = self.io.now() + timeout;
            loop {
                if let Some(a) = self.acks.iter().find(|a| a.typ == typ) {
                    return Some(*a);
                }
                let now = self.io.now();
                if now >= deadline || !self.pump((deadline - now).min(PUMP_SLICE)).await {
                    return None;
                }
            }
        })
    }

    /// Sends, and waits (10 s) for the phone's message of type `reply` (default `typ`) whose message id is one of
    /// `msgids` (default any).
    ///
    /// # Errors
    ///
    /// [`Error::NoAnswer`] when none came.
    pub fn request<'a>(
        &'a mut self,
        typ: u8,
        payload: &'a [u8],
        reply: Option<u8>,
        msgids: Option<&'a [u8]>,
    ) -> Waiting<'a, Result<Message, Error>> {
        self.request_within(typ, payload, reply, msgids, REQUEST_TIMEOUT)
    }

    /// [`Link::request`] with its patience given.
    ///
    /// # Errors
    ///
    /// As [`Link::request`].
    pub fn request_within<'a>(
        &'a mut self,
        typ: u8,
        payload: &'a [u8],
        reply: Option<u8>,
        msgids: Option<&'a [u8]>,
        timeout: Duration,
    ) -> Waiting<'a, Result<Message, Error>> {
        Box::pin(async move {
            let want = reply.unwrap_or(typ);
            self.send(typ, payload);
            let m = self
                .wait(
                    move |m| m.typ == want && msgids.is_none_or(|ids| m.msgid().is_some_and(|x| ids.contains(&x))),
                    timeout,
                )
                .await;
            m.ok_or_else(|| {
                Error::NoAnswer(format!(
                    "no answer of type {want:02X} to {typ:02X} {}",
                    HexSpaced(payload)
                ))
            })
        })
    }
}
