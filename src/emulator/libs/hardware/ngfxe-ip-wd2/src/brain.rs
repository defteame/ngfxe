// SPDX-License-Identifier: MPL-2.0

//! BRAIN (PDA), the PDA generation's system controller (clocks, resets, routing) at `0x0C3A0000` (`0xE0` bytes) on
//! TIKU's die \[C:fw\]; not the UPP8M's BRAIN (`ngfxe-ip-upp`).
//!
//! The register names are Nokia's register tool's, device "TikuEdge v1.1" \[C:fw\]. Each [`Row`] is three words
//! `0x10` apart: `OUTPUT` (read-write), `SET` (sets the bits written) and `CLEAR` (clears them). The tool marks `SET`
//! and `CLEAR` write-only (codes 8 and 4) and no reached code reads one, so their reads are refused. The read-only
//! status words [`SSR1`] and [`SSR2`] and two reserved words sit between `USBCCR` and `MCR`.
//!
//! `SSR1` follows `SCR` \[C:fw: the clock switch of the 6230's 05.50, the routine its start copies to on-chip RAM, its
//! image at `0x76E064`\]: the routine sets and clears `SCR`'s bits and waits on `SSR1`'s. The model derives each bit
//! \[S\]:
//!
//! | `SSR1` bit | reads 1 while | the routine's evidence |
//! |---|---|---|
//! | 29 | `SCR` bit 0 is set | `SCR.SET` 1 → it waits for bit 29 set; `SCR.CLEAR` 1 → for it clear |
//! | 28 | `SCR` bit 2 is set | `SCR.CLEAR` 4 → it waits for bit 28 clear; `SCR.SET` 4 → for it set |
//! | 30 | always: no switch of the clock is under way, and the model's takes no time | `SCR` bits 3 and 10 both cleared, then both set (with `CCR` bits 23 and 26) → it waits for bit 30 set. The phone's versions up to 04.44 wait for it at their start, before any code has set a bit of `SCR`, and then set bits 3 and 2 (04.28, its image at `0x594CEC`) |
//!
//! Every other status bit reads 0 \[U: no reached code waits on one\] ([`SSR1_UNREAD`], [`SSR2_UNREAD`]).
//!
//! `SCR` bits 24–27 are the C-DSP's flash-window nibble and bits 28–31 the A-DSP's, each set by its DSP's start to the
//! window's base in 2 MB units \[C:fw: the two DSP starts of 05.50\]. The node maps the windows
//! ([`Brain::dsp_window`]).
//!
//! `AIDR` and `DRSR` route the SDMA's requests; the other rows gate clocks and release resets. The model keeps the
//! rows; nothing they gate is modelled \[U\], but for one store: `CCR.CLEAR` naming bit 23 stops the MCU's clock
//! ([`CCR_MCU_STOP`]), which the node takes from [`Brain::take_mcu_stop`]. The reset values are 0 \[U\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

/// The block's base on TIKU's die \[C:fw\].
pub const BASE: u32 = 0x0C3A_0000;
/// Its window \[C:fw\].
pub const SIZE: u32 = 0xE0;
/// The rows of three.
pub const ROWS: usize = 13;
/// `SSR1`'s offset.
pub const SSR1: u32 = 0x50;
/// `SSR2`'s offset.
pub const SSR2: u32 = 0x58;

/// The rows, in their order (`+0x00` … `+0x40`, then `+0x60` … `+0xD0`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Row {
    /// `SCR`: the system control (the clock switch's bits, the DSPs' window nibbles).
    Scr,
    /// `CCR`: the clock control.
    Ccr,
    /// `DSPCCR`: the DSPs' clock control.
    Dspccr,
    /// `IR4MCCR`: the fast infrared block's clock control.
    Ir4mccr,
    /// `USBCCR`: the USB block's clock control.
    Usbccr,
    /// `MCR`.
    Mcr,
    /// `AER`.
    Aer,
    /// `AIDR`: DMA request routing.
    Aidr,
    /// `DRSR`: DMA request routing.
    Drsr,
    /// `IMMR`.
    Immr,
    /// `ETMMMD`.
    Etmmmd,
    /// `CCR2`.
    Ccr2,
    /// `DRSR2`.
    Drsr2,
}

impl Row {
    /// The row's `OUTPUT` offset.
    #[must_use]
    pub const fn offset(self) -> u32 {
        let k = self as u32;
        if k < 5 { 0x10 * k } else { 0x10 * (k + 1) }
    }
}

/// The row a word at `off` belongs to and which of its three it is (0 `OUTPUT`, 1 `SET`, 2 `CLEAR`); `None` for the
/// status words, the unused ones and anything outside the window.
#[must_use]
pub const fn row_of(off: u32) -> Option<(usize, u32)> {
    if off >= SIZE || off & 3 != 0 {
        return None;
    }
    let (r, w) = (off / 0x10, (off % 0x10) / 4);
    if w == 3 {
        return None;
    }
    match r {
        0..=4 => Some((r as usize, w)),
        5 => None,
        _ => Some((r as usize - 1, w)),
    }
}

