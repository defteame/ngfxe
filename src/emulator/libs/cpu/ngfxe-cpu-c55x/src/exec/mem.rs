// SPDX-License-Identifier: MPL-2.0

//! Memory (data words, MMRs, ports) and the stacks.

use super::*;

impl<'a, B: C55xBus, const P: bool> Exec<'a, B, P> {
    // ---- memory ----------------------------------------------------------------------------------------------------

    fn at(&self) -> Origin {
        Origin {
            pc: self.pc,
            lr: 0,
            mode: 0,
        }
    }

    /// Applies the unknown-access policy to a bus fault: a stop, or behind the knob BERR (IFR1's BERRINTF set; the
    /// access reads 0 or its write is dropped).
    fn fault_policy(&mut self, space: AddrSpace, addr: u32, write: bool, fault: BusFault) -> Result<(), Stop> {
        match self.core.cfg.unmapped {
            Unmapped::Stop => Err(Stop::Unmapped {
                space,
                addr,
                write,
                fault,
            }),
            Unmapped::Berr => {
                self.raise_bus_error();
                Ok(())
            }
        }
    }

    /// Raises the bus-error interrupt: IFR1's BERRINTF (bit 8, vector 24) and, where the layout has it, CBERR set. The
    /// next boundary takes the interrupt if IER1 enables it and INTM lets it; masked, the flag waits (SPRU371F §6.7)
    /// \[C:doc\].
    pub(crate) fn raise_bus_error(&mut self) {
        let v = self.core.regs.ifr[1] | 1 << 8;
        self.put_ifr(1, v);
        self.set_mode(Mode::Cberr, true);
    }

    /// The word a soft-dual packet's second member reads at an MMR through its `Ymem` ([`Exec::soft_dual_mmr`]):
    /// the bus error raised, and 0. No document assures a value (SPRU371F Table 6-20 leaves open what the instruction
    /// does then); 0 is this core's choice, what its other refused reads give \[S\]. The packet's end tells the bus
    /// ([`Exec::tell_bus_error`]).
    #[cold]
    #[inline(never)]
    fn ymem_bus_error(&mut self) -> u16 {
        self.raise_bus_error();
        0
    }

    /// Tells the bus, whose node has the log, of the bus error the packet at `pc` raised at MMR `mmr` and the core goes
    /// on from.
    ///
    /// # Errors
    /// The stall of a bus that has the bundle run again ([`C55xBus::bus_error`]).
    #[cold]
    #[inline(never)]
    pub(crate) fn tell_bus_error(&mut self, pc: u32, mmr: u8) -> Result<(), Stop> {
        let e = BusError {
            pc,
            mmr,
            instret: self.core.instret,
        };
        self.bus
            .bus_error(&e)
            .map_err(|_| self.stalled(AddrSpace::Data, u32::from(mmr), false))
    }

    /// Whether the bundle about to run at `pc`, which holds row `row` with a reserved bit a later manual gives a meaning,
    /// goes on with the older manual's instruction, as the bus says ([`C55xBus::reads_on`]).
    ///
    /// # Errors
    /// The stall of a bus that has the bundle run again.
    #[cold]
    #[inline(never)]
    pub(crate) fn reads_on(&mut self, pc: u32, row: RowId) -> Result<bool, Stop> {
        let f = LaterForm {
            pc,
            row,
            instret: self.core.instret,
            at_entry: false,
        };
        self.bus
            .reads_on(&f)
            .map_err(|_| self.stalled(AddrSpace::Program, pc, false))
    }

    /// The stop a stalled access ends the bundle with: the stall itself, which the core undoes
    /// ([`crate::Lead3::bundle`]), or a plain stop when the bundle already wrote or reached a port
    /// ([`Exec::committed`]) and the bus did not put that back ([`C55xBus::undoes_writes`]).
    fn stalled(&self, space: AddrSpace, addr: u32, write: bool) -> Stop {
        if self.committed && !self.bus.undoes_writes() {
            return Stop::Invalid(
                "an access the bus stalled after the bundle's own write or port access: the bundle cannot run again \
                 whole",
            );
        }
        Stop::Unmapped {
            space,
            addr,
            write,
            fault: BusFault::Stall,
        }
    }

