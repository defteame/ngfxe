// SPDX-License-Identifier: MPL-2.0

//! LEAD3MMI at `0x06002000`: the Lead3 DSP's memory interface as the MCU configures it, seven 16-bit slots named in
//! Nokia's block map \[C\]: `+0x00` "dummy", `MMI_CR` `+0x02`, `MMI_BSR` `+0x04`, `MMI_ACR0..3` `+0x06..+0x0C`. ESIM's
//! model asserts on any access to `+0x00`, so it is a declared hole here.
//!
//! The firmware writes one burst in `hw_conf_start_dsp`, before the DSP boot window is filled and DSPMIF is armed, and
//! never reads the block \[C\]: `MMI_CR ← 0`, `MMI_ACR0 ← 2`, `MMI_ACR1 ← 2`, `MMI_ACR2 ← 0`, `MMI_ACR3 ← 0`. So every
//! register is a latch. `MMI_BSR`, a status register by its name, reads 0 (an idle DSP bus) and refuses writes (ESIM's
//! access class \[S\]; no build touches it).
//!
//! What it does to the machine: in HLE mode nothing the MCU can see (the DSP is answered at its mailbox); in LLE mode
//! the latches are shared with the DSP (below).
//!
//! # The DSP's side (LLE mode)
//!
//! [`Lead3Mmi::with_lle`] adds the DSP's side ([`crate::lle`]): ports `0x1000`–`0x1006` through [`DSP_REGS`] on the
//! MCU's latches, its state in [`LLE_SECTION`].
//!
//! The DSP's use \[C: runs of the 04.08 and 03.10 boots\]: RH-20's `init` writes `MMI_ACR1` once (04.08 `0x01E92F`),
//! right after its PLL lock; RM-37's boot does not touch the block. In reached code `MMI_CR` is written once and
//! `MMI_BSR` read once, neither before `main`'s first idle. `MMI_BSR` reads 0 to the DSP too \[S: an idle bus; the boot
//! does not poll it\].
//!
//! The names are the Lead 3 megacell's memory interface's (US 6,658,578 §13 \[R\]): a control register, and the access
//! control of four 4 MB regions by program address bits 23–22 (internal RAM and small banks, big banks, the NOR, the
//! boot window's alias): fast or slow device, aborts, pipelining, timed or handshaked, the access length, a bus-error
//! timeout \[D\]. Which bits are which is \[U\]; the node's DSP views do not read them (the DSP's timing is
//! `ngfxe_node_upp::lle::one_fabric::DspTiming`'s).

use ngfxe_emu_bus::{Device, Fidelity, Rung, Side, regs};
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Width};

use crate::lle::DspCounts;

/// The block's base \[C\].
pub const BASE: u32 = 0x0600_2000;
/// The block's window in bytes \[C\].
pub const SPAN: u32 = 0x0E;
/// Halfword slots.
pub const NREGS: usize = (SPAN >> 1) as usize;

/// `+0x00`, ESIM's "dummy": a declared hole.
pub const DUMMY: u32 = 0x00;
/// `MMI_CR`.
pub const CR: u32 = 0x02;
/// `MMI_BSR`, status, read-only.
pub const BSR: u32 = 0x04;
/// `MMI_ACR0`: access control.
pub const ACR0: u32 = 0x06;
/// `MMI_ACR1`.
pub const ACR1: u32 = 0x08;
/// `MMI_ACR2`.
pub const ACR2: u32 = 0x0A;
/// `MMI_ACR3`.
pub const ACR3: u32 = 0x0C;

/// The section's version.
pub const STATE_VERSION: u32 = 1;

/// The block's section leaf (`upp.lead3mmi` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3mmi", STATE_VERSION);
/// The DSP side's section leaf (LLE mode only).
pub const LLE_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3mmi", "lle", crate::lle::LLE_STATE_VERSION);

/// LEAD3MMI's DSP side (LLE mode): the DSP's accesses per slot; section [`LLE_SECTION`].
pub type Lead3MmiLle = DspCounts<NREGS>;

/// LEAD3MMI: every register latch and the write counters.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, Default, PartialEq, Eq)]
#[schema(prefix = "m->")]
pub struct Lead3Mmi {
    /// The latched value of every slot, indexed `off >> 1`.
    #[state]
    pub reg: [u16; NREGS],
    /// Writes per slot; survives a reset (a model count, not the silicon's).
    #[state]
    pub n_wr: [u64; NREGS],
    /// The DSP's side, LLE mode only: wiring here; its state is [`LLE_SECTION`].
    #[skip(wiring)]
    pub lle: Option<LlePart<Lead3MmiLle>>,
}

impl Lead3Mmi {
    /// A new block: every latch and counter zero.
    #[must_use]
    pub const fn new() -> Lead3Mmi {
        Lead3Mmi {
            reg: [0; NREGS],
            n_wr: [0; NREGS],
            lle: None,
        }
    }

    /// The block as LLE mode builds it, with its DSP side for a node whose DSP agent is bus master `dsp`.
    #[must_use]
    pub fn with_lle(dsp: MasterId) -> Lead3Mmi {
        Lead3Mmi {
            lle: ngfxe_emu_core::lle::part(Lead3MmiLle::new(dsp)),
            ..Lead3Mmi::new()
        }
    }

