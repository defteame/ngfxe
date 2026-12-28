// SPDX-License-Identifier: MPL-2.0

//! A parallel pair: its views and logs, its run by the pipeline's phases (`run_pair`), and a member's writes.

use super::*;

impl Default for Scratch {
    fn default() -> Scratch {
        Scratch {
            writes: [MemberWrites::default(); 2],
            staged: [Staged {
                ea: Ea::Data(0),
                value: 0,
                member: 0,
            }; MAX_STAGED],
            nstaged: 0,
            written: [0; MAX_WRITTEN],
            nwritten: 0,
            written_overflow: false,
            logs: [Log {
                mask: 0,
                start: [0; field::IDS],
            }; 2],
            b_first: false,
            over: [(0, 0); 2],
            nover: 0,
            files: [Regs::zero(); 2],
            own_ad: [false; 2],
        }
    }
}

impl Scratch {
    /// [`Scratch::log`] out of line, for the accessors' writers.
    #[inline(never)]
    pub(super) fn log_write(&mut self, m: usize, id: u32, old: u64) {
        self.log(m, id, old);
    }

    /// Shows a member's address-phase write of address register `k` as `v` in its views but [`View::PairStart`].
    fn note_address(&mut self, k: u8, v: u16) {
        for f in 0..2 {
            if self.own_ad[f] {
                put_address_register(&mut self.files[f], k, v);
            }
        }
    }

    /// Logs member `m`'s write of register `id`; only its first write keeps `old`.
    #[inline(always)]
    fn log(&mut self, m: usize, id: u32, old: u64) {
        let l = &mut self.logs[m & 1];
        if l.mask & 1 << id == 0 {
            l.mask |= 1 << id;
            l.start[id as usize] = old;
        }
    }

    /// Register `id`'s value before the pair (`live` its value now): the first runner's log, then the second's.
    fn pair_start(&self, id: u32, live: u64) -> u64 {
        let f = usize::from(self.b_first);
        self.logs[f].start_or(id, self.logs[f ^ 1].start_or(id, live))
    }

    /// Builds register file `k` for member `m`'s `view` from `live`: logged registers at their values before the pair,
    /// the first member's overrides, then the partner's address-phase writes in [`View::AfterAddress`]. The member's
    /// own address-phase writes come as it makes them.
    fn build(&mut self, k: usize, view: View, m: usize, live: &Regs) {
        self.files[k] = *live;
        self.own_ad[k] = matches!(view, View::Start | View::Mid | View::AfterAddress);
        // the partner's address-phase writes, which [`View::AfterAddress`] shows
        let ad = if view == View::AfterAddress {
            self.writes[m ^ 1].ad
        } else {
            0
        };
        if matches!(view, View::Start | View::PairStart | View::AfterAddress) {
            // a register a member logged: its log holds its value before the pair
            let mut w = (self.logs[0].mask | self.logs[1].mask) & !as_fields(ad);
            while w != 0 {
                let id = w.trailing_zeros();
                let v = self.pair_start(id, 0);
                put(&mut self.files[k], id, v);
                w &= w - 1;
            }
        }
        if view == View::Start {
            for n in 0..usize::from(self.nover) {
                let (id, v) = self.over[n];
                put(&mut self.files[k], u32::from(id), v);
            }
        }
        let mut b = ad;
        while b != 0 {
            let j = b.trailing_zeros() as u8;
            put_address_register(&mut self.files[k], j, self.writes[m ^ 1].values[usize::from(j)]);
            b &= b - 1;
        }
    }

    /// Drops the pre-decoded code the last bundle wrote over (all of it when the words were too many to list).
    pub(crate) fn drop_code<B: C55xBus>(&self, cache: &mut crate::predecode::Cache<B>) {
        if self.written_overflow {
            cache.flush();
            return;
        }
        for &w in &self.written[..usize::from(self.nwritten)] {
            cache.invalidate(w << 1, (w << 1) + 2);
        }
    }
}

