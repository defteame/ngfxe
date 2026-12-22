// SPDX-License-Identifier: MPL-2.0

//! DSPMIF at `0x0600B000`: the MCU's side of the DSP's memory interface, four 16-bit registers named in Nokia's block
//! map \[C\]: `+0x00 DSP_UPPIdR`, `+0x02 DSP_DMIfCtrlR1`, `+0x04 DSP_DMIfCtrlR2`, `+0x06 DSP_DMIfCtrlR3`.
//!
//! The firmware's use \[C: 04.08; 06.34 and 03.10 the same\]:
//! - `DSP_UPPIdR`, read-only: the die's id (the silicon descriptor's `asic_id`), read by the id readers and `hw_mdi`'s
//!   family gate.
//! - `DSP_DMIfCtrlR1 ← 0x0AA9`: the DSP's start, written once per start, last in `hw_conf_start_dsp`, never read. That
//!   it starts the DSP is \[D\]; which bits do it is \[U\].
//! - `DSP_DMIfCtrlR2` bits 2..8 give banks 2..8 to the DSP (set) or the MCU (clear). The rest is written once at the
//!   start (0x50FC on a v3 UPP; 0x18FC on v2.2, or 0x187C where a build keeps bank 7) \[C\]; bits 9..15 are \[U\].
//! - `DSP_DMIfCtrlR3`: never touched.
//!
//! The model is latches with the firmware's values as L1c contracts; it counts starts and bank hand-overs. In HLE mode
//! a [`DspMifHook`] tells the DSP model of every control write (the DSPMIF-hook back door), reaching the mixer
//! (`tone_stop`) and the network clock (`air_fn`). The control registers reset to 0 \[S\].
//!
//! # The DSP's side (LLE mode)
//!
//! [`DspMif::with_lle`] adds the DSP's side ([`crate::lle`]): ports `0x5800`–`0x5803` through [`DSP_REGS`], its state
//! in [`LLE_SECTION`].
//!
//! - `DSP_DMIfCtrlR1` is one latch for both masters. The DSP writes it twice in reached code on 04.08 and nothing reads
//!   it \[C\], so its write rule is unobservable: [`R1Rule`], the plain store by default \[S\] or ESIM's paired-bit
//!   rule \[R: commentary\].
//! - The start \[C: the write; D: that it releases the DSP\] releases the DSP's hold: in place of the hook, the block
//!   drives the DSP's nets ([`DspNets`]). A start while the DSP runs is counted and changes nothing \[S: the release is
//!   a level; no build does it\]; another MCU value holds nothing \[U: whether it stops the DSP\]; the DSP's own `R1`
//!   writes never hold it \[S\]. `hw_conf_start_dsp`'s stop stub is the same start with the stub in the boot window.
//! - `DSP_DMIfCtrlR2`: the DSP reads and writes it too (a read-modify-write in RH-20's `init`, 04.08
//!   `0x01E933`/`0x01E93F` \[C\]; not on RM-37's boot). Hand-overs are counted per side, never enforced.
//! - `DSP_DMIfCtrlR3` is the DSP's: its reset handler writes it four times \[C\]; its meaning is \[U\].
//! - `DSP_UPPIdR` gives the DSP the die's id too (one read, in `main`'s initialisation \[C\]) \[S: one register\].
//!
//! A peer holding the DSP again (the CTSI's `+0x04` strobe, written before the download) is \[U\] and not wired.
//!
//! TIKU's revision, a DSP held by its interface's `DMIFCR2` hold bits, is in [`tiku`]; WD2's, the same bits read from
//! the MCU's writes alone, in [`wd2`].

pub mod tiku;
pub mod wd2;

use ngfxe_emu_bus::{Device, Fidelity, Rung, Side, regs};
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Width};
use ngfxe_emu_state::Wire;

/// The block's base \[C\].
pub const BASE: u32 = 0x0600_B000;
/// The block's window in bytes \[C\].
pub const SPAN: u32 = 0x08;
/// Halfword slots.
pub const NREGS: usize = (SPAN >> 1) as usize;

// The registers' offsets and the start value, defined in `ngfxe-mdi`, where the DSP models read them too.
pub use ngfxe_mdi::dspmif::{CTRL1, CTRL2, CTRL3, START, UPPID};