    /// Refuses an access the operand cannot make although its target exists (a byte of an MMR, an MMR on a bus that
    /// does not reach the MMRs, an I/O access through an operand I/O space does not take), where the DSP raises
    /// BERRINT (SPRU371F §6.7, §6.10) \[C:doc\]: a stop or, behind the knob, BERR, after which the caller completes the
    /// access as a read of 0 or a dropped write.
    ///
    /// # Errors
    /// [`Stop::Unmapped`] under [`Unmapped::Stop`].
    pub fn refuse(&mut self, ea: Ea, write: bool) -> Result<(), Stop> {
        let (space, addr) = match ea {
            Ea::Data(w) => (AddrSpace::Data, w),
            Ea::Mmr(a) => (AddrSpace::Data, u32::from(a)),
            Ea::Io(p) => (AddrSpace::Io, u32::from(p)),
        };
        self.fault_policy(space, addr, write, BusFault::Refused)
    }

    /// Reads the word at `ea`.
    ///
    /// # Errors
    /// An MMR the page model does not declare; a bus fault under [`Unmapped::Stop`].
    pub fn read16(&mut self, ea: Ea) -> Result<u16, Stop> {
        match ea {
            Ea::Mmr(a) => {
                if P && self.ymem_mmr.is_some() && self.member != 0 {
                    return Ok(self.ymem_bus_error());
                }
                let Some(r) = mmr::decode(self.core.cfg.page, a) else {
                    return Err(Stop::UnknownMmr { addr: a, write: false });
                };
                self.rptc_in_repeat(r, false)?;
                let v = self.core.mmr_of(self.r(), r);
                // ST2_55's bits 12-14 as the bus's core reads them (`crate::facts::St2High`)
                Ok(match B::CORE.st2_high {
                    crate::facts::St2High::Zero if matches!(r, MmrReg::St(2)) => v & !crate::facts::ST2_HIGH,
                    _ => v,
                })
            }
            Ea::Data(w) => {
                let at = self.at();
                match self.bus.read(w, at) {
                    Ok(v) => Ok(v),
                    Err(BusFault::Stall) => Err(self.stalled(AddrSpace::Data, w, false)),
                    Err(f) => self.fault_policy(AddrSpace::Data, w, false, f).map(|()| 0),
                }
            }
            Ea::Io(p) => {
                if let Some(w) = self.port {
                    self.port_io |= if w { 4 } else { 1 };
                }
                let at = self.at();
                match self.bus.io_read(p, at) {
                    Ok(v) => {
                        // a port read reaches a device, which may change on it
                        self.committed = true;
                        Ok(v)
                    }
                    Err(BusFault::Stall) => Err(self.stalled(AddrSpace::Io, u32::from(p), false)),
                    Err(f) => self.fault_policy(AddrSpace::Io, u32::from(p), false, f).map(|()| 0),
                }
            }
        }
    }

    /// Writes the word at `ea`. Inside a pair every write, an MMR's too, is held until the pair's end
    /// (`Exec::end_pair`), as the write phase follows the execute phase (SPRU371F §1.4) \[C:doc\]; an undeclared MMR or
    /// RPTC under a single repeat still stops at once.
    ///
    /// # Errors
    /// As [`Exec::read16`].
    pub fn write16(&mut self, ea: Ea, v: u16) -> Result<(), Stop> {
        if matches!(ea, Ea::Io(_))
            && let Some(w) = self.port
        {
            self.port_io |= if w { 8 } else { 2 };
        }
        if P && self.in_pair {
            if let Ea::Mmr(a) = ea {
                if self.xmem_mmr && self.member == 0 {
                    // a soft-dual's Xmem written: the E bus by US 6,658,578's Table 47, the F bus (no MMR) by
                    // revision 2's dual writes ([`Exec::soft_dual_mmr`])
                    return Err(Stop::Invalid(
                        "an MMR written through a soft-dual packet's Xmem: the bus it takes is open (L3-SD-UNDECIDED) \
                         [U]",
                    ));
                }
                if self.ymem_mmr.is_some() && self.member != 0 {
                    return Err(Stop::Invalid(
                        "an MMR written through a soft-dual packet's Ymem: the bus it takes is open (L3-SD-UNDECIDED) \
                         [U]",
                    ));
                }
                let Some(r) = mmr::decode_write(self.core.cfg.page, a) else {
                    return Err(Stop::UnknownMmr { addr: a, write: true });
                };
                self.rptc_in_repeat(r, true)?;
            }
            let n = usize::from(self.core.scratch.nstaged);
            if n == MAX_STAGED {
                return Err(Stop::Pair("more than eight memory writes"));
            }
            self.core.scratch.staged[n] = Staged {
                ea,
                value: v,
                member: self.member as u8,
            };
            self.core.scratch.nstaged += 1;
            return Ok(());
        }
        self.store(ea, v)
    }