    /// The side `a` comes from: the DSP's only in LLE mode ([`Side::of_part`]).
    fn side(&self, a: &Access) -> Side {
        Side::of_part(a, self.lle.as_deref().map(|l| l.dsp))
    }

    /// The DSP's read of a latch: the shared value, counted on the DSP's side.
    fn dsp_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let i = (a.off >> 1) as usize;
        if let Some(l) = self.lle.as_deref_mut() {
            l.count_read(i);
        }
        u32::from(self.reg[i])
    }

    /// The DSP's write of a latch: into the shared value, counted on the DSP's side.
    fn dsp_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let i = (a.off >> 1) as usize;
        if let Some(l) = self.lle.as_deref_mut() {
            l.count_write(i);
        }
        self.reg[i] = v as u16;
    }

    /// The DSP's read of `MMI_BSR`: 0, as the MCU's \[S\].
    fn dsp_rd_bsr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        if let Some(l) = self.lle.as_deref_mut() {
            l.count_read((BSR >> 1) as usize);
        }
        0
    }

    /// A latch's read: the register at the access's offset.
    fn rd_latch(&mut self, a: &Access, _: &mut Effects) -> u32 {
        u32::from(self.reg[(a.off >> 1) as usize])
    }

    /// A latch's write: into the register at the access's offset, counted.
    fn wr_latch(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let i = (a.off >> 1) as usize;
        self.reg[i] = v as u16;
        self.n_wr[i] += 1;
    }

    /// `MMI_BSR`, the DSP-side bus status, as the MCU reads it: 0, an idle bus \[S\].
    fn rd_bsr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        0
    }

    /// The block's report: one line. HLE mode's ends "no DSP executes" (its DSP is answered at the mailbox; the line
    /// is pinned in `tests/hle_pins.rs`); LLE mode runs the DSP's own code and leaves that out.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let w: u64 = self.n_wr.iter().fold(0u64, |a, &n| a.wrapping_add(n));
        let hle = if self.lle.is_none() { "; no DSP executes" } else { "" };
        writeln!(
            f,
            "lead3mmi  CR=0x{:04X} ACR0..3=0x{:04X} 0x{:04X} 0x{:04X} 0x{:04X}  writes={}  (DSP-side configuration{hle})",
            self.reg[(CR >> 1) as usize],
            self.reg[(ACR0 >> 1) as usize],
            self.reg[(ACR1 >> 1) as usize],
            self.reg[(ACR2 >> 1) as usize],
            self.reg[(ACR3 >> 1) as usize],
            w
        )
    }
}

regs! {
    /// The MCU's table. `legal_mask` is the union of what both builds write. `MMI_CR` and `ACR2`/`ACR3` are only ever
    /// written 0, which a mask cannot say (0 means no contract), so they carry none.
    pub const REGS: RegTable<Lead3Mmi> = "LEAD3MMI" {
        0x00 reserved;
        0x02 MMI_CR   L1 off         rw(Lead3Mmi::rd_latch, Lead3Mmi::wr_latch);
        0x04 MMI_BSR  L0 off         r(Lead3Mmi::rd_bsr);
        0x06 MMI_ACR0 L1 warn(0x0002) rw(Lead3Mmi::rd_latch, Lead3Mmi::wr_latch);
        0x08 MMI_ACR1 L1 warn(0x0002) rw(Lead3Mmi::rd_latch, Lead3Mmi::wr_latch);
        0x0A MMI_ACR2 L1 off         rw(Lead3Mmi::rd_latch, Lead3Mmi::wr_latch);
        0x0C MMI_ACR3 L1 off         rw(Lead3Mmi::rd_latch, Lead3Mmi::wr_latch);
    }
}

regs! {
    /// The DSP's rows (LLE mode): the same latches, counted on the DSP's side; no contract.
    pub const DSP_REGS: RegTable<Lead3Mmi> = "LEAD3MMI/dsp" {
        0x00 reserved;
        0x02 MMI_CR   L1 off rw(Lead3Mmi::dsp_rd, Lead3Mmi::dsp_wr);
        0x04 MMI_BSR  L0 off r(Lead3Mmi::dsp_rd_bsr);
        0x06 MMI_ACR0 L1 off rw(Lead3Mmi::dsp_rd, Lead3Mmi::dsp_wr);
        0x08 MMI_ACR1 L1 off rw(Lead3Mmi::dsp_rd, Lead3Mmi::dsp_wr);
        0x0A MMI_ACR2 L1 off rw(Lead3Mmi::dsp_rd, Lead3Mmi::dsp_wr);
        0x0C MMI_ACR3 L1 off rw(Lead3Mmi::dsp_rd, Lead3Mmi::dsp_wr);
    }
}

impl Device for Lead3Mmi {
    const FIDELITY: Fidelity = Fidelity {
        device: "LEAD3MMI",
        rung: Rung::L1,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        if self.side(a) == Side::Dsp {
            return DSP_REGS.read(self, a, fx);
        }
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        if self.side(a) == Side::Dsp {
            DSP_REGS.write(self, a, value, fx);
            return;
        }
        REGS.write(self, a, value, fx);
    }

    /// The latch; `MMI_BSR` and anything past the block read 0.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        if off == BSR || (off >> 1) as usize >= NREGS {
            return Some(0);
        }
        Some(u32::from(self.reg[(off >> 1) as usize]))
    }

    /// Every latch to 0 (ESIM's value too \[S\]); the counters survive.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reg = [0; NREGS];
    }
}
