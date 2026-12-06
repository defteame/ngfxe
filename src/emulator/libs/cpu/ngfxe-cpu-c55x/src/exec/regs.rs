// SPDX-License-Identifier: MPL-2.0

//! The register writes with rules, the register file kept and put back, and the software reset.

use super::*;

impl<'a, B: C55xBus, const P: bool> Exec<'a, B, P> {
    /// Writes page register `p`, keeping its 7 bits (the mutation tests' mask fault keeps 6).
    pub fn set_page(&mut self, p: Page, v: u16) {
        let mask = if self.fault(Fault::PageMask) {
            PAGE_MASK >> 1
        } else {
            PAGE_MASK
        };
        let v = (v as u8) & mask;
        self.wrote(match p {
            Page::Dph => field::DPH,
            Page::Mdp05 => field::MDP05,
            Page::Mdp67 => field::MDP67,
            Page::Sph => field::SPH,
            Page::Cdph => field::CDPH,
        });
        match p {
            Page::Dph => self.put_dph(v),
            Page::Mdp05 => self.put_mdp05(v),
            Page::Mdp67 => self.put_mdp67(v),
            Page::Sph => self.put_sph(v),
            Page::Cdph => self.put_cdph(v),
        }
    }

    /// Writes SP (a load, not an increment: SSP stays in every stack mode) and notes that software wrote it.
    pub fn set_sp(&mut self, v: u16) {
        if P && self.in_pair {
            self.pair_noted(field::SP);
            self.put_sp_init(true);
        }
        self.core.regs.sp = v;
        self.core.regs.sp_init = true;
    }

    /// Writes SSP and notes that software wrote it.
    pub fn set_ssp(&mut self, v: u16) {
        if P && self.in_pair {
            self.pair_noted(field::SSP);
            self.put_ssp_init(true);
        }
        self.core.regs.ssp = v;
        self.core.regs.ssp_init = true;
    }

    /// Adds `d` to SP as the stack instructions do: in the 32-bit stack configuration SSP moves too (SPRU371F §4.1,
    /// SPRU374G p. 5-6) \[C:doc\]. The move is the address phase's ("PUSH, POP, RET or AADD #K8, SP: SP is read and
    /// modified in the AD phase", SPRU371F Table 1-4), which a parallel pair's second instruction sees.
    pub fn move_sp(&mut self, d: i16) {
        let sp = self.core.regs.sp.wrapping_add(d as u16);
        if P && self.in_pair {
            self.pair_address(9, sp);
        }
        self.core.regs.sp = sp;
        if self.core.regs.stack == StackMode::Single32 {
            let v = self.core.regs.ssp.wrapping_add(d as u16);
            if P && self.in_pair {
                self.pair_address(10, v);
            }
            self.core.regs.ssp = v;
        }
    }

    /// Writes status register `i` (0–3) as a whole, through its C54x alias when `alias`, with the rules of
    /// [`crate::status`]: the read-only bits and the alias's protected bits keep their value, and `ST0_55`'s DP field
    /// writes DP. DBGM keeps its value: "writes to ST2_55 do not affect DBGM", which only `BSET`/`BCLR`, an interrupt's
    /// entry and `RETI` change (SPRU371F §2.10.3.4, as revised in edition F) \[C:doc\]. So does INTM: "Modify the INTM
    /// bit with status bit clear and set instructions... The only other instructions that affect INTM are the software
    /// interrupt instruction and the software reset instruction" (§2.10.2.8) \[C:doc\]; `RETI` and an interrupt's
    /// entry write it on their own paths. The Lead3's firmware agrees: a routine that sets INTM around its body clears
    /// it with `BCLR` before the `POP mmap(@ST1)` that restores its modes (B 03.10 `0x852369`) \[D\]; the N-version
    /// reference keeps INTM too. The effects: a change of INTM reaches interrupt acceptance five packets on (the INTM
    /// window), a BRAF change trips, and revision 2's CACLR completes at once \[S\].
    pub fn write_status(&mut self, i: u8, v: u16, alias: bool) {
        let kept = |m: Mode| match self.core.place(m) {
            Place::At { reg, bit } if reg == i => 1 << bit,
            _ => 0,
        };
        let keep = kept(Mode::Dbgm) | kept(Mode::Intm);
        self.store_status(i, v, alias, keep);
    }

