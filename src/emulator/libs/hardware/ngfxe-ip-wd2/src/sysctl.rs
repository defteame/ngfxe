// SPDX-License-Identifier: MPL-2.0

//! WD2's system controller as the 7610's code reaches it: the rows its clock switches write and the status they wait on.
//!
//! The block sits at `0x0C120000`, where TIKU's die has BRAIN ([`crate::brain`]). Nokia's register tool names this
//! die's words by BRAIN's offsets: `SCR`, `CCR` and `IR4MCCR`, each an `OUTPUT` word with `SET` and `CLEAR` beside it
//! at `+4` and `+8` \[D: the register tool's table, by offset\]. The code writes `SCR`'s, `CCR`'s and `IR4MCCR`'s pairs
//! and waits on `+0x20` (BRAIN's `DSPCCR.OUTPUT`), a status here \[C:fw: 4.0421.4\]:
//!
//! - the boot (`0x3FD4`) sets `SCR` bits 2 and 3 and waits for bit 26; (`0x40DC`) sets bits 0 and 1 and waits for bit
//!   27; its clearing of bits 0 and 1 (`0x3F08`) compares a masked bit with 1 and never waits;
//! - the cellular software (`0x5289A66C`) sets bits 6 and 5 and waits for bit 25; (`0x528AF458`) the same request and
//!   bit 26; its PLL routine (`0x528AFDFC`), after it programs MCUPLL, waits for bit 28, sets bits 3 and 2 and waits for
//!   bit 26, sets bits 1 and 0 and waits for bit 27;
//! - its sleep (`0x528A36F8`) clears bit 2 and waits for bit 26 to clear; clears bits 3 and 10 and sets them again and
//!   waits for bit 28 (or, if it is clear, waits a loop of 27, sets bit 2 and waits for it); sets `CCR`'s bits again
//!   and waits for bit 26; sets bits 0 and 1 and waits for bit 27.
//!
//! So `+0x20` reads ([`STATUS_BITS`]): bit 25 while `SCR` bits 5 and 6 are set, bit 26 while bits 2 and 3 are, bit 27
//! while bits 0 and 1 are, bit 28 while bit 3 is (the one bit set at both of its waits that the sleep's request
//! sets), each at once, the rest 0 \[S: the rule every wait above fits; how long a switch takes is not read\]. On TIKU's
//! die the clock switch waits on `SSR1` instead, whose bits follow `SCR` in the same way (`crate::brain`).
//!
//! The row at `+0x60`, `MCR` by BRAIN's offsets, is the DMA's request select: four bits a channel, channel *n* at bits
//! 4*n* to 4*n* + 3 ([`SysCtl::dma_request`]) \[C:fw: the kernel's request select (`ekern.exe` export 357, `0x5031C5FC`)
//! writes the channel's nibble cleared through `+0x68` and its request's value set through `+0x64`, from its tables
//! of values by request (`0x5034017C` for a transfer from memory, `0x503401A0` for one into it)\]. The die's other
//! words (BRAIN's `USBCCR` and `AER` rows, the write-to-clear status at `+0x50`) are not modelled: they reach the
//! discovery hook. Nothing the controller gates is modelled, but for one store: `CCR.CLEAR` naming bit 25 stops the
//! MCU's clock ([`CCR_MCU_STOP`]), which the node takes from [`SysCtl::take_mcu_stop`].

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

/// The block's base on WD2's die \[C:fw\].
pub const BASE: u32 = 0x0C12_0000;
/// Its window: the SoC table's row (the IRQ banks follow at `+0x100`) \[C:fw\].
pub const SIZE: u32 = 0x100;
/// The status word's offset.
pub const STATUS: u32 = 0x20;
/// The status bits and the `SCR` bits each reads set while all of them are \[S: the module's rule\].
pub const STATUS_BITS: [(u32, u32); 4] = [(25, 0x60), (26, 0x0C), (27, 0x03), (28, 0x08)];

