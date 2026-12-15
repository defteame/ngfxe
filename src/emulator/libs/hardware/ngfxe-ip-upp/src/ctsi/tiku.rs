// SPDX-License-Identifier: MPL-2.0

//! TIKU's revision of the block, [`TikuCtsi`]: the UPP's CTSI with two more MCU interrupt banks, the masks of a second
//! DSP and the registers past the UPP's window. It is the 2G body of TI's TIKU die (the Nokia 6230) as Nokia's register
//! tool lists it, device "TikuEdge v1.1" \[C\]. The TIKU node places it at `0x0C348000` (the A-DSP's bridge window; the
//! tool lists the C-DSP's, `0x0C308000`).
//!
//! At and below `+0x124` every register has the UPP block map's name at the UPP's offset, except `+0x0F0` (the UPP's
//! `CTSIPSFTCWCR`; on TIKU an unused row, the register being `CTSIPSFTCCWVR` at `+0x152`) and `+0x110` (reserved on the
//! UPP, an unused row on TIKU). Past the UPP's window ([`super::SIZE`], `0x12E`) TIKU has 52 more up to [`SIZE`]
//! (`0x18E`), among them banks 8 and 9 of the MCU and the C-DSP, the A-DSP's nine mask pairs, and `CTSIIIDR8` and
//! `CTSIIIDR9`: 167 registers in all ([`REGS_TIKU`]).
//!
//! [`TikuCtsi`] holds the UPP's block whole with a part beside it, so the UPP's block has no field, branch or byte for
//! TIKU: its code and layout stay the 6220's, on the hot path above all. That block answers every register HLE mode's
//! [`REGS`] decodes. [`TikuPart`] holds TIKU's additions in its own section, beside the held block's `upp.ctsi`: the
//! MCU's banks 8 and 9 with the seven's semantics, the two DSPs' nine mask pairs, which the node reads for each DSP's
//! requests, and every other register as a store. nIRQ follows TIKU's own sources ([`IRQ_BITS_TIKU`]).
//!
//! In LLE mode a TIKU node attaches the held block's DSP half ([`Ctsi::attach_timing_half`], the C-DSP its master) for
//! its TDMA timing engine alone. The engine's rows go to its accessors (`TikuCtsi::timing_rd`), and its compares raise
//! their sources in the held block's banks, as on the UPP \[S: TIKU's banks one to seven are the UPP's\]. 05.50's C-DSP
//! waits for `CTSIFTC` to count before its report \[C:fw, C:run: `0x8061CA`–`0x8061DF`\]. Without the half these rows
//! are stores. The half's own masks stay at reset (all masked) and [`Ctsi::dsp_requests`] reads all zero; no TIKU code
//! reads either (its known-limitations row, `ngfxe-node-tiku::ctsi-dsp-half`). So a DSP's write to a pending register
//! clears every bit it names, where the UPP's leaves the sources that are the MCU's alone ([`super::dsp`]): that rule
//! needs the DSP's own masks and a record of what it has unmasked. The quarter bit counts the UPP's `CTSIPSFTCWCR`
//! (`+0x0F0`) from its reset, 12 system clocks \[S\]. The tool's `CTSIPSFTCCWVR` (`+0x152`) stays a store, since no
//! TIKU code is seen to write it; a write that changes it prints a line.
//!
//! Taken \[S\] until the evidence named:
//! - `CTSIIIDR8` is read-only, as the tool marks it (its other rows' access codes match the UPP's use); a write of bank
//!   8's acknowledgement in the image's interrupt dispatcher would refute it.
//! - Banks 8 and 9 are IRQ banks and FIQ stays banks 1 and 2 (the UPP's split, the banks appended); the image's
//!   interrupt table's rows for their bits, and where TIKU's FIQ controller takes CTSI's cascade, would confirm it.
//! - The block's own units (the MCU timer, the call timer, the registered event) raise in their UPP places; the
//!   interrupt table's names for those bits would confirm it.
//! - The stores' reset values ([`TikuPart::reset`]); a read of the part after reset would confirm them.

use core::fmt;

use ngfxe_emu_bus::{Slot, regs};
use ngfxe_emu_core::{Access, Effects};
use ngfxe_emu_state::Visit;

use super::{Call, Ctsi, CtsiConfig, CtsiPorts, GROUPS, InvalidClock, REGS};

/// TIKU's window \[C\].
pub const SIZE: u32 = 0x18E;
/// Halfword slots in TIKU's window.
pub const NREGS: u32 = SIZE / 2;
/// The MCU's interrupt banks on TIKU \[C\].
pub const BANKS: usize = 9;
/// The banks past the UPP's seven: 8 and 9 (indices 7 and 8).
pub const EXTRA: usize = BANKS - GROUPS;
/// `CTSIIIDR8`: bank 8's pending word, read-only as the tool marks it \[S\].
pub const IIDR8: u32 = 0x0126;
/// `CTSIIIDR9`: bank 9's pending word, write-1-to-clear.
pub const IIDR9: u32 = 0x0128;

