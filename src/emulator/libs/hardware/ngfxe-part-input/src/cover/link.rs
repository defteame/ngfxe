// SPDX-License-Identifier: MPL-2.0

//! The Fun Shell's processor as the phone's link sees it: the frames the cover and the phone exchange over the bus, the
//! link's negotiation and checks, and the Phonet messages the linked frames carry both ways.
//!
//! A frame \[C:fw\]: its type (byte 0: [`NEGOTIATE`], [`DATA`], [`CONTROL_44`], [`CONTROL_45`]), the version
//! ([`VERSION`]), its length (bytes 2–3, big-endian, at most [`FRAME_MAX`]), the sender's address on the link (byte 4),
//! the type's body, and the check over everything before it: one byte, the XOR of the bytes ([`CHECK_XOR`]), or two,
//! an additive sum of the Fletcher kind ([`CHECK_SUM`]).
//!
//! The negotiation takes three bus frames \[C:run\]. The cover sends an indication (byte 6 = `5`: it is present). The
//! phone then writes its offer (byte 6 = `1`: its address, the frame size and the count it wants). The cover sends its
//! response (byte 6 = `2`: accept, the agreed settings), which the phone validates field by field: version `0x10`, the
//! choices each 1 or 2, the size at least the check's plus 8, the count at least 10, the check agreeing. The phone's
//! final confirm (byte 6 = `4`) is a message to its own core server, not a bus frame, so the link is made once the
//! cover has responded. No value in it is a secret: the settings are what a cover proposes.
//!
//! Linked, the frames carry Phonet messages \[C:run, C:fw\]. A data frame ([`DATA`]) holds a whole message after a
//! 6-byte header (byte 5 = [`WHOLE`]), or one fragment of a longer one after an 8-byte header (byte 5 = [`FRAGMENT`],
//! bytes 6–7 the fragment's number: [`FIRST`] on the first, the low 15 bits the fragments still to come, so `0x8003`,
//! `0x0002`, `0x0001`, `0x0000` for four). The other side acknowledges every data frame with [`CONTROL_44`] before the
//! next is sent, or refuses it with [`CONTROL_45`]: the phone sends its next fragment only on the cover's `0x44`, and
//! re-sends the last until then. A message is the phone's router's: the medium [`MEDIA_I2C`], the receiver's device,
//! the sender's, the resource, its length (big-endian) and its bytes. The phone gives the cover's link the device its
//! offer names (byte 4: `0x80`) and addresses its messages to it.
//!
//! The model asks for the link with the XOR check and frames of at most 26 bytes, and pulls FCINT low while it has a
//! frame for the phone to read (the phone reads 19.5 ms after FCINT's edge). Linked, it sends one message at a time
//! ([`Link::send`]), each frame on the phone's acknowledgement. It acknowledges each of the phone's data frames once (a
//! frame written again before the acknowledgement is read is a re-send) and puts the fragments together for the
//! cover's processor ([`Link::received`]). It logs each frame both ways for the report.
//!
//! Chosen, not read \[S\]: the cover's address on the link ([`COVER_LINK_ADDRESS`]), byte 5 of its request (6, as the
//! phone's own), its two choices (1 each) and its count (10).

use alloc::vec::Vec;

use ngfxe_emu_state::Visit;