/// `CCR` bit 25: a store to `CCR.CLEAR` naming it stops the MCU's clock until an interrupt \[D\].
///
/// The cellular software's two sleeps end in this store \[C:fw: the 6600's 5.53.0, `0x92E18` and `0x93148` of its flash,
/// and the same two in the 7610's 4.0421.4, `0xA35F8` and `0xA392C`\]. The kernel's idle thread calls them with the
/// core's IRQ and FIQ masked. The light one loads Timer0 with all the ticks it may sleep, stores `CCR.CLEAR` ← bit 25,
/// then `CCR.SET` ← bit 25, and reads from Timer0's count how many ticks went by; the deep one does the same with
/// Timer5 and bits 20, 25 and 29, after it has looked for a request at the six interrupt sources and switched its clock
/// off. The time read after the store can only have passed at the store, and an interrupt is all that is left to end it.
/// It is the UPP's and TIKU's idle store at another bit (`crate::brain`'s bit 23).
pub const CCR_MCU_STOP: u32 = 1 << 25;

/// The rows the model keeps, in their order (`+0x00`, `+0x10`, `+0x30`, `+0x60`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Row {
    /// `SCR`: the clock switch's requests.
    Scr,
    /// `CCR`: the clock control.
    Ccr,
    /// `IR4MCCR`: the fast infrared block's clock control, by BRAIN's name.
    Ir4mccr,
    /// `MCR` by BRAIN's name: the DMA's request select, a nibble a channel.
    Mcr,
}

/// The rows the model keeps.
pub const ROWS: usize = 4;

/// The row a word at `off` belongs to and which of its three it is (0 `OUTPUT`, 1 `SET`, 2 `CLEAR`).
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
        0 => Some((Row::Scr as usize, w)),
        1 => Some((Row::Ccr as usize, w)),
        3 => Some((Row::Ir4mccr as usize, w)),
        6 => Some((Row::Mcr as usize, w)),
        _ => None,
    }
}

/// The block. Its fields are its section's, in order.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "s->")]
pub struct SysCtl {
    /// Each row's `OUTPUT` word.
    #[state]
    pub out: [u32; ROWS],
    /// Writes of the rows' words.
    #[state]
    pub n_writes: u64,
    /// Reads of the status word.
    #[state]
    pub n_status_reads: u64,
    /// A store to `CCR.CLEAR` named [`CCR_MCU_STOP`] since the node last took it. Not state: the node takes it after
    /// the storing instruction.
    #[skip(transient)]
    pub mcu_stop: bool,
}

/// The section's version: 2 with the request select's row.
pub const STATE_VERSION: u32 = 2;
/// The section's leaf (`wd2.sysctl` on WD2's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("sysctl", STATE_VERSION);

impl Default for SysCtl {
    fn default() -> Self {
        SysCtl::new()
    }
}

impl SysCtl {
    /// The block at its reset: every word 0 \[S: the reset values are not read\].
    #[must_use]
    pub const fn new() -> SysCtl {
        SysCtl {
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

    /// The request DMA channel `ch` (0 to 7) is set to: its nibble of `MCR`.
    #[must_use]
    pub const fn dma_request(&self, ch: usize) -> u32 {
        (self.out[Row::Mcr as usize] >> (4 * (ch as u32 & 7))) & 0xF
    }

    /// The status word as read: each of [`STATUS_BITS`] while its `SCR` bits are all set \[S\].
    #[must_use]
    pub const fn status(&self) -> u32 {
        let scr = self.out[Row::Scr as usize];
        let mut v = 0;
        let mut k = 0;
        while k < STATUS_BITS.len() {
            let (bit, need) = STATUS_BITS[k];
            if scr & need == need {
                v |= 1 << bit;
            }
            k += 1;
        }
        v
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

    /// `CCR.CLEAR`: as every `CLEAR`; a store naming bit 25 is the MCU's stop ([`CCR_MCU_STOP`]).
    fn ccr_clear_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.clear_wr(a, fx, v);
        if v & CCR_MCU_STOP != 0 {
            self.mcu_stop = true;
        }
    }

    fn status_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_status_reads = self.n_status_reads.wrapping_add(1);
        self.status()
    }
}

regs! {
    /// The words the model keeps, in the register tool's names by BRAIN's offsets.
    pub const REGS: RegTable<SysCtl> = "SYSCTL" {
        0x0000 "SCR.OUTPUT"       L1 off rw(SysCtl::output_rd, SysCtl::output_wr);
        0x0004 "SCR.SET"          L1 off w(SysCtl::set_wr);
        0x0008 "SCR.CLEAR"        L1 off w(SysCtl::clear_wr);
        0x0010 "CCR.OUTPUT"       L1 off rw(SysCtl::output_rd, SysCtl::output_wr);
        0x0014 "CCR.SET"          L1 off w(SysCtl::set_wr);
        0x0018 "CCR.CLEAR"        L1 off w(SysCtl::ccr_clear_wr);
        0x0020 "DSPCCR.OUTPUT"    L1 off r(SysCtl::status_rd);
        0x0030 "IR4MCCR.OUTPUT"   L1 off rw(SysCtl::output_rd, SysCtl::output_wr);
        0x0034 "IR4MCCR.SET"      L1 off w(SysCtl::set_wr);
        0x0038 "IR4MCCR.CLEAR"    L1 off w(SysCtl::clear_wr);
        0x0060 "MCR.OUTPUT"       L1 off rw(SysCtl::output_rd, SysCtl::output_wr);
        0x0064 "MCR.SET"          L1 off w(SysCtl::set_wr);
        0x0068 "MCR.CLEAR"        L1 off w(SysCtl::clear_wr);
    }
}

impl Device for SysCtl {
    const FIDELITY: Fidelity = Fidelity {
        device: "sysctl",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// Side-effect free: an `OUTPUT` word, the status word; 0 for anything else.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(match (off, row_of(off)) {
            (STATUS, _) => self.status(),
            (_, Some((r, 0))) => self.out[r],
            _ => 0,
        })
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_core::{AccessCtx, AccessKind, AddrSpace, Time};

