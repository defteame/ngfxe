// SPDX-License-Identifier: MPL-2.0

//! FBUS v2 framing: encode, decode, checksum, sequence and fragment, as a pure codec over byte buffers.
//!
//! The facts were read in Gammu's `fbus2.c` and gnokii's `common/links/fbus.c` (both GPL; nothing is copied), cited
//! as `G fbus2.c:<line>` (Gammu) and `N fbus.c:<line>` (gnokii).
//!
//! This is the PC's end (the phone's FBUS runs in ACCIF), usable in either direction: `dest` and `src` are arguments,
//! and the receiver accepts any source and answers whoever sent.
//!
//! The dialects differ in two places. gnokii ORs 0x20 into the sequence byte of the first frame after connecting
//! (N fbus.c:566-573); Gammu never does. A zero-length message is no frame for Gammu (`nom = (0 + 119) / 120 = 0`,
//! G fbus2.c:90-93) and one empty frame for gnokii (N fbus.c:600-607).
//!
//! Hardening beyond both tools: the receiver refuses a counted length below 2 or above [`MAX_BLOCK`] before reading the
//! block, and a first frame with FramesToGo 0. It verifies with the strict [`checksum_ok`]; the tools' accumulator
//! ([`checksum_ok_accum`], kept for comparison) passes whenever the two checksum errors are equal.

/// Sync byte, cable FBUS v2 (G fbus2.h:23, N fbus.h:35); direct IrDA's is `0x1C` (G fbus2.h:22, N fbus.h:38).
pub const FRAME_ID: u8 = 0x1E;
/// The phone: `PN_DEV_HOST` (G fbus2.h:24, N fbus-common.h:25).
pub const DEV_PHONE: u8 = 0x00;
/// The PC, as both GPL tools hard-code it: `PN_DEV_DATA_CARD` (G fbus2.h:25, N fbus-common.h:28).
pub const DEV_PC: u8 = 0x0C;
/// The other host id Phoenix uses: `PN_DEV_PC`.
pub const DEV_PC_PHONET: u8 = 0x10;
/// Link-layer acknowledge (G fbus2.h:26, N fbus.c:621).
pub const TYPE_ACK: u8 = 0x7F;
/// Debug/trace channel, never acknowledged (G fbus2.c:220).
pub const TYPE_TRACE: u8 = 0x00;
/// UART resync preamble (G fbus2.c:369-370, N fbus.c:644), ended by `0xC1` (N fbus.c:109). The line runs at 115,200
/// baud (G fbus2.c:452, N fbus.c:64); nothing here depends on it.
pub const SYNC_BYTE: u8 = 0x55;
/// Payload bytes per frame in normal mode (G fbus2.h:28, N fbus.h:31; Phoenix's `SPLIT_RATE 120`).
pub const SPLIT_NORMAL: u16 = 120;
/// Payload bytes per frame in flash-loader mode.
pub const SPLIT_LOADER: u16 = 1024;
/// FrameID, Dest, Src, MsgType, LenHi, LenLo (G fbus2.c:39-50).
pub const HDR_BYTES: u32 = 6;
/// FramesToGo + SeqNo, inside the counted block (G fbus2.c:107-108, :113).
pub const TRAILER_BYTES: u32 = 2;
/// ChkSum1 + ChkSum2 (G fbus2.c:61, :67).
pub const CKSUM_BYTES: u32 = 2;
/// SeqNo: the 0..7 counter (G fbus2.c:94-99, N fbus.c:563-573).
pub const SEQ_COUNTER_MASK: u8 = 0x07;
/// SeqNo: the first frame of a message.
pub const SEQ_FIRST_FRAME: u8 = 0x40;
/// SeqNo: gnokii's one-shot "initialise the phone's counter" flag.
pub const SEQ_INIT_GNOKII: u8 = 0x20;
/// SeqNo: what an ACK echoes (G fbus2.c:221).
pub const SEQ_ACK_MASK: u8 = 0x0F;
/// FramesToGo counts down and is 1 on the last frame (G fbus2.c:107, N fbus.c:596).
pub const LAST_FRAME: u8 = 0x01;
/// The largest counted block the decoder accepts.
pub const MAX_BLOCK: u32 = SPLIT_LOADER as u32 + TRAILER_BYTES;
/// Worst-case wire bytes for one frame.
pub const MAX_FRAME: usize = (HDR_BYTES + MAX_BLOCK + 1 + CKSUM_BYTES) as usize;