/// `CCR` bit 23: a store to `CCR.CLEAR` naming it stops the MCU's clock until an interrupt \[D\].
///
/// The 6230's idle routine (05.50, image `0x1E8E`) runs with the core's IRQ and FIQ masked in the CPSR: it puts CTSI's
/// two master mask ports back to their reset command (`CTSIMCUIMMR` and `CTSIMCUFMMR` ← 4), enables CTSI's two
/// cascades in the interrupt controllers, waits for `CTSIARR`'s busy bit to clear, stores `CCR.CLEAR` ← bit 23 and
/// then `CCR.SET` ← bit 23, and unmasks the core. The 6220's idle routine takes the same steps on the UPP and ends with
/// the store that stops its MCU's clock, `CTSIMCUCCCR1` ← bit 4 \[C:run: 05.50 and the 6220's RH-20 build in ngfxe\].
/// So the `CCR.CLEAR` store is the stop, and the `CCR.SET` after it the restore the UPP's hardware does at the wake.
/// The model stops at the store whatever the bit held: the routine sets the bit again after every stop and the boot
/// keeps what it reads, so the UPP's rule (a fall of the bit from 1) stops at the same stores if the bit is 1 out of
/// reset, which no run shows \[U: `CCR`'s reset value\]. The clock switch in on-chip RAM clears bits 23 and 26
/// together and stores the switch's command before it sets them again, so the clock may not stop there \[U\]; no
/// run reaches it, and the model would stop the clock there too.
pub const CCR_MCU_STOP: u32 = 1 << 23;

/// `SSR1`'s bits no reached code reads; they read 0.
pub const SSR1_UNREAD: u32 = !((1 << 28) | (1 << 29) | (1 << 30));
/// `SSR2`'s bits no reached code reads: all.
pub const SSR2_UNREAD: u32 = 0xFFFF_FFFF;

/// Which DSP's flash window.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Dsp {
    /// The C-DSP (`SCR` bits 24–27).
    C,
    /// The A-DSP (`SCR` bits 28–31).
    A,
}

/// The block. Its fields are its section's, in order.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "b->")]
pub struct Brain {
    /// Each row's `OUTPUT` word.
    #[state]
    pub out: [u32; ROWS],
    /// Writes of the rows' words.
    #[state]
    pub n_writes: u64,
    /// Reads of the status words.
    #[state]
    pub n_status_reads: u64,
    /// A store to `CCR.CLEAR` named [`CCR_MCU_STOP`] since the node last took it. Not state: the node takes it after
    /// the storing instruction.
    #[skip(transient)]
    pub mcu_stop: bool,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`tiku.brain` on TIKU's node; the UPP's BRAIN is `upp.brain`).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("brain", STATE_VERSION);

impl Default for Brain {
    fn default() -> Self {
        Brain::new()
    }
}

impl Brain {
    /// The block at its reset: every word 0.
    #[must_use]
    pub const fn new() -> Brain {
        Brain {
            out: [0; ROWS],
            n_writes: 0,
            n_status_reads: 0,
            mcu_stop: false,
        }
    }

    /// A row's `OUTPUT` word.
    #[must_use]
    pub const fn output(&self, row: Row) -> u32 {
        self.out[row as usize]
    }

    /// `SSR1` as read: bits 28 and 29 follow `SCR`, bit 30 reads 1 \[S\], the rest read 0.
    #[must_use]
    const fn ssr1(&self) -> u32 {
        let scr = self.out[Row::Scr as usize];
        let mut v = 1 << 30;
        if scr & 1 != 0 {
            v |= 1 << 29;
        }
        if scr & (1 << 2) != 0 {
            v |= 1 << 28;
        }
        v
    }

    /// A DSP's flash-window nibble (`SCR` bits 24–27, 28–31): the window's base in 2 MB units, as the DSP's start wrote
    /// it.
    #[must_use]
    pub const fn dsp_window(&self, dsp: Dsp) -> u8 {
        let scr = self.out[Row::Scr as usize];
        match dsp {
            Dsp::C => ((scr >> 24) & 0xF) as u8,
            Dsp::A => (scr >> 28) as u8,
        }
    }

    /// The reset: every word 0, the counts kept.
    pub fn reset_state(&mut self) {
        self.out = [0; ROWS];
        self.mcu_stop = false;
    }

    /// Whether a store stopped the MCU's clock since the last call ([`CCR_MCU_STOP`]); clears it.
    pub fn take_mcu_stop(&mut self) -> bool {
        core::mem::take(&mut self.mcu_stop)
    }

    fn word(&mut self, off: u32) -> Option<&mut u32> {
        row_of(off).and_then(|(r, _)| self.out.get_mut(r))
    }

