// SPDX-License-Identifier: MPL-2.0

//! The three-wire bus: a W/R line, a CLOCK and a DATA line, in frames; a tuner's bus (see [`crate::pins`]).
//!
//! **The frames** \[C: the frames the 6220's firmware clocks, as its TEA5767 takes them (`ngfxe-part-wireless`)\]:
//! W/R at its write level opens a write frame; each rising CLOCK samples DATA, most significant bit first, eight a
//! byte. W/R leaving the write level closes it: the target takes its whole bytes ([`ThreeWireTarget::write_frame`]; a
//! frame of fewer bytes than the frame length is counted short). That also opens a read frame: the target gives its
//! bytes ([`ThreeWireTarget::read_frame`]), the first bit is on DATA at once, each falling CLOCK puts the next, and
//! DATA reads `1` past the frame's end. CLOCK's edges in a read frame sample nothing from the master.
//!
//! **The decoder** ([`ThreeWire`]) is told each line the master moves, with the three lines' levels as the master now
//! leaves them ([`Lines`]). The line that moved is taken first, the others already at their new levels (a block whose
//! write moves several lines reports them one by one, in its order). It returns what the target drives
//! ([`ThreeWire::drive`]: DATA in a read frame). Its state is the section [`SECTION`].

use alloc::string::String;

use crate::effects::Effects;
use crate::visit::{Skip, Visit, Visitor};

/// The longest frame the decoder holds, in bytes.
pub const MAX_FRAME: usize = 8;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The decoder's section leaf; the node composes the name (`tiku.three_wire`; `three_wire` on a one-node UPP board).
pub const SECTION: crate::Leaf = crate::leaf!("three_wire", STATE_VERSION);

/// What a three-wire part implements.
pub trait ThreeWireTarget {
    /// A write frame closed: its whole bytes, at most the frame's length.
    fn write_frame(&mut self, bytes: &[u8], fx: &mut Effects);
    /// The read frame it answers, most significant bit first: `out` is the frame's length.
    fn read_frame(&mut self, out: &mut [u8]);
}

/// The bus's lines, by role.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Role {
    /// W/R: its write level opens a write frame.
    WriteRead,
    /// CLOCK.
    Clock,
    /// DATA: the master's in a write frame, the target's in a read frame.
    Data,
}

/// The three lines' levels as the master leaves them.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Lines {
    /// W/R.
    pub wr: bool,
    /// CLOCK.
    pub clk: bool,
    /// DATA.
    pub data: bool,
}

/// How a bus is built: W/R's write level and the frame's length.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Config {
    /// The level of W/R that opens a write frame.
    pub write_level: bool,
    /// The frame's length in bytes, 1 to [`MAX_FRAME`].
    pub frame: u8,
}

/// The decoder.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ThreeWire {
    /// How it is built (wiring).
    pub config: Config,
    /// W/R's last level.
    pub wr: bool,
    /// CLOCK's last level.
    pub clk: bool,
    /// In a write frame.
    pub write_mode: bool,
    /// The target drives DATA (a read frame).
    pub driving: bool,
    /// Bits clocked in this write frame.
    pub nbits: u32,
    /// Whole bytes of this write frame.
    pub wbytes: u32,
    /// Bits of the byte being clocked.
    pub curbits: u32,
    /// The read frame's bit index.
    pub ridx: u32,
    /// The byte being clocked.
    pub cur: u8,
    /// The write frame's bytes.
    pub wbuf: [u8; MAX_FRAME],
    /// The read frame.
    pub rd: [u8; MAX_FRAME],
    /// The level the target puts on DATA.
    pub out: bool,
    /// Write frames of the frame's length.
    pub n_write_frames: u64,
    /// Shorter ones.
    pub n_short_frames: u64,
    /// Read frames.
    pub n_read_frames: u64,
}

impl ThreeWire {
    /// A bus whose lines stand at `lines` as the node builds it, `target` behind it: in a write frame if W/R stands at
    /// its write level, else the target's read frame on DATA. `None` for a frame of 0 or past [`MAX_FRAME`].
    pub fn new<T: ThreeWireTarget + ?Sized>(config: Config, lines: Lines, target: &mut T) -> Option<ThreeWire> {
        if config.frame == 0 || usize::from(config.frame) > MAX_FRAME {
            return None;
        }
        let mut b = ThreeWire {
            config,
            wr: lines.wr,
            clk: lines.clk,
            write_mode: lines.wr == config.write_level,
            driving: false,
            nbits: 0,
            wbytes: 0,
            curbits: 0,
            ridx: 0,
            cur: 0,
            wbuf: [0; MAX_FRAME],
            rd: [0; MAX_FRAME],
            out: true,
            n_write_frames: 0,
            n_short_frames: 0,
            n_read_frames: 0,
        };
        target.read_frame(&mut b.rd[..usize::from(config.frame)]);
        b.out = b.bit(0);
        b.driving = !b.write_mode;
        Some(b)
    }