/// The PC-side encoder's dialect.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Dialect {
    /// Gammu's `fbus2.c`.
    Gammu = 0,
    /// gnokii's `common/links/fbus.c`.
    Gnokii = 1,
}

/// Wire bytes for a frame with `block_len` counted bytes, including the pad byte after an odd block (G fbus2.c:53).
#[must_use]
pub const fn frame_bytes(block_len: u16) -> u32 {
    HDR_BYTES + block_len as u32 + (block_len as u32 & 1) + CKSUM_BYTES
}

/// The two checksums over `frame`: ChkSum1 = XOR of the even indices, ChkSum2 = XOR of the odd (G fbus2.c:56-67,
/// N fbus.c:526-540).
#[must_use]
pub fn checksum(frame: &[u8]) -> (u8, u8) {
    let (mut e, mut o) = (0u8, 0u8);
    for (i, &b) in frame.iter().enumerate() {
        if i % 2 == 0 {
            e ^= b;
        } else {
            o ^= b;
        }
    }
    (e, o)
}

/// Strict verification: the last two bytes equal [`checksum`] of the rest.
#[must_use]
pub fn checksum_ok(frame: &[u8]) -> bool {
    let n = frame.len();
    if n < (HDR_BYTES + CKSUM_BYTES) as usize {
        return false;
    }
    let (e, o) = checksum(&frame[..n - 2]);
    frame[n - 2] == e && frame[n - 1] == o
}

/// Both GPL tools' verification, for comparison: accumulators seeded `{frame_id, 0}`, indexed by a counter reset at
/// the block's start, then `acc[0] == acc[1]`. It passes whenever the two checksum errors are equal
/// (G fbus2.c:146/156, N fbus.c:211/332).
#[must_use]
pub fn checksum_ok_accum(frame: &[u8]) -> bool {
    let n = frame.len();
    if n < (HDR_BYTES + CKSUM_BYTES) as usize {
        return false;
    }
    let mut acc = [frame[0], 0u8];
    let mut count = 0usize;
    for &b in &frame[1..HDR_BYTES as usize] {
        acc[count & 1] ^= b;
    }
    for &b in &frame[HDR_BYTES as usize..] {
        acc[count & 1] ^= b;
        count += 1;
    }
    acc[0] == acc[1]
}

/// Whether a received message type is acknowledged: neither an ACK nor the trace channel is (G fbus2.c:220).
#[must_use]
pub const fn type_needs_ack(msg_type: u8) -> bool {
    msg_type != TYPE_ACK && msg_type != TYPE_TRACE
}

/// One frame around an assembled counted block (Gammu's `FBUS2_WriteFrame`, gnokii's `fbus_tx_send_frame`). Returns
/// the bytes written into `out`, 0 when the block is too long or `out` too small.
pub fn encode_frame(out: &mut [u8], frame_id: u8, dest: u8, src: u8, msg_type: u8, block: &[u8]) -> u32 {
    let block_len = block.len();
    if block_len > MAX_BLOCK as usize {
        return 0;
    }
    let n = frame_bytes(block_len as u16) as usize;
    if out.len() < n {
        return 0;
    }
    out[..6].copy_from_slice(&[frame_id, dest, src, msg_type, (block_len >> 8) as u8, block_len as u8]);
    out[6..6 + block_len].copy_from_slice(block);
    let mut k = 6 + block_len;
    if block_len & 1 != 0 {
        out[k] = 0x00; // G fbus2.c:53-55
        k += 1;
    }
    let (e, o) = checksum(&out[..k]);
    out[k] = e;
    out[k + 1] = o;
    (k + 2) as u32
}

