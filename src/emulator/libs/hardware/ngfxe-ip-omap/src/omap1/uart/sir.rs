// SPDX-License-Identifier: MPL-2.0

//! UART3's infrared, `MDR1`'s SIR mode: whole frames over a light that carries characters \[C:doc: SPRU676 §8.2 and
//! §9.9 to §9.16\].
//!
//! - **Sending.** `EBLR` characters open a frame, the last of them its BOF; then come `TXFL` bytes of the FIFO, the
//!   checksum and the EOF, each byte escaped that would read as one of the three marks. A frame begins with the first
//!   byte in the FIFO, or with `ACREG`'s `SCTX_EN` where `MDR1` has `SCT` set. A FIFO that runs empty inside the frame
//!   ends it with a wrong checksum, and nothing goes out until `RESUME` is read.
//! - **Receiving.** What lies between a BOF and an EOF goes unescaped into the FIFO with its checksum; its length and
//!   its faults go into a status FIFO of eight. A byte that finds the FIFO full ends the frame, and nothing more is
//!   taken until `RESUME` is read.
//! - **Interrupts.** Eight with no order among them: `IIR` has a bit each. A sent frame's end has none of its own.
//!
//! The end of a frame by `ACREG`'s `EOT`, a frame broken off by its `ABORT_EN` and the sleep mode are not here. A frame
//! that begins inside another ends the first as broken off \[D\]. The interrupt for the last byte comes as the frame
//! ends, not as that byte reaches the FIFO's top \[D\].
//!
//! `RXFL`'s longest frame is counted as the status FIFO's lengths are, its checksum with it. TI has one more for the EOF.
//! The 9500's driver sets 2,052, a frame of the 2,048 data bytes its software says it takes, so without \[C:fw: 05.22's
//! `Euart3.pdd`; D: such a frame comes in\].

use ngfxe_digest::crc::crc16_x25_step;

/// `MDR1`'s `MODE_SELECT` of the SIR mode.
pub const MODE: u8 = 1;
/// `MDR1`'s `SCT`: `ACREG` starts a frame, not the FIFO's first byte.
pub const SCT: u8 = 1 << 5;

/// `MDR2`: the status FIFO's trigger level.
pub const MDR2: u32 = 0x24;
/// `SFLSR`, whose read takes a status off; `TXFLL`.
pub const SFLSR: u32 = 0x28;
/// `RESUME`; `TXFLH`.
pub const RESUME: u32 = 0x2C;
/// `SFREGL`; `RXFLL`.
pub const SFREGL: u32 = 0x30;
/// `SFREGH`; `RXFLH`.
pub const SFREGH: u32 = 0x34;
/// `BLR`; `UASR` with `LCR`'s `DIV_EN`.
pub const BLR: u32 = 0x38;
/// `ACREG`; `DIV1.6` with `DIV_EN`.
pub const ACREG: u32 = 0x3C;
/// `EBLR`: the characters that open a frame, 0 for 256.
pub const EBLR: u32 = 0x48;

/// `BLR`'s bits.
pub mod opening {
    /// The status FIFO is emptied.
    pub const STS_FIFO_RESET: u8 = 1 << 7;
    /// The characters before the BOF are BOFs too, not `0xFF`.
    pub const XBOF_TYPE: u8 = 1 << 6;
}

/// `ACREG`'s bits.
pub mod control {
    /// The transceiver's shutdown pin is low: it is on.
    pub const SD_MOD: u8 = 1 << 6;
    /// The receiver hears nothing.
    pub const DIS_IR_RX: u8 = 1 << 5;
    /// The transmitter waits for a FIFO that ran empty.
    pub const DIS_TX_UNDERRUN: u8 = 1 << 4;
    /// The frame starts; clears itself.
    pub const SCTX_EN: u8 = 1 << 2;
}

/// The bits of `IIR` and `IER` in this mode.
pub mod event {
    /// Received bytes wait.
    pub const RHR: u8 = 1 << 0;
    /// There is room to send.
    pub const THR: u8 = 1 << 1;
    /// A frame's last byte is in the FIFO.
    pub const LAST: u8 = 1 << 2;
    /// A byte found the FIFO full.
    pub const OVERRUN: u8 = 1 << 3;
    /// The status FIFO reached its trigger level.
    pub const STATUS: u8 = 1 << 4;
    /// A frame ran out of bytes.
    pub const UNDERRUN: u8 = 1 << 5;
    /// A status with a fault waits.
    pub const LINE: u8 = 1 << 6;
    /// A frame ended.
    pub const EOF: u8 = 1 << 7;
}