impl<'a, B: C55xBus, const P: bool> Exec<'a, B, P> {
    // ---- the pair ----------------------------------------------------------------------------------------------

    /// Begins a parallel pair: memory writes are held and register writes noted from here on.
    pub(crate) fn begin_pair(&mut self) {
        // only a pair's context runs a pair: a lone bundle's has no views
        assert!(P, "a pair runs in a pair's context");
        self.in_pair = true;
        self.xmem_mmr = false;
        self.ymem_mmr = None;
        let s = &mut *self.core.scratch;
        s.writes = [MemberWrites::default(); 2];
        s.nstaged = 0;
        s.logs[0].mask = 0;
        s.logs[1].mask = 0;
        s.b_first = false;
        s.nover = 0;
    }

    /// A soft-dual member's dual operand reached MMR `mmr`, a word's (`word`) or a long word's. Which buses a Lead3
    /// soft-dual's operands take is open, but both readings give the first member's Xmem read the D bus: US 6,658,578
    /// (Table 47) for a soft-dual's, SPRU371F (Table 6-20) for revision 2's dual instructions, where the D bus reaches
    /// the MMRs; the A-DSP's video player reads AC2L so (the delta register's `L3-SD-XMEM-MMR`) \[D\]. So the first's
    /// word access goes through and is noted, and a write through it stops ([`Exec::write16`]).
    ///
    /// The second member's Ymem is read on the C bus by both readings, which reaches no MMR: its word read raises the
    /// bus error and goes on ([`Exec::ymem_bus_error`]), as the core of US 6,658,578 (section 6) and SPRU371F's Table
    /// 6-20 have it and as the firmware meets it (`L3-SD-YMEM-MMR`) \[D\]; a write through it stops, as the Xmem's
    /// does. A long word (which takes both read buses) stops (`L3-SD-UNDECIDED` (8)) \[U\].
    ///
    /// # Errors
    /// [`Stop::Invalid`] for the accesses the evidence leaves open.
    pub(crate) fn soft_dual_mmr(&mut self, mmr: u8, word: bool) -> Result<(), Stop> {
        if !word {
            return Err(Stop::Invalid(
                "an MMR's long word reached through a soft-dual packet's Xmem or Ymem: a long read takes both read \
                 buses, and the buses a long write takes are open (L3-SD-UNDECIDED) [U]",
            ));
        }
        if self.member == 0 {
            self.xmem_mmr = true;
        } else {
            self.ymem_mmr = Some(mmr);
        }
        Ok(())
    }

    /// The pair's second member runs first (an address-phase row): its log's starts are the pair's.
    pub(crate) fn second_first(&mut self) {
        self.core.scratch.b_first = true;
    }

    /// Readies the pair's member `i` (0 the first, 1 the second) at `pc` to run: it reads through the `read` view and
    /// forms its addresses through the `address` view.
    pub(crate) fn member(&mut self, i: usize, pc: u32, read: View, address: View) {
        self.member = i;
        self.pc = pc;
        let (s, live) = (&mut *self.core.scratch, &self.core.regs);
        s.own_ad = [false; 2];
        let mut next = 0;
        self.rfile = if read == View::Live {
            0
        } else {
            s.build(next, read, i & 1, live);
            next += 1;
            1
        };
        self.afile = if address == read {
            self.rfile
        } else if address == View::Live {
            0
        } else {
            s.build(next, address, i & 1, live);
            next as u8 + 1
        };
    }

    /// Register file `k` ([`Exec::rfile`]): the live registers, or a view's.
    #[must_use]
    #[inline(always)]
    pub(super) fn file(&self, k: u8) -> &Regs {
        // a lone bundle's context reads the live registers alone (no view to choose)
        if !P || k == 0 {
            &self.core.regs
        } else {
            &self.core.scratch.files[usize::from(k - 1) & 1]
        }
    }