    fn output_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.word(a.off).map_or(0, |w| *w)
    }

    fn output_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.n_writes = self.n_writes.wrapping_add(1);
        if let Some(w) = self.word(a.off) {
            *w = v;
        }
    }

    fn set_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.n_writes = self.n_writes.wrapping_add(1);
        if let Some(w) = self.word(a.off) {
            *w |= v;
        }
    }

    fn clear_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.n_writes = self.n_writes.wrapping_add(1);
        if let Some(w) = self.word(a.off) {
            *w &= !v;
        }
    }

    /// `CCR.CLEAR`: as every `CLEAR`; a store naming bit 23 is the MCU's stop ([`CCR_MCU_STOP`]).
    fn ccr_clear_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.clear_wr(a, fx, v);
        if v & CCR_MCU_STOP != 0 {
            self.mcu_stop = true;
        }
    }

    fn ssr1_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_status_reads = self.n_status_reads.wrapping_add(1);
        self.ssr1()
    }

    fn ssr2_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_status_reads = self.n_status_reads.wrapping_add(1);
        0
    }
}

regs! {
    /// BRAIN's table, in the register tool's names.
    pub const REGS: RegTable<Brain> = "BRAIN" {
        0x0000 "SCR.OUTPUT"       L1 off rw(Brain::output_rd, Brain::output_wr);
        0x0004 "SCR.SET"          L1 off w(Brain::set_wr);
        0x0008 "SCR.CLEAR"        L1 off w(Brain::clear_wr);
        0x0010 "CCR.OUTPUT"       L1 off rw(Brain::output_rd, Brain::output_wr);
        0x0014 "CCR.SET"          L1 off w(Brain::set_wr);
        0x0018 "CCR.CLEAR"        L1 off w(Brain::ccr_clear_wr);
        0x0020 "DSPCCR.OUTPUT"    L1 off rw(Brain::output_rd, Brain::output_wr);
        0x0024 "DSPCCR.SET"       L1 off w(Brain::set_wr);
        0x0028 "DSPCCR.CLEAR"     L1 off w(Brain::clear_wr);
        0x0030 "IR4MCCR.OUTPUT"   L1 off rw(Brain::output_rd, Brain::output_wr);
        0x0034 "IR4MCCR.SET"      L1 off w(Brain::set_wr);
        0x0038 "IR4MCCR.CLEAR"    L1 off w(Brain::clear_wr);
        0x0040 "USBCCR.OUTPUT"    L1 off rw(Brain::output_rd, Brain::output_wr);
        0x0044 "USBCCR.SET"       L1 off w(Brain::set_wr);
        0x0048 "USBCCR.CLEAR"     L1 off w(Brain::clear_wr);
        0x0050 "SSR1"        L1 off r(Brain::ssr1_rd);
        0x0054 reserved;
        0x0058 "SSR2"        L0 off r(Brain::ssr2_rd);
        0x005C reserved;
        0x0060 "MCR.OUTPUT"       L1 off rw(Brain::output_rd, Brain::output_wr);
        0x0064 "MCR.SET"          L1 off w(Brain::set_wr);
        0x0068 "MCR.CLEAR"        L1 off w(Brain::clear_wr);
        0x0070 "AER.OUTPUT"       L1 off rw(Brain::output_rd, Brain::output_wr);
        0x0074 "AER.SET"          L1 off w(Brain::set_wr);
        0x0078 "AER.CLEAR"        L1 off w(Brain::clear_wr);
        0x0080 "AIDR.OUTPUT"      L1 off rw(Brain::output_rd, Brain::output_wr);
        0x0084 "AIDR.SET"         L1 off w(Brain::set_wr);
        0x0088 "AIDR.CLEAR"       L1 off w(Brain::clear_wr);
        0x0090 "DRSR.OUTPUT"      L1 off rw(Brain::output_rd, Brain::output_wr);
        0x0094 "DRSR.SET"         L1 off w(Brain::set_wr);
        0x0098 "DRSR.CLEAR"       L1 off w(Brain::clear_wr);
        0x00A0 "IMMR.OUTPUT"      L1 off rw(Brain::output_rd, Brain::output_wr);
        0x00A4 "IMMR.SET"         L1 off w(Brain::set_wr);
        0x00A8 "IMMR.CLEAR"       L1 off w(Brain::clear_wr);
        0x00B0 "ETMMMD.OUTPUT"    L1 off rw(Brain::output_rd, Brain::output_wr);
        0x00B4 "ETMMMD.SET"       L1 off w(Brain::set_wr);
        0x00B8 "ETMMMD.CLEAR"     L1 off w(Brain::clear_wr);
        0x00C0 "CCR2.OUTPUT"      L1 off rw(Brain::output_rd, Brain::output_wr);
        0x00C4 "CCR2.SET"         L1 off w(Brain::set_wr);
        0x00C8 "CCR2.CLEAR"       L1 off w(Brain::clear_wr);
        0x00D0 "DRSR2.OUTPUT"     L1 off rw(Brain::output_rd, Brain::output_wr);
        0x00D4 "DRSR2.SET"        L1 off w(Brain::set_wr);
        0x00D8 "DRSR2.CLEAR"      L1 off w(Brain::clear_wr);
    }
}

impl Device for Brain {
    const FIDELITY: Fidelity = Fidelity {
        device: "brain.pda",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// Side-effect free: an `OUTPUT` word, a status word; 0 for anything else.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(match (off, row_of(off)) {
            (SSR1, _) => self.ssr1(),
            (_, Some((r, 0))) => self.out[r],
            _ => 0,
        })
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