    pub(super) fn store(&mut self, ea: Ea, v: u16) -> Result<(), Stop> {
        match ea {
            Ea::Mmr(a) => {
                let Some(r) = mmr::decode_write(self.core.cfg.page, a) else {
                    return Err(Stop::UnknownMmr { addr: a, write: true });
                };
                self.rptc_in_repeat(r, true)?;
                self.mmr_store(r, v);
                Ok(())
            }
            Ea::Data(w) => {
                // one data word written twice by one bundle (or one interrupt's context save): "In the event of a dual
                // data write to the same address, the result is undefined" (SPRU371F §1.6 note), and a parallel pair
                // may write a location once per phase (SPRU374G §2.2) \[C:doc\]: a stop, as in the N-version reference
                if self.core.scratch.written[..usize::from(self.core.scratch.nwritten)].contains(&w) {
                    return Err(Stop::Invalid(
                        "one data word written twice by one bundle (SPRU371F section 1.6: undefined)",
                    ));
                }
                self.note_write(w);
                let at = self.at();
                match self.bus.write(w, v, at) {
                    Ok(()) => {
                        self.committed = true;
                        Ok(())
                    }
                    Err(BusFault::Stall) => Err(self.stalled(AddrSpace::Data, w, true)),
                    Err(f) => self.fault_policy(AddrSpace::Data, w, true, f),
                }
            }
            Ea::Io(p) => {
                let at = self.at();
                match self.bus.io_write(p, v, at) {
                    Ok(()) => {
                        self.committed = true;
                        Ok(())
                    }
                    Err(BusFault::Stall) => Err(self.stalled(AddrSpace::Io, u32::from(p), true)),
                    Err(f) => self.fault_policy(AddrSpace::Io, u32::from(p), true, f),
                }
            }
        }
    }

    /// Stops an access to RPTC through its MMR by an iteration of a single repeat (CFCT's bit 7 set, Table 2-11, by a
    /// repeat instruction of an earlier bundle): the counter "must not be accessed when it is being decremented in the
    /// repeat single mechanism" (SPRU374G pp. 5-390, 5-392, 5-395, 5-396, 5-411; the conditional repeat's is the same
    /// counter \[S\]), and no page says what such an access reads or leaves \[U\]. `MOV RPTC, TAx` cannot be repeated
    /// at all (Table 1-4). The N-version reference stops too.
    ///
    /// Except a read on the Lead3 (`L3-RPTC-READ`), which reads the iterations left after this one \[S\]: the reset
    /// handler of some Series 30 builds copies data words `0x40` and on with a repeated `MOV`, RPTC's among them, and
    /// the phone goes on all the same \[C:fw\].
    ///
    /// # Errors
    /// [`Stop::Invalid`] for RPTC under a single repeat.
    fn rptc_in_repeat(&self, r: MmrReg, write: bool) -> Result<(), Stop> {
        let regs = &self.core.regs;
        let lead3 = matches!(self.core.cfg.page, PageModel::Lead3Mdp);
        if matches!(r, MmrReg::Rptc)
            && regs.loop_ctx & crate::regs::loop_ctx::SINGLE != 0
            && !regs.flow.rpt_new
            && (write || !lead3)
        {
            return Err(Stop::Invalid(
                "RPTC accessed by the instruction a single repeat repeats (SPRU374G p. 5-390: \"must not be accessed \
                 when it is being decremented\") [U]",
            ));
        }
        Ok(())
    }