/// `LSR`'s bits in this mode.
pub mod line {
    /// No received byte waits.
    pub const RX_FIFO_E: u8 = 1 << 0;
    /// No status waits.
    pub const STS_FIFO_E: u8 = 1 << 1;
    /// The next status' checksum was wrong ...
    pub const CRC: u8 = 1 << 2;
    /// ... its frame was broken off ...
    pub const ABORT: u8 = 1 << 3;
    /// ... or longer than `RXFL` allows.
    pub const LONG: u8 = 1 << 4;
    /// The byte read last was its frame's last.
    pub const RX_LAST_BYTE: u8 = 1 << 5;
    /// Eight statuses wait.
    pub const STS_FIFO_FULL: u8 = 1 << 6;
    /// The transmit FIFO is empty.
    pub const THR_EMPTY: u8 = 1 << 7;
}

/// `SFLSR`'s bits.
pub mod fault {
    /// The checksum was wrong.
    pub const CRC: u8 = 1 << 1;
    /// The frame was broken off.
    pub const ABORT: u8 = 1 << 2;
    /// It was longer than `RXFL` allows.
    pub const LONG: u8 = 1 << 3;
    /// It found the FIFO full.
    pub const OVERRUN: u8 = 1 << 4;
}

/// The marks on the light \[S: IrPHY 1.4 §5.2\].
mod mark {
    /// A frame begins.
    pub(super) const BOF: u8 = 0xC0;
    /// It ends.
    pub(super) const EOF: u8 = 0xC1;
    /// The next byte is escaped ...
    pub(super) const ESCAPE: u8 = 0x7D;
    /// ... by this bit.
    pub(super) const FLIP: u8 = 0x20;
    /// What fills the time before a frame.
    pub(super) const FILL: u8 = 0xFF;
}

/// What the transmitter sends next.
mod step {
    /// Nothing: no frame is under way.
    pub(super) const IDLE: u8 = 0;
    /// A character of the opening, `left` with it.
    pub(super) const OPENING: u8 = 1;
    /// A byte of the FIFO, `left` with it.
    pub(super) const DATA: u8 = 2;
    /// The checksum's low byte.
    pub(super) const LOW: u8 = 3;
    /// Its high one.
    pub(super) const HIGH: u8 = 4;
    /// The EOF.
    pub(super) const END: u8 = 5;
    /// Nothing: the EOF is on its way.
    pub(super) const LAST: u8 = 6;
}

/// Statuses the FIFO holds.
const STATUSES: usize = 8;
/// What a frame's checksum runs to with the received one in it.
const RESIDUE: u16 = 0xF0B8;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf: one of the UART that has the mode.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("sir", STATE_VERSION);

/// The SIR mode's registers and its two state machines.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "ir->")]
pub struct Sir {
    /// `MDR2`.
    #[state]
    mdr2: u8,
    /// `TXFLH` and `TXFLL`.
    #[state]
    txfl: u16,
    /// `RXFLH` and `RXFLL`.
    #[state]
    rxfl: u16,
    /// `BLR` but its reset bit.
    #[state]
    blr: u8,
    /// `EBLR`.
    #[state]
    eblr: u8,
    /// `DIV1.6`.
    #[state]
    div16: u8,
    /// `ACREG` but its start bit.
    #[state]
    acreg: u8,
    /// `ACREG` asked for a frame that has not begun.
    #[state]
    go: bool,
    /// Where the frame under way is, of [`step`].
    #[state]
    step: u8,
    /// Characters left of the step.
    #[state]
    left: u16,
    /// The checksum of what the frame has sent.
    #[state]
    tx_crc: u16,
    /// The byte an escape just sent is for, 0 for none: no escaped byte is 0.
    #[state]
    escaped: u8,
    /// The FIFO ran empty inside a frame: the transmitter stands until `RESUME` is read.
    #[state]
    underrun: bool,
    /// The receiver is inside a frame ...
    #[state]
    inside: bool,
    /// ... behind an escape ...
    #[state]
    after_escape: bool,
    /// ... that has run to this checksum ...
    #[state]
    rx_crc: u16,
    /// ... and this length, its checksum's bytes with it.
    #[state]
    rx_len: u16,
    /// A byte found the FIFO full: the receiver stands until `RESUME` is read.
    #[state]
    overrun: bool,
    /// The statuses' lengths, a ring ...
    #[state]
    lengths: [u16; STATUSES],
    /// ... and their faults, of [`fault`] ...
    #[state]
    faults: [u8; STATUSES],
    /// ... from the oldest one on ...
    #[state]
    first: u8,
    /// ... and how many wait.
    #[state]
    statuses: u8,
    /// A frame ended and `IIR` has not told: its last byte's bit and its end's.
    #[state]
    ended: u8,
    /// `LSR`'s `RX_LAST_BYTE`.
    #[state]
    last_read: bool,
}

impl Default for Sir {
    fn default() -> Sir {
        Sir::new()
    }
}

