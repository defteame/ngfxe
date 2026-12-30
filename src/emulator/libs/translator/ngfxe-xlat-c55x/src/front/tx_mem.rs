// SPDX-License-Identifier: MPL-2.0

//! **Memory and the I/O space through the block's context**: data addresses on the fast path and outside it (another
//! page's word, through the ports), reads and writes with their guards, the ports and their waits, a flow's cost.

use super::*;
use ngfxe_xlat::ir::Var;

/// The registers a pointer that is a counter is read on ([`Tx::low_data`]): the interrupt and status registers at 0 to 7
/// (SPRU371F Table 2-2).
const LOW_MMRS: u8 = 8;

impl Tx {
    /// A guarded fast-path data word address from page `page` and 16-bit offset `off`: the internal RAM, not an MMR, a
    /// plain-memory page (when some are not). The address is the offset in page 0; past page 0, the page sits above its
    /// 16 bits ([`FrontOptions::pages`]).
    pub(super) fn data(&mut self, page: Val, off: Val) -> Translated<Val> {
        let a = match page {
            Val::C(0) => off,
            _ if self.opts.pages > 1 => self.past_page_0(page, off)?,
            Val::C(_) => return Err(no("a data page other than 0")),
            p @ Val::V(_) => {
                // a page the block wrote (a context restore through the MMRs): the fast path's page guarded to 0
                let ok = self.b.eqz(p);
                self.guard(ok)?;
                off
            }
        };
        if self.opts.slow_pages {
            // the MMRs and a slow page from the granule's byte
            let at = self.attr_of(a);
            let s = self.b.and(at, Val::C(i64::from(SLOW | MMR)));
            let ok = self.b.eqz(s);
            self.guard(ok)?;
        } else {
            let ok = self.b.geu(off, Val::C(i64::from(MMR_END)));
            self.guard(ok)?;
        }
        self.bundle.formed.push(a);
        Ok(a)
    }

    /// A word of page 0 at `off` to be read, a register or memory as the run finds it: one of the first [`LOW_MMRS`]
    /// registers, or a word on the fast path as [`Tx::data`]'s. The registers past them are the interpreter's. For a
    /// pointer that is a counter elsewhere, read through for the sake of the bundle's other effects (a multiply that
    /// steps CDP by T0): it changes from pass to pass, so no variant can hold it.
    pub(super) fn low_data(&mut self, off: Val) -> Translated<Val> {
        let low = self.b.ltu(off, Val::C(i64::from(LOW_MMRS)));
        let memory = if self.opts.slow_pages {
            let at = self.attr_of(off);
            let s = self.b.and(at, Val::C(i64::from(SLOW | MMR)));
            self.b.eqz(s)
        } else {
            self.b.geu(off, Val::C(i64::from(MMR_END)))
        };
        let ok = self.b.or(low, memory);
        self.guard(ok)?;
        self.bundle.low = Some((off, low));
        self.bundle.formed.push(off);
        Ok(off)
    }

    /// The word at `a`, which [`Tx::low_data`] formed: the register where `low`, else memory (counted as a read there).
    fn read_low(&mut self, a: Val, low: Val) -> Val {
        let memory = self.b.eqz(low);
        let m = self.member();
        let at = m.writes.len();
        m.reads.push((at, Some(memory)));
        let mut v = self.b.read(a, Acc::BE16);
        for k in 0..LOW_MMRS {
            match rows::mmr_read(self, k) {
                Ok(r) => {
                    let here = self.b.eq(a, Val::C(i64::from(k)));
                    v = self.b.select(here, r, v);
                }
                Err(e) => self.bundle.mmr_fail = Some(e.0),
            }
        }
        v
    }

    /// A window past page 0 ([`Tx::data`]): the address of offset `off` in page `page` (a page the block wrote is
    /// guarded to the window). Out of line: a one-page block never comes here, and [`Tx::data`] runs for every data
    /// address.
    #[cold]
    #[inline(never)]
    fn past_page_0(&mut self, page: Val, off: Val) -> Translated<Val> {
        match page {
            Val::C(1) => Ok(self.b.or(off, Val::C(1 << 16))),
            Val::C(_) => Err(no("a data page past the window")),
            p @ Val::V(_) => {
                let ok = self.b.bin(Bin::LtU, p, Val::C(2));
                self.guard(ok)?;
                let hi = self.b.shl(p, 16);
                Ok(self.b.or(off, hi))
            }
        }
    }