    /// Sets register `id` to `v` in the first member's [`View::Start`].
    fn override_register(&mut self, id: u32, v: u64) {
        let s = &mut *self.core.scratch;
        s.over[usize::from(s.nover)] = (id as u8, v);
        s.nover += 1;
    }

    /// Writes BRCn's tripwire memory ([`FlowState::brc_seen`]).
    pub(crate) fn put_brc_seen(&mut self, n: u8, v: u16) {
        let i = usize::from(n & 1);
        if P && self.in_pair {
            let old = self.core.regs.flow.brc_seen[i];
            self.core.scratch.log(self.member, field::brc_seen(n), u64::from(old));
        }
        self.core.regs.flow.brc_seen[i] = v;
    }

    /// Writes [`FlowState::ibq`], the queue a running local loop occupies.
    pub(crate) fn put_ibq(&mut self, q: [u32; 2]) {
        if P && self.in_pair {
            let old = self.core.regs.flow.ibq;
            for n in 0..2u8 {
                self.core
                    .scratch
                    .log(self.member, field::ibq(n), u64::from(old[usize::from(n)]));
            }
        }
        self.core.regs.flow.ibq = q;
    }

    /// The registers member `i`'s run changed that no writer noted, as bits of [`field`]'s first 66: logged ones whose
    /// value now differs from the one before its first write.
    #[must_use]
    pub(crate) fn changed(&self, i: usize) -> u128 {
        let (l, w) = (&self.core.scratch.logs[i & 1], &self.core.scratch.writes[i & 1]);
        // [`Exec::phases`] counts noted, address-phase and accumulator writes whatever their values
        let mut m = l.mask & field::FIELDS & !w.regs & !field::ACCUMULATORS & !as_fields(w.ad);
        let mut out = 0u128;
        while m != 0 {
            let id = m.trailing_zeros();
            if l.start[id as usize] != get(&self.core.regs, id) {
                out |= 1 << id;
            }
            m &= m - 1;
        }
        out
    }

    /// Status register `n` (0–3, `ST0_55`'s DP field included) as it was before member `i` first wrote it.
    fn status_before(&self, i: usize, n: u8) -> u16 {
        let (l, r) = (&self.core.scratch.logs[i & 1], &self.core.regs);
        let st = l.start_or(field::st(n), u64::from(r.st[usize::from(n & 3)])) as u16;
        if n & 3 == 0 {
            let dp = l.start_or(field::DP, u64::from(r.dp)) as u16;
            (st & !DP_FIELD) | (dp >> 7)
        } else {
            st
        }
    }