/// `DSP_DMIfCtrlR2`'s first bank bit: bank n is bit n \[C\].
pub const BANK_FIRST: u32 = 2;
/// Its last bank bit.
pub const BANK_LAST: u32 = 8;
/// Its bank bits.
pub const BANK_MASK: u16 = 0x01FC;

/// The section's version.
pub const STATE_VERSION: u32 = 1;

/// The block's section leaf (`upp.dspmif` on the UPP node; a second copy adds its instance, `tiku.dspmif.adsp`).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("dspmif", STATE_VERSION);
/// The DSP side's section leaf (LLE mode only).
pub const LLE_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("dspmif", "lle", crate::lle::LLE_STATE_VERSION);

/// `DSP_DMIfCtrlR1`'s write rule for a write that does not start the DSP.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum R1Rule {
    /// The plain store: the latch takes the value \[S\].
    #[default]
    Plain,
    /// ESIM's paired-bit rule \[R\]: bits `2n` and `2n + 1` are a pair. A 1 written to one sets it and clears its
    /// partner. A pair written `00` is kept; one written `11` is kept and counted (the rule does not say).
    PairedBits,
}

impl R1Rule {
    /// `was` after a write of `v` under this rule, and whether a pair was written `11`.
    #[must_use]
    pub const fn apply(self, was: u16, v: u16) -> (u16, bool) {
        match self {
            R1Rule::Plain => (v, false),
            R1Rule::PairedBits => {
                let mut out = was;
                let mut both = false;
                let mut n = 0;
                while n < 8 {
                    let lo = 1u16 << (2 * n);
                    let hi = lo << 1;
                    match (v & lo != 0, v & hi != 0) {
                        (true, false) => out = (out | lo) & !hi,
                        (false, true) => out = (out | hi) & !lo,
                        (true, true) => both = true,
                        (false, false) => {}
                    }
                    n += 1;
                }
                (out, both)
            }
        }
    }
}

impl Wire<u8> for R1Rule {
    fn to_wire(&self) -> u8 {
        match self {
            R1Rule::Plain => 0,
            R1Rule::PairedBits => 1,
        }
    }
    fn from_wire(w: u8) -> Option<Self> {
        match w {
            0 => Some(R1Rule::Plain),
            1 => Some(R1Rule::PairedBits),
            _ => None,
        }
    }
}

/// How LLE mode builds the DSP side.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DspMifLleConfig {
    /// The DSP agent's bus master (the node's master table).
    pub dsp: MasterId,
    /// `DSP_DMIfCtrlR1`'s write rule.
    pub r1_rule: R1Rule,
}

/// The DSP's control nets as DSPMIF drives them in LLE mode; the node's agent 1 samples them.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DspNets {
    /// The hold (`GateReasons::HOLD`): asserted from power-on and by every UPP reset until the MCU's start.
    pub hold: bool,
    /// Reset pulses so far, one per UPP reset: a hardware reset of the core (`ResetKind::PowerOn`), which fetches its
    /// vector from the boot window when it next runs. Power-on is not counted.
    pub resets: u64,
}

/// DSPMIF's DSP side (LLE mode): the nets, `R1`'s rule and the DSP's accesses; section [`LLE_SECTION`].
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DspMifLle {
    /// The DSP agent's bus master (wiring).
    #[skip(wiring)]
    pub dsp: MasterId,
    /// `DSP_DMIfCtrlR1`'s write rule.
    #[fact("DSP_DMIfCtrlR1's write rule")]
    #[wire(u8)]
    pub r1_rule: R1Rule,
    /// The hold net.
    #[state]
    pub hold: bool,
    /// Reset pulses (UPP resets and peers' re-holds).
    #[state]
    pub resets: u64,
    /// Starts that released the DSP.
    #[state]
    pub releases: u64,
    /// Starts while the DSP ran (no edge).
    #[state]
    pub starts_running: u64,
    /// MCU writes of `R1` with another value (latched, holding nothing).
    #[state]
    pub r1_other: u64,
    /// DSP writes of `R1` that wrote a pair `11` under the paired-bit rule.
    #[state]
    pub r1_both: u64,
    /// Holds by a peer: 0, since none is wired; the section's layout keeps the count.
    #[state]
    pub reholds: u64,
    /// The DSP's reads, per slot.
    #[state]
    pub n_rd: [u64; NREGS],
    /// The DSP's writes, per slot.
    #[state]
    pub n_wr: [u64; NREGS],
    /// Bank hand-overs the DSP's `R2` writes made to the DSP, per bank bit.
    #[state]
    pub dsp_to_dsp: u64,
    /// Likewise, to the MCU.
    #[state]
    pub dsp_to_mcu: u64,
}

