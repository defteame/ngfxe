// SPDX-License-Identifier: MPL-2.0

//! STI at `0x0600D000`: the window the reset routine polls on its way to CTSIARR ([`crate::reset_latch`]), and the
//! DSP's trace registers.
//!
//! The window (0x016 bytes) is store-and-return, counted. The model drives bit 8 of `+0x0000`, and a write never forges
//! it \[D\]. Bit 8 reads set by default and is a board fact of the section; what it means is unknown.
//!
//! # The DSP's side (LLE mode)
//!
//! [`Sti::with_lle`] adds the DSP's side ([`crate::lle`]): ports `0x6800`–`0x680A` through [`DSP_STI_REGS`], with
//! Nokia's names from ESIM's list \[C: name and offset, block `STI`\], its state in [`LLE_SECTION`]. Both masters
//! share one store; `STICR0`'s bit 8 is the model's for either. The DSP's writes of `STIDOAR` and `STIDODR` feed the
//! trace decoder ([`trace`]); its first [`STI_PRINTED`] closings print on stderr, the rest are counted. The list's
//! read-only registers (`STIURXDRR`, `STIUSRR`, `STIRxDLLR`) refuse the DSP's writes.
//!
//! TIKU's STI, 13 halfwords with its own section, is in [`tiku`].

pub mod tiku;
pub mod trace;

use core::fmt;

use ngfxe_emu_bus::{Contract, Device, Fidelity, RegSpec, RegTable, Rung, Side, Slot, regs};
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Stream, Width};
use ngfxe_emu_state::Visit;

use self::trace::{Closed, StiDecoder};

/// STI's base \[C\] (the firmware's access-control table; the poll site's literal).
pub const STI_BASE: u32 = 0x0600_D000;
/// STI's window \[C\].
pub const STI_SIZE: u32 = 0x16;
/// Halfword slots, `+0x00..+0x14`.
pub const STI_NREGS: u32 = STI_SIZE / 2;
/// The polled register, offset 0 \[C\].
pub const STI_STATUS: u32 = 0x0000;
/// A bit position, not a meaning: the firmware waits for bit 8 to read 1 \[C\].
pub const STI_BIT8: u16 = 0x0100;

/// The DSP side's section leaf (LLE mode only).
pub const LLE_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("sti", "lle", crate::lle::LLE_STATE_VERSION);
/// The trace decoder's closings printed as lines; the rest are counted.
pub const STI_PRINTED: u64 = 16;
/// `STIDOAR`'s offset: the trace's address.
pub const STIDOAR: u32 = 0x000A;
/// `STIDODR`'s offset: the trace's data.
pub const STIDODR: u32 = 0x000C;

/// The status word a read of `+0x0000` returns: the stored word with bit 8 the model's.
#[must_use]
pub(crate) const fn status_of(stored: u16, bit8: bool) -> u16 {
    (stored & !STI_BIT8) | if bit8 { STI_BIT8 } else { 0 }
}

/// The STI window. On the UPP its state saves in `upp.resetpath` ([`crate::resetpath`]), interleaved with the reset
/// latch's.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Sti {
    /// Store-and-return backing for the window.
    pub store: [u16; STI_NREGS as usize],
    /// What bit 8 of STI+0x0000 reads (a board fact; set by default).
    pub bit8: bool,
    /// Reads of STI+0x0000 (the poll).
    pub n_sti_reads: u64,
    /// Reads of every other STI offset.
    pub n_sti_reads_other: u64,
    /// STI writes.
    pub n_sti_writes: u64,
    /// The DSP's side, LLE mode only: wiring here; its state is [`LLE_SECTION`].
    pub lle: Option<LlePart<StiLle>>,
}

/// STI's DSP side (LLE mode).
#[derive(Clone, PartialEq, Eq, Debug, Hash, Visit)]
pub struct StiLle {
    /// The DSP agent's bus master (the node's master table).
    #[skip(wiring)]
    pub dsp: MasterId,
    /// The DSP's reads, per slot.
    #[state]
    pub n_rd: [u64; STI_NREGS as usize],
    /// The DSP's writes, per slot.
    #[state]
    pub n_wr: [u64; STI_NREGS as usize],
    /// The DSP's writes a read-only register refused.
    #[state]
    pub refused: u64,
    /// The trace decoder.
    #[state]
    pub dec: StiDecoder,
    /// Closings printed so far.
    #[state]
    pub printed: u64,
}

impl StiLle {
    /// The DSP side, untouched.
    #[must_use]
    pub const fn new(dsp: MasterId) -> StiLle {
        StiLle {
            dsp,
            n_rd: [0; STI_NREGS as usize],
            n_wr: [0; STI_NREGS as usize],
            refused: 0,
            dec: StiDecoder::new(),
            printed: 0,
        }
    }