/// A frame's type: the link's negotiation.
pub const NEGOTIATE: u8 = 0x41;
/// A frame's type: data (the phone's messages).
pub const DATA: u8 = 0x42;
/// A frame's type: one of the link's two control frames (the media module's start or stop).
pub const CONTROL_44: u8 = 0x44;
/// The other control frame.
pub const CONTROL_45: u8 = 0x45;
/// The link's version.
pub const VERSION: u8 = 0x10;
/// The largest frame the phone reads (its first read's size) \[C:run\].
pub const FRAME_MAX: usize = 26;
/// The check: the XOR of the bytes, one byte.
pub const CHECK_XOR: u8 = 1;
/// The check: an additive sum of the Fletcher kind, two bytes (the running sum, then the sum of the sums).
pub const CHECK_SUM: u8 = 2;
/// A negotiation frame's byte 6: the phone's offer, which the cover responds to.
const OFFER: u8 = 1;
/// A negotiation frame's byte 6: the cover's response (what the phone validates). The phone takes a 0x41 frame for a
/// response only when its byte 6 is 2 and its XOR at byte 13 holds \[C:fw: the frame classifier, 04.94 `0x01102422`,
/// the same code in 06.22\]; with any other byte 6 its link machine returns to waiting for an indication \[C:run:
/// 06.22's machine, `0x011C83D4`, watched\].
const RESPONSE: u8 = 2;
/// A negotiation frame's byte 6: the phone's confirm, if it writes one.
const CONFIRM: u8 = 4;
/// A negotiation frame's byte 6: the cover's indication (it is present), on which the phone starts the negotiation.
const INDICATION: u8 = 5;
/// The cover's address on the link \[S\]: the low byte of its bus address.
pub const COVER_LINK_ADDRESS: u8 = 0xFC;
/// The frames' buffers: the largest frame and some slack for a longer write.
const BUF: usize = 32;
/// A data frame's byte 5: the frame holds a whole message after its 6-byte header \[C:fw: the phone's sender, 04.94
/// `0x010EE404`\].
pub const WHOLE: u8 = 6;
/// A data frame's byte 5: the frame holds one fragment after its 8-byte header \[C:fw: 04.94 `0x010EE4BE`; C:run\].
pub const FRAGMENT: u8 = 8;
/// A fragment number's bit: the message's first fragment (the low 15 bits: the fragments still to come).
pub const FIRST: u16 = 0x8000;
/// The phone's router's medium for the cover's link: `PN_MEDIA_I2C` \[C:fw: the core server's assert
/// `resp->media == PN_MEDIA_I2C` compares with `0x24`\].
pub const MEDIA_I2C: u8 = 0x24;
/// The phone's own device on its router.
pub const PHONE_DEVICE: u8 = 0x00;
/// The longest message the cover keeps, either way: the file system's requests that carry an object (its 0xE8 bytes
/// and 20 more, 252 with the router's header) and a write of [`super::push::CHUNK`] bytes fit.
pub const MSG_MAX: usize = 288;
/// No message being put together.
const RX_NONE: u16 = 0xFFFF;
/// The frames the report keeps, each way.
const LOG_MAX: usize = 256;

/// The link's state while unpowered.
pub const IDLE: u8 = 0;
/// Powered, its request waiting to be read.
pub const ASKING: u8 = 1;
/// Its request read, the phone's answer awaited.
pub const AWAITING: u8 = 2;
/// The phone accepted the link.
pub const LINKED: u8 = 3;
/// The phone refused it.
pub const REFUSED: u8 = 4;

/// The check of `kind` over `data`: its bytes, the first [`check_len`] of them meaningful.
#[must_use]
pub fn check(kind: u8, data: &[u8]) -> [u8; 2] {
    if kind == CHECK_SUM {
        let (mut a, mut b) = (0u8, 0u8);
        for &x in data {
            a = a.wrapping_add(x);
            b = b.wrapping_add(a);
        }
        [a, b]
    } else {
        [data.iter().fold(0u8, |a, x| a ^ x), 0]
    }
}

/// The check's length in bytes.
#[must_use]
pub const fn check_len(kind: u8) -> usize {
    if kind == CHECK_SUM { 2 } else { 1 }
}

/// A frame crossing the link, as the report shows it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Logged {
    /// The machine's tick when it crossed.
    pub at: u64,
    /// From the cover to the phone (a read), or from the phone (a write).
    pub to_phone: bool,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// The cover's side of the link, and its state visit (part of the `cover` section).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Visit)]