impl DspMifLle {
    /// The DSP side at power-on: held.
    #[must_use]
    pub const fn new(cfg: &DspMifLleConfig) -> DspMifLle {
        DspMifLle {
            dsp: cfg.dsp,
            r1_rule: cfg.r1_rule,
            hold: true,
            resets: 0,
            releases: 0,
            starts_running: 0,
            r1_other: 0,
            r1_both: 0,
            reholds: 0,
            n_rd: [0; NREGS],
            n_wr: [0; NREGS],
            dsp_to_dsp: 0,
            dsp_to_mcu: 0,
        }
    }
}

/// The DSP model's hook on `DMIfCtrlR1..R3` in HLE mode: called for every control write inside the register callback,
/// after the latch took the value and before the access drains. `size` is always 2; `now` is in node ticks.
pub trait DspMifHook {
    /// A write of `val` at `off` (`CTRL1`, `CTRL2` or `CTRL3`).
    fn dspmif_write(&mut self, off: u32, val: u32, size: u8, now: u64, fx: &mut Effects);
}

/// Nobody listens.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NoHook;

impl DspMifHook for NoHook {
    fn dspmif_write(&mut self, _: u32, _: u32, _: u8, _: u64, _: &mut Effects) {}
}

/// How the machine builds the block.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DspMifConfig {
    /// What `DSP_UPPIdR` answers: the die's id (the silicon descriptor's `asic_id`, 0 when the block is blank).
    pub asic_id: u16,
}

/// DSPMIF.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "m->")]
pub struct DspMif {
    /// The die's id: a build fact.
    #[fact("the UPP's id")]
    pub asic_id: u16,
    /// The latches, indexed `off >> 1`; `[0]` unused (the id).
    #[state]
    pub reg: [u16; NREGS],
    /// `DMIfCtrlR1` took the start since the last reset.
    #[state]
    pub started: bool,
    /// Starts; survives a reset.
    #[state]
    pub n_starts: u64,
    /// Bank hand-overs to the DSP, per bank bit.
    #[state]
    pub n_to_dsp: u64,
    /// Bank hand-overs to the MCU, per bank bit.
    #[state]
    pub n_to_mcu: u64,
    /// `DSP_UPPIdR` reads.
    #[state]
    pub n_id_reads: u64,
    /// Writes per slot.
    #[state]
    pub n_wr: [u64; NREGS],
    /// The hook call the last write owes, made by [`DspMif::write_with`].
    #[skip(transient)]
    told: Option<(u32, u32)>,
    /// The DSP's side, LLE mode only: wiring here, since its presence is the mode; its state is [`LLE_SECTION`].
    #[skip(wiring)]
    pub lle: Option<LlePart<DspMifLle>>,
}

impl DspMif {
    /// A new block, as HLE mode builds it.
    #[must_use]
    pub const fn new(cfg: &DspMifConfig) -> DspMif {
        DspMif {
            asic_id: cfg.asic_id,
            reg: [0; NREGS],
            started: false,
            n_starts: 0,
            n_to_dsp: 0,
            n_to_mcu: 0,
            n_id_reads: 0,
            n_wr: [0; NREGS],
            told: None,
            lle: None,
        }
    }

    /// The block as LLE mode builds it, with its DSP side.
    #[must_use]
    pub fn with_lle(cfg: &DspMifConfig, lle: &DspMifLleConfig) -> DspMif {
        let mut m = DspMif::new(cfg);
        m.lle = ngfxe_emu_core::lle::part(DspMifLle::new(lle));
        m
    }

    /// The DSP's nets (LLE mode); `None` in HLE mode, where the DSPMIF hook stands for them.
    #[must_use]
    pub fn dsp_nets(&self) -> Option<DspNets> {
        self.lle.as_deref().map(|l| DspNets {
            hold: l.hold,
            resets: l.resets,
        })
    }