/// The bits of the seven shared banks that carry an MCU interrupt source on TIKU: every bit of banks 3 to 7
/// (`CTSIIIDR3` … `CTSIIIDR7`), where the UPP's bank 4 has nine sources and its banks 6 and 7 fourteen \[C:fw: 05.50's
/// interrupt-id table at `0x732418` gives each id from `0x400` its (bit, bank): ids `0x406`–`0x415` bank 3's bits 15 to
/// 0, `0x416`–`0x425` bank 4's, `0x426`–`0x435` bank 5's, `0x436`–`0x445` bank 6's, `0x446`–`0x455` bank 7's; the
/// A-DSP's mail lines are among them, `0x41B` bank 4 bit 10 and `0x419` bit 12\]. The FIQ banks 1 and 2 carry none, the
/// UPP's split \[S\].
pub const IRQ_BITS_TIKU: [u16; GROUPS] = [0x0000, 0x0000, 0xFFFF, 0xFFFF, 0xFFFF, 0xFFFF, 0xFFFF];

/// The MCU's mask pairs of banks 8 and 9 (indices 7 and 8), past the UPP's seven banks' registers.
const MCU_EXTRA: u32 = 0x0154;
/// The C-DSP's banks 8 and 9's mask pairs.
const CDSP_EXTRA: u32 = 0x015C;
/// The C-DSP's banks 1 to 7's mask pairs (the UPP's DSP masks' place).
const CDSP_FIRST: u32 = 0x0052;
/// The A-DSP's nine mask pairs.
const ADSP_FIRST: u32 = 0x0164;

/// `CTSIMCUIMSR<b+1>` for bank `b` (0..9): the UPP's seven, then `+0x154` and `+0x158`.
#[must_use]
pub const fn imsr(bank: u32) -> u32 {
    if bank < GROUPS as u32 {
        super::imsr(bank)
    } else {
        MCU_EXTRA + 4 * (bank - GROUPS as u32)
    }
}

/// `CTSIMCUIMCR<b+1>` for bank `b` (0..9): the mask-CLEAR beside its set.
#[must_use]
pub const fn imcr(bank: u32) -> u32 {
    imsr(bank) + 2
}

/// `CTSIIIDR<b+1>` for bank `b` (0..9); `0xFFFF_FFFF` past the ninth.
#[must_use]
pub const fn iidr_off(bank: u32) -> u32 {
    match bank {
        7 => IIDR8,
        8 => IIDR9,
        b => super::iidr_off(b),
    }
}

/// `CTSIDSPIMSR<b+1>`, the C-DSP's mask-SET for bank `b` (0..9): the UPP's DSP masks' place, then `+0x15C`.
#[must_use]
pub const fn cdsp_imsr(bank: u32) -> u32 {
    if bank < GROUPS as u32 {
        CDSP_FIRST + 4 * bank
    } else {
        CDSP_EXTRA + 4 * (bank - GROUPS as u32)
    }
}

/// `CTSIADSPIMSR<b+1>`, the A-DSP's mask-SET for bank `b` (0..9).
#[must_use]
pub const fn adsp_imsr(bank: u32) -> u32 {
    ADSP_FIRST + 4 * bank
}

/// Whose masks a pair of TIKU's table names.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum MaskOwner {
    /// The MCU's banks 8 and 9.
    Mcu,
    /// The C-DSP's nine.
    CDsp,
    /// The A-DSP's nine.
    ADsp,
}

/// The mask that TIKU's own pair register at `off` names: whose it is ([`MaskOwner`]), its bank (0..9) and whether
/// `off` is the set half. `None` elsewhere, the UPP's seven MCU banks included ([`REGS`]'s).
#[must_use]
pub const fn mask_at(off: u32) -> Option<(MaskOwner, usize, bool)> {
    if off & 1 != 0 {
        return None;
    }
    let (owner, first, banks) = match off {
        0x0052..=0x006C => (MaskOwner::CDsp, CDSP_FIRST, 0),
        0x0154..=0x015A => (MaskOwner::Mcu, MCU_EXTRA, GROUPS as u32),
        0x015C..=0x0162 => (MaskOwner::CDsp, CDSP_EXTRA, GROUPS as u32),
        0x0164..=0x0186 => (MaskOwner::ADsp, ADSP_FIRST, 0),
        _ => return None,
    };
    let k = off - first;
    Some((owner, (banks + k / 4) as usize, k.is_multiple_of(4)))
}