    /// The page of fast-path address `a` ([`Tx::data`]): 0 but past page 0.
    pub(super) fn page_of(&mut self, a: Val) -> Val {
        if self.opts.pages > 1 {
            self.b.shru(a, 16)
        } else {
            Val::C(0)
        }
    }

    /// The attributes of data word `a`'s granule ([`crate::frame::Part::attr`]), loaded once per address and bundle:
    /// one byte answers every guard of an access (an MMR, a slow page, a code page).
    fn attr_of(&mut self, a: Val) -> Val {
        if let Some(&(_, at)) = self.bundle.attrs.iter().find(|(x, _)| *x == a) {
            return at;
        }
        let g = self.b.shru(a, 5);
        let at = self.b.attr(g);
        self.bundle.attrs.push((a, at));
        at
    }

    /// A data word address that may lie outside the internal RAM: a constant page other than 0 (external memory, a
    /// shared store) is read through the ports (`Ports::data_read`, the bus's read; a long word's both words with
    /// `Ports::data_read2`, [`Tx::read_long`]), its offset guarded past the MMRs (words 00h–5Fh of every page, so a
    /// long word's second word, at the offset with bit 0 flipped, is past them too; none there on a core of revision
    /// 2's page model); page 0 takes the fast path ([`Tx::data`]).
    pub(super) fn data_far(&mut self, page: Val, off: Val) -> Translated<Val> {
        let Some(p) = self.page_outside(page) else {
            return self.data(page, off);
        };
        self.far_allowed()?;
        // revision 2's MMRs lie in page 0 alone (SPRU371F §3.1)
        if !self.rev2() {
            let ok = self.b.geu(off, Val::C(i64::from(MMR_END)));
            self.guard(ok)?;
        }
        let a = self.b.or(off, Val::C((p & 0x7F) << 16));
        let a = self.b.copy(a);
        self.bundle.io.far_addrs.push(a);
        Ok(a)
    }

    /// The page `page` where the block knows it and the internal RAM's window does not hold it.
    pub(super) const fn page_outside(&self, page: Val) -> Option<i64> {
        match page {
            Val::C(p) if p != 0 && !(p == 1 && self.opts.pages > 1) => Some(p),
            _ => None,
        }
    }

    /// Whether a bundle that reaches the I/O space may be a block-repeat loop's last ([`BusRules::FAR_WRITES`], whose
    /// hot writes sit there): an I/O repeat at the loop's end, or the loop's plain last bundle, each iteration held to
    /// the step's edge, the BRC tripwire guarded before the bundle, a waited access ending the block on each way out
    /// (`loops::loop_end`). Without the rule such a bundle stays the interpreter's.
    pub(super) fn io_at_loop_end(&self) -> bool {
        self.opts.bus.has(BusRules::FAR_WRITES)
    }

    /// Whether a call may run inside a running block repeat and a return restore one ([`BusRules::FAR_WRITES`], TIKU's,
    /// whose hot loops call subroutines): the call saves the loop context and clears it as the core does
    /// (`flow::save_return`), so the callee runs outside the loops; a return restores a context of external levels
    /// alone (no single repeat, no local loop, so the queue stays empty), else it stays the interpreter's. Without the
    /// rule such a call and such a return are the interpreter's.
    pub(super) fn calls_in_loops(&self) -> bool {
        self.opts.bus.has(BusRules::FAR_WRITES)
    }

    /// Whether the rows of an operating system's context switch run in blocks ([`BusRules::FAR_WRITES`], TIKU's, whose
    /// scheduler switches tasks in hot code): the loads of SP and SSP (`MOV k16, SP/SSP`, `MOV Smem, SP/SSP`; with
    /// `MOV SP, Smem` in the same pair, a swap) and RETA's store and load with CFCT (`MOV RETA, dbl(Lmem)`,
    /// `MOV dbl(Lmem), RETA`), which flush the pipeline. Without the rule those rows stay the interpreter's.
    pub(super) fn context_switches(&self) -> bool {
        self.opts.bus.has(BusRules::FAR_WRITES)
    }