    /// A closing's line, while fewer than [`STI_PRINTED`] have been printed.
    fn say(&mut self, c: Option<Closed>, fx: &mut Effects) {
        let Some(c) = c else { return };
        if self.printed >= STI_PRINTED {
            return;
        }
        self.printed += 1;
        match c {
            Closed::Message(m) => fx.print(Stream::Stderr, format_args!("STI  dsp trace {m}")),
            Closed::Empty { addr } => fx.print(
                Stream::Stderr,
                format_args!("STI  dsp trace 0x{addr:04X}: an address with no word (malformed)"),
            ),
            Closed::Orphan { word } => fx.print(
                Stream::Stderr,
                format_args!("STI  dsp trace: a word 0x{word:04X} with no address (malformed)"),
            ),
        }
    }
}

impl Default for Sti {
    fn default() -> Self {
        Sti::new()
    }
}

const fn storage(off: u16, name: &'static str) -> Slot<Sti> {
    Slot::Reg(RegSpec {
        off,
        name,
        rung: Rung::L0,
        contract: Contract::Off,
        read: Some(Sti::sti_rd_other),
        write: Some(Sti::sti_wr_other),
        legal_mask: 0,
    })
}

const STI_SLOTS: [Slot<Sti>; STI_NREGS as usize] = [
    Slot::Reg(RegSpec {
        off: 0x0000,
        name: "STI+0x0000",
        rung: Rung::L1,
        contract: Contract::Off,
        read: Some(Sti::sti_status_rd),
        write: Some(Sti::sti_status_wr),
        legal_mask: 0,
    }),
    storage(0x0002, "STI+0x0002"),
    storage(0x0004, "STI+0x0004"),
    storage(0x0006, "STI+0x0006"),
    storage(0x0008, "STI+0x0008"),
    storage(0x000A, "STI+0x000A"),
    storage(0x000C, "STI+0x000C"),
    storage(0x000E, "STI+0x000E"),
    storage(0x0010, "STI+0x0010"),
    storage(0x0012, "STI+0x0012"),
    storage(0x0014, "STI+0x0014"),
];

/// The MCU's register table, its slots named by offset.
pub const STI_REGS: RegTable<Sti> = RegTable::new("sti", &STI_SLOTS);

impl Sti {
    /// A new window: empty, bit 8 set.
    #[must_use]
    pub const fn new() -> Sti {
        Sti {
            store: [0; STI_NREGS as usize],
            bit8: true,
            n_sti_reads: 0,
            n_sti_reads_other: 0,
            n_sti_writes: 0,
            lle: None,
        }
    }

    /// The window as LLE mode builds it, with the DSP's side for a node whose DSP agent is bus master `dsp`.
    #[must_use]
    pub fn with_lle(dsp: MasterId) -> Sti {
        Sti {
            lle: ngfxe_emu_core::lle::part(StiLle::new(dsp)),
            ..Sti::new()
        }
    }

    /// The side `a` comes from: the DSP's only in LLE mode ([`Side::of_part`]).
    fn side(&self, a: &Access) -> Side {
        Side::of_part(a, self.lle.as_deref().map(|l| l.dsp))
    }

    /// Closes the DSP's open trace message (the end of a run; LLE mode), printing it as a closing is.
    pub fn flush_trace(&mut self, fx: &mut Effects) {
        if let Some(l) = self.lle.as_deref_mut() {
            let c = l.dec.flush();
            l.say(c, fx);
        }
    }

    /// The DSP's trace decoder (LLE mode).
    #[must_use]
    pub fn decoder(&self) -> Option<&StiDecoder> {
        self.lle.as_deref().map(|l| &l.dec)
    }

    // --- the DSP's rows (LLE mode) ------------------------------------------------------------------------------

    fn dsp_count(&mut self, off: u32, write: bool) {
        if let Some(l) = self.lle.as_deref_mut() {
            let i = (off >> 1) as usize;
            if write {
                l.n_wr[i] += 1;
            } else {
                l.n_rd[i] += 1;
            }
        }
    }

    /// `STICR0` read by the DSP: the status the MCU reads ([`Sti::status`], bit 8 the model's), counted on the DSP's
    /// side.
    fn dsp_rd_status(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.dsp_count(a.off, false);
        u32::from(self.status())
    }