/// TIKU's part of the block: the MCU's banks 8 and 9, the two DSPs' masks and TIKU's other registers (section
/// [`SECTION`]).
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub struct TikuPart {
    /// `CTSIMCUIMSR/IMCR8` and `9`: the masks of banks 8 and 9, 1 = masked.
    #[state]
    pub mask: [u16; EXTRA],
    /// `CTSIIIDR8` and `9`: 1 = pending.
    #[state]
    pub pending: [u16; EXTRA],
    /// Every bit a mask-clear write of banks 8 and 9 has named (the source audit, as the seven banks' `ever_unmasked`).
    #[state]
    pub ever_mask_cleared: [u16; EXTRA],
    /// Every bit raised in banks 8 and 9 (the source audit).
    #[state]
    pub ever_raised: [u16; EXTRA],
    /// `CTSIDSPIMSR/IMCR1` … `9`: the C-DSP's masks, 1 = masked.
    #[state]
    pub cdsp_mask: [u16; BANKS],
    /// `CTSIADSPIMSR/IMCR1` … `9`: the A-DSP's masks, 1 = masked.
    #[state]
    pub adsp_mask: [u16; BANKS],
    /// Every other register of TIKU's table, by halfword slot: what was written, or the reset value.
    #[state]
    pub store: [u16; NREGS as usize],
    /// Writes of the stored registers.
    #[state]
    pub n_store_writes: u64,
    /// `CTSIIIDR9` writes (bank 9's acknowledgements).
    #[state]
    pub n_acks: u64,
}

/// The `ctsi.tiku` section's version.
pub const STATE_VERSION: u32 = 1;
/// The part's section: `tiku` under the CTSI's leaf (`tiku.ctsi.tiku` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("ctsi", "tiku", STATE_VERSION);

impl Default for TikuPart {
    fn default() -> Self {
        TikuPart::new()
    }
}

impl TikuPart {
    /// The part at its reset.
    #[must_use]
    pub fn new() -> TikuPart {
        let mut t = TikuPart {
            mask: [0; EXTRA],
            pending: [0; EXTRA],
            ever_mask_cleared: [0; EXTRA],
            ever_raised: [0; EXTRA],
            cdsp_mask: [0; BANKS],
            adsp_mask: [0; BANKS],
            store: [0; NREGS as usize],
            n_store_writes: 0,
            n_acks: 0,
        };
        t.reset();
        t
    }

    /// The reset: every mask set (all masked, as the UPP's banks and its DSP's \[D\]), nothing pending, the audit and
    /// the counters cleared. Each store takes the UPP block map's value for the same name, or 0 for TIKU's own rows and
    /// `+0x0F0` \[S\].
    pub fn reset(&mut self) {
        self.mask = [0xFFFF; EXTRA];
        self.pending = [0; EXTRA];
        self.ever_mask_cleared = [0; EXTRA];
        self.ever_raised = [0; EXTRA];
        self.cdsp_mask = [0xFFFF; BANKS];
        self.adsp_mask = [0xFFFF; BANKS];
        for (k, s) in self.store.iter_mut().enumerate() {
            *s = reset_value(2 * k as u32);
        }
        self.n_store_writes = 0;
        self.n_acks = 0;
    }

    /// The mask word a pair names.
    fn mask_word(&mut self, owner: MaskOwner, bank: usize) -> Option<&mut u16> {
        match owner {
            MaskOwner::Mcu => self.mask.get_mut(bank.wrapping_sub(GROUPS)),
            MaskOwner::CDsp => self.cdsp_mask.get_mut(bank),
            MaskOwner::ADsp => self.adsp_mask.get_mut(bank),
        }
    }

    /// Whether banks 8 and 9 hold a live IRQ request: pending and unmasked (every bit an IRQ source \[S\]).
    #[must_use]
    fn irq_live(&self) -> bool {
        (0..EXTRA).any(|k| self.pending[k] & !self.mask[k] != 0)
    }

    /// A side-effect-free read of a register this part answers (its masks, the pending words of banks 8 and 9, its
    /// stores); `None` for the registers [`REGS`] decodes and anything outside TIKU's window.
    #[must_use]
    pub fn peek(&self, off: u32) -> Option<u32> {
        if off >= SIZE || off & 1 != 0 || matches!(REGS.slot(off), Some(Slot::Reg(_))) {
            return None;
        }
        if let Some((owner, bank, set)) = mask_at(off) {
            let m = match owner {
                MaskOwner::Mcu => self.mask[bank - GROUPS],
                MaskOwner::CDsp => self.cdsp_mask[bank],
                MaskOwner::ADsp => self.adsp_mask[bank],
            };
            return Some(u32::from(if set { m } else { !m }));
        }
        match off {
            IIDR8 => Some(u32::from(self.pending[0])),
            IIDR9 => Some(u32::from(self.pending[1])),
            _ => matches!(REGS_TIKU.slot(off), Some(Slot::Reg(_))).then(|| u32::from(self.store[(off >> 1) as usize])),
        }
    }
}