    /// The bus's coprocessor runs `op` (TI's hardware extensions, [`crate::copr`]) and gives back what it writes;
    /// `None` when the bus carries none. The coprocessor keeps state, so a later stall cannot undo the bundle
    /// ([`Exec::committed`]).
    pub(crate) fn copr(&mut self, op: &crate::copr::CoprOp) -> Option<crate::copr::CoprResult> {
        let out = self.bus.copr(op);
        if out.is_some() {
            self.committed = true;
        }
        out
    }

    /// Reads the long word at `ea`: its most significant half there, its least at [`Ea::lsw`].
    ///
    /// # Errors
    /// As [`Exec::read16`]; a long word in I/O space is refused (the I/O space holds words, SPRU371F §3.4) \[S\].
    pub fn read32(&mut self, ea: Ea) -> Result<u32, Stop> {
        if matches!(ea, Ea::Io(_)) {
            return Err(Stop::Invalid("a long word in I/O space"));
        }
        let hi = self.read16(ea)?;
        let lo = self.read16(ea.lsw())?;
        Ok(u32::from(hi) << 16 | u32::from(lo))
    }

    /// Writes the long word at `ea`.
    ///
    /// # Errors
    /// As [`Exec::read32`].
    pub fn write32(&mut self, ea: Ea, v: u32) -> Result<(), Stop> {
        if matches!(ea, Ea::Io(_)) {
            return Err(Stop::Invalid("a long word in I/O space"));
        }
        self.write16(ea, (v >> 16) as u16)?;
        self.write16(ea.lsw(), v as u16)
    }

    /// Records a data write, whose program bytes lose their pre-decoded code after the bundle. A write into bytes
    /// already fetched trips: the bundle's own and the next [`FETCHED_WINDOW`], or a running local loop's body
    /// ([`crate::regs::FlowState::ibq`]).
    fn note_write(&mut self, word: u32) {
        let lo = word << 1;
        let (a, b) = (self.bundle_pc, self.next.wrapping_add(FETCHED_WINDOW));
        let [qa, qb] = self.core.regs.flow.ibq;
        if (lo.wrapping_add(2) > a && lo < b) || (lo.wrapping_add(2) > qa && lo < qb) {
            self.trip(Trip::FetchedWindowWrite);
        }
        let n = usize::from(self.core.scratch.nwritten);
        if n == MAX_WRITTEN {
            self.core.scratch.written_overflow = true;
        } else {
            self.core.scratch.written[n] = word;
            self.core.scratch.nwritten += 1;
        }
    }

