// SPDX-License-Identifier: MPL-2.0

//! The MPU's interrupt handlers: level 1 at [`L1_BASE`] and level 2 at [`L2_BASE`], 32 sources each, one model for both
//! \[C:doc: SPRU671 §11-13, SPRS197 tables 3-2 and 3-8 on\]. Level 2's IRQ is level 1's source 0.
//!
//! - `ITR` holds the requests. An edge source's bit is set by its edge and cleared by a read of `SIR_IRQ_CODE` or
//!   `SIR_FIQ_CODE` that names it, or by a 0 written to it; a 1 written changes nothing. A level source's bit is its
//!   line \[C:doc: SPRU671 tables 71 and 73; the level's by SPRU757 table 7, the same handler's text for the next
//!   chip\].
//! - `ILRn` gives a source its output (bit 0: FIQ), its sensitivity (bit 1: level) and its priority (bits 6:2), 0 the
//!   highest; among equals the higher number is served first \[C:doc: SPRU671 table 76; the order by SPRU757
//!   table 14\].
//! - An output goes active with the first unmasked request routed to it, and the handler works out which source it is:
//!   that number stays in `SIR_IRQ_CODE` or `SIR_FIQ_CODE` until software writes `NEW_IRQ_AGR` or `NEW_FIQ_AGR` 1 to
//!   `CONTROL_REG`, which drops the output, clears the number and lets the next request out \[C:doc: SPRU671
//!   table 75\]. Masking the source meanwhile does not drop it \[C:doc: SPRU757 table 8\].
//! - `ISR` sets the bits of edge sources and reads 0 \[C:doc: SPRU671 table 77\].
//!
//! The model drives no net: the node reads the two outputs ([`Intc::out`]) after each access and each line it drives,
//! so level 2's IRQ reaches level 1 in the same access.
//!
//! The source numbers are taken at once, the outputs in the same access: the handler's three cycles to an output and
//! ten to a number \[C:doc: SPRU757 §2.1.4\] are not counted. The lines are given here active high; the chip's are
//! active low.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};

/// Level 1's base \[C:doc: SPRU671 §13\].
pub const L1_BASE: u32 = 0xFFFE_CB00;
/// Level 2's base \[C:doc: SPRU671 §13\].
pub const L2_BASE: u32 = 0xFFFE_0000;
/// A handler's window.
pub const SIZE: u32 = 0x100;
/// The sources a handler has.
pub const SOURCES: usize = 32;

/// `ITR`: the requests.
pub const ITR: u32 = 0x00;
/// `MIR`: a one masks its source.
pub const MIR: u32 = 0x04;
/// `SIR_IRQ_CODE`: the number of the source whose IRQ is out.
pub const SIR_IRQ: u32 = 0x10;
/// `SIR_FIQ_CODE`: the number of the source whose FIQ is out.
pub const SIR_FIQ: u32 = 0x14;
/// `CONTROL_REG`: the agreements to the next IRQ (bit 0) and the next FIQ (bit 1).
pub const CONTROL: u32 = 0x18;
/// `ILR0`; `ILRn` follows at 4 bytes a source.
pub const ILR0: u32 = 0x1C;
/// `ISR`: software's requests.
pub const ISR: u32 = 0x9C;

/// `ILRn` bit 0: the source goes to FIQ.
const ILR_FIQ: u8 = 1 << 0;
/// `ILRn` bit 1: the source is a level.
const ILR_LEVEL: u8 = 1 << 1;
/// `ILRn`'s bits.
const ILR_BITS: u32 = 0x7F;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf, one copy a handler.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("intc", STATE_VERSION);

/// The IRQ, an output's index.
pub const IRQ: usize = 0;
/// The FIQ.
pub const FIQ: usize = 1;
const OUTPUTS: usize = 2;

/// One handler.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "i->")]
pub struct Intc {
    /// The sources' lines: 1 = active.
    #[state]
    pub line: u32,
    /// The edge sources' requests.
    #[state]
    pub edge: u32,
    /// `MIR`.
    #[state]
    pub mir: u32,
    /// `ILR0` to `ILR31`.
    #[state]
    pub ilr: [u8; SOURCES],
    /// Whether each output is active.
    #[state]
    active: [bool; OUTPUTS],
    /// The source each active output is for.
    #[state]
    pub source: [u8; OUTPUTS],
    /// Requests let out, an output each.
    #[state]
    pub n_out: [u64; OUTPUTS],
}

impl Default for Intc {
    fn default() -> Self {
        Intc::new()
    }
}

impl Intc {
    /// A handler at its reset, every line idle.
    #[must_use]
    pub const fn new() -> Intc {
        Intc {
            line: 0,
            edge: 0,
            mir: u32::MAX,
            ilr: [0; SOURCES],
            active: [false; OUTPUTS],
            source: [0; OUTPUTS],
            n_out: [0; OUTPUTS],
        }
    }

    /// Whether output `o` ([`IRQ`] or [`FIQ`]) is active.
    #[must_use]
    pub const fn out(&self, o: usize) -> bool {
        self.active[o % OUTPUTS]
    }

    /// The level sources, a bit each.
    fn levels(&self) -> u32 {
        self.ilr
            .iter()
            .enumerate()
            .filter(|(_, r)| **r & ILR_LEVEL != 0)
            .fold(0, |m, (n, _)| m | 1 << n)
    }

    /// `ITR`.
    #[must_use]
    pub fn itr(&self) -> u32 {
        let levels = self.levels();
        (self.line & levels) | (self.edge & !levels)
    }