/// A store's reset value ([`TikuPart::reset`]), from the UPP's LLE-mode rows; `+0x0F0` differs between the two.
fn reset_value(off: u32) -> u16 {
    if off == 0x00F0 {
        return 0;
    }
    super::dsp::row_at(off).and_then(|r| r.reset).unwrap_or(0)
}

/// A raise or lower by (bank, bit) of a line the block lacks: a bank past its ninth or a bit past 15.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct NoSuchLine {
    /// The bank asked, from 0.
    pub bank: u32,
    /// The bit asked.
    pub bit: u32,
}

impl fmt::Display for NoSuchLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[ctsi] raise of bank {} bit {}, which the block lacks",
            self.bank + 1,
            self.bit
        )
    }
}

impl core::error::Error for NoSuchLine {}

/// The CTSI on TIKU's die: the UPP's block and TIKU's part beside it. The held block serves what the two share (the
/// timer, the due, the first seven banks, FIQ) and is saved as the UPP's; the part holds what the revision changes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TikuCtsi {
    /// The UPP's block. A TIKU node attaches its DSP half in LLE mode only, for the timing engine.
    pub ctsi: Ctsi,
    /// TIKU's part, section [`SECTION`].
    pub part: TikuPart,
}

impl TikuCtsi {
    /// The block as a node builds it: [`Ctsi::build`] and TIKU's part at its reset. Its region is [`SIZE`].
    ///
    /// # Errors
    ///
    /// [`InvalidClock`], as [`Ctsi::build`].
    pub fn build(cfg: &CtsiConfig, now: u64) -> Result<TikuCtsi, InvalidClock> {
        Ok(TikuCtsi {
            ctsi: Ctsi::build(cfg, now)?,
            part: TikuPart::new(),
        })
    }

    /// A reset at tick `now`: the held block's and the part's.
    pub fn reset_at(&mut self, now: u64) {
        self.ctsi.reset_at(now);
        self.part.reset();
    }

    /// A register read inside the caller's bracket: the UPP's rows by the held block, TIKU's by [`REGS_TIKU`].
    pub fn read_with<P: CtsiPorts + ?Sized>(&mut self, a: &Access, fx: &mut Effects, ports: &mut P) -> u32 {
        if upp_row(a.off) {
            return self.ctsi.read_with(a, fx, ports);
        }
        let v = REGS_TIKU.read(self, a, fx);
        // deliver the arrivals a timing row's sync found (DSP half attached), as the held block's accesses do
        core::mem::take(&mut self.ctsi.regev).deliver(ports);
        v
    }

    /// A register write inside the caller's bracket: the UPP's rows by the held block; TIKU's by [`REGS_TIKU`], with a
    /// `CTSIIIDR9` acknowledgement sent to `ports` last, as for the seven banks.
    pub fn write_with<P: CtsiPorts + ?Sized>(&mut self, a: &Access, v: u32, fx: &mut Effects, ports: &mut P) {
        if upp_row(a.off) {
            self.ctsi.write_with(a, v, fx, ports);
            return;
        }
        REGS_TIKU.write(self, a, v, fx);
        core::mem::take(&mut self.ctsi.regev).deliver(ports);
        if let Some(Call::Ack { group, bits }) = self.ctsi.call.take() {
            ports.ack(group, bits);
        }
    }

    /// A peek at tick `now`: TIKU's rows by its part, the rest by the held block.
    #[must_use]
    pub fn peek_at(&self, off: u32, now: u64) -> u32 {
        self.part.peek(off).unwrap_or_else(|| self.ctsi.peek_at(off, now))
    }

    /// nIRQ as the CPU would see it: the IRQ depth 0 and an unmasked pending source of the seven banks the two blocks
    /// share, by TIKU's sources ([`IRQ_BITS_TIKU`]), or of banks 8 and 9.
    #[must_use]
    pub fn irq_active(&self) -> bool {
        if self.ctsi.immcvr != 0 {
            return false;
        }
        (super::FIQ_GROUPS..GROUPS).any(|g| self.ctsi.pending_of(g) & !self.ctsi.mask[g] & IRQ_BITS_TIKU[g] != 0)
            || self.part.irq_live()
    }