    /// Whether `a` is one of the bundle's addresses outside the internal RAM.
    pub(super) fn is_far(&self, a: Val) -> bool {
        self.bundle.io.far_addrs.contains(&a)
    }

    /// Whether the block may read another page's word here: as it may reach the I/O space ([`Tx::io_allowed`]); with
    /// [`BusRules::FAR_READS`] under [`IoMode::FirstBundle`] also past the block's first bundle outside the loops it
    /// holds, the step crossed first where the bundle starts past the edge (`loops::cross_guard`: the interpreter
    /// crosses there before the bundle, and its bus answers the read at that step).
    fn far_allowed(&mut self) -> Translated<()> {
        let in_loop = "another page's word in a loop the block holds";
        if self.opts.bus.has(BusRules::FAR_READS)
            && self.opts.io == IoMode::FirstBundle
            && self.bundles != 0
            && !self.io_loop
        {
            if self.b.loops != 0 {
                return Err(no(in_loop));
            }
            // once a bundle; after a bus access the read is a second one, which fails the bundle anyway
            if !self.bundle.io.crossed && !self.bundle.io.read_done {
                self.bundle.io.crossed = true;
                let pc = self.bundle.bpc;
                loops::cross_guard(self, pc);
            }
            return Ok(());
        }
        self.io_allowed(
            "another page's word (a bus access: the interpreter's)",
            "another page's word past a block's first bundle",
            in_loop,
        )
    }

    /// Whether the block may reach outside the internal RAM here ([`IoMode`]); else the refusal: `never` where it may
    /// not at all, `past` past a block's first bundle, `in_loop` in a loop the block holds.
    fn io_allowed(&self, never: &'static str, past: &'static str, in_loop: &'static str) -> Translated<()> {
        match self.opts.io {
            IoMode::Never => return Err(no(never)),
            IoMode::FirstBundle if self.bundles != 0 && !self.io_loop => return Err(no(past)),
            _ => {}
        }
        if self.b.loops != 0 && !self.io_loop {
            return Err(no(in_loop));
        }
        Ok(())
    }

    /// Whether a member of the bundle may write data memory: its syntax names a word as what it writes, or it changes
    /// the word it reads, or pushes. One held to write none that does has its write refused past a bus access
    /// ([`Tx::guard`]), so this decides which guards are taken ahead and never what a block does.
    fn may_store(&self) -> bool {
        const WORDS: [&str; 4] = ["{M}", "{m}", "{n}", "{c}"];
        const CHANGES: [&str; 9] = [
            "BSET",
            "BCLR",
            "BNOT",
            "BTSTSET",
            "BTSTCLR",
            "BTSTNOT",
            "MACM[r:R]Z",
            "PSH",
            "CALL",
        ];
        let last = |part: &str| {
            part.rsplit(", ")
                .next()
                .is_some_and(|to| WORDS.iter().any(|w| to.contains(w)))
        };
        self.bundle
            .syntax
            .iter()
            .any(|s| s.split(" :: ").any(last) || CHANGES.iter().any(|c| s.starts_with(c)) || s.contains("copr("))
    }

    /// Before a bus access (a far read, a port read): whether the bundle makes it here. One access a bundle (`two`
    /// refuses a second); the fetch's check and, where the bundle may store, every formed address's write guard are
    /// taken ahead and all guards checked, since none may follow the access (a side exit would make it again). Where it
    /// stores nothing, a word it reads may lie beside code. A refusal fails the bundle.
    fn before_bus_access(&mut self, two: &'static str) -> bool {
        if self.bundle.io.inert {
            return false;
        }
        self.bundle.io.accesses += 1;
        if self.bundle.io.accesses > 1 {
            self.bundle.io.fail = Some(two);
            return false;
        }
        if let Err(e) = self.fill_to_guard() {
            self.bundle.io.fail = Some(e.0);
            return false;
        }
        if self.may_store() {
            let formed = core::mem::take(&mut self.bundle.formed);
            for &f in &formed {
                if !self.bundle.write_guarded.contains(&f) {
                    if let Err(e) = self.write_guard(f) {
                        self.bundle.io.fail = Some(e.0);
                        return false;
                    }
                    self.bundle.write_guarded.push(f);
                }
            }
            self.bundle.formed = formed;
        }
        if let Err(e) = self.flush_guards() {
            self.bundle.io.fail = Some(e.0);
            return false;
        }
        true
    }