    /// Writes MMR register `r` (SPRU371F Table 2-2's rules, [`crate::mmr`]).
    fn mmr_store(&mut self, r: MmrReg, v: u16) {
        match r {
            MmrReg::Ier0 => self.put_ier(0, v & IR0_MASK),
            MmrReg::Ifr0 => self.put_ifr(0, self.core.regs.ifr[0] & !(v & IR0_MASK)),
            MmrReg::St(i) => self.write_status(i, v, false),
            MmrReg::StAlias(i) => {
                self.write_status(i, v, true);
                // with C54CM = 1, "whenever ASM is loaded by a write to address 00 0007h, the 5-bit ASM value is
                // sign-extended to 16 bits and written to" T2 (SPRU371F §2.10.2.1) \[C:doc\]
                if let Some((reg, lsb)) = status::asm_field(self.core.cfg.status)
                    && reg == i
                    && self.mode(Mode::C54cm)
                {
                    let asm = (self.core.regs.status(reg) >> lsb) & 0x1F;
                    self.put_t(2, (((asm << 11) as i16) >> 11) as u16);
                }
            }
            MmrReg::AcL(n) => self.put_ac(n, (self.core.regs.ac[usize::from(n)] & !0xFFFF) | u64::from(v)),
            MmrReg::AcH(n) => self.put_ac(
                n,
                (self.core.regs.ac[usize::from(n)] & !0xFFFF_0000) | u64::from(v) << 16,
            ),
            MmrReg::AcG(n) => self.put_ac(
                n,
                (self.core.regs.ac[usize::from(n)] & 0xFFFF_FFFF) | u64::from(v & 0xFF) << 32,
            ),
            MmrReg::T(n) => self.set_t(n, v),
            MmrReg::Trn(n) => self.put_trn(n, v),
            MmrReg::Ar(n) => self.put_ar(n, v),
            // an MMR write to SP does not move SSP in the 32-bit configuration (SPRU371F Table 4-2 note)
            MmrReg::Sp => self.set_sp(v),
            MmrReg::Ssp => self.set_ssp(v),
            MmrReg::Sph => self.set_page(Page::Sph, v),
            MmrReg::Bk(n) => self.put_bk(n, v),
            MmrReg::Bsa(n) => self.put_bsa(n, v),
            MmrReg::Brc(0) => self.set_brc(0, v),
            // a load of BRC1 loads BRS1 with the same value (Table 2-2 note 3)
            MmrReg::Brc(_) => {
                self.set_brc(1, v);
                self.put_brs1(v);
            }
            MmrReg::Brs1 => self.put_brs1(v),
            // bits 23-16 at the lower address, its eight upper bits ignored (§2.9.2 note)
            MmrReg::RsaH(n) => self.put_rsa(
                n,
                (self.core.regs.rsa[usize::from(n)] & 0xFFFF) | u32::from(v & 0xFF) << 16,
            ),
            MmrReg::RsaL(n) => self.put_rsa(n, (self.core.regs.rsa[usize::from(n)] & !0xFFFF) | u32::from(v)),
            MmrReg::ReaH(n) => self.put_rea(
                n,
                (self.core.regs.rea[usize::from(n)] & 0xFFFF) | u32::from(v & 0xFF) << 16,
            ),
            MmrReg::ReaL(n) => self.put_rea(n, (self.core.regs.rea[usize::from(n)] & !0xFFFF) | u32::from(v)),
            MmrReg::Csr => self.put_csr(v),
            MmrReg::Rptc => self.put_rptc(v),
            MmrReg::Cdp => self.put_cdp(v),
            MmrReg::Cdph => self.set_page(Page::Cdph, v),
            MmrReg::Dp => self.put_dp(v),
            MmrReg::Dph => self.set_page(Page::Dph, v),
            MmrReg::Mdp05 => self.set_page(Page::Mdp05, v),
            MmrReg::Mdp67 => self.set_page(Page::Mdp67, v),
            MmrReg::Pdp => self.put_pdp(v & PDP_MASK),
            MmrReg::Ier1 => self.put_ier(1, v & IR1_MASK),
            MmrReg::Ifr1 => self.put_ifr(1, self.core.regs.ifr[1] & !(v & IR1_MASK)),
            MmrReg::Dbier(0) => self.put_dbier(0, v & IR0_MASK),
            MmrReg::Dbier(_) => self.put_dbier(1, v & IR1_MASK),
            MmrReg::Ivpd => self.put_ivpd(v),
            MmrReg::Ivph => self.put_ivph(v),
            MmrReg::Xpc => self.put_xpc(v & 0xFF),
            // the Lead3's acknowledgement word: the handlers' restores write it, and nothing changes
            MmrReg::Mmr37 if self.core.cfg.status == StatusLayout::Lead3 => {}
            MmrReg::Mmr37 => self.put_mmr37(v),
            MmrReg::Mmr5c => self.put_mmr5c(v),
            // never reached: `mmr::decode_write` stops a write to them (`L3-MMR-05`, `L3-MMR-1F`, `L3-MMR-RSVD`,
            // `R2-MMR-RSVD`)
            MmrReg::Test05 | MmrReg::Reserved => {}
        }
    }

    // ---- the stacks ------------------------------------------------------------------------------------------------

    /// The data stack's top: `SPH:SP` (both page models \[S for the Lead3\]).
    #[must_use]
    pub fn xsp(&self) -> Ea {
        let r = self.r();
        crate::exec::data_ea!(B, u32::from(r.sph()) << 16 | u32::from(r.sp()), self.core.cfg.page)
    }