    /// A raise of the source at (`bank`, `bit`), the form TIKU's interrupt table names its sources in, on any of the
    /// nine banks: its pending bit set, counted and audited as [`Ctsi::raise_source`]'s.
    ///
    /// # Errors
    ///
    /// [`NoSuchLine`] for a bank past the ninth or a bit past 15: dropped and uncounted.
    pub fn raise_at(&mut self, bank: u32, bit: u32) -> Result<(), NoSuchLine> {
        let (pending, raised) = self.line(bank, bit)?;
        *pending |= 1 << bit;
        *raised |= 1 << bit;
        self.ctsi.n_raise = self.ctsi.n_raise.wrapping_add(1);
        Ok(())
    }

    /// A lower of the source at (`bank`, `bit`): the pending bit cleared, counted; a line the block lacks is dropped.
    pub fn lower_at(&mut self, bank: u32, bit: u32) {
        if let Ok((pending, _)) = self.line(bank, bit) {
            *pending &= !(1 << bit);
            self.ctsi.n_lower = self.ctsi.n_lower.wrapping_add(1);
        }
    }

    /// The pending word and the audit word of (`bank`, `bit`).
    fn line(&mut self, bank: u32, bit: u32) -> Result<(&mut u16, &mut u16), NoSuchLine> {
        let none = NoSuchLine { bank, bit };
        if bit > 15 {
            return Err(none);
        }
        let b = bank as usize;
        if b < GROUPS {
            return Ok((&mut self.ctsi.pending[b], &mut self.ctsi.ever_raised[b]));
        }
        let k = b.checked_sub(GROUPS).filter(|&k| k < EXTRA).ok_or(none)?;
        Ok((&mut self.part.pending[k], &mut self.part.ever_raised[k]))
    }

    /// Bank `b`'s pending word as a read of its `CTSIIIDR` returns it (bank 3's with its four level-high software
    /// interrupts), for the nine banks; 0 past the last.
    #[must_use]
    pub fn pending_word(&self, bank: usize) -> u16 {
        if bank < GROUPS {
            return self.ctsi.pending_of(bank);
        }
        self.part.pending.get(bank - GROUPS).copied().unwrap_or(0)
    }

    /// Bank `b`'s mask word (1 = masked), for the nine banks; all masked past the last.
    #[must_use]
    pub fn mask_word(&self, bank: usize) -> u16 {
        if bank < GROUPS {
            return self.ctsi.mask[bank];
        }
        self.part.mask.get(bank - GROUPS).copied().unwrap_or(0xFFFF)
    }

    // --- the table's accessors -------------------------------------------------------------------------------------