    fn access(off: u32, kind: AccessKind) -> Access {
        Access::new(&AccessCtx::harness(Time::ZERO), AddrSpace::Data, off, Width::W32, kind)
    }

    fn wr(s: &mut SysCtl, fx: &mut Effects, off: u32, v: u32) {
        Device::write(s, &access(off, AccessKind::Write), v, fx);
    }

    fn rd(s: &mut SysCtl, fx: &mut Effects, off: u32) -> u32 {
        Device::read(s, &access(off, AccessKind::Read), fx)
    }

    const B25: u32 = 1 << 25;
    const B26: u32 = 1 << 26;
    const B27: u32 = 1 << 27;
    const B28: u32 = 1 << 28;

    /// The boot code's clock switch, as it writes and waits: `SCR.SET` ← 0xC and bit 26; `SCR.CLEAR` ← 1 and 2;
    /// `SCR.SET` ← 3 and bit 27; `CCR` and `IR4MCCR` set and cleared beside them.
    #[test]
    fn the_clock_switch_s_waits_end() {
        let mut cx = Ctx::new("sysctl");
        let fx = &mut cx.fx;
        let mut s = SysCtl::new();
        assert_eq!(rd(&mut s, fx, STATUS), 0, "no request, no status");
        wr(&mut s, fx, 0x04, 0xC);
        assert_eq!(rd(&mut s, fx, STATUS) & B26, B26);
        wr(&mut s, fx, 0x08, 1);
        wr(&mut s, fx, 0x08, 2);
        assert_eq!(rd(&mut s, fx, STATUS), B26 | B28, "bit 3 alone brings 28");
        wr(&mut s, fx, 0x18, 0x180F_8000);
        assert!(!s.take_mcu_stop(), "the boot's switch does not stop the MCU");
        wr(&mut s, fx, 0x14, 0x0801_8000);
        wr(&mut s, fx, 0x38, 0xC);
        wr(&mut s, fx, 0x34, 8);
        wr(&mut s, fx, 0x34, 3);
        assert_eq!(s.output(Row::Ccr), 0x0801_8000);
        assert_eq!(s.output(Row::Ir4mccr), 0xB);
        wr(&mut s, fx, 0x04, 3);
        assert_eq!(rd(&mut s, fx, STATUS), B26 | B27 | B28);
        assert_eq!(rd(&mut s, fx, 0x00), 0xF);
        assert_eq!((s.n_writes, s.n_status_reads), (9, 4));
        assert_eq!(fx.counters().n_unknown_reads + fx.counters().n_unknown_writes, 0);
        // a word the model does not keep reaches the hook
        let _ = rd(&mut s, fx, 0x50);
        assert_eq!(fx.counters().n_unknown_reads, 1);
        Device::reset(&mut s, ResetKind::PowerOn, &mut Ctx::new("sysctl"));
        assert_eq!((s.status(), s.out), (0, [0; ROWS]));
    }