/// An ACK frame: type 0x7F, block `{acked_type, acked_seq}` (G fbus2.c:122-137). The caller masks the sequence
/// (G fbus2.c:221).
pub fn encode_ack(out: &mut [u8], frame_id: u8, dest: u8, src: u8, acked_type: u8, acked_seq: u8) -> u32 {
    encode_frame(out, frame_id, dest, src, TYPE_ACK, &[acked_type, acked_seq])
}

/// The transmit side's state: one per link, never shared.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct FbusTx {
    /// [`FRAME_ID`], or direct IrDA's `0x1C`.
    pub frame_id: u8,
    /// The destination.
    pub dest: u8,
    /// The source.
    pub src: u8,
    /// The 0..7 counter.
    pub seq: u8,
    /// Payload bytes per frame.
    pub split: u16,
    /// The dialect.
    pub dialect: Dialect,
    /// gnokii's one-shot 0x20; false under Gammu.
    pub init_pending: bool,
}

impl FbusTx {
    /// Both tools' start state: counter 0, split 120, and (gnokii only) the one-shot init flag armed
    /// (G fbus2.c:408, N fbus.c:664-665).
    #[must_use]
    pub const fn new(frame_id: u8, dest: u8, src: u8, dialect: Dialect) -> FbusTx {
        FbusTx {
            frame_id,
            dest,
            src,
            seq: 0,
            split: SPLIT_NORMAL,
            dialect,
            init_pending: matches!(dialect, Dialect::Gnokii),
        }
    }

    /// Frames this dialect would emit for a message of `msg_len` bytes.
    #[must_use]
    pub const fn frame_count(&self, msg_len: u32) -> u32 {
        if self.split == 0 {
            return 0;
        }
        let split = self.split as u32;
        if msg_len == 0 {
            // Gammu sends no frame, gnokii one empty frame.
            return if matches!(self.dialect, Dialect::Gnokii) { 1 } else { 0 };
        }
        msg_len.wrapping_add(split - 1) / split
    }

    /// Encodes a whole message into `out`, fragmented at `split`, each frame with FramesToGo and SeqNo (Gammu's
    /// `FBUS2_WriteMessage`, gnokii's `fbus_send_message`). Returns `(bytes, frames)`, or `(0, 0)` on refusal, which
    /// leaves the counter and the one-shot flag unchanged.
    pub fn encode_message(&mut self, out: &mut [u8], msg_type: u8, msg: &[u8]) -> (u32, u32) {
        let msg_len = msg.len() as u32;
        if self.split == 0 || self.split > SPLIT_LOADER {
            return (0, 0);
        }
        let nom = self.frame_count(msg_len);
        if nom == 0 || nom > 0xFF {
            return (0, 0); // Gammu's zero-length message; FramesToGo is one byte
        }
        let split = u32::from(self.split);
        // Size the whole thing before emitting anything.
        let mut togo = msg_len;
        let mut total = 0u32;
        for _ in 0..nom {
            let t = togo.min(split);
            total += frame_bytes((t + TRAILER_BYTES) as u16);
            togo -= t;
        }
        if (out.len() as u64) < u64::from(total) {
            return (0, 0);
        }
        let mut block = [0u8; (SPLIT_LOADER as u32 + TRAILER_BYTES) as usize];
        let mut togo = msg_len;
        let mut at = 0usize;
        let mut frames = 0u32;
        for i in 0..nom {
            let thislen = togo.min(split) as usize;
            let mut seq = self.seq & SEQ_COUNTER_MASK;
            if i == 0 {
                seq |= SEQ_FIRST_FRAME;
                if self.init_pending {
                    seq |= SEQ_INIT_GNOKII;
                    self.init_pending = false;
                }
            }
            self.seq = (self.seq.wrapping_add(1)) & SEQ_COUNTER_MASK;
            let from = (msg_len - togo) as usize;
            block[..thislen].copy_from_slice(&msg[from..from + thislen]);
            block[thislen] = (nom - i) as u8;
            block[thislen + 1] = seq;
            togo -= thislen as u32;
            let wrote = encode_frame(
                &mut out[at..],
                self.frame_id,
                self.dest,
                self.src,
                msg_type,
                &block[..thislen + 2],
            );
            if wrote == 0 {
                return (0, frames); // unreachable: the size check proved the room
            }
            at += wrote as usize;
            frames = i + 1;
        }
        (at as u32, frames)
    }
}