    /// **After a bus access** that answered `ok`: a wait is noted; a refusal (a fault, a stall) exits at the bundle as
    /// the interpreter meets it.
    pub(super) fn after_bus_access(&mut self, ok: Var) {
        let w = self.b.eq(Val::V(ok), Val::C(2));
        self.note_wait(w);
        let bad = self.b.eqz(Val::V(ok));
        let pc = i64::from(self.bundle.bpc);
        self.b.if_(
            bad,
            |b| {
                b.exit_with(ExitKind::Side, Val::C(pc), |_| {});
            },
            |_| {},
        );
    }

    /// A read of another page's word through the ports (`Exec::read16` of `Ea::Data` beyond the internal RAM).
    fn far_read(&mut self, a: Val) -> Val {
        if !self.before_bus_access("two bus accesses in one bundle") {
            return Val::C(0);
        }
        let (dst, ok) = (self.b.var(), self.b.var());
        let at = self.op_pc;
        self.b.emit(ngfxe_xlat::ir::Inst::FarRead { dst, ok, word: a, at });
        self.b.bits_of(dst, 16);
        self.after_bus_access(ok);
        self.bundle.io.read_done = true;
        self.bundle.io.far_read = true;
        Val::V(dst)
    }

    /// A read of another page's long word through the ports (`Exec::read32` of `Ea::Data` beyond the internal RAM,
    /// `a` from [`Tx::data_far`]): both words in one access ([`ngfxe_xlat::ir::Inst::FarRead2`]), as (high, low), the
    /// high word the one at `a`.
    pub(super) fn read_long(&mut self, a: Val) -> (Val, Val) {
        if !self.before_bus_access("two bus accesses in one bundle") {
            return (Val::C(0), Val::C(0));
        }
        let (dst, ok) = (self.b.var(), self.b.var());
        let at = self.op_pc;
        self.b.emit(ngfxe_xlat::ir::Inst::FarRead2 { dst, ok, word: a, at });
        self.b.bits_of(dst, 32);
        self.after_bus_access(ok);
        self.bundle.io.read_done = true;
        self.bundle.io.far_read = true;
        let hi = self.b.shru(Val::V(dst), 16);
        let lo = self.b.and(Val::V(dst), Val::C(0xFFFF));
        (hi, lo)
    }

    /// Whether the bundle may write a port after its one access, a read of another page's word
    /// ([`BusRules::PORT_BESIDE_READ`]).
    fn port_beside_read(&self) -> bool {
        self.opts.bus.has(BusRules::PORT_BESIDE_READ) && self.one_far_read()
    }

    /// Whether the bundle's one bus access so far is a read of another page's word.
    const fn one_far_read(&self) -> bool {
        self.bundle.io.far_read && self.bundle.io.accesses == 1
    }

    /// The mark in a write's `at` that its bundle read another page's word before it ([`crate::READ_BESIDE`]), else 0.
    pub(super) const fn beside_read(&self) -> u32 {
        if self.bundle.io.far_read { crate::READ_BESIDE } else { 0 }
    }

    /// The guard a write to data word `a` takes: its page neither code nor slow; for runs apart
    /// ([`BusRules::PRIVATE_RUNS`]), nor a granule the run has not saved where the frame's `wextra` says so
    /// ([`crate::frame::SAVE`] in such a run).
    fn write_guard(&mut self, a: Val) -> Translated<()> {
        let at = self.attr_of(a);
        // the MMRs' bit too: the read's comparison is then one the write's byte answers
        let bits = Val::C(i64::from(CODE | SLOW | MMR));
        let mask = if self.opts.bus.has(BusRules::PRIVATE_RUNS) {
            let x = self.b.ld(Field::WEXTRA);
            self.b.or(bits, x)
        } else {
            bits
        };
        let s = self.b.and(at, mask);
        let ok = self.b.eqz(s);
        self.guard(ok)
    }

