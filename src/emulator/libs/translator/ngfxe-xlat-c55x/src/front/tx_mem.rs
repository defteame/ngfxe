// SPDX-License-Identifier: MPL-2.0

//! **Memory and the I/O space through the block's context**: data addresses on the fast path and outside it (another
//! page's word, through the ports), reads and writes with their guards, the ports and their waits, a flow's cost.

use super::*;
use ngfxe_xlat::ir::Var;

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
    /// shared store) is read through the ports (`Ports::data_read`, the bus's read), its offset guarded past the MMRs
    /// (words 00h–5Fh of every page); page 0 takes the fast path ([`Tx::data`]).
    pub(super) fn data_far(&mut self, page: Val, off: Val) -> Translated<Val> {
        let Val::C(p) = page else {
            return self.data(page, off);
        };
        if p == 0 || (p == 1 && self.opts.pages > 1) {
            return self.data(page, off);
        }
        self.io_allowed(
            "another page's word (a bus access: the interpreter's)",
            "another page's word past a block's first bundle",
            "another page's word in a loop the block holds",
        )?;
        let ok = self.b.geu(off, Val::C(i64::from(MMR_END)));
        self.guard(ok)?;
        let a = self.b.or(off, Val::C((p & 0x7F) << 16));
        let a = self.b.copy(a);
        self.bundle.io.far_addrs.push(a);
        Ok(a)
    }

    /// Whether `a` is one of the bundle's addresses outside the internal RAM.
    pub(super) fn is_far(&self, a: Val) -> bool {
        self.bundle.io.far_addrs.contains(&a)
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

    /// Before a bus access (a far read, a port read): whether the bundle makes it here. One access a bundle (`two`
    /// refuses a second); the fetch's check and every formed address's write guard are taken ahead and all guards
    /// checked, since none may follow the access (a side exit would make it again). A refusal fails the bundle.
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
        self.after_bus_access(ok);
        self.bundle.io.read_done = true;
        Val::V(dst)
    }

    /// The guard a write to data word `a` takes: its page neither code nor slow.
    fn write_guard(&mut self, a: Val) -> Translated<()> {
        let at = self.attr_of(a);
        // the MMRs' bit too: the read's comparison is then one the write's byte answers
        let s = self.b.and(at, Val::C(i64::from(CODE | SLOW | MMR)));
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

    /// The running member writes data word `a` (held until the bundle commits); the code pages guarded.
    pub(super) fn write(&mut self, a: Val, v: Val) -> Translated<()> {
        if self.is_far(a) {
            return Err(no(
                "a write to another page (shared memory: an event, the interpreter's)",
            ));
        }
        if let Some(kind) = self.io_kind(a) {
            if self.bundle.io.inert {
                return Ok(());
            }
            self.bundle.io.accesses += 1;
            if self.bundle.io.accesses > 1 {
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

    /// After a bundle and its repeat's bookkeeping: if one of its port accesses waited, the block leaves at `pc`, so
    /// the dispatcher counts the waits with the bundle's cycles, as the interpreter does at its end.
    pub(super) fn waited_exit(&mut self, pc: u32) {
        if let Some(w) = self.bundle.io.wait.take() {
            let pc = i64::from(pc);
            let mut site = None;
            self.b.if_(
                w,
                |b| {
                    site = Some(b.exit_with(ExitKind::End, Val::C(pc), |_| {}));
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