pub struct Link {
    /// The link's state ([`IDLE`] … [`REFUSED`]).
    #[state]
    state: u8,
    /// The check the link uses.
    #[state]
    check: u8,
    /// The frame waiting for the phone to read it.
    #[state]
    out: [u8; BUF],
    /// Its length; 0 when none waits.
    #[state]
    out_len: u8,
    /// The bytes of it read so far.
    #[state]
    out_pos: u8,
    /// The bytes the phone has written in the transfer under way.
    #[state]
    inb: [u8; BUF],
    /// Their count (at most the buffer's; more are counted in `in_over`).
    #[state]
    in_len: u8,
    /// Bytes written beyond the buffer in the transfer under way.
    #[state]
    in_over: u8,
    /// Frames from the phone, a count.
    #[state]
    n_in: u64,
    /// Frames to the phone, a count.
    #[state]
    n_out: u64,
    /// Frames from the phone whose length or check did not hold, a count.
    #[state]
    n_bad: u64,
    /// The frame size agreed (the phone's offer, echoed).
    #[state]
    size: u8,
    /// The cover's device on the phone's router: the offer's byte 4.
    #[state]
    device: u8,
    /// What the frame waiting to be read is: [`OUT_NONE`], [`OUT_CONTROL`], [`OUT_DATA`].
    #[state]
    out_kind: u8,
    /// An acknowledgement owed for the phone's last data frame, not yet in `out`.
    #[state]
    #[wire(bool8)]
    ack_due: bool,
    /// The message being sent: its bytes.
    #[state]
    tx: [u8; MSG_MAX],
    /// Its length; 0 when none is being sent.
    #[state]
    tx_len: u16,
    /// Its bytes the phone has acknowledged.
    #[state]
    tx_sent: u16,
    /// The bytes of it in the data frame in flight (read, or waiting to be).
    #[state]
    tx_piece: u16,
    /// The data frame in flight was read whole: the phone's acknowledgement is awaited.
    #[state]
    #[wire(bool8)]
    tx_wait: bool,
    /// The message being put together from the phone's frames.
    #[state]
    rx: [u8; MSG_MAX],
    /// Its length so far.
    #[state]
    rx_len: u16,
    /// The fragments still to come; [`RX_NONE`] when none is being put together.
    #[state]
    rx_left: u16,
    /// A whole message from the phone waits for the cover's processor.
    #[state]
    #[wire(bool8)]
    rx_ready: bool,
    /// Messages sent whole, a count.
    #[state]
    n_msg_out: u64,
    /// Messages received whole, a count.
    #[state]
    n_msg_in: u64,
    /// Data frames the phone wrote again (its re-sends while the cover's acknowledgement waited), a count.
    #[state]
    n_again: u64,
    /// The frames that crossed, both ways, for the report (the first [`LOG_MAX`] of each way).
    #[skip(transient)]
    log: Vec<Logged>,
}

/// `out` holds nothing.
const OUT_NONE: u8 = 0;
/// `out` holds a negotiation or control frame.
const OUT_CONTROL: u8 = 1;
/// `out` holds a data frame of the message being sent.
const OUT_DATA: u8 = 2;

impl Default for Link {
    fn default() -> Link {
        Link {
            state: IDLE,
            check: 0,
            out: [0; BUF],
            out_len: 0,
            out_pos: 0,
            inb: [0; BUF],
            in_len: 0,
            in_over: 0,
            n_in: 0,
            n_out: 0,
            n_bad: 0,
            size: FRAME_MAX as u8,
            device: 0,
            out_kind: OUT_NONE,
            ack_due: false,
            tx: [0; MSG_MAX],
            tx_len: 0,
            tx_sent: 0,
            tx_piece: 0,
            tx_wait: false,
            rx: [0; MSG_MAX],
            rx_len: 0,
            rx_left: RX_NONE,
            rx_ready: false,
            n_msg_out: 0,
            n_msg_in: 0,
            n_again: 0,
            log: Vec::new(),
        }
    }
}

impl Link {
    /// The supply switched on: the cover asks for the link.
    pub fn power_on(&mut self) {
        *self = Link {
            log: core::mem::take(&mut self.log),
            n_in: self.n_in,
            n_out: self.n_out,
            n_bad: self.n_bad,
            n_msg_out: self.n_msg_out,
            n_msg_in: self.n_msg_in,
            n_again: self.n_again,
            ..Link::default()
        };
        self.check = CHECK_XOR;
        self.state = ASKING;
        self.send_indication();
    }

    /// The cover's indication frame: it is present, the phone starts the negotiation on it.
    fn send_indication(&mut self) {
        let mut f = [0u8; BUF];
        let body = [
            NEGOTIATE,
            VERSION,
            0,
            0,
            COVER_LINK_ADDRESS,
            6,
            INDICATION,
            1, // a choice: 1
            0,
            FRAME_MAX as u8, // the largest frame
            CHECK_XOR,       // the check
            1,               // a choice: 1
            10,              // the count
        ];
        f[..body.len()].copy_from_slice(&body);
        self.queue(f, body.len());
    }