    /// Reads data word `a` (a fast-path address, or an MMR by `mmap()`).
    pub(super) fn read(&mut self, a: Val) -> Val {
        if let Some(kind) = self.io_kind(a) {
            return self.port_read(a, kind);
        }
        if self.is_far(a) {
            return self.far_read(a);
        }
        if let Some((_, low)) = self.bundle.low.filter(|&(w, _)| w == a) {
            return self.read_low(a, low);
        }
        if let Val::C(x) = a
            && x & rows::MMR_TAG != 0
        {
            // an MMR: its register as the member reads it; one the translator does not map makes the bundle fail
            return match rows::mmr_read(self, (x & 0x7F) as u8) {
                Ok(v) => v,
                Err(e) => {
                    self.bundle.mmr_fail = Some(e.0);
                    Val::C(0)
                }
            };
        }
        let m = self.member();
        let at = m.writes.len();
        m.reads.push((at, None));
        self.b.read(a, Acc::BE16)
    }

    /// Counts a write of another page's word or long word: the bundle's one bus access, or the one beside its read of
    /// such a word ([`BusRules::WORD_BESIDE_READ`]).
    fn far_write_beside(&mut self) -> Translated<()> {
        let beside = self.opts.bus.has(BusRules::WORD_BESIDE_READ) && self.one_far_read();
        self.bundle.io.accesses += 1;
        if self.bundle.io.accesses > 1 && !beside {
            return Err(no("two bus accesses in one bundle (another page's word written)"));
        }
        Ok(())
    }

    /// The running member writes the long word at `a` ([`Tx::data`], or [`Tx::data_far`] with [`Tx::long_far`]), `hi`
    /// there and `lo` at bit 0 flipped: in another page both in one access, refused as one.
    pub(super) fn write_long(&mut self, a: Val, hi: Val, lo: Val) -> Translated<()> {
        if !self.is_far(a) {
            self.write(a, hi)?;
            let second = self.b.xor(a, Val::C(1));
            return self.write(second, lo);
        }
        if self.bundle.io.inert {
            return Ok(());
        }
        self.far_write_beside()?;
        let hi = self.b.shl(hi, 16);
        let v = self.b.or(hi, lo);
        let (a, v) = (self.b.copy(a), self.b.copy(v));
        self.member().writes.push(Wr::FarLong(a, v));
        Ok(())
    }

    /// The running member writes data word `a` (held until the bundle commits); the code pages guarded.
    pub(super) fn write(&mut self, a: Val, v: Val) -> Translated<()> {
        if self.is_far(a) {
            if !self.opts.bus.has(BusRules::FAR_WRITES) {
                return Err(no(
                    "a write to another page (shared memory: an event, the interpreter's)",
                ));
            }
            // the bundle's one bus access, made at the commit (a refusal there leaves with nothing written)
            if self.bundle.io.inert {
                return Ok(());
            }
            self.far_write_beside()?;
            let (a, v) = (self.b.copy(a), self.b.copy(v));
            self.member().writes.push(Wr::Far(a, v));
            return Ok(());
        }
        if let Some(kind) = self.io_kind(a) {
            if self.bundle.io.inert {
                return Ok(());
            }
            let beside = self.port_beside_read();
            self.bundle.io.accesses += 1;
            if self.bundle.io.accesses > 1 && !beside {
                return Err(no("two port accesses in one bundle"));
            }
            self.bundle.io.dir |= match kind {
                1 => 2,
                2 => 8,
                _ => 0,
            };
            let (a, v) = (self.b.copy(a), self.b.copy(v));
            self.member().writes.push(Wr::Port(a, v));
            return Ok(());
        }
        if let Val::C(x) = a
            && x & rows::MMR_TAG != 0
        {
            if self.bundle.xmem_mmr {
                return Err(no(
                    "a write to an MMR through a soft-dual packet's Xmem (the interpreter stops)",
                ));
            }
            return rows::mmr_write(self, (x & 0x7F) as u8, v);
        }
        if !self.bundle.write_guarded.contains(&a) {
            self.write_guard(a)?;
        }
        // copies: the address may be a pointer's own variable, which the commit's register writes change first
        let (a, v) = (self.b.copy(a), self.b.copy(v));
        self.member().writes.push(Wr::Mem(a, v, None));
        Ok(())
    }