    /// Bit `k` of the read frame, most significant first; `1` past its end.
    #[must_use]
    pub fn bit(&self, k: u32) -> bool {
        if k < u32::from(self.config.frame) * 8 {
            (self.rd[(k >> 3) as usize] >> (7 - (k & 7))) & 1 != 0
        } else {
            true
        }
    }

    /// The master moved `role`'s line; `lines` are the three as it now leaves them.
    pub fn edge<T: ThreeWireTarget + ?Sized>(&mut self, role: Role, lines: Lines, target: &mut T, fx: &mut Effects) {
        match role {
            Role::WriteRead if lines.wr != self.wr => {
                self.wr = lines.wr;
                if lines.wr == self.config.write_level {
                    self.write_mode = true;
                    self.driving = false;
                    self.wbytes = 0;
                    self.curbits = 0;
                    self.cur = 0;
                    self.nbits = 0;
                } else if self.write_mode {
                    let frame = usize::from(self.config.frame);
                    let n = (self.wbytes as usize).min(frame);
                    target.write_frame(&self.wbuf[..n], fx);
                    if n == frame {
                        self.n_write_frames = self.n_write_frames.wrapping_add(1);
                    } else {
                        self.n_short_frames = self.n_short_frames.wrapping_add(1);
                    }
                    self.write_mode = false;
                    target.read_frame(&mut self.rd[..frame]);
                    self.ridx = 0;
                    self.out = self.bit(0);
                    self.driving = true;
                    self.n_read_frames = self.n_read_frames.wrapping_add(1);
                }
            }
            Role::Clock if lines.clk != self.clk => {
                self.clk = lines.clk;
                if lines.clk && self.write_mode {
                    self.nbits = self.nbits.wrapping_add(1);
                    self.cur = (self.cur << 1) | u8::from(lines.data);
                    self.curbits = self.curbits.wrapping_add(1);
                    if self.curbits == 8 {
                        if (self.wbytes as usize) < usize::from(self.config.frame) {
                            self.wbuf[self.wbytes as usize] = self.cur;
                            self.wbytes += 1;
                        }
                        self.curbits = 0;
                        self.cur = 0;
                    }
                } else if !lines.clk && !self.write_mode && self.driving {
                    self.ridx = self.ridx.wrapping_add(1);
                    self.out = self.bit(self.ridx);
                }
            }
            _ => {}
        }
    }

    /// What the target drives on DATA: its bit in a read frame; `None` in a write frame.
    #[must_use]
    pub const fn drive(&self) -> Option<bool> {
        if self.driving { Some(self.out) } else { None }
    }
}

impl Visit for ThreeWire {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.skip(Skip::Wiring); // config
        v.field("b->wr");
        v.bool(&mut self.wr);
        v.field("b->clk");
        v.bool(&mut self.clk);
        v.field("b->write_mode");
        v.bool(&mut self.write_mode);
        v.field("b->driving");
        v.bool(&mut self.driving);
        v.field("b->nbits");
        v.u32(&mut self.nbits);
        v.field("b->wbytes");
        v.u32(&mut self.wbytes);
        v.field("b->curbits");
        v.u32(&mut self.curbits);
        v.field("b->ridx");
        v.u32(&mut self.ridx);
        v.field("b->cur");
        v.u8(&mut self.cur);
        v.field("b->wbuf");
        v.bytes(&mut self.wbuf);
        v.field("b->rd");
        v.bytes(&mut self.rd);
        v.field("b->out");
        v.bool(&mut self.out);
        v.field("b->n_write_frames");
        v.u64(&mut self.n_write_frames);
        v.field("b->n_short_frames");
        v.u64(&mut self.n_short_frames);
        v.field("b->n_read_frames");
        v.u64(&mut self.n_read_frames);
        if v.loading() && v.ok() && self.wbytes as usize > MAX_FRAME {
            let why = String::from("a write frame past the decoder's buffer");
            v.fail(crate::ResultCode::ErrFormat, why);
        }
    }
}