    /// The supply switched off: the link is down.
    pub fn power_off(&mut self) {
        self.state = IDLE;
        self.out_len = 0;
        self.out_pos = 0;
        self.out_kind = OUT_NONE;
        self.in_len = 0;
        self.in_over = 0;
        self.ack_due = false;
        self.tx_len = 0;
        self.tx_wait = false;
        self.rx_left = RX_NONE;
        self.rx_ready = false;
    }

    /// A frame of `n` bytes (`f[..n]`, before its length and check) waiting to be read: its length and check filled in.
    fn queue(&mut self, mut f: [u8; BUF], n: usize) {
        let k = check_len(self.check);
        let len = n + k;
        f[2] = 0;
        f[3] = len as u8;
        let c = check(self.check, &f[..n]);
        f[n..len].copy_from_slice(&c[..k]);
        self.out = f;
        self.out_len = len as u8;
        self.out_pos = 0;
        self.out_kind = OUT_CONTROL;
    }

    /// The link's state.
    #[must_use]
    pub const fn state(&self) -> u8 {
        self.state
    }

    /// Whether a frame waits for the phone to read it: the cover then pulls FCINT low.
    #[must_use]
    pub const fn wants_read(&self) -> bool {
        self.out_pos < self.out_len
    }

    /// The next byte the phone reads: the waiting frame's, then `0xFF` (the bus released) past its end.
    pub fn byte_out(&mut self) -> u8 {
        if self.out_pos < self.out_len {
            let b = self.out[self.out_pos as usize];
            self.out_pos += 1;
            b
        } else {
            0xFF
        }
    }

    /// A read ended at `now`: a frame read whole is sent.
    pub fn read_end(&mut self, now: u64) {
        if self.out_len > 0 && self.out_pos >= self.out_len {
            let bytes = self.out[..self.out_len as usize].to_vec();
            self.log_frame(now, true, bytes);
            self.n_out = self.n_out.wrapping_add(1);
            if self.out_kind == OUT_DATA {
                self.tx_wait = true;
            }
            self.out_len = 0;
            self.out_pos = 0;
            self.out_kind = OUT_NONE;
            if self.state == ASKING {
                self.state = AWAITING;
            }
        }
        self.refill();
    }

    /// A byte the phone wrote.
    pub fn byte_in(&mut self, b: u8) {
        if (self.in_len as usize) < BUF {
            self.inb[self.in_len as usize] = b;
            self.in_len += 1;
        } else {
            self.in_over = self.in_over.saturating_add(1);
        }
    }

    /// A write ended at `now`: the bytes written are a frame.
    pub fn write_end(&mut self, now: u64) {
        if self.in_len == 0 {
            return;
        }
        let n = self.in_len as usize;
        let bytes = self.inb[..n].to_vec();
        self.in_len = 0;
        let over = core::mem::take(&mut self.in_over);
        self.n_in = self.n_in.wrapping_add(1);
        let ok = over == 0 && self.frame_ok(&bytes);
        if !ok {
            self.n_bad = self.n_bad.wrapping_add(1);
        }
        if ok && bytes[0] == NEGOTIATE && bytes.len() > 6 {
            match bytes[6] {
                // the phone's offer: the cover responds, accepting, with the phone's settings
                OFFER => self.respond(&bytes),
                // the phone's confirm: the link is made
                CONFIRM => self.state = LINKED,
                _ => {}
            }
        } else if ok && self.state == LINKED {
            match bytes[0] {
                DATA => self.take_data(&bytes),
                // the phone's acknowledgement of the data frame in flight: the message moves on
                CONTROL_44 if self.tx_wait => {
                    self.tx_wait = false;
                    self.tx_sent += core::mem::take(&mut self.tx_piece);
                    if self.tx_sent >= self.tx_len {
                        self.tx_len = 0;
                        self.tx_sent = 0;
                        self.n_msg_out = self.n_msg_out.wrapping_add(1);
                    }
                }
                // its refusal: the frame is sent again
                CONTROL_45 if self.tx_wait => {
                    self.tx_wait = false;
                    self.tx_piece = 0;
                }
                _ => {}
            }
        }
        self.log_frame(now, false, bytes);
        self.refill();
    }