    /// The system stack's top: `SPH:SSP`.
    #[must_use]
    pub fn xssp(&self) -> Ea {
        let r = self.r();
        crate::exec::data_ea!(B, u32::from(r.sph()) << 16 | u32::from(r.ssp()), self.core.cfg.page)
    }

    /// A stack word's write. An MMR is refused: a stack access (call, return, `INTR`, `TRAP`, push, pop) cannot reach
    /// the memory-mapped registers, a bus error after which "the functionality of the instruction … cannot be assured"
    /// (SPRU371F Table 6-20) \[C:doc\]. Under the BERR knob the write is dropped.
    fn stack_write(&mut self, ea: Ea, v: u16) -> Result<(), Stop> {
        if matches!(ea, Ea::Mmr(_)) {
            return self.refuse(ea, true);
        }
        self.write16(ea, v)
    }

    /// A stack word's read, refused at an MMR as [`Exec::stack_write`] (a read of 0 under the BERR knob).
    fn stack_read(&mut self, ea: Ea) -> Result<u16, Stop> {
        if matches!(ea, Ea::Mmr(_)) {
            return self.refuse(ea, false).map(|()| 0);
        }
        self.read16(ea)
    }

    /// `PSH`: SP down by one (SSP too in the 32-bit configuration), then the word at the new top.
    ///
    /// # Errors
    /// The write's stop; a top in the MMR block is refused (SPRU371F Table 6-20).
    pub fn push(&mut self, v: u16) -> Result<(), Stop> {
        self.move_sp(-1);
        let ea = crate::exec::data_ea!(
            B,
            u32::from(self.core.regs.sph) << 16 | u32::from(self.core.regs.sp),
            self.core.cfg.page,
        );
        self.stack_write(ea, v)
    }

    /// `POP`: the word at the top, then SP up by one (SSP too in the 32-bit configuration).
    ///
    /// # Errors
    /// The read's stop; a top in the MMR block is refused (SPRU371F Table 6-20).
    pub fn pop(&mut self) -> Result<u16, Stop> {
        let v = self.stack_read(self.xsp())?;
        self.move_sp(1);
        Ok(v)
    }

    /// A call's or an interrupt's save: SP and SSP down by one each, then `data` and `system` at the two stacks' tops,
    /// in parallel (SPRU371F §4.4) \[C:doc\].
    ///
    /// # Errors
    /// The writes' stops; a top in the MMR block is refused (SPRU371F Table 6-20).
    pub fn push_both(&mut self, data: u16, system: u16) -> Result<(), Stop> {
        let (sp, ssp) = (self.core.regs.sp.wrapping_sub(1), self.core.regs.ssp.wrapping_sub(1));
        if P && self.in_pair {
            self.pair_address(9, sp);
            self.pair_address(10, ssp);
        }
        (self.core.regs.sp, self.core.regs.ssp) = (sp, ssp);
        let sph = self.core.regs.sph;
        let (d, s) = (
            crate::exec::data_ea!(B, u32::from(sph) << 16 | u32::from(sp), self.core.cfg.page),
            crate::exec::data_ea!(B, u32::from(sph) << 16 | u32::from(ssp), self.core.cfg.page),
        );
        self.stack_write(s, system)?;
        self.stack_write(d, data)
    }

    /// A return's restore: the words at the data and system stacks' tops, then SP and SSP up by one each.
    ///
    /// # Errors
    /// The reads' stops; a top in the MMR block is refused (SPRU371F Table 6-20).
    pub fn pop_both(&mut self) -> Result<(u16, u16), Stop> {
        let s = self.stack_read(self.xssp())?;
        let d = self.stack_read(self.xsp())?;
        let (sp, ssp) = (self.core.regs.sp.wrapping_add(1), self.core.regs.ssp.wrapping_add(1));
        if P && self.in_pair {
            self.pair_address(9, sp);
            self.pair_address(10, ssp);
        }
        (self.core.regs.sp, self.core.regs.ssp) = (sp, ssp);
        Ok((d, s))
    }
}