/// What the byte just fed in produced: exactly one per byte.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum FbusEvent {
    /// Mid-frame, or a discarded resync byte.
    None = 0,
    /// A valid type-0x7F frame.
    Ack,
    /// A valid frame; the message is not complete.
    Fragment,
    /// A valid frame; the message is complete.
    Message,
    /// Addressed to somebody else.
    ErrDest,
    /// FrameLength below 2, or above [`MAX_BLOCK`].
    ErrLength,
    /// A checksum is wrong.
    ErrChecksum,
    /// A frame of a multiframe message was missed.
    ErrSequence,
    /// A different type arrived mid-message.
    ErrTypeMix,
    /// Reassembly exceeded the buffer.
    ErrOverflow,
}

impl FbusEvent {
    /// The event's name, in capitals (`ERR_CHECKSUM`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            FbusEvent::None => "NONE",
            FbusEvent::Ack => "ACK",
            FbusEvent::Fragment => "FRAGMENT",
            FbusEvent::Message => "MESSAGE",
            FbusEvent::ErrDest => "ERR_DEST",
            FbusEvent::ErrLength => "ERR_LENGTH",
            FbusEvent::ErrChecksum => "ERR_CHECKSUM",
            FbusEvent::ErrSequence => "ERR_SEQUENCE",
            FbusEvent::ErrTypeMix => "ERR_TYPE_MIX",
            FbusEvent::ErrOverflow => "ERR_OVERFLOW",
        }
    }
}

/// The receiver's position in a frame.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum RxState {
    /// Hunting for the sync byte.
    Sync = 0,
    /// The destination.
    Dest,
    /// The source.
    Src,
    /// The message type.
    Type,
    /// The length's high byte.
    LenHi,
    /// The length's low byte.
    LenLo,
    /// The block, its pad and the checksums.
    Block,
}

/// The receive side, a byte at a time. The reassembly buffer is allocated once, at construction; nothing is allocated
/// per message.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FbusRx {
    /// The sync byte to hunt for.
    pub frame_id: u8,
    /// Our device id.
    pub local_dev: u8,
    msg_buf: alloc::boxed::Box<[u8]>,
    /// Where in a frame the receiver is.
    pub state: RxState,
    /// The frame's destination.
    pub dest: u8,
    /// The frame's source.
    pub src: u8,
    /// The frame's type.
    pub ty: u8,
    /// The counted FrameLength.
    pub block_len: u16,
    /// `block_len` + pad + the two checksum bytes.
    pub block_want: u16,
    /// Block bytes received.
    pub block_got: u16,
    /// Bytes of `frame` filled.
    pub frame_len: u32,
    frame: [u8; MAX_FRAME],
    /// The frame just completed: its FramesToGo (an ACK's acknowledged type).
    pub frames_to_go_rx: u8,
    /// The frame just completed: its SeqNo (an ACK's acknowledged sequence).
    pub seq_rx: u8,
    /// A message is being reassembled.
    pub in_msg: bool,
    /// The message's type.
    pub msg_type: u8,
    /// Frames the message still expects.
    pub frames_to_go: u8,
    /// The message's bytes so far.
    pub msg_len: u32,
    /// Bytes discarded while hunting for the sync byte.
    pub n_sync_discarded: u32,
    /// Frames that checked.
    pub n_frames_ok: u32,
    /// Frames with a bad checksum.
    pub n_frames_bad: u32,
    /// Messages completed.
    pub n_messages: u32,
}