    /// A data frame from the phone (whole): acknowledged once, its message or fragment taken.
    fn take_data(&mut self, f: &[u8]) {
        // the cover's acknowledgement of the last one is still to be read: the phone has sent that frame again
        if self.ack_due || (self.out_kind == OUT_CONTROL && self.out[0] == CONTROL_44) {
            self.n_again = self.n_again.wrapping_add(1);
            return;
        }
        self.ack_due = true;
        // the cover's data frame not yet begun gives way to the acknowledgement and is laid again after it
        if self.out_kind == OUT_DATA && self.out_pos == 0 {
            self.out_len = 0;
            self.out_kind = OUT_NONE;
            self.tx_piece = 0;
        }
        let end = f.len() - check_len(self.check);
        match f.get(5) {
            Some(&WHOLE) if end > 6 => {
                self.rx_len = 0;
                self.rx_left = RX_NONE;
                self.rx_put(&f[6..end]);
                self.rx_done();
            }
            Some(&FRAGMENT) if end > 8 => {
                let num = u16::from_be_bytes([f[6], f[7]]);
                if num & FIRST != 0 {
                    self.rx_len = 0;
                } else if self.rx_left == RX_NONE || num + 1 != self.rx_left {
                    // a fragment out of its message's order: what was put together is dropped
                    self.rx_left = RX_NONE;
                    self.n_bad = self.n_bad.wrapping_add(1);
                    return;
                }
                self.rx_put(&f[8..end]);
                self.rx_left = num & !FIRST;
                if self.rx_left == 0 {
                    self.rx_done();
                }
            }
            _ => self.n_bad = self.n_bad.wrapping_add(1),
        }
    }

    /// Bytes of the message being put together (past [`MSG_MAX`] the message is spoilt: it will not be whole).
    fn rx_put(&mut self, b: &[u8]) {
        let at = usize::from(self.rx_len);
        if at + b.len() > MSG_MAX {
            self.rx_len = u16::MAX;
            return;
        }
        self.rx[at..at + b.len()].copy_from_slice(b);
        self.rx_len += b.len() as u16;
    }

    /// The message put together: whole when its length is its header's.
    fn rx_done(&mut self) {
        self.rx_left = RX_NONE;
        let n = usize::from(self.rx_len);
        if (6..=MSG_MAX).contains(&n) && usize::from(u16::from_be_bytes([self.rx[4], self.rx[5]])) + 6 == n {
            self.rx_ready = true;
            self.n_msg_in = self.n_msg_in.wrapping_add(1);
        } else {
            self.n_bad = self.n_bad.wrapping_add(1);
        }
    }

    /// The frame for the phone to read next, when none waits: the acknowledgement owed, else the next data frame of
    /// the message being sent (none while the last one's acknowledgement is awaited).
    fn refill(&mut self) {
        if self.out_len != 0 || self.state != LINKED {
            return;
        }
        let k = check_len(self.check);
        let mut f = [0u8; BUF];
        let n = if self.ack_due {
            self.ack_due = false;
            f[..6].copy_from_slice(&[CONTROL_44, VERSION, 0, 0, COVER_LINK_ADDRESS, WHOLE]);
            6
        } else if self.tx_len > 0 && !self.tx_wait {
            let (from, left) = (usize::from(self.tx_sent), usize::from(self.tx_len - self.tx_sent));
            let size = usize::from(self.size).min(BUF);
            f[..5].copy_from_slice(&[DATA, VERSION, 0, 0, COVER_LINK_ADDRESS]);
            if from == 0 && left + 6 + k <= size {
                f[5] = WHOLE;
                f[6..6 + left].copy_from_slice(&self.tx[..left]);
                self.tx_piece = left as u16;
                6 + left
            } else {
                let per = size - 8 - k;
                let piece = left.min(per);
                let after = (left - piece).div_ceil(per) as u16;
                let num = if from == 0 { FIRST | after } else { after };
                f[5] = FRAGMENT;
                f[6..8].copy_from_slice(&num.to_be_bytes());
                f[8..8 + piece].copy_from_slice(&self.tx[from..from + piece]);
                self.tx_piece = piece as u16;
                8 + piece
            }
        } else {
            return;
        };
        let kind = if f[0] == DATA { OUT_DATA } else { OUT_CONTROL };
        self.queue(f, n);
        self.out_kind = kind;
    }