impl Sir {
    /// The mode at its reset \[C:doc: tables 72 to 86\].
    #[must_use]
    pub const fn new() -> Sir {
        Sir {
            mdr2: 0,
            txfl: 0,
            rxfl: 0,
            blr: opening::XBOF_TYPE,
            eblr: 0,
            div16: 0,
            acreg: 0,
            go: false,
            step: step::IDLE,
            left: 0,
            tx_crc: 0,
            escaped: 0,
            underrun: false,
            inside: false,
            after_escape: false,
            rx_crc: 0,
            rx_len: 0,
            overrun: false,
            lengths: [0; STATUSES],
            faults: [0; STATUSES],
            first: 0,
            statuses: 0,
            ended: 0,
            last_read: false,
        }
    }

    /// Whether `ACREG` has the transceiver on: its shutdown pin low.
    #[must_use]
    pub const fn lit(&self) -> bool {
        self.acreg & control::SD_MOD != 0
    }

    // --- the registers -------------------------------------------------------------------------------------------

    /// The register at `off`, `div` with `LCR`'s `DIV_EN`; no read's effect.
    pub(super) fn value(&self, off: u32, div: bool) -> u8 {
        let top = usize::from(self.first) % STATUSES;
        let waits = self.statuses != 0;
        match off {
            MDR2 => self.mdr2,
            SFLSR if waits => self.faults[top],
            SFREGL if waits => self.lengths[top] as u8,
            SFREGH if waits => (self.lengths[top] >> 8) as u8,
            BLR if !div => self.blr,
            ACREG if div => self.div16,
            ACREG => self.acreg,
            EBLR => self.eblr,
            _ => 0,
        }
    }

    /// The register at `off` was read.
    pub(super) const fn was_read(&mut self, off: u32) {
        match off {
            SFLSR if self.statuses != 0 => {
                self.first = (self.first + 1) % STATUSES as u8;
                self.statuses -= 1;
            }
            RESUME => {
                self.underrun = false;
                self.overrun = false;
            }
            _ => {}
        }
    }

    /// `v` written to the register at `off`; whether there is one.
    pub(super) const fn write(&mut self, off: u32, v: u8, div: bool, mdr1: u8) -> bool {
        match off {
            MDR2 => self.mdr2 = v & 0x06,
            SFLSR => self.txfl = self.txfl & 0x1F00 | v as u16,
            RESUME => self.txfl = self.txfl & 0x00FF | (v as u16 & 0x1F) << 8,
            SFREGL => self.rxfl = self.rxfl & 0x0F00 | v as u16,
            SFREGH => self.rxfl = self.rxfl & 0x00FF | (v as u16 & 0x0F) << 8,
            BLR if !div => {
                self.blr = v & opening::XBOF_TYPE;
                if v & opening::STS_FIFO_RESET != 0 {
                    self.statuses = 0;
                }
            }
            ACREG if div => self.div16 = v,
            ACREG => {
                self.acreg = v & !control::SCTX_EN;
                self.go |= v & control::SCTX_EN != 0 && mdr1 & SCT != 0;
            }
            EBLR => self.eblr = v,
            _ => return false,
        }
        true
    }

    /// `IIR`'s bits but the two FIFOs' own.
    pub(super) fn events(&self) -> u8 {
        let mut v = self.ended;
        if self.overrun {
            v |= event::OVERRUN;
        }
        if self.statuses >= [1, 4, 7, 8][usize::from(self.mdr2 >> 1 & 3)] {
            v |= event::STATUS;
        }
        if self.underrun {
            v |= event::UNDERRUN;
        }
        if (0..self.statuses).any(|n| self.faults[usize::from(self.first + n) % STATUSES] != 0) {
            v |= event::LINE;
        }
        v
    }

    /// `IIR` was read as `told`: what its read clears of that is over.
    pub(super) const fn told(&mut self, told: u8) {
        self.ended &= !told;
    }

    /// `LSR`'s bits but the two FIFOs' own.
    pub(super) fn line(&self) -> u8 {
        let mut v = match self.statuses {
            0 => line::STS_FIFO_E,
            n if usize::from(n) == STATUSES => line::STS_FIFO_FULL,
            _ => 0,
        };
        let faults = self.value(SFLSR, false);
        for (fault, bit) in [
            (fault::CRC, line::CRC),
            (fault::ABORT, line::ABORT),
            (fault::LONG, line::LONG),
        ] {
            if faults & fault != 0 {
                v |= bit;
            }
        }
        if self.last_read {
            v |= line::RX_LAST_BYTE;
        }
        v
    }

    /// `LSR` was read.
    pub(super) const fn line_read(&mut self) {
        self.last_read = false;
    }

    /// A byte was read off the receive FIFO, `n` left in it.
    pub(super) const fn byte_read(&mut self, n: u8) {
        self.last_read = n == 0 && !self.inside;
    }