    /// An I/O address for the bundle's operand: port `port` (16 bits), reached as `kind` (0 `port(#k16)`, 1 under
    /// `readport()`, 2 under `writeport()`), where the block may reach the I/O space ([`IoMode`]).
    pub(super) fn io_addr(&mut self, port: Val, kind: u8) -> Translated<Val> {
        self.io_allowed(
            "I/O (a device's: the interpreter's)",
            "I/O past a block's first bundle (an event: a block starts at it)",
            "I/O in a loop the block holds",
        )?;
        let p = self.b.zext(port, 16);
        let p = self.b.copy(p);
        self.bundle.io.addrs.push((p, kind));
        Ok(p)
    }

    /// Notes that a port access of the bundle waited when `w` (0/1).
    pub(super) fn note_wait(&mut self, w: Val) {
        let w = match self.bundle.io.wait {
            Some(v) => self.b.or(v, w),
            None => w,
        };
        self.bundle.io.wait = Some(self.b.copy(w));
    }

    /// After a bundle and its repeat's bookkeeping: if one of its bus accesses waited, the block ends at `pc`. The
    /// dispatcher then counts the waits with the bundle's cycles, as the interpreter does at its end, and asks the bus
    /// whether it wants the core back; that end is never a chain point (`waited_sites`). With
    /// [`BusRules::WAITS_IN_CODE`] the block asks and counts first ([`ngfxe_xlat::ir::Inst::Waits`]): where the bus
    /// wants the core back, the same end; else the waits in its cycles and an end as any other, a chain point.
    pub(super) fn waited_exit(&mut self, pc: u32) {
        if let Some(w) = self.bundle.io.wait.take() {
            let pc = i64::from(pc);
            let in_code = self.opts.bus.has(BusRules::WAITS_IN_CODE);
            let mut site = None;
            self.b.if_(
                w,
                |b| {
                    if !in_code {
                        site = Some(b.exit_with(ExitKind::End, Val::C(pc), |_| {}));
                        return;
                    }
                    let c = b.var();
                    b.emit(ngfxe_xlat::ir::Inst::Waits { dst: c });
                    let back = b.bin(Bin::LtS, Val::V(c), Val::C(0));
                    b.if_(
                        back,
                        |b| {
                            site = Some(b.exit_with(ExitKind::End, Val::C(pc), |_| {}));
                        },
                        |_| {},
                    );
                    b.count_val(CYCLES, Val::V(c));
                    b.exit_with(ExitKind::End, Val::C(pc), |_| {});
                },
                |_| {},
            );
            self.waited_sites.extend(site);
        }
    }

    /// How the operand at address `a` reaches the I/O space, if it is one of the bundle's I/O addresses.
    pub(super) fn io_kind(&self, a: Val) -> Option<u8> {
        self.bundle.io.addrs.iter().find(|(x, _)| *x == a).map(|&(_, k)| k)
    }

    /// A port read (`Exec::read16` of `Ea::Io`).
    fn port_read(&mut self, a: Val, kind: u8) -> Val {
        if !self.before_bus_access("two port accesses in one bundle") {
            return Val::C(0);
        }
        self.bundle.io.dir |= match kind {
            1 => 1,
            2 => 4,
            _ => 0,
        };
        let (dst, ok) = (self.b.var(), self.b.var());
        let at = self.op_pc;
        self.b.emit(ngfxe_xlat::ir::Inst::PortRead { dst, ok, port: a, at });
        self.b.bits_of(dst, 16);
        self.after_bus_access(ok);
        self.bundle.io.read_done = true;
        Val::V(dst)
    }

    pub(super) fn charge_flow(
        &mut self,
        taken: CostClass,
        cond: Val,
        target: Val,
        not_taken: CostClass,
    ) -> Translated<()> {
        let m = self.member();
        if m.jump.is_some() {
            return Err(no("two flow changes"));
        }
        m.jump = Some(Jump {
            cond,
            target,
            taken,
            not_taken,
        });
        Ok(())
    }
}