    /// The side `a` comes from: the DSP's only in LLE mode ([`Side::of_part`]).
    fn side(&self, a: &Access) -> Side {
        Side::of_part(a, self.lle.as_deref().map(|l| l.dsp))
    }

    /// The node tick of the access.
    fn now(&self, a: &Access) -> u64 {
        crate::clock::ticks(a.time)
    }

    fn rd_uppid(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_id_reads += 1;
        u32::from(self.asic_id)
    }

    fn rd_ctrl1(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.reg[(CTRL1 >> 1) as usize])
    }

    /// The start: the latch takes any value; the start value starts the DSP (its model is told either way).
    fn wr_ctrl1(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[(CTRL1 >> 1) as usize] = v as u16;
        self.n_wr[(CTRL1 >> 1) as usize] += 1;
        if v as u16 == START {
            self.started = true;
            self.n_starts += 1;
        }
        self.told = Some((CTRL1, v));
    }

    fn rd_ctrl2(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.reg[(CTRL2 >> 1) as usize])
    }

    /// The banks' owners: a bank bit that goes up hands the bank to the DSP, one that goes down to the MCU.
    fn wr_ctrl2(&mut self, _: &Access, _: &mut Effects, v: u32) {
        let was = self.reg[(CTRL2 >> 1) as usize];
        let now = v as u16;
        let up = now & !was & BANK_MASK;
        let down = was & !now & BANK_MASK;
        for b in BANK_FIRST..=BANK_LAST {
            if up & (1 << b) != 0 {
                self.n_to_dsp += 1;
            }
            if down & (1 << b) != 0 {
                self.n_to_mcu += 1;
            }
        }
        self.reg[(CTRL2 >> 1) as usize] = now;
        self.n_wr[(CTRL2 >> 1) as usize] += 1;
        self.told = Some((CTRL2, v));
    }

    fn rd_ctrl3(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.reg[(CTRL3 >> 1) as usize])
    }

    fn wr_ctrl3(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[(CTRL3 >> 1) as usize] = v as u16;
        self.n_wr[(CTRL3 >> 1) as usize] += 1;
        self.told = Some((CTRL3, v));
    }

    /// A write with the DSP model's hook wired (the machine's path). A control write's handler leaves one hook call
    /// owed, made here inside the access before it drains, with nothing between the handler and the call.
    ///
    /// In LLE mode the DSP's writes go through [`DSP_REGS`] and the MCU's through [`REGS`], `R1`'s value then set by
    /// the rule both masters share. The hook is never called: the start drives the DSP's nets instead.
    pub fn write_with<H: DspMifHook + ?Sized>(&mut self, a: &Access, value: u32, fx: &mut Effects, hook: &mut H) {
        if self.lle.is_some() {
            if self.side(a) == Side::Dsp {
                DSP_REGS.write(self, a, value, fx);
                return;
            }
            let was = self.reg[(CTRL1 >> 1) as usize];
            self.told = None;
            REGS.write(self, a, value, fx);
            if let Some((off, val)) = self.told.take() {
                if off == CTRL1 {
                    self.r1_rule(was, val as u16);
                }
                self.mcu_control(off, val);
            }
            return;
        }
        self.told = None;
        REGS.write(self, a, value, fx);
        if let Some((off, val)) = self.told.take() {
            let now = self.now(a);
            hook.dspmif_write(off, val, 2, now, fx);
        }
    }

    /// LLE mode: an MCU control write after the latch took it. The start releases the DSP's hold.
    fn mcu_control(&mut self, off: u32, val: u32) {
        let Some(l) = self.lle.as_deref_mut() else {
            return;
        };
        if off != CTRL1 {
            return;
        }
        if val as u16 != START {
            l.r1_other += 1;
        } else if l.hold {
            l.hold = false;
            l.releases += 1;
        } else {
            l.starts_running += 1;
        }
    }

    // --- the DSP's rows (LLE mode) -------------------------------------------------------------------------------

    fn lle_mut(&mut self) -> Option<&mut DspMifLle> {
        self.lle.as_deref_mut()
    }

    fn count_dsp(&mut self, off: u32, write: bool) {
        if let Some(l) = self.lle_mut() {
            let i = (off >> 1) as usize;
            if write {
                l.n_wr[i] += 1;
            } else {
                l.n_rd[i] += 1;
            }
        }
    }

    fn dsp_rd_uppid(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.count_dsp(UPPID, false);
        u32::from(self.asic_id)
    }

    fn dsp_rd_ctrl1(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.count_dsp(CTRL1, false);
        u32::from(self.reg[(CTRL1 >> 1) as usize])
    }

    /// `R1` after a write of `v` over `was`, by the slot's rule (LLE mode): the latch, and a pair written `11` counted.
    fn r1_rule(&mut self, was: u16, v: u16) {
        let rule = self.lle.as_deref().map_or(R1Rule::Plain, |l| l.r1_rule);
        let (now, both) = rule.apply(was, v);
        self.reg[(CTRL1 >> 1) as usize] = now;
        if both && let Some(l) = self.lle_mut() {
            l.r1_both += 1;
        }
    }

    /// The DSP's own `R1` write: the rule's store; it never holds or releases the DSP \[S\].
    fn dsp_wr_ctrl1(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.count_dsp(CTRL1, true);
        let was = self.reg[(CTRL1 >> 1) as usize];
        self.r1_rule(was, v as u16);
    }

    fn dsp_rd_ctrl2(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.count_dsp(CTRL2, false);
        u32::from(self.reg[(CTRL2 >> 1) as usize])
    }

    /// The DSP's `R2` write: the banks' owners, hand-overs counted on the DSP's side.
    fn dsp_wr_ctrl2(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.count_dsp(CTRL2, true);
        let was = self.reg[(CTRL2 >> 1) as usize];
        let now = v as u16;
        let up = (now & !was & BANK_MASK).count_ones();
        let down = (was & !now & BANK_MASK).count_ones();
        self.reg[(CTRL2 >> 1) as usize] = now;
        if let Some(l) = self.lle_mut() {
            l.dsp_to_dsp += u64::from(up);
            l.dsp_to_mcu += u64::from(down);
        }
    }

    fn dsp_rd_ctrl3(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.count_dsp(CTRL3, false);
        u32::from(self.reg[(CTRL3 >> 1) as usize])
    }

    fn dsp_wr_ctrl3(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.count_dsp(CTRL3, true);
        self.reg[(CTRL3 >> 1) as usize] = v as u16;
    }

    /// The DSP side's report line (LLE mode); nothing in HLE mode.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report_lle(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let Some(l) = self.lle.as_deref() else {
            return Ok(());
        };
        writeln!(
            f,
            "dspmif.dsp  DSP {}, {} release(s), {} reset pulse(s) ({} by a peer), {} start(s) while it ran, {} other MCU \
             R1 write(s); the DSP's reads id {} R1 {} R2 {} R3 {}, writes R1 {} (rule {:?}) R2 {} R3 {}; its bank \
             hand-overs: to itself {}, to the MCU {}",
            if l.hold { "held" } else { "released" },
            l.releases,
            l.resets,
            l.reholds,
            l.starts_running,
            l.r1_other,
            l.n_rd[0],
            l.n_rd[1],
            l.n_rd[2],
            l.n_rd[3],
            l.n_wr[1],
            l.r1_rule,
            l.n_wr[2],
            l.n_wr[3],
            l.dsp_to_dsp,
            l.dsp_to_mcu
        )
    }

    /// The DSP has been started since the UPP last reset.
    #[must_use]
    pub const fn started(&self) -> bool {
        self.started
    }

    /// `DSP_DMIfCtrlR2` as last written.
    #[must_use]
    pub const fn ctrl2(&self) -> u16 {
        self.reg[(CTRL2 >> 1) as usize]
    }

    /// Bank `bank` (2..8) is the DSP's; false outside 2..8.
    #[must_use]
    pub const fn dsp_owns(&self, bank: u32) -> bool {
        if bank < BANK_FIRST || bank > BANK_LAST {
            return false;
        }
        (self.reg[(CTRL2 >> 1) as usize] >> bank) & 1 != 0
    }

    /// The bank bits of `DSP_DMIfCtrlR2` (bit `n` set: bank `n` is the DSP's).
    #[must_use]
    pub const fn banks(&self) -> u16 {
        self.reg[(CTRL2 >> 1) as usize] & BANK_MASK
    }

    /// The block's report: one line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let c2 = self.reg[(CTRL2 >> 1) as usize];
        write!(
            f,
            "dspmif    id 0x{:04X} (read {})  DSP {}, {} start(s)  DMIfCtrlR1=0x{:04X} DMIfCtrlR2=0x{:04X}: banks the \
             DSP holds",
            self.asic_id,
            self.n_id_reads,
            if self.started { "started" } else { "held" },
            self.n_starts,
            self.reg[(CTRL1 >> 1) as usize],
            c2
        )?;
        let mut n = 0u32;
        for b in BANK_FIRST..=BANK_LAST {
            if (c2 >> b) & 1 != 0 {
                write!(f, " {b}")?;
                n += 1;
            }
        }
        write!(
            f,
            "{}; hand-overs to the DSP {}, to the MCU {}",
            if n != 0 { "" } else { " none" },
            self.n_to_dsp,
            self.n_to_mcu
        )?;
        let w3 = self.n_wr[(CTRL3 >> 1) as usize];
        if w3 != 0 {
            write!(
                f,
                "  DMIfCtrlR3=0x{:04X} written {} time(s) -- no build does",
                self.reg[(CTRL3 >> 1) as usize],
                w3
            )?;
        }
        writeln!(f)
    }
}