    /// The mode was left or chosen: no frame is under way, no event waits.
    pub(super) const fn restart(&mut self) {
        *self = Sir {
            mdr2: self.mdr2,
            txfl: self.txfl,
            rxfl: self.rxfl,
            blr: self.blr,
            eblr: self.eblr,
            div16: self.div16,
            acreg: self.acreg,
            ..Sir::new()
        };
    }

    // --- the transmitter -----------------------------------------------------------------------------------------

    /// A frame begins if none is under way and one may: `ready` with a byte in the FIFO.
    pub(super) const fn begin(&mut self, ready: bool, mdr1: u8) {
        let asked = if mdr1 & SCT != 0 { self.go } else { ready };
        if self.step == step::IDLE && asked && !self.underrun {
            self.go = false;
            self.step = step::OPENING;
            self.left = if self.eblr == 0 { 256 } else { self.eblr as u16 };
        }
    }

    /// The frame's next character, `byte` the FIFO's; `None` while no frame is under way or it waits for a byte.
    pub(super) fn next(&mut self, byte: impl FnOnce() -> Option<u8>) -> Option<u8> {
        if self.escaped != 0 {
            return Some(core::mem::take(&mut self.escaped));
        }
        if self.step == step::DATA {
            if self.left != 0 {
                match byte() {
                    Some(b) => {
                        self.left -= 1;
                        self.tx_crc = crc16_x25_step(self.tx_crc, b);
                        return Some(self.escape(b));
                    }
                    None if self.acreg & control::DIS_TX_UNDERRUN != 0 => return None,
                    // sent as it is and not complemented: a checksum that is wrong
                    None => {
                        self.underrun = true;
                        self.tx_crc = !self.tx_crc;
                    }
                }
            }
            self.step = step::LOW;
        }
        match self.step {
            step::OPENING => {
                self.left -= 1;
                if self.left != 0 {
                    return Some(if self.blr & opening::XBOF_TYPE != 0 {
                        mark::BOF
                    } else {
                        mark::FILL
                    });
                }
                self.step = step::DATA;
                self.left = self.txfl;
                self.tx_crc = 0xFFFF;
                Some(mark::BOF)
            }
            step::LOW => {
                self.step = step::HIGH;
                Some(self.escape(!self.tx_crc as u8))
            }
            step::HIGH => {
                self.step = step::END;
                Some(self.escape((!self.tx_crc >> 8) as u8))
            }
            step::END => {
                self.step = step::LAST;
                Some(mark::EOF)
            }
            _ => None,
        }
    }

    /// The character that stands for `b`, its second one kept for the next.
    const fn escape(&mut self, b: u8) -> u8 {
        if matches!(b, mark::BOF | mark::EOF | mark::ESCAPE) {
            self.escaped = b ^ mark::FLIP;
            mark::ESCAPE
        } else {
            b
        }
    }

    /// A character is out: with the EOF the frame is.
    pub(super) const fn character_out(&mut self) {
        if self.step == step::LAST {
            self.step = step::IDLE;
        }
    }

    // --- the receiver --------------------------------------------------------------------------------------------

    /// A character off the light, `room` with a free place in the FIFO: the byte for it.
    pub(super) fn hear(&mut self, c: u8, room: bool) -> Option<u8> {
        if self.overrun || self.acreg & control::DIS_IR_RX != 0 {
            return None;
        }
        if c == mark::BOF {
            if self.inside && self.rx_len != 0 {
                self.close(fault::ABORT);
            }
            self.inside = true;
            self.after_escape = false;
            self.rx_crc = 0xFFFF;
            self.rx_len = 0;
            return None;
        }
        if !self.inside {
            return None;
        }
        if c == mark::EOF {
            self.close(if self.after_escape {
                fault::ABORT
            } else if self.rx_crc != RESIDUE {
                fault::CRC
            } else {
                0
            });
            return None;
        }
        if c == mark::ESCAPE {
            self.after_escape = true;
            return None;
        }
        let b = if self.after_escape { c ^ mark::FLIP } else { c };
        self.after_escape = false;
        if self.rx_len >= self.rxfl {
            self.close(fault::LONG);
            return None;
        }
        if !room {
            self.overrun = true;
            self.close(fault::OVERRUN);
            return None;
        }
        self.rx_crc = crc16_x25_step(self.rx_crc, b);
        self.rx_len += 1;
        Some(b)
    }

    /// The frame under way is over: its status waits, or is lost with eight there as a byte is with the FIFO full
    /// \[D\].
    fn close(&mut self, faults: u8) {
        self.inside = false;
        self.after_escape = false;
        if usize::from(self.statuses) == STATUSES {
            self.overrun = true;
            return;
        }
        let at = usize::from(self.first + self.statuses) % STATUSES;
        self.lengths[at] = self.rx_len;
        self.faults[at] = faults;
        self.statuses += 1;
        self.ended = event::LAST | event::EOF;
    }
}