    /// The live registers, whatever view the running member reads.
    #[must_use]
    #[inline(always)]
    pub(crate) fn live(&self) -> Seen<'_> {
        Seen::of(&self.core.regs)
    }

    /// `L3-DUAL-ONE-MOD` across a soft-dual packet's two members (the delta register's `L3-SD-MEM`), Lead3 page model
    /// only: an auxiliary register both members' dual operands leave at one value in the address phase is written
    /// once, as a dual instruction's Xmem and Ymem write it once (the address engine's commit rule). Two values stay
    /// two writes (a stop).
    pub(crate) fn one_mod_across(&mut self) {
        if self.core.cfg.page != PageModel::Lead3Mdp {
            return;
        }
        let (a, b) = (self.core.scratch.writes[0], self.core.scratch.writes[1]);
        for id in 0..8u8 {
            let bit = 1u16 << id;
            if a.ad & b.ad & bit != 0 && a.values[usize::from(id)] == b.values[usize::from(id)] {
                self.core.scratch.writes[1].ad &= !bit;
                self.core.scratch.writes[1].merged |= bit;
            }
        }
    }

    /// Puts back the first member's execute-phase value in each register a soft-dual packet's second member wrote in
    /// the address phase and the first in the execute phase (`first_execute`). The address phase comes first, but the
    /// core runs the first member whole before the second, whose pointer update would otherwise land last
    /// (`SUB *AR1-, T1, AR1 || MOV *AR1-, BSA01`: AR1 gets the difference).
    pub(crate) fn execute_after_address(&mut self, first_execute: u128) {
        let ad = self.core.scratch.writes[1].ad;
        for id in 0..11u8 {
            let f = AD_FIELDS[usize::from(id)];
            if ad & 1 << id != 0 && first_execute & 1 << f != 0 {
                let mid = self.core.scratch.logs[1].start_or(f, get(&self.core.regs, f)) as u16;
                put_address_register(&mut self.core.regs, id, mid);
            }
        }
    }

    /// Member `i`'s address-phase write of pointer `p`, if it made one.
    #[must_use]
    pub(crate) fn address_write(&self, i: usize, p: Ptr) -> Option<u16> {
        let id = match p {
            Ptr::Ar(n) => n & 7,
            Ptr::Cdp => 8,
        };
        let w = &self.core.scratch.writes[i & 1];
        (w.ad & 1 << id != 0).then(|| w.values[usize::from(id)])
    }

    /// Member `i`'s address-phase register writes as bits of [`field`].
    fn address_fields(&self, i: usize) -> u128 {
        as_fields(self.core.scratch.writes[i].ad)
    }

    /// Notes that the pair's running member wrote register `f` ([`field`]), whatever the value, as the N-version
    /// reference logs every write.
    pub(crate) fn wrote(&mut self, f: u32) {
        if P && self.in_pair {
            self.core.scratch.writes[self.member].regs |= 1 << f;
        }
    }

    /// What member `i` wrote in each phase: an address-phase row all in the address phase; another row its address
    /// registers there and the rest in the execute phase. `changed` adds the writes no writer noted.
    #[must_use]
    pub(crate) fn phases(&self, i: usize, address_row: bool, changed: u128) -> Phases {
        let w = &self.core.scratch.writes[i];
        let ad = self.address_fields(i);
        // DP(15-7) changed through ST0_55's DP field (`BSET`/`BCLR k4, ST0_55`) is a write of status bits (SPRU374G
        // §2.2), not a load of DP: `BCLR #8, ST0_55 || BCLR #0, ST0_55` writes both, as the N-version reference does
        let changed = if w.status[0] & DP_FIELD == 0 {
            changed
        } else {
            changed & !(1 << field::DP)
        };
        let (noted, changed) = (
            w.regs & !field::ACCUMULATORS,
            changed & !field::ACCUMULATORS & !as_fields(w.merged),
        );
        let mut p = Phases::default();
        if address_row {
            p.regs[0] = ad | noted | changed;
            p.ac[0] = w.ac;
            p.status[0] = w.status;
        } else {
            p.regs[0] = ad;
            p.regs[1] = noted | (changed & !ad);
            p.ac[1] = w.ac;
            p.status[1] = w.status;
        }
        p
    }

    /// Notes the status bits `mask` of register `reg` the pair's running member writes.
    pub(super) fn note_status_write(&mut self, reg: u8, mask: u16) {
        if P && self.in_pair {
            self.core.scratch.writes[self.member].status[usize::from(reg & 3)] |= mask;
        }
    }

    /// The registers the executing instruction forms its addresses from: for a pair's first member whose second (an
    /// address-phase row) ran first, the registers before the pair; else what it reads.
    #[must_use]
    #[inline(always)]
    pub(crate) fn ad(&self) -> Seen<'_> {
        Seen {
            r: self.file(self.afile),
        }
    }

    /// Mode `m`, as [`Exec::ad`] holds it.
    #[must_use]
    #[inline(always)]
    pub(crate) fn ad_mode(&self, m: Mode) -> bool {
        self.core.mode_of(self.ad(), m)
    }

    /// Makes an operand's pointer modification: pointer `p` becomes `v` in the address phase, which a pair's second
    /// instruction sees (`MOV *ARx+, AC0`: "ARx is read and updated in the AD phase", SPRU371F Table 1-4) \[C:doc\].
    #[inline(always)]
    pub(crate) fn address_update(&mut self, p: Ptr, v: u16) {
        let k = match p {
            Ptr::Ar(n) => n & 7,
            Ptr::Cdp => 8,
        };
        if P && self.in_pair {
            self.pair_address(k, v);
        }
        put_address_register(&mut self.core.regs, k, v);
    }

    /// Ends the pair: the held writes are made, in order.
    ///
    /// # Errors
    /// [`Stop::Invalid`] when the held writes reach one location twice (SPRU374G §2.2; SPRU371F §1.6 note) \[C:doc\],
    /// as in the N-version reference; under the Lead3 a data word both members write with one value is written once
    /// (`L3-PAIR-ONE-WORD` \[D\]). Also when the pair loads DP and writes `ST0_55`'s DP field
    /// ([`Exec::dp_and_its_field`]), and the stop a held write's fault raises.
    pub(crate) fn end_pair(&mut self) -> Result<(), Stop> {
        let n = usize::from(self.core.scratch.nstaged);
        let both = self.dp_and_its_field(n);
        self.in_pair = false;
        self.rfile = 0;
        self.afile = 0;
        self.member = 0;
        self.core.scratch.nstaged = 0;
        if both {
            return Err(Stop::Invalid(
                "DP loaded and ST0_55's DP field written by one parallel pair: which stands is undocumented (SPRU371F \
                 §2.10.1.3)",
            ));
        }
        for i in 0..n {
            let s = self.core.scratch.staged[i];
            if let Some(t) = self.core.scratch.staged[..i].iter().find(|t| t.ea == s.ea) {
                // the delta register's `L3-PAIR-ONE-WORD` [D]: the downlink speech processing's clearing loop (B 03.10
                // 0x827879) meets its two pointers in the middle of its band. Two values still stop, and so does one
                // member's own second write of the word (SPRU371F §1.6's undefined dual write)
                if self.core.cfg.page == PageModel::Lead3Mdp
                    && matches!(s.ea, Ea::Data(_))
                    && t.value == s.value
                    && t.member != s.member
                {
                    continue;
                }
                return Err(Stop::Invalid(
                    "one register or memory word written twice by a parallel pair in one pipeline phase (SPRU374G \
                     §2.2)",
                ));
            }
            self.store(s.ea, s.value)?;
        }
        Ok(())
    }

    /// Whether the pair loads DP (`MOV k16, DP`, `MOV Smem, DP`, a write of `XDP`, a held write of its MMR) and writes
    /// `ST0_55`'s DP field (a `BSET`/`BCLR k4, ST0_55` of bits 8–0, a held write of `ST0_55` or of its C54x alias
    /// `ST0`), the `n` held writes among them. A change to either shows in the other (SPRU371F §2.10.1.3) \[C:doc\],
    /// and neither manual says which stands when one packet writes both, in one phase or in two \[U\]: a stop, as
    /// wherever the sources leave a case open (`MOV #k16, DP || BCLR #7, ST0_55`, for one).
    fn dp_and_its_field(&self, n: usize) -> bool {
        let page = self.core.cfg.page;
        let held = |f: fn(MmrReg) -> bool| {
            self.core.scratch.staged[..n]
                .iter()
                .any(|s| matches!(s.ea, Ea::Mmr(a) if mmr::decode(page, a).is_some_and(f)))
        };
        let [a, b] = &self.core.scratch.writes;
        let dp = (a.regs | b.regs) & 1 << field::DP != 0 || held(|r| r == MmrReg::Dp);
        let dp_field =
            (a.status[0] | b.status[0]) & DP_FIELD != 0 || held(|r| matches!(r, MmrReg::St(0) | MmrReg::StAlias(0)));
        dp && dp_field
    }

    // ---- a pair member's writes, out of line (a writer outside a pair pays one test) ------------------

    /// A pair member's write of the status bits `mask` of register `reg`, before it is made: noted, and the register
    /// logged (DP too with `ST0_55`).
    #[inline(never)]
    pub(super) fn pair_status(&mut self, reg: u8, mask: u16) {
        let (s, r, m) = (&mut *self.core.scratch, &self.core.regs, self.member);
        s.writes[m].status[usize::from(reg & 3)] |= mask;
        s.log(m, field::st(reg), u64::from(r.st[usize::from(reg & 3)]));
        if reg & 3 == 0 {
            s.log(m, field::DP, u64::from(r.dp));
        }
    }

    /// A pair member's noted write of register `f` ([`field`]), before it is made: noted ([`Exec::wrote`]) and logged.
    #[inline(never)]
    pub(super) fn pair_noted(&mut self, f: u32) {
        let (s, r, m) = (&mut *self.core.scratch, &self.core.regs, self.member);
        s.writes[m].regs |= 1 << f;
        s.log(m, f, get(r, f));
    }

    /// A pair member's write of the bits `mask` of accumulator `n`, before it is made: noted by its bits and logged.
    #[inline(never)]
    fn pair_ac(&mut self, n: u8, mask: u64) {
        let (s, r, m) = (&mut *self.core.scratch, &self.core.regs, self.member);
        let w = &mut s.writes[m];
        w.regs |= 1 << field::ac(n);
        w.ac[usize::from(n & 3)] |= mask;
        s.log(m, field::ac(n), r.ac[usize::from(n & 3)]);
    }

    /// A pair member's address-phase write of address register `k` as `v`, before it is made: logged, noted with its
    /// value ([`MemberWrites`]) and shown in the member's views.
    #[inline(never)]
    pub(super) fn pair_address(&mut self, k: u8, v: u16) {
        let f = AD_FIELDS[usize::from(k)];
        let old = get(&self.core.regs, f);
        let (s, m) = (&mut *self.core.scratch, self.member);
        s.log(m, f, old);
        let w = &mut s.writes[m];
        w.ad |= 1 << k;
        w.values[usize::from(k)] = v;
        s.note_address(k, v);
    }

    /// Writes the 40-bit `v` to accumulator `n`, a write of its bits `mask` ([`crate::unit::d::acc_set`],
    /// [`crate::unit::d::acc_merge`]).
    #[inline(always)]
    pub(crate) fn write_ac(&mut self, n: u8, v: u64, mask: u64) {
        if P && self.in_pair {
            self.pair_ac(n, mask);
        }
        self.core.regs.ac[usize::from(n & 3)] = v;
    }

    /// Writes ARn, a noted write ([`Exec::wrote`]).
    #[inline(always)]
    pub(crate) fn write_ar(&mut self, n: u8, v: u16) {
        if P && self.in_pair {
            self.pair_noted(field::ar(n));
        }
        self.core.regs.ar[usize::from(n & 7)] = v;
    }
}