regs! {
    /// The MCU's table. Its contracts are what the builds write: 0x0AA9 to `DMIfCtrlR1`; to `DMIfCtrlR2` both UPP
    /// generations' start values (0x50FC; 0x18FC or 0x187C) and the bank bits. Nothing writes `DMIfCtrlR3`, which a
    /// mask cannot say.
    pub const REGS: RegTable<DspMif> = "DSPMIF" {
        0x00 DSP_UPPIdR     L1 off           r(DspMif::rd_uppid);
        0x02 DSP_DMIfCtrlR1 L1 warn(0x0AA9)  rw(DspMif::rd_ctrl1, DspMif::wr_ctrl1);
        0x04 DSP_DMIfCtrlR2 L1 warn(0x59FC)  rw(DspMif::rd_ctrl2, DspMif::wr_ctrl2);
        0x06 DSP_DMIfCtrlR3 L1 off           rw(DspMif::rd_ctrl3, DspMif::wr_ctrl3);
    }
}

regs! {
    /// The DSP's rows (LLE mode) on the MCU's latches, with no contract: the DSP's values are its own.
    pub const DSP_REGS: RegTable<DspMif> = "DSPMIF/dsp" {
        0x00 DSP_UPPIdR     L1 off r(DspMif::dsp_rd_uppid);
        0x02 DSP_DMIfCtrlR1 L1 off rw(DspMif::dsp_rd_ctrl1, DspMif::dsp_wr_ctrl1);
        0x04 DSP_DMIfCtrlR2 L1 off rw(DspMif::dsp_rd_ctrl2, DspMif::dsp_wr_ctrl2);
        0x06 DSP_DMIfCtrlR3 L1 off rw(DspMif::dsp_rd_ctrl3, DspMif::dsp_wr_ctrl3);
    }
}

impl Device for DspMif {
    // The DSP's side (LLE mode) is L1 as far as the firmware shows it: which bits of R1 start the DSP is [U], and
    // nothing reads R1.
    const FIDELITY: Fidelity = Fidelity {
        device: "DSPMIF",
        rung: Rung::L1,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        if self.side(a) == Side::Dsp {
            return DSP_REGS.read(self, a, fx);
        }
        REGS.read(self, a, fx)
    }

    /// A write with nobody listening ([`NoHook`]).
    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.write_with(a, value, fx, &mut NoHook);
    }

    /// The id, or the latch; 0 past the block.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        if (off >> 1) as usize >= NREGS {
            return Some(0);
        }
        if off == UPPID {
            return Some(u32::from(self.asic_id));
        }
        Some(u32::from(self.reg[(off >> 1) as usize]))
    }

    /// The latches to 0 \[S\]; the DSP held until the MCU starts it again; the id stays. In LLE mode the hold is
    /// asserted and the DSP's reset pulsed.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reg = [0; NREGS];
        self.started = false;
        if let Some(l) = self.lle.as_deref_mut() {
            l.hold = true;
            l.resets += 1;
        }
    }
}