    /// A timing-engine register: with the held block's DSP half attached (a TIKU node in LLE mode), the engine through
    /// the held block's accessors, as the UPP's LLE table answers these rows; a store otherwise.
    fn timing_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        if self.ctsi.lle.is_some() {
            self.ctsi.tdma_rd(a, fx)
        } else {
            self.store_rd(a, fx)
        }
    }

    /// A timing-engine register written: the held block's engine where its DSP half is attached, a store otherwise
    /// ([`TikuCtsi::timing_rd`]).
    fn timing_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if self.ctsi.lle.is_some() {
            self.ctsi.tdma_wr(a, fx, v);
        } else {
            self.store_wr(a, fx, v);
        }
    }

    /// `CTSIPSFTCCWVR` (`+0x152`, the tool's name for a quarter bit's prescaler) written: a store, and with the held
    /// block's DSP half attached a line on stderr whenever a write changes it. The engine keeps counting from the UPP's
    /// `CTSIPSFTCWCR` (`+0x0F0`).
    fn prescaler_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        let was = self.part.store.get((a.off >> 1) as usize).copied();
        self.store_wr(a, fx, v);
        if self.ctsi.lle.is_some() && was != Some(v as u16) {
            fx.print(
                ngfxe_emu_core::Stream::Stderr,
                format_args!(
                    "[ctsi] CTSIPSFTCCWVR (+0x152) <- 0x{:04X} by master {}: a quarter bit's prescaler by the tool's \
                     name, kept and not routed to the timing engine, which counts the UPP's reset of 12 system clocks",
                    v as u16, a.master.0
                ),
            );
        }
    }

    /// A row of the held block's DSP half the C-DSP drives (the DSP clock control `CTSIDSPCCSR1/CCCR1/CCSR2/CCCR2`,
    /// the window control `CTSIRTCSR/RTCCR`): with the half attached, the UPP's LLE row on the held block
    /// ([`super::dsp::REGS_LLE`]), so the pairs set and clear one word and the timing engine's windows follow `CTSIRTC`
    /// as on the UPP; a store otherwise \[C:fw: 05.50's C-DSP opens each receive window by setting `CTSIRTC` bit 0 and
    /// reads the clock control back around its sleep\].
    fn half_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        if self.ctsi.lle.is_some() {
            super::dsp::REGS_LLE.read(&mut self.ctsi, a, fx)
        } else {
            self.store_rd(a, fx)
        }
    }

    /// A row of the held block's DSP half written ([`TikuCtsi::half_rd`]).
    fn half_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if self.ctsi.lle.is_some() {
            super::dsp::REGS_LLE.write(&mut self.ctsi, a, v, fx);
        } else {
            self.store_wr(a, fx, v);
        }
    }

    /// The sleep controller's RET and DSPGPTR written: with the half attached, the UPP's LLE row (a DSP's write
    /// counted on its side and the timing engine told of RET, `ctsi::dsp`), else the UPP's row ([`REGS`]).
    fn sleep_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if self.ctsi.lle.is_some() {
            super::dsp::REGS_LLE.write(&mut self.ctsi, a, v, fx);
        } else {
            REGS.write(&mut self.ctsi, a, v, fx);
        }
    }

    /// A row of the UPP's, through [`REGS`] on the held block.
    fn upp_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(&mut self.ctsi, a, fx)
    }

    /// A row of the UPP's, through [`REGS`] on the held block.
    fn upp_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        REGS.write(&mut self.ctsi, a, v, fx);
    }

    fn store_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.part.store.get((a.off >> 1) as usize).map_or(0, |&v| u32::from(v))
    }

    fn store_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let t = &mut self.part;
        if let Some(s) = t.store.get_mut((a.off >> 1) as usize) {
            *s = v as u16;
            t.n_store_writes = t.n_store_writes.wrapping_add(1);
        }
    }

    fn mask_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let Some((owner, bank, set)) = mask_at(a.off) else {
            return 0;
        };
        let m = self.part.mask_word(owner, bank).map(|w| *w);
        m.map_or(0, |m| u32::from(if set { m } else { !m }))
    }

    fn mask_set(&mut self, a: &Access, _: &mut Effects, v: u32) {
        if let Some((owner, bank, _)) = mask_at(a.off)
            && let Some(w) = self.part.mask_word(owner, bank)
        {
            *w |= v as u16;
        }
    }

    fn mask_clr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        if let Some((owner, bank, _)) = mask_at(a.off) {
            let t = &mut self.part;
            if let Some(w) = t.mask_word(owner, bank) {
                *w &= !(v as u16);
            }
            if owner == MaskOwner::Mcu {
                t.ever_mask_cleared[bank - GROUPS] |= v as u16;
            }
        }
    }

    fn iidr_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let bank = if a.off == IIDR8 { GROUPS } else { GROUPS + 1 };
        u32::from(self.pending_word(bank))
    }

    /// `CTSIIIDR9`: write-1-to-clear, and the acknowledgement to the peers, as the seven banks' (bank 8's is
    /// read-only).
    fn iidr_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        let t = &mut self.part;
        t.pending[1] &= !(v as u16);
        t.n_acks = t.n_acks.wrapping_add(1);
        self.ctsi.call = Some(Call::Ack {
            group: GROUPS as u32 + 1,
            bits: v as u16,
        });
    }
}

/// Whether the UPP's block decodes `off`: [`REGS`] has a register there.
fn upp_row(off: u32) -> bool {
    matches!(REGS.slot(off), Some(Slot::Reg(_)))
}