    /// The source output `o` takes next: the unmasked request routed to it with the lowest priority number, the higher
    /// source of two equals.
    fn next(&self, o: usize) -> Option<u8> {
        let mut open = self.itr() & !self.mir;
        let mut best: Option<(u8, u8)> = None;
        while open != 0 {
            let n = open.trailing_zeros() as u8;
            open &= open - 1;
            let r = self.ilr[usize::from(n)];
            if usize::from(r & ILR_FIQ) == o && best.is_none_or(|(p, _)| r >> 2 <= p) {
                best = Some((r >> 2, n));
            }
        }
        best.map(|(_, n)| n)
    }

    /// Each idle output takes its next request, if there is one.
    fn serve(&mut self) {
        for o in 0..OUTPUTS {
            if self.active[o] {
                continue;
            }
            if let Some(n) = self.next(o) {
                self.active[o] = true;
                self.source[o] = n;
                self.n_out[o] = self.n_out[o].wrapping_add(1);
            }
        }
    }

    /// Source `n`'s line goes active, or idle. The edge is the line's going active \[C:doc: a falling edge of the
    /// chip's active-low line\]. A source past the last is ignored.
    pub fn drive(&mut self, n: u32, active: bool) {
        let Some(bit) = 1u32.checked_shl(n) else { return };
        if active {
            self.edge |= bit & !self.line & !self.levels();
            self.line |= bit;
        } else {
            self.line &= !bit;
        }
        self.serve();
    }

    /// An edge on source `n` whose line does not stay active.
    pub fn pulse(&mut self, n: u32) {
        self.drive(n, true);
        self.drive(n, false);
    }

    /// Whether source `n` is masked: its line then moves neither output.
    #[must_use]
    pub const fn masks(&self, n: u32) -> bool {
        n < u32::BITS && self.mir >> n & 1 != 0
    }

    /// Whether an unmasked source requests: what wakes a stopped MPU \[C:doc: SPRU757 §2.1.7\].
    #[must_use]
    pub fn wakes(&self) -> bool {
        self.itr() & !self.mir != 0
    }

    fn itr_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(self.itr(), a)
    }

    fn itr_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.edge &= lanes::merge(u32::MAX, a, v);
        self.serve();
    }

    fn mir_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(self.mir, a)
    }

    fn mir_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.mir = lanes::merge(self.mir, a, v);
        self.serve();
    }

    /// The register at `off`'s output: `SIR_FIQ_CODE`'s is the FIQ.
    const fn output(off: u32) -> usize {
        (off & !3 == SIR_FIQ) as usize
    }

    /// `SIR_IRQ_CODE` and `SIR_FIQ_CODE`: a read takes an edge source's request.
    fn sir_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let o = Self::output(a.off);
        let n = self.source[o];
        if self.active[o] && self.ilr[usize::from(n)] & ILR_LEVEL == 0 {
            self.edge &= !(1 << n);
        }
        lanes::read(u32::from(n), a)
    }

    fn control_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        0
    }

    fn control_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let v = lanes::merge(0, a, v);
        for o in 0..OUTPUTS {
            if v >> o & 1 != 0 && self.active[o] {
                self.active[o] = false;
                self.source[o] = 0;
            }
        }
        self.serve();
    }

    /// The source whose `ILRn` is at `off`.
    const fn ilr_at(off: u32) -> usize {
        ((off - ILR0) / 4) as usize % SOURCES
    }

    fn ilr_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(u32::from(self.ilr[Self::ilr_at(a.off)]), a)
    }

    fn ilr_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let r = &mut self.ilr[Self::ilr_at(a.off)];
        *r = (lanes::merge(u32::from(*r), a, v) & ILR_BITS) as u8;
        self.serve();
    }

    fn isr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        0
    }

    fn isr_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.edge |= lanes::merge(0, a, v) & !self.levels();
        self.serve();
    }
}

regs! {
    /// A handler's registers but `ILR1` to `ILR31`, which follow `ILR0`.
    pub const REGS: RegTable<Intc> = "OMAP1 interrupt handler" {
        0x00 ITR          L1 off rw(Intc::itr_rd, Intc::itr_wr);
        0x04 MIR          L1 off rw(Intc::mir_rd, Intc::mir_wr);
        0x10 SIR_IRQ_CODE L1 off r(Intc::sir_rd);
        0x14 SIR_FIQ_CODE L1 off r(Intc::sir_rd);
        0x18 CONTROL_REG  L1 off rw(Intc::control_rd, Intc::control_wr);
        0x1C ILR0         L1 off rw(Intc::ilr_rd, Intc::ilr_wr);
        0x9C ISR          L1 off rw(Intc::isr_rd, Intc::isr_wr);
    }
}

impl Device for Intc {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.intc`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.intc",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        if (ILR0..ISR).contains(&a.off) {
            return self.ilr_rd(a, fx);
        }
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        if (ILR0..ISR).contains(&a.off) {
            return self.ilr_wr(a, fx, v);
        }
        REGS.write(self, a, v, fx);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        let v = match off & !3 {
            ITR => self.itr(),
            MIR => self.mir,
            r @ (SIR_IRQ | SIR_FIQ) => u32::from(self.source[Self::output(r)]),
            r if (ILR0..ISR).contains(&r) => u32::from(self.ilr[Self::ilr_at(r)]),
            _ => 0,
        };
        Some(lanes::peek(v, off, w))
    }

    /// Every source masked, an edge, to IRQ, at priority 0; no request, both outputs idle. The lines are the sources'.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        *self = Intc {
            line: self.line,
            n_out: self.n_out,
            ..Intc::new()
        };
    }
}