    /// A latch read by the DSP.
    fn dsp_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.dsp_count(a.off, false);
        u32::from(self.store[(a.off >> 1) as usize])
    }

    /// A latch written by the DSP; `STIDOAR` and `STIDODR` feed the decoder.
    fn dsp_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.dsp_count(a.off, true);
        self.store[(a.off >> 1) as usize] = v as u16;
        if let Some(l) = self.lle.as_deref_mut() {
            let c = match a.off {
                STIDOAR => l.dec.address(v as u16),
                STIDODR => l.dec.data(v as u16),
                _ => None,
            };
            l.say(c, fx);
        }
    }

    /// A read-only register written by the DSP: refused, counted.
    fn dsp_wr_ro(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.dsp_count(a.off, true);
        if let Some(l) = self.lle.as_deref_mut() {
            l.refused += 1;
        }
        fx.count_ro_write();
        let _ = v;
    }

    /// The DSP's side's report line (LLE mode); nothing in HLE mode.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report_lle(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let Some(l) = self.lle.as_deref() else {
            return Ok(());
        };
        let d = &l.dec;
        writeln!(
            f,
            "sti.dsp    the DSP's reads {}, writes {} (refused {}); its trace: {} well-formed message(s) ({} truncated), \
             {} empty, {} orphan word(s){}",
            l.n_rd.iter().sum::<u64>(),
            l.n_wr.iter().sum::<u64>(),
            l.refused,
            d.well_formed,
            d.truncated,
            d.empty,
            d.orphans,
            if d.open { ", one open" } else { "" }
        )
    }

    /// Sets what bit 8 reads (a board fact; the poll ends either way).
    pub fn set_bit8(&mut self, set: bool) {
        self.bit8 = set;
    }

    /// STI+0x0000 as a read returns it: the stored word with bit 8 the model's.
    #[must_use]
    pub const fn status(&self) -> u16 {
        status_of(self.store[0], self.bit8)
    }

    /// The window and its counts to zero; bit 8 kept.
    pub fn reset_state(&mut self) {
        self.store = [0; STI_NREGS as usize];
        self.n_sti_reads = 0;
        self.n_sti_reads_other = 0;
        self.n_sti_writes = 0;
    }

    fn sti_status_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_sti_reads = self.n_sti_reads.wrapping_add(1);
        u32::from(self.status())
    }

    fn sti_status_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.n_sti_writes = self.n_sti_writes.wrapping_add(1);
        self.store[0] = v as u16;
    }

    fn sti_rd_other(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.n_sti_reads_other = self.n_sti_reads_other.wrapping_add(1);
        u32::from(self.store[(a.off >> 1) as usize])
    }

    fn sti_wr_other(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.n_sti_writes = self.n_sti_writes.wrapping_add(1);
        self.store[(a.off >> 1) as usize] = v as u16;
    }
}

regs! {
    /// STI's DSP rows (LLE mode): ESIM's names over the MCU's store; the list's read-only registers refuse a write; no
    /// contract.
    pub const DSP_STI_REGS: RegTable<Sti> = "sti/dsp" {
        0x0000 STICR0    L1 off rw(Sti::dsp_rd_status, Sti::dsp_wr);
        0x0002 STITER0   L0 off rw(Sti::dsp_rd, Sti::dsp_wr);
        0x0004 STITER1   L0 off rw(Sti::dsp_rd, Sti::dsp_wr);
        0x0006 STIDBWR   L0 off rw(Sti::dsp_rd, Sti::dsp_wr);
        0x0008 STIRBSR   L0 off rw(Sti::dsp_rd, Sti::dsp_wr);
        0x000A STIDOAR   L0 off rw(Sti::dsp_rd, Sti::dsp_wr);
        0x000C STIDODR   L0 off rw(Sti::dsp_rd, Sti::dsp_wr);
        0x000E STIURXDRR L0 off rw(Sti::dsp_rd, Sti::dsp_wr_ro);
        0x0010 STIUSRR   L0 off rw(Sti::dsp_rd, Sti::dsp_wr_ro);
        0x0012 STIRxDLLR L0 off rw(Sti::dsp_rd, Sti::dsp_wr_ro);
        0x0014 STIIOTSR  L0 off rw(Sti::dsp_rd, Sti::dsp_wr);
    }
}

/// STI's DSP side's fidelity, its known-limitations row (`ngfxe-ip-upp::sti.dsp`): the trace decoder frames messages
/// by an \[S\] rule ([`trace`]), as the DSP's trace routines are not read.
pub const STI_DSP_FIDELITY: Fidelity = Fidelity {
    device: "sti.dsp",
    rung: Rung::L0,
    target: Rung::L1,
};

impl Device for Sti {
    // Nothing here needs timing. The DSP's side (LLE mode) declares its own, STI_DSP_FIDELITY.
    const FIDELITY: Fidelity = Fidelity {
        device: "sti",
        rung: Rung::L1,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        if self.side(a) == Side::Dsp {
            return DSP_STI_REGS.read(self, a, fx);
        }
        STI_REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        if self.side(a) == Side::Dsp {
            DSP_STI_REGS.write(self, a, v, fx);
            return;
        }
        STI_REGS.write(self, a, v, fx);
    }

    /// Side-effect free (the poll count does not move), 0 outside the window or at an odd offset.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        if off >= STI_SIZE || off & 1 != 0 {
            return Some(0);
        }
        Some(u32::from(if off == STI_STATUS {
            self.status()
        } else {
            self.store[(off >> 1) as usize]
        }))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