regs! {
    /// TIKU's register table: [`REGS`]'s 45 registers, answered through [`REGS`] on the held block, and TIKU's other
    /// 122 rows by the tool's names (the masks with pair semantics, `CTSIIIDR8` and `9`, the rest stores, the four the
    /// tool marks read-only refusing a write). The UPP block map's 32 holes stay reserved (`+0x72` … `+0xB0`).
    pub const REGS_TIKU: RegTable<TikuCtsi> = "ctsi" {
        0x0000 CTSIARR           L2 off             rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0002 CTSISSSR          L1 off             rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0004 CTSISSCR          L1 off             rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0006 CTSISWDCR         L1 off             rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0008 CTSIMCUIMSR1      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x000A CTSIMCUIMCR1      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x000C CTSIMCUIMSR2      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x000E CTSIMCUIMCR2      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0010 CTSIMCUIMSR3      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0012 CTSIMCUIMCR3      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0014 CTSIMCUIMSR4      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0016 CTSIMCUIMCR4      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0018 CTSIMCUIMSR5      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x001A CTSIMCUIMCR5      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x001C CTSIMCUIMSR6      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x001E CTSIMCUIMCR6      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0020 CTSIMCUIMSR7      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0022 CTSIMCUIMCR7      L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0024 CTSIMCUIMMR       L1 warn(0x001F)    w(TikuCtsi::upp_wr);
        0x0026 CTSIMCUIMMCVR     L1 off             r(TikuCtsi::upp_rd);
        0x0028 CTSIMCUFMMR       L1 warn(0x001F)    w(TikuCtsi::upp_wr);
        0x002A CTSIMCUFMMCVR     L1 off             r(TikuCtsi::upp_rd);
        0x002C CTSISFSSR         L1 off             rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x002E CTSISFSCR         L1 off             rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0030 CTSIMCUCCSR1      L1 off             rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0032 CTSIMCUCCCR1      L1 off             rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0034 CTSIMCUCCSR2      L0 off             rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0036 CTSIMCUCCCR2      L0 off             rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0038 CTSISCCHR         L3 off             r(TikuCtsi::upp_rd);
        0x003A CTSISCCLR         L3 off             r(TikuCtsi::upp_rd);
        0x003C CTSIDSPDMAIRSR1   L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x003E CTSIDSPDMAIRSR2   L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0040 CTSIRETHR         L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::sleep_wr);
        0x0042 CTSIRETLR         L2 warn(0x000F)    rw(TikuCtsi::upp_rd, TikuCtsi::sleep_wr);
        0x0044 CTSIGUBRSR        L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0046 CTSIMUBRSR        L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0048 CTSISCSBFTCR      L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x004A CTSIDSPCCSR1      L0 off             rw(TikuCtsi::half_rd, TikuCtsi::half_wr);
        0x004C CTSIDSPCCCR1      L0 off             rw(TikuCtsi::half_rd, TikuCtsi::half_wr);
        0x004E CTSIDSPCCSR2      L0 off             rw(TikuCtsi::half_rd, TikuCtsi::half_wr);
        0x0050 CTSIDSPCCCR2      L0 off             rw(TikuCtsi::half_rd, TikuCtsi::half_wr);
        0x0052 CTSIDSPIMSR1      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0054 CTSIDSPIMCR1      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0056 CTSIDSPIMSR2      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0058 CTSIDSPIMCR2      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x005A CTSIDSPIMSR3      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x005C CTSIDSPIMCR3      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x005E CTSIDSPIMSR4      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0060 CTSIDSPIMCR4      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0062 CTSIDSPIMSR5      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0064 CTSIDSPIMCR5      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0066 CTSIDSPIMSR6      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0068 CTSIDSPIMCR6      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x006A CTSIDSPIMSR7      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x006C CTSIDSPIMCR7      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x006E CTSIRTCSR         L0 off             rw(TikuCtsi::half_rd, TikuCtsi::half_wr);
        0x0070 CTSIRTCCR         L0 off             rw(TikuCtsi::half_rd, TikuCtsi::half_wr);
        0x0072 reserved;
        0x0074 reserved;
        0x0076 reserved;
        0x0078 reserved;
        0x007A reserved;
        0x007C reserved;
        0x007E reserved;
        0x0080 reserved;
        0x0082 reserved;
        0x0084 reserved;
        0x0086 reserved;
        0x0088 reserved;
        0x008A reserved;
        0x008C reserved;
        0x008E reserved;
        0x0090 reserved;
        0x0092 reserved;
        0x0094 reserved;
        0x0096 reserved;
        0x0098 reserved;
        0x009A reserved;
        0x009C reserved;
        0x009E reserved;
        0x00A0 reserved;
        0x00A2 reserved;
        0x00A4 reserved;
        0x00A6 reserved;
        0x00A8 reserved;
        0x00AA reserved;
        0x00AC reserved;
        0x00AE reserved;
        0x00B0 reserved;
        0x00B2 CTSITTR           L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00B4 CTSITSTR          L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00B6 CTSIRTR           L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00B8 CTSIIIDR1         L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x00BA CTSIIIDR2         L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x00BC CTSIGIOOFFTRA     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00BE CTSIGIOONTRB      L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00C0 CTSIGIOOFFTRB     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00C2 CTSIGPFTCITR0     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00C4 CTSIGPFTCITR1     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00C6 CTSIGPFTCITR2     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00C8 CTSIGPFTCITR3     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00CA CTSIGPFTCITR4     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00CC CTSIGPFTCITR5     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00CE CTSIGPFTCITR6     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00D0 CTSIGPFTCITR7     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00D2 CTSIGPFTCITR8     L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00D4 CTSINMFTCITR      L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00D6 CTSIPABONTR       L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00D8 CTSIPABOFFTR      L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00DA CTSIMFICLKONTXTR  L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00DC CTSIMFICLKOFFTXTR L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00DE CTSIMFICLKONRXTR  L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00E0 CTSIMFICLKOFFRXTR L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00E2 CTSIDSTR          L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x00E4 CTSIFTC           L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00E6 CTSIFTCLR         L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00E8 CTSIFTCITR        L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00EA CTSIFC            L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00EC CTSIFCLR          L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00EE CTSIFCITR         L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00F0 TIKU_NOT_USED1    L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x00F2 CTSISFTCCR        L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00F4 CTSIFTCCR         L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00F6 CTSIFCCR          L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00F8 CTSIHRFTCLR       L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x00FA CTSISETR          L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00FC CTSIGIOONTRA      L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x00FE CTSIDSPGPTR       L1 off             rw(TikuCtsi::upp_rd, TikuCtsi::sleep_wr);
        0x0100 CTSIIIDR3         L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0102 CTSIIIDR4         L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0104 CTSIIIDR5         L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0106 CTSIIIDR6         L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0108 CTSIIIDR7         L2 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x010A CTSIMCUDMAIRSR1   L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x010C CTSIMCUDMAIRSR2   L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x010E CTSICTCWCR        L2 warn(0x3FFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0110 NOT_USED1         L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0112 CTSIMTPCR         L3 off             r(TikuCtsi::upp_rd);
        0x0114 CTSIMTPLR         L3 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x0116 CTSIMTCR          L3 off             r(TikuCtsi::upp_rd);
        0x0118 CTSIMTITR         L3 warn(0xFFFF)    rw(TikuCtsi::upp_rd, TikuCtsi::upp_wr);
        0x011A CTSIMNFITR        L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x011C CTSITASTR         L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x011E CTSIFC2ITR        L0 off             rw(TikuCtsi::timing_rd, TikuCtsi::timing_wr);
        0x0120 CTSIFMCFR         L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0122 CTSISCFMR         L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0124 CTSISCFMTR        L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0126 CTSIIIDR8         L2 off             r(TikuCtsi::iidr_rd);
        0x0128 CTSIIIDR9         L2 warn(0xFFFF)    rw(TikuCtsi::iidr_rd, TikuCtsi::iidr_wr);
        0x012A CTSIADSPDMAIRSR1  L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x012C CTSIADSPDMAIRSR1B L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x012E CTSIADSPDMAIRSR2  L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0130 CTSIADSPDMAIRSR2B L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0132 CTSIDSPDMAIRSR1B  L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0134 CTSIDSPDMAIRSR2B  L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0136 CTSIMCUDMAIRSR1B  L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0138 CTSIMCUDMAIRSR2B  L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x013A CTSIADSPOSTITR1   L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x013C CTSIADSPOSTITR2   L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x013E CTSICDSPOSTITR1   L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0140 CTSICDSPOSTITR2   L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0142 CTSIADSPOSTCR1    L0 off             r(TikuCtsi::store_rd);
        0x0144 CTSIADSPOSTCR2    L0 off             r(TikuCtsi::store_rd);
        0x0146 CTSICDSPOSTCR1    L0 off             r(TikuCtsi::store_rd);
        0x0148 CTSICDSPOSTCR2    L0 off             r(TikuCtsi::store_rd);
        0x014A CTSINMFTCITR2     L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x014C CTSISFTCCLVR      L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x014E CTSISFTCCAVR      L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0150 CTSISFTCCSVR      L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x0152 CTSIPSFTCCWVR     L0 off             rw(TikuCtsi::store_rd, TikuCtsi::prescaler_wr);
        0x0154 CTSIMCUIMSR8      L2 warn(0xFFFF)    rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0156 CTSIMCUIMCR8      L2 warn(0xFFFF)    rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0158 CTSIMCUIMSR9      L2 warn(0xFFFF)    rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x015A CTSIMCUIMCR9      L2 warn(0xFFFF)    rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x015C CTSIDSPIMSR8      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x015E CTSIDSPIMCR8      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0160 CTSIDSPIMSR9      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0162 CTSIDSPIMCR9      L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0164 CTSIADSPIMSR1     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0166 CTSIADSPIMCR1     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0168 CTSIADSPIMSR2     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x016A CTSIADSPIMCR2     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x016C CTSIADSPIMSR3     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x016E CTSIADSPIMCR3     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0170 CTSIADSPIMSR4     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0172 CTSIADSPIMCR4     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0174 CTSIADSPIMSR5     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0176 CTSIADSPIMCR5     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0178 CTSIADSPIMSR6     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x017A CTSIADSPIMCR6     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x017C CTSIADSPIMSR7     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x017E CTSIADSPIMCR7     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0180 CTSIADSPIMSR8     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0182 CTSIADSPIMCR8     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0184 CTSIADSPIMSR9     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_set);
        0x0186 CTSIADSPIMCR9     L1 off             rw(TikuCtsi::mask_rd, TikuCtsi::mask_clr);
        0x0188 CTSIDFTR          L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x018A CTSIRTC2SR        L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
        0x018C CTSIRTC2CR        L0 off             rw(TikuCtsi::store_rd, TikuCtsi::store_wr);
    }
}