    /// Whether the link is made and no message of the cover's is under way: one can be sent.
    #[must_use]
    pub const fn can_send(&self) -> bool {
        self.state == LINKED && self.tx_len == 0
    }

    /// The cover's device on the phone's router (the offer's byte 4), which its messages come from.
    #[must_use]
    pub const fn device(&self) -> u8 {
        self.device
    }

    /// Sends `msg` (a whole Phonet message: its 6-byte header and its bytes) when [`Link::can_send`]; whether it was
    /// taken.
    pub fn send(&mut self, msg: &[u8]) -> bool {
        if !self.can_send() || msg.is_empty() || msg.len() > MSG_MAX {
            return false;
        }
        self.tx[..msg.len()].copy_from_slice(msg);
        self.tx_len = msg.len() as u16;
        self.tx_sent = 0;
        self.tx_piece = 0;
        self.tx_wait = false;
        self.refill();
        true
    }

    /// The whole message from the phone waiting for the cover's processor, if one does.
    #[must_use]
    pub fn received(&self) -> Option<&[u8]> {
        self.rx_ready.then(|| &self.rx[..usize::from(self.rx_len)])
    }

    /// The waiting message taken.
    pub const fn consume(&mut self) {
        self.rx_ready = false;
    }

    /// Accepts the phone's offer: a 0x41 frame with byte 6 = 2, the version, the cover's address, and the settings the
    /// phone validates (byte 7 = 1, the frame size, the XOR check, byte 11 = 1, the count), echoed from the offer.
    fn respond(&mut self, offer: &[u8]) {
        let mut f = [0u8; BUF];
        let g = |i: usize, d: u8| offer.get(i).copied().unwrap_or(d);
        let body = [
            NEGOTIATE,
            VERSION,
            0,
            0,
            COVER_LINK_ADDRESS,
            6,
            RESPONSE,
            1, // accept
            g(8, 0),
            g(9, FRAME_MAX as u8), // the frame size, echoed
            CHECK_XOR,             // the check
            1,
            g(10, 10).max(10), // the count, from the offer
        ];
        f[..body.len()].copy_from_slice(&body);
        self.queue(f, body.len());
        self.size = g(9, FRAME_MAX as u8).clamp(12, BUF as u8);
        self.device = g(4, 0);
        // the phone confirms the link to its own core server, not on the bus
        self.state = LINKED;
    }

    /// Whether `f` is whole: its length field its length, its check agreeing.
    fn frame_ok(&self, f: &[u8]) -> bool {
        let k = check_len(self.check);
        if f.len() < 4 + k {
            return false;
        }
        let len = usize::from(u16::from_be_bytes([f[2], f[3]]));
        if len != f.len() {
            return false;
        }
        let c = check(self.check, &f[..len - k]);
        f[len - k..] == c[..k]
    }

    fn log_frame(&mut self, at: u64, to_phone: bool, bytes: Vec<u8>) {
        if self.log.iter().filter(|l| l.to_phone == to_phone).count() < LOG_MAX {
            self.log.push(Logged { at, to_phone, bytes });
        }
    }