    /// [`Exec::write_status`] keeping the bits `keep_also` as well.
    fn store_status(&mut self, i: u8, v: u16, alias: bool, keep_also: u16) {
        let lay = self.core.cfg.status;
        let keep = status::read_only(i) | if alias { status::protected(lay, i) } else { 0 } | keep_also;
        let old = self.core.regs.status(i);
        let mut new = (old & keep) | (v & !keep);
        let intm_before = self.core.mode_in(&self.core.regs, Mode::Intm);
        // CACLR, where the layout places it (revision 2's bit in both: `L3-CACLR-ACK` gives the Lead3 revision 2's
        // protocol): the flush completes at once; the instruction cache's lines are invalidated after the bundle, for
        // time only (`crate::icache`)
        if let Place::At { reg, bit } = self.core.place(Mode::Caclr)
            && reg == i
        {
            if new & (1 << bit) != 0 {
                self.core.cache_clear = true;
            }
            new &= !(1 << bit);
        }
        // CBERR, where the layout places it: "Writing a 1 to the CBERR bit has no effect. This bit is 1 only if an
        // internal bus error has occurred" (SPRU371F §2.10.4.4) \[C:doc\]: a program's write clears it or leaves it,
        // as in the N-version reference; only a bus error sets it ([`Exec::set_mode`])
        if let Place::At { reg, bit } = self.core.place(Mode::Cberr)
            && reg == i
        {
            let m = 1 << bit;
            new = (new & !m) | (new & old & m);
        }
        if i == 0 {
            self.put_st0(new);
        } else {
            self.put_st(i, new);
        }
        if let Place::At { reg, bit } = self.core.place(Mode::Braf)
            && reg == i
            && (old ^ new) & (1 << bit) != 0
        {
            self.trip(Trip::BrafWrite);
        }
        let intm_after = self.core.mode_in(&self.core.regs, Mode::Intm);
        if intm_before != intm_after {
            // INTM's change reaches acceptance five packets on, either way (`Regs::intm_window`). SPRU371F §2.10.2.8:
            // "the INTM bit is updated in the execute phase of the pipeline", so before revision 2.2 "an interrupt can
            // be taken in between any of the 5 instructions following the INTM set instruction" \[C:doc\]: the five
            // behind it in the decode, address, access and read phases (Figure 1-7) \[D\]; a pair passes as one packet
            // \[S\]. A clear, by the same pipeline, lets none in before the sixth \[D\] (the firmware's pads: four NOPs
            // after a set, the least its window needs, its fifth boundary before the section's first instruction; six
            // between a clear and a set after the light idle's `IDLE`, A 06.34 `0x01F5A4`-`0x01F5B4` \[C:fw\]). Every
            // value in flight now differs from INTM: flip the line's bits, six boundaries' worth;
            // [`crate::unit::p::after`] shifts this bundle's own out. Counted under both knobs, so revision 2.2's can
            // report what the pre-2.2 window would have let in.
            let w = self.core.regs.intm_window;
            self.put_intm_window(w ^ INTM_FLIP);
        }
    }

    /// Writes `ST0_55` as [`Regs::set_st0`] does: bits 15–9 to the register, bits 8–0 to DP(15–7).
    fn put_st0(&mut self, v: u16) {
        let dp = self.core.regs.dp;
        self.put_st(0, v & !DP_FIELD);
        self.put_dp((dp & 0x007F) | ((v & DP_FIELD) << 7));
    }