impl FbusRx {
    /// A receiver hunting for `frame_id`, answering as `local_dev`, reassembling into `msg_cap` bytes.
    #[must_use]
    pub fn new(frame_id: u8, local_dev: u8, msg_cap: usize) -> FbusRx {
        FbusRx {
            frame_id,
            local_dev,
            msg_buf: alloc::vec![0u8; msg_cap].into_boxed_slice(),
            state: RxState::Sync,
            dest: 0,
            src: 0,
            ty: 0,
            block_len: 0,
            block_want: 0,
            block_got: 0,
            frame_len: 0,
            frame: [0; MAX_FRAME],
            frames_to_go_rx: 0,
            seq_rx: 0,
            in_msg: false,
            msg_type: 0,
            frames_to_go: 0,
            msg_len: 0,
            n_sync_discarded: 0,
            n_frames_ok: 0,
            n_frames_bad: 0,
            n_messages: 0,
        }
    }

    /// Drops any partial frame and any partial message; keeps the configuration.
    pub fn reset(&mut self) {
        self.state = RxState::Sync;
        self.block_len = 0;
        self.block_want = 0;
        self.block_got = 0;
        self.frame_len = 0;
        self.in_msg = false;
        self.msg_len = 0;
        self.frames_to_go = 0;
    }

    /// The whole reassembly buffer, not only the message.
    #[must_use]
    pub fn msg_buf(&self) -> &[u8] {
        &self.msg_buf
    }

    /// The message reassembled so far (valid as a whole after [`FbusEvent::Message`]).
    #[must_use]
    pub fn msg(&self) -> &[u8] {
        &self.msg_buf[..self.msg_len as usize]
    }

    /// The counted block of the frame just completed.
    #[must_use]
    pub fn block(&self) -> &[u8] {
        &self.frame[HDR_BYTES as usize..HDR_BYTES as usize + usize::from(self.block_len)]
    }

    /// Abandon the current frame and, optionally, the message.
    fn fail(&mut self, ev: FbusEvent, drop_msg: bool) -> FbusEvent {
        self.state = RxState::Sync;
        self.frame_len = 0;
        self.block_got = 0;
        if drop_msg {
            self.in_msg = false;
            self.msg_len = 0;
        }
        ev
    }

    /// Routes a complete frame whose checksums verified.
    fn complete_frame(&mut self) -> FbusEvent {
        let h = HDR_BYTES as usize;
        self.n_frames_ok = self.n_frames_ok.wrapping_add(1);
        self.state = RxState::Sync;
        self.frame_len = 0;
        self.block_got = 0;
        // An ACK is a frame, never a message: {acked_type, acked_seq}, no FramesToGo (G fbus2.c:167-175).
        if self.ty == TYPE_ACK {
            self.frames_to_go_rx = self.frame[h];
            self.seq_rx = self.frame[h + 1];
            return FbusEvent::Ack;
        }
        let bl = usize::from(self.block_len);
        self.frames_to_go_rx = self.frame[h + bl - 2]; // G fbus2.c:177
        self.seq_rx = self.frame[h + bl - 1]; // G fbus2.c:165
        let payload_len = bl - TRAILER_BYTES as usize;
        if self.seq_rx & SEQ_FIRST_FRAME != 0 {
            // Hardening: FramesToGo 0 on a first frame would wedge Gammu's reassembler (G fbus2.c:215).
            if self.frames_to_go_rx == 0 {
                return self.fail(FbusEvent::ErrSequence, true);
            }
            self.in_msg = true;
            self.msg_type = self.ty;
            self.frames_to_go = self.frames_to_go_rx;
            self.msg_len = 0;
        } else {
            if !self.in_msg || self.frames_to_go != self.frames_to_go_rx {
                return self.fail(FbusEvent::ErrSequence, true); // G fbus2.c:187
            }
            if self.ty != self.msg_type {
                return self.fail(FbusEvent::ErrTypeMix, true); // G fbus2.c:196
            }
        }
        let at = self.msg_len as usize;
        if at + payload_len > self.msg_buf.len() {
            return self.fail(FbusEvent::ErrOverflow, true);
        }
        self.msg_buf[at..at + payload_len].copy_from_slice(&self.frame[h..h + payload_len]);
        self.msg_len += payload_len as u32;
        self.frames_to_go = self.frames_to_go.wrapping_sub(1); // G fbus2.c:215
        if self.frames_to_go == 0 {
            self.in_msg = false;
            self.n_messages = self.n_messages.wrapping_add(1);
            return FbusEvent::Message;
        }
        FbusEvent::Fragment
    }