    /// The report's lines: the link's state and counts, then each frame logged (`cover frame …`).
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl core::fmt::Write) -> core::fmt::Result {
        let state = match self.state {
            ASKING => "asking",
            AWAITING => "awaiting",
            LINKED => "linked",
            REFUSED => "refused",
            _ => "idle",
        };
        writeln!(
            f,
            "cover     link {state}: frames to the phone {}, from it {} ({} not whole)",
            self.n_out, self.n_in, self.n_bad
        )?;
        if self.n_msg_out + self.n_msg_in > 0 {
            writeln!(
                f,
                "cover     link messages: to the phone {}, from it {} (its frames sent again {})",
                self.n_msg_out, self.n_msg_in, self.n_again
            )?;
        }
        for l in &self.log {
            write!(
                f,
                "cover     frame {:>12} {} ",
                l.at,
                if l.to_phone { "->" } else { "<-" }
            )?;
            writeln!(f, "{}", ngfxe_digest::HexUpper(&l.bytes))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The checks: an XOR of the bytes, and the Fletcher kind's running sum and sum of sums.
    #[test]
    fn the_two_checks() {
        assert_eq!(check(CHECK_XOR, &[0x41, 0x10, 0x00, 0x0E])[0], 0x41 ^ 0x10 ^ 0x0E);
        assert_eq!(check(CHECK_SUM, &[1, 2, 3]), [6, 1 + 3 + 6]);
        assert_eq!((check_len(CHECK_XOR), check_len(CHECK_SUM)), (1, 2));
    }

    /// The handshake: the cover sends its indication, read whole; the phone writes its offer (byte 6 = 1); the cover
    /// responds (byte 6 = 2, the only response the phone's classifier takes), and the link is made.
    #[test]
    fn the_cover_indicates_and_answers_a_request() {
        let mut l = Link::default();
        l.power_on();
        assert!(l.wants_read());
        let ind: Vec<u8> = (0..14).map(|_| l.byte_out()).collect();
        assert_eq!((ind[0], ind[1], ind[6]), (NEGOTIATE, VERSION, INDICATION));
        assert_eq!(ind[13], check(CHECK_XOR, &ind[..13])[0]);
        l.read_end(5);
        assert_eq!(l.state(), AWAITING);
        assert!(!l.wants_read());
        // the phone's offer: type 0x41, version, length 12, its address, 6, 1, a setting, the frame size, the count, a check
        let mut offer = alloc::vec![NEGOTIATE, VERSION, 0, 12, 0x80, 6, OFFER, 1, 0, FRAME_MAX as u8, 10];
        offer.push(check(CHECK_XOR, &offer)[0]);
        for b in &offer {
            l.byte_in(*b);
        }
        l.write_end(9);
        assert_eq!(l.state(), LINKED);
        // the cover's response waits to be read: byte 6 = 2 (the phone's classifier takes no other), the agreed
        // settings, a valid check
        assert!(l.wants_read());
        let mut resp = Vec::new();
        while l.wants_read() {
            resp.push(l.byte_out());
        }
        assert_eq!((resp[0], resp[6], resp[7]), (NEGOTIATE, 2, 1));
        assert_eq!(resp.len(), 14, "the classifier reads the check at byte 13");
        assert_eq!(usize::from(u16::from_be_bytes([resp[8], resp[9]])), FRAME_MAX);
        assert_eq!(resp[13], check(CHECK_XOR, &resp[..13])[0]);
        l.read_end(12);
        let mut s = alloc::string::String::new();
        l.report(&mut s).unwrap();
        assert!(
            s.contains("link linked: frames to the phone 2, from it 1 (0 not whole)"),
            "{s}"
        );
    }

    /// A link made: the indication read, the phone's offer (its device `0x80`, frames of 26 bytes) written, the
    /// response read.
    fn linked() -> Link {
        let mut l = Link::default();
        l.power_on();
        read(&mut l);
        write(
            &mut l,
            &[NEGOTIATE, VERSION, 0, 0, 0x80, 6, OFFER, 1, 0, FRAME_MAX as u8, 10],
        );
        read(&mut l);
        assert_eq!((l.state(), l.device()), (LINKED, 0x80));
        l
    }

    /// The frame waiting, read whole.
    fn read(l: &mut Link) -> Vec<u8> {
        let mut f = Vec::new();
        while l.wants_read() {
            f.push(l.byte_out());
        }
        l.read_end(1);
        f
    }

    /// `body` written as a frame by the phone: its length and check filled in.
    fn write(l: &mut Link, body: &[u8]) {
        let mut f = body.to_vec();
        f[2..4].copy_from_slice(&((body.len() + 1) as u16).to_be_bytes());
        f.push(check(CHECK_XOR, &f)[0]);
        for b in &f {
            l.byte_in(*b);
        }
        l.write_end(2);
    }

    /// The phone's acknowledgement.
    fn ack(l: &mut Link) {
        write(l, &[CONTROL_44, VERSION, 0, 0, 0x80, WHOLE]);
    }

    /// A message of `n` bytes in all: the router's header and its bytes.
    fn message(n: usize) -> Vec<u8> {
        let mut m = alloc::vec![MEDIA_I2C, PHONE_DEVICE, 0x80, 0x6D];
        m.extend_from_slice(&((n - 6) as u16).to_be_bytes());
        m.extend((0..n - 6).map(|i| i as u8));
        m
    }

    /// A message longer than a frame goes in fragments numbered as the phone numbers its own (`0x8003`, `0x0002`,
    /// `0x0001`, `0x0000`), each sent on the phone's acknowledgement of the last; a short one goes whole.
    #[test]
    fn a_long_message_goes_in_fragments_each_on_an_acknowledgement() {
        let mut l = linked();
        let m = message(60);
        assert!(l.send(&m));
        assert!(!l.can_send(), "one message at a time");
        let mut pieces = Vec::new();
        let mut nums = Vec::new();
        for _ in 0..4 {
            let f = read(&mut l);
            assert_eq!((f[0], f[5]), (DATA, FRAGMENT));
            assert_eq!(f[f.len() - 1], check(CHECK_XOR, &f[..f.len() - 1])[0]);
            nums.push(u16::from_be_bytes([f[6], f[7]]));
            pieces.extend_from_slice(&f[8..f.len() - 1]);
            assert!(!l.wants_read(), "the next fragment waits for the acknowledgement");
            ack(&mut l);
        }
        assert_eq!(nums, [0x8003, 0x0002, 0x0001, 0x0000]);
        assert_eq!(pieces, m);
        assert!(l.can_send());
        let short = message(12);
        assert!(l.send(&short));
        let f = read(&mut l);
        assert_eq!((f[5], &f[6..f.len() - 1]), (WHOLE, &short[..]));
    }

    /// The phone's fragments are put together and each acknowledged once: a fragment it writes again while the
    /// cover's acknowledgement waits to be read is the same one, sent again.
    #[test]
    fn the_phones_fragments_are_put_together_and_acknowledged_once() {
        let mut l = linked();
        let m = message(30);
        let mut first = alloc::vec![DATA, VERSION, 0, 0, 0x80, FRAGMENT, 0x80, 0x01];
        first.extend_from_slice(&m[..17]);
        let mut last = alloc::vec![DATA, VERSION, 0, 0, 0x80, FRAGMENT, 0x00, 0x00];
        last.extend_from_slice(&m[17..]);
        write(&mut l, &first);
        write(&mut l, &first);
        let a = read(&mut l);
        assert_eq!(&a[..6], &[CONTROL_44, VERSION, 0, 7, COVER_LINK_ADDRESS, WHOLE]);
        assert!(!l.wants_read(), "one acknowledgement for the frame and its re-send");
        assert!(l.received().is_none());
        write(&mut l, &last);
        assert_eq!(read(&mut l)[0], CONTROL_44);
        assert_eq!(l.received(), Some(&m[..]));
        l.consume();
        assert!(l.received().is_none());
        let mut r = alloc::string::String::new();
        l.report(&mut r).unwrap();
        assert!(
            r.contains("link messages: to the phone 0, from it 1 (its frames sent again 1)"),
            "{r}"
        );
    }

    /// The cover's own data frame not yet begun gives way to the acknowledgement it owes, and is laid again after it.
    #[test]
    fn an_acknowledgement_goes_before_a_frame_not_begun() {
        let mut l = linked();
        let m = message(12);
        assert!(l.send(&m));
        let mut whole = alloc::vec![DATA, VERSION, 0, 0, 0x80, WHOLE];
        whole.extend_from_slice(&message(10));
        write(&mut l, &whole);
        assert_eq!(read(&mut l)[0], CONTROL_44);
        let f = read(&mut l);
        assert_eq!((f[0], f[5], &f[6..f.len() - 1]), (DATA, WHOLE, &m[..]));
    }

    /// A frame from the phone whose check does not hold is counted, and does not link.
    #[test]
    fn a_frame_not_whole_is_counted() {
        let mut l = Link::default();
        l.power_on();
        while l.wants_read() {
            l.byte_out();
        }
        l.read_end(1);
        for b in [NEGOTIATE, VERSION, 0, 9, 0x01, 6, OFFER, 1, 0x00] {
            l.byte_in(b);
        }
        l.write_end(2);
        assert_eq!((l.n_bad, l.state()), (1, AWAITING));
    }
}