    /// Sets or clears one bit of status register `i` (`BSET`/`BCLR k4`) in the live register, keeping a pair's other
    /// half's changes, with [`Exec::write_status`]'s rules and effects.
    pub fn set_status_bit(&mut self, i: u8, bit: u8, v: bool) {
        // with C54CM = 1, "clear/set status register bit instructions do not affect" the ASM field (SPRU371F
        // §2.10.2.1) \[C:doc\]
        if let Some((reg, lsb)) = status::asm_field(self.core.cfg.status)
            && reg == i
            && (lsb..lsb + 5).contains(&bit)
            && self.mode(Mode::C54cm)
        {
            return;
        }
        // a write of the bit for the one-write rule, where the bit takes one: not a read-only bit, not CACLR (its flush
        // completes at once), not a set of CBERR (a program can only clear it); as the N-version reference logs it
        let fixed = |m: Mode| matches!(self.core.place(m), Place::At { reg, bit: b } if reg == i && b == bit);
        if status::read_only(i) & 1 << bit == 0 && !fixed(Mode::Caclr) && !(v && fixed(Mode::Cberr)) {
            self.note_status_write(i, 1 << bit);
        }
        let old = self.core.regs.status(i);
        let new = if v { old | 1 << bit } else { old & !(1 << bit) };
        self.store_status(i, new, false, 0);
    }

    /// Loads block-repeat counter `n` (an instruction's write, not a loop's decrement) and sets the BRC tripwire's
    /// memory to differ, so the bundle's end sees the write whatever its value: for the C54x-compatible mode's rule
    /// that "an instruction writes 0 to the block-repeat counter, BRC0. BRAF is automatically cleared one cycle later"
    /// (SPRU371F §2.10.2.2) \[C:doc; the N-version differential: a write of 0 over a counter already at 0\], and for
    /// the tripwire (§2.9.2 note).
    pub fn set_brc(&mut self, n: u8, v: u16) {
        self.wrote(field::brc(n));
        self.put_brc(n, v);
        self.put_brc_seen(n, v ^ 1);
    }

    /// Loads temporary register `n` (every instruction's write of a T register goes through here) with the ASM coupling
    /// of the C54x-compatible mode: when C54CM = 1, "whenever T2 is loaded, the five least significant bits are copied
    /// to ASM" (SPRU371F §2.10.2.1), on a layout that has the field (revision 2's; the Lead3's has none,
    /// `L3-ST1-LAYOUT`) \[C:doc; the N-version differential\].
    pub fn set_t(&mut self, n: u8, v: u16) {
        let n = n & 3;
        if P && self.in_pair {
            self.pair_noted(field::t(n));
        }
        self.core.regs.t[usize::from(n)] = v;
        if n == 2
            && let Some((reg, lsb)) = status::asm_field(self.core.cfg.status)
            && self.mode(Mode::C54cm)
        {
            self.note_status_write(reg, 0x1F << lsb);
            let s = self.core.regs.st[usize::from(reg)];
            self.put_st(reg, (s & !(0x1F << lsb)) | ((v & 0x1F) << lsb));
        }
    }

    /// The registers, kept ([`Saved`]): a failing conditional repeat's iteration runs its bundle again from them and
    /// puts back what its address phase left.
    #[must_use]
    pub(crate) fn save(&self) -> Saved {
        Saved(self.core.regs)
    }

    /// Puts back the registers [`Exec::save`] kept.
    pub(crate) fn restore(&mut self, s: &Saved) {
        debug_assert!(!self.in_pair, "a register file put back whole, outside any pair");
        self.core.regs = s.0;
    }

    /// A software reset of the registers ([`Regs::software_reset`]: the `RESET` instruction).
    pub(crate) fn software_reset(&mut self) {
        debug_assert!(!self.in_pair, "RESET is never paired");
        let lay = self.core.cfg.status;
        self.core.regs.software_reset(lay);
    }
}