    /// Feeds one byte; returns what it produced.
    pub fn byte(&mut self, b: u8) -> FbusEvent {
        match self.state {
            RxState::Sync => {
                // The 0x55 preamble and anything else is discarded, counted, while hunting.
                if b != self.frame_id {
                    self.n_sync_discarded = self.n_sync_discarded.wrapping_add(1);
                    return FbusEvent::None;
                }
                self.frame[0] = b;
                self.frame_len = 1;
                self.state = RxState::Dest;
                FbusEvent::None
            }
            RxState::Dest => {
                self.push(b);
                self.dest = b;
                if b != self.local_dev {
                    return self.fail(FbusEvent::ErrDest, false);
                }
                self.state = RxState::Src;
                FbusEvent::None
            }
            RxState::Src => {
                // Not validated: recorded, and answered.
                self.push(b);
                self.src = b;
                self.state = RxState::Type;
                FbusEvent::None
            }
            RxState::Type => {
                self.push(b);
                self.ty = b;
                self.state = RxState::LenHi;
                FbusEvent::None
            }
            RxState::LenHi => {
                self.push(b);
                self.block_len = u16::from(b) << 8; // G fbus2.c:241
                self.state = RxState::LenLo;
                FbusEvent::None
            }
            RxState::LenLo => {
                self.push(b);
                self.block_len = self.block_len.wrapping_add(u16::from(b)); // G fbus2.c:232
                // Hardening: no room for FramesToGo and SeqNo, or more than the loader's block.
                if u32::from(self.block_len) < TRAILER_BYTES || u32::from(self.block_len) > MAX_BLOCK {
                    return self.fail(FbusEvent::ErrLength, true);
                }
                // Completion: block + its pad + both checksum bytes (G fbus2.c:153, N fbus.c:328).
                self.block_want = self.block_len + (self.block_len & 1) + CKSUM_BYTES as u16;
                self.block_got = 0;
                self.state = RxState::Block;
                FbusEvent::None
            }
            RxState::Block => {
                self.push(b);
                self.block_got += 1;
                if self.block_got < self.block_want {
                    return FbusEvent::None;
                }
                if !checksum_ok(&self.frame[..self.frame_len as usize]) {
                    self.n_frames_bad = self.n_frames_bad.wrapping_add(1);
                    return self.fail(FbusEvent::ErrChecksum, true);
                }
                self.complete_frame()
            }
        }
    }

    fn push(&mut self, b: u8) {
        self.frame[self.frame_len as usize] = b;
        self.frame_len += 1;
    }

    /// Feeds bytes, stopping at the first that produces an event: `(consumed, event)`, the event `None` when `p` ran
    /// out.
    pub fn bytes(&mut self, p: &[u8]) -> (u32, FbusEvent) {
        for (i, &b) in p.iter().enumerate() {
            let e = self.byte(b);
            if e != FbusEvent::None {
                return (i as u32 + 1, e);
            }
        }
        (p.len() as u32, FbusEvent::None)
    }

    /// Writes the ACK for the frame just received into `out`, addressed to its sender, the sequence masked to its low
    /// nibble (G fbus2.c:221). Returns the bytes written; 0 when the type is not acknowledged.
    pub fn encode_ack_for(&self, out: &mut [u8]) -> u32 {
        if !type_needs_ack(self.ty) {
            return 0;
        }
        encode_ack(
            out,
            self.frame_id,
            self.src,
            self.local_dev,
            self.ty,
            self.seq_rx & SEQ_ACK_MASK,
        )
    }
}