    /// The cellular software's waits, from the boot's `SCR` (`0xF`), each ending as it polls: its request of bits 6
    /// and 5 (`0x5289A66C` waits for 25, `0x528AF458` for 26); its PLL routine (28 at once, then 8 and 4 for 26, 2 and
    /// 1 for 27); its sleep (clearing 2 ends 26; clearing 3 and 10 ends 28 and setting them brings it back; setting 2
    /// brings 26; setting 0 and 1 again 27).
    #[test]
    fn the_cellular_software_s_waits_end() {
        let mut cx = Ctx::new("sysctl");
        let fx = &mut cx.fx;
        let mut s = SysCtl::new();
        wr(&mut s, fx, 0x04, 0xC);
        wr(&mut s, fx, 0x04, 3);
        // the request of bits 6 and 5
        assert_eq!(rd(&mut s, fx, STATUS) & B25, 0);
        wr(&mut s, fx, 0x04, 0x40);
        wr(&mut s, fx, 0x04, 0x20);
        assert_eq!(rd(&mut s, fx, STATUS) & (B25 | B26), B25 | B26);
        wr(&mut s, fx, 0x04, 0x10);
        wr(&mut s, fx, 0x08, 0x8000);
        // the PLL routine
        assert_eq!(rd(&mut s, fx, STATUS) & B28, B28, "its first wait ends at once");
        for (set, bit) in [(8, B26), (4, B26), (2, B27), (1, B27)] {
            wr(&mut s, fx, 0x04, set);
            assert_eq!(rd(&mut s, fx, STATUS) & bit, bit);
        }
        // the sleep
        wr(&mut s, fx, 0x08, 1);
        wr(&mut s, fx, 0x08, 2);
        wr(&mut s, fx, 0x04, 0x80);
        assert_eq!(rd(&mut s, fx, STATUS) & B27, 0, "the MCU's switch undone");
        wr(&mut s, fx, 0x08, 4);
        assert_eq!(rd(&mut s, fx, STATUS) & B26, 0, "the wait for 26 to clear ends");
        wr(&mut s, fx, 0x08, 0x408);
        assert_eq!(rd(&mut s, fx, STATUS) & B28, 0);
        assert!(!s.take_mcu_stop());
        wr(&mut s, fx, 0x18, 0x2210_0000);
        assert!(s.take_mcu_stop(), "bit 25 among them: the MCU's stop");
        assert!(!s.take_mcu_stop(), "taken once");
        wr(&mut s, fx, 0x04, 0x408);
        assert_eq!(rd(&mut s, fx, STATUS) & B28, B28);
        wr(&mut s, fx, 0x04, 4);
        wr(&mut s, fx, 0x14, 0x2210_0000);
        assert_eq!(rd(&mut s, fx, STATUS) & B26, B26);
        wr(&mut s, fx, 0x08, 0x80);
        wr(&mut s, fx, 0x04, 3);
        assert_eq!(rd(&mut s, fx, STATUS), B25 | B26 | B27 | B28);
    }

    #[test]
    fn the_rows_sit_at_brain_s_offsets() {
        assert_eq!(row_of(0x00), Some((0, 0)));
        assert_eq!(row_of(0x18), Some((1, 2)));
        assert_eq!(row_of(0x34), Some((2, 1)));
        assert_eq!(row_of(0x64), Some((3, 1)));
        assert_eq!(
            (row_of(0x20), row_of(0x40), row_of(0x0C), row_of(0x50)),
            (None, None, None, None)
        );
    }

    /// The kernel's request select for channel 1 as the 7610's display driver's transfer sets it: its nibble cleared,
    /// then the display port's request (7) set; the other channels' nibbles kept; the row reads back.
    #[test]
    fn the_request_select_keeps_a_nibble_a_channel() {
        let mut cx = Ctx::new("sysctl");
        let fx = &mut cx.fx;
        let mut s = SysCtl::new();
        wr(&mut s, fx, 0x64, 2);
        wr(&mut s, fx, 0x68, 0xF << 4);
        wr(&mut s, fx, 0x64, 7 << 4);
        assert_eq!((s.dma_request(0), s.dma_request(1), s.dma_request(7)), (2, 7, 0));
        assert_eq!(rd(&mut s, fx, 0x60), 0x72);
        assert_eq!(fx.counters().n_unknown_reads + fx.counters().n_unknown_writes, 0);
        Device::reset(&mut s, ResetKind::PowerOn, &mut Ctx::new("sysctl"));
        assert_eq!(s.dma_request(1), 0);
    }
}