// ---- the pair's frame -------------------------------------------------------------------------------------------

/// Runs a parallel pair by the pipeline's phases ([`crate::exec`] has the rules): both members' address phases on the
/// registers before the pair, then both execute phases on what the address phases left (SPRU371F Figure 1-7, Table
/// 1-4) \[C:doc\]. A push's or a pop's second moves SP in the address phase, so the first's execute phase reads the
/// moved SP (`MOV SP, AR1 || PSH AR2`: AR1 gets SP − 1) while its addresses are formed from SP before the pair.
///
/// Then the one-write rule (SPRU374G §2.2) \[C:doc\]. Under the Lead3 a status bit both members write in one phase,
/// outside DP's field, takes the second's value and trips [`Trip::PairStatus`] (`L3-PAIR-STATUS`); on revision 2 CARRY
/// alone does (`R2-PAIR-CARRY`), and any other stops. A paired `XCCPART`'s `overflow(ACx)` test clears ACOVx in the
/// execute phase ("When this condition is used, the corresponding ACOVx is cleared to 0", SPRU375G Table 1-3; the
/// D-unit form tests in the execute phase, SPRU371F Table 1-4) \[C:doc\], a write of the bit the instruction it controls
/// meets when that one overflows ACx.
///
/// A soft-dual packet (`soft`; `L3-SD-FAMILY`), both members memory operations, runs by the same phases. The second's
/// operand comes from the registers before the packet too (its dual operand, `L3-SD-MEM`, or a MAR's sources,
/// `L3-SD-MAR`), and its pointer updates (its dual operand's, a `Cmem`'s CDP) are what the first's execute phase reads:
/// computed ahead from the address stage ([`crate::unit::ea::dual_updates`]), then checked against the member's own. A
/// register the first then writes in its execute phase keeps that value ([`Exec::execute_after_address`]); one both
/// dual operands leave at one value is written once (`L3-DUAL-ONE-MOD`, [`Exec::one_mod_across`]).
///
/// `run` runs a member's semantics (its op and its place, 0 the first): its row's ([`crate::cpu`]), or the hardware
/// extensions' part it plays in a `copr()` bundle ([`crate::copr`]).
pub(crate) fn run_pair<B: C55xBus, const P: bool, R>(
    x: &mut Exec<'_, B, P>,
    a: &crate::predecode::Op<B>,
    b: &crate::predecode::Op<B>,
    (run_a, run_b): (bool, bool),
    soft: bool,
    mut run: R,
) -> Result<(), (u32, Stop)>
where
    for<'x> Exec<'x, B, P>: RunOp<B>,
    R: FnMut(&mut Exec<'_, B, P>, &crate::predecode::Op<B>, usize) -> Result<(), (u32, Stop)>,
{
    // the members read the live registers, and through the write logs what they were before the pair
    debug_assert!(x.rfile == 0 && x.afile == 0, "a pair begins on the live registers");
    x.begin_pair();
    let (ad_a, ad_b) = (
        crate::unit::p::rows::address_phase_only(a),
        crate::unit::p::rows::address_phase_only(b),
    );
    let b_first = ad_b && run_b;
    // the second's changes, when it ran first: against the registers as it left them (its log's starts)
    let mut changed_b = 0;
    if b_first {
        x.second_first();
        x.member(1, b.pc, View::Start, View::Start);
        run(x, b, 1)?;
        changed_b = x.changed(1);
    }
    let moves = if run_b && !b_first && !ad_a {
        crate::unit::p::rows::stack_step(b.row)
    } else {
        None
    };
    // a soft-dual's second pointer updates, which the first's execute phase reads (its address stage alone, from the
    // registers before the packet)
    let ahead = if soft && run_b && !b_first && !ad_a {
        crate::unit::ea::dual_updates(x, b, crate::unit::p::rows::has(b.row, crate::unit::p::rows::LONG))
            .map_err(|s| (b.pc, s))?
    } else {
        [None, None]
    };
    match (ad_a, b_first, moves, ahead.iter().any(Option::is_some)) {
        (true, ..) => x.member(0, a.pc, View::Start, View::Start),
        (false, true, ..) => x.member(0, a.pc, View::Live, View::PairStart),
        (false, false, Some((d, both)), _) => {
            // the second's stack move, which the first's execute phase reads
            let r = &x.core.regs;
            let (sp, ssp, single) = (r.sp, r.ssp, r.stack == StackMode::Single32);
            x.override_register(field::SP, u64::from(sp.wrapping_add(d as u16)));
            if both || single {
                x.override_register(field::SSP, u64::from(ssp.wrapping_add(d as u16)));
            }
            x.member(0, a.pc, View::Start, View::PairStart);
        }
        (false, false, None, true) => {
            for &(ptr, v) in ahead.iter().flatten() {
                let id = match ptr {
                    Ptr::Ar(n) => field::ar(n),
                    Ptr::Cdp => field::CDP,
                };
                x.override_register(id, u64::from(v));
            }
            x.member(0, a.pc, View::Start, View::PairStart);
        }
        (false, false, None, false) => x.member(0, a.pc, View::Live, View::Live),
    }
    if run_a {
        run(x, a, 0)?;
    }
    let pa = x.phases(0, ad_a, x.changed(0));
    if run_b && !b_first {
        let read = if ad_a { View::Mid } else { View::AfterAddress };
        x.member(1, b.pc, read, if soft { View::PairStart } else { read });
        run(x, b, 1)?;
        if ahead
            .iter()
            .flatten()
            .any(|&(ptr, v)| x.address_write(1, ptr) != Some(v))
        {
            return Err((
                b.pc,
                Stop::Invalid("a soft-dual packet's second pointer update other than its address stage's"),
            ));
        }
        if soft {
            x.execute_after_address(pa.execute_regs());
        }
    }
    if soft && a.dual.is_some() && b.dual.is_some() {
        x.one_mod_across();
    }
    // the second's changes against the registers as the first left them (`one_mod_across` writes none)
    let mut pb = if b_first {
        x.phases(1, true, changed_b)
    } else {
        let changed = x.changed(1);
        x.phases(1, ad_b, changed)
    };
    if run_a && let Some((reg, mask)) = crate::unit::p::xcc_overflow_clear(x, b) {
        pb.status_in_execute(reg, mask);
    }
    let written_twice = || {
        Err((
            a.pc,
            Stop::Invalid("one register (or status bit) written twice in one pipeline phase (SPRU374G §2.2)"),
        ))
    };
    if pa.meet_registers(&pb) {
        return written_twice();
    }
    let both = pa.status_both(&pb);
    if both.iter().any(|&m| m != 0) {
        // the delta register's `L3-PAIR-STATUS` [S]: the hardware does not stop. Family B's packet path runs `SFTL AC0,
        // #1 || SFTL AR1, #-1` (RM-37 03.10 0x84D64F), both halves writing CARRY, rewritten two instructions on.
        // Revision 2 runs such pairs too where CARRY is the one bit (`R2-PAIR-CARRY` [S]: the MP3 decoder's `ADD AC1,
        // AC0 || SFTL AR2, #1`) and keeps the manual's undefined value, a stop, for the rest; DP's field follows DP's
        // rule ([`Exec::end_pair`])
        let stands = match x.cfg().page {
            PageModel::Lead3Mdp => both[0] & DP_FIELD == 0,
            PageModel::Rev2 => {
                let mut carry = [0; 4];
                if let Place::At { reg, bit } = status::place(x.cfg().status, Mode::Carry) {
                    carry[usize::from(reg)] = 1 << bit;
                }
                both == carry
            }
        };
        if !stands {
            return written_twice();
        }
        let xcc = if run_a {
            crate::unit::p::xcc_overflow_clear(x, b)
        } else {
            None
        };
        // the second member's value (its log's starts when it ran first, else the live registers), less the ACOVx a
        // paired XCCPART's overflow test clears
        for n in 0..4u8 {
            let m = both[usize::from(n)];
            if m == 0 {
                continue;
            }
            let second = if b_first {
                x.status_before(0, n)
            } else {
                x.core.regs.status(n)
            };
            let mut v = second & m;
            if !b_first
                && let Some((reg, clear)) = xcc
                && reg == n
            {
                v &= !clear;
            }
            let r = &mut x.core.regs;
            r.st[usize::from(n)] = (r.st[usize::from(n)] & !m) | v;
        }
        x.trip(Trip::PairStatus);
    }
    if pa.cross(&pb) {
        x.trip(Trip::PairSameDestination);
    }
    x.end_pair().map_err(|s| (b.pc, s))?;
    if soft && let Some(mmr) = x.ymem_mmr {
        x.tell_bus_error(a.pc, mmr).map_err(|s| (a.pc, s))?;
    }
    Ok(())
}
