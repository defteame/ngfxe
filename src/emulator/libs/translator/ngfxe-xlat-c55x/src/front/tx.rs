// SPDX-License-Identifier: MPL-2.0

//! **The block's context** ([`Tx`]): the builder, the members' views of the registers, the modes and flags, the
//! guards; a member's writes are held until the bundle commits ([`Wr`], [`Member`]).

use super::*;

/// A write a member makes, held until the bundle commits (a memory write may carry a conditional execution's
/// condition).
#[derive(Clone, Copy, Debug)]
pub(super) enum Wr {
    Reg(Field, Val),
    Mem(Val, Val, Option<Val>),
    /// A port write (port, value), made at the commit before anything else.
    Port(Val, Val),
    /// Another page's word written (address, value; [`super::BusRules::FAR_WRITES`]), made at the commit as a port
    /// write is.
    Far(Val, Val),
    /// Another page's long word written (the address of its most significant word, its 32 bits), its two words in one
    /// access ([`super::BusRules::WORD_BESIDE_READ`]).
    FarLong(Val, Val),
}

/// A member of the bundle being translated: what it wrote (visible to its own reads), its address-phase writes
/// (visible to the pair's second's reads), its view.
#[derive(Default)]
pub(super) struct Member {
    /// The fields it wrote, in order (a later write of a field replaces the earlier for its reads).
    pub(super) writes: Vec<Wr>,
    /// Its fast-path reads: the length of [`Member::writes`] at each (a mark for a later condition) and its condition
    /// (`None`: always). Counted at the commit (a read under a false conditional execution is not made, SPRU374G
    /// p. 5-508).
    pub(super) reads: Vec<(usize, Option<Val>)>,
    /// Its address-phase writes (pointer updates, stack moves): their fields and indices in [`Member::writes`].
    pub(super) ad: Vec<Field>,
    pub(super) ad_idx: Vec<usize>,
    /// The status bits of `ST0_55` it wrote.
    pub(super) st0_mask: u16,
    /// The view its reads start from: fields another member's address phase changed.
    pub(super) view: Vec<(Field, Val)>,
    /// A flow change: taken when `cond` (0/1), to `target`, charging `taken` (else `not_taken`).
    pub(super) jump: Option<Jump>,
    /// Its addresses come from the registers before the bundle, whatever its view (a soft-dual packet's members).
    pub(super) ad_pre: bool,
}

/// A member's flow change.
#[derive(Clone, Copy, Debug)]
pub(super) struct Jump {
    pub(super) cond: Val,
    pub(super) target: Val,
    pub(super) taken: CostClass,
    pub(super) not_taken: CostClass,
}

/// The translator of one block.
pub(crate) struct Tx {
    pub(super) b: Builder,
    pub(super) opts: FrontOptions,
    /// The core's facts ([`C55xBus::CORE`] of the bus it runs on).
    pub(super) facts: CoreFacts,
    /// The bundle's members (0 the first, 1 the second).
    pub(super) m: Vec<Member>,
    /// The running member.
    pub(super) cur: usize,
    /// The running instruction's address (an access's origin).
    pub(super) op_pc: u32,
    pub(super) bundle: BundleState,
    /// Bundles and instructions translated.
    pub(super) bundles: u32,
    pub(super) instrs: u64,
    /// Rows translated (statistics).
    pub(super) rows: Vec<u16>,
    /// The key the block is made under, unpacked.
    pub(super) key: Unpacked,
    /// The registers the block is translated from: entry values it may take as constants, checked at its entry.
    pub(super) snap: Regs,
    /// A local loop set up, whose fit is to be checked: (start, end).
    pub(super) local_check: Option<(u32, u32)>,
    /// BRC0's or BRC1's age reset by a load in the block (its entry value no longer holds).
    pub(super) age_reset: [bool; 2],
    /// At a bundle that is both levels' last, BRC0 as level 0's decision leaves it, and whether level 0 goes on
    /// (`loop_end`).
    pub(super) pre_extra: Option<(Field, Val, Val)>,
    /// The calls the block followed and has not returned from: (return address, the system stack's word), or
    /// the words a fast return's call saved.
    pub(super) rets: Vec<(u32, i64)>,
    /// The P unit's gate's writes before the bundle (a loop's decision), which every member reads; committed first.
    pub(super) pre_view: Vec<(Field, Val)>,
    /// A standalone `XCC`'s verdict for the next bundle (`FlowState::xcc`): its condition (0/1) and whether it is
    /// `XCCPART`'s.
    pub(super) xcc_next: Option<(Val, bool)>,
    /// The block's bundles with I/O.
    pub(super) io_bundles: u32,
    /// A single repeat's iteration is being translated: port accesses and other pages' words are allowed in the loop
    /// and past the block's first bundle.
    pub(super) io_loop: bool,
    /// A `dbl(Lmem)` read's operand is being formed (`rows::lword`, with [`BusRules::FAR_READS`]), or a long move's two
    /// (with [`BusRules::WORD_BESIDE_READ`]): its long word may lie in another page, both words then read or written in
    /// one access ([`Tx::read_long`], [`Tx::write_long`]).
    pub(super) long_far: bool,
    /// The word a multiply reads beside its coefficient is being formed (revision 2's rows alone): its pointer, stepped
    /// by the block since it was a small number, may stand on one of the first registers ([`Tx::low_data`]).
    pub(super) low_read: bool,
    /// A single repeat's bundle is a block-repeat loop's last (`loops::repeat`): its iterations but the last decide no
    /// loop (`unit::p::gate` asks the loop only before the repeat's last), so they run as plain bundles.
    pub(super) single_at_end: bool,
    /// The loop's last bundle being made has its BRC tripwire guarded before it (`loops::loop_end` under
    /// [`Tx::io_at_loop_end`]): its commit takes no such guard, so none follows a read of the I/O space.
    pub(super) lasts_ahead: bool,
    /// The pass of a conditional repeat whose condition no longer holds is being made (`loops::failing_pass`): how
    /// often the bundle's address phase runs (a value).
    pub(super) failing: Option<Val>,
    /// The budget checks' static bundles, in placeholder order ([`ngfxe_xlat::build::BUDGET_MARK`]); the segments'
    /// marks among them.
    pub(super) budget_checks: Vec<u32>,
    pub(super) marks: Vec<u32>,
    /// Each static bundle's cycles on the path that stays in the block (the dearest: a budget in cycles).
    pub(super) static_cycles: Vec<i64>,
    /// The exit sites a waited access leaves by ([`Tx::waited_exit`]): never chain points (the dispatcher counts the
    /// waits and asks the bus after the bundle).
    pub(super) waited_sites: Vec<u16>,
    /// The instruction cache serves the block's fetches from memory that waits (CAEN set, [`FrontOptions::icache`];
    /// `Lead3::bundle`'s fetch).
    pub(super) cache_on: bool,
    /// The caller ([`translate`]'s loop) charges a repeat's set-up fetches (`Lead3::setup_fetches`) after the bundle.
    pub(super) setup_here: bool,
    /// The cache blocks of the set-up fetches the bundle being made again owes, checked with its guards.
    pub(super) setup_guards: Vec<CacheBlock>,
    /// Each resume point's pc and static bundle, by its index among the builder's marks.
    pub(super) resume_pcs: Vec<(u32, u32)>,
}

/// **One bundle's translation state**, made at its start ([`BundleState::start`]) and kept until the next for callers
/// to read. What survives remaking a bundle, what a caller sets before it, and the members' views stay in [`Tx`].
#[derive(Default)]
pub(super) struct BundleState {
    /// The bundle's address (side exits go there).
    pub(super) bpc: u32,
    /// Its first member, known by the decoded op itself ([`BundleState::place`]): a soft-dual packet's two members
    /// share one pc.
    pub(super) first: usize,
    /// Its members' syntax, which says whether they write memory ([`Tx::may_store`]).
    pub(super) syntax: [&'static str; 2],
    /// A soft-dual packet's first member read an MMR through its `Xmem` (`L3-SD-XMEM-MMR`): a write through it is the
    /// interpreter's, which stops there.
    pub(super) xmem_mmr: bool,
    /// The bundle's end (labels count from it).
    pub(super) next: u32,
    /// The fields the bundle committed.
    pub(super) last_written: Vec<Field>,
    /// The bundle steps a pointer other than by adding (a circular buffer, a reversed carry).
    pub(super) bent: bool,
    /// The bundle loaded BRC0, BRC1.
    pub(super) brc_set: [bool; 2],
    /// Whether that load happens, where a condition decides it (0/1).
    pub(super) brc_when: Option<Val>,
    /// The bundle set up a repeat (`Exec::set_up_repeat`: a flow effect, one a packet).
    pub(super) repeat_set: bool,
    /// The bundle ends this level's block-repeat loop; and level 0's too ([`Tx::pre_extra`]).
    pub(super) loop_last: Option<usize>,
    pub(super) loop_last0: bool,
    /// The loop's decision before the bundle (`rpt::loop_end`): whether level `loop_last` goes on; at both levels' last
    /// bundle, whether level 0 goes on (level 1 ending there).
    pub(super) loop_on: Option<Val>,
    pub(super) loop_on0: Option<Val>,
    /// The bundle's guards not yet checked ([`Tx::flush_guards`] at its commit).
    pub(super) pending: Vec<(Val, &'static core::panic::Location<'static>)>,
    /// An MMR read the translator does not map (the bundle is untranslatable).
    pub(super) mmr_fail: Option<&'static str>,
    /// The bundle's call (what [`Tx::rets`] gets when the block follows it), and whether its return took the top.
    pub(super) call_push: Option<(u32, i64)>,
    pub(super) ret_pop: bool,
    /// The bundle changes what a block's entry is checked by (INTM cleared, the interrupt enables): the block ends
    /// after it.
    pub(super) end_after: bool,
    /// A member flushed the pipeline (`Exec::charge`'s `CostClass::Flush`: RETA's store and load): the bundle costs
    /// the dearer of that class and the plain one, as the core's charge keeps the dearest class a bundle met.
    pub(super) flush: bool,
    /// The loop context after the bundle is a value of the run that sets no single repeat up and leaves the queue as
    /// it was, with [`Tx::calls_in_loops`] (`rows::p`): a return's restore, guarded to hold external levels alone (no
    /// single repeat, no local level), or a conditional call's context, the cleared one or the one before (a call is
    /// never repeated, and one in a local loop is refused). [`Tx::setup_due`] needs no more of it.
    pub(super) no_setup: bool,
    /// The data addresses the bundle formed, and those whose write guard a bus access took ahead of itself
    /// (`Tx::before_bus_access`, where the bundle may store).
    pub(super) formed: Vec<Val>,
    /// The address that may be one of the first registers' and whether it is (0/1): [`Tx::low_data`].
    pub(super) low: Option<(Val, Val)>,
    pub(super) write_guarded: Vec<Val>,
    /// The granules' attributes the bundle loaded, by address (one load an address).
    pub(super) attrs: Vec<(Val, Val)>,
    pub(super) io: IoState,
    pub(super) fetch: FetchState,
    /// The bundle's `copr()` operation (`ngfxe_isa_c55x::copr::of`) and its first member ([`rows::copr_place`]), by
    /// which a member knows its place: each member's semantics are then its part in the operation (`rows::copr`).
    #[cfg(feature = "copr")]
    pub(super) copr: Option<(ngfxe_isa_c55x::copr::Copr, usize)>,
    /// The operation the computing member held for the commit, which makes the coprocessor's call.
    #[cfg(feature = "copr")]
    pub(super) copr_held: Option<rows::Held>,
}

/// How a bundle reaches the I/O space and the words outside the internal RAM.
#[derive(Default)]
pub(super) struct IoState {
    /// Its I/O addresses (the port and how the operand reaches it: 0 `port(#k16)`, 1 `readport()`, 2 `writeport()`),
    /// its port accesses, the qualifiers' directions (`Exec::port_direction`'s bits), whether a port was read (no
    /// guard may follow), and why its I/O fails.
    pub(super) addrs: Vec<(Val, u8)>,
    pub(super) accesses: u8,
    pub(super) dir: u8,
    pub(super) read_done: bool,
    /// Its one access so far read another page's word ([`BusRules::PORT_BESIDE_READ`]).
    pub(super) far_read: bool,
    pub(super) fail: Option<&'static str>,
    /// Its port accesses waited (a value, 0/1): the block leaves after it ([`Tx::waited_exit`]).
    pub(super) wait: Option<Val>,
    /// It runs under a pending `XCC`'s verdict known false at translation: its port accesses do not happen.
    pub(super) inert: bool,
    /// Its addresses outside the internal RAM (another page's words, 23 bits): read through the ports, never written
    /// by a block.
    pub(super) far_addrs: Vec<Val>,
    /// Its step crossed before another page's word past the block's first bundle ([`BusRules::FAR_READS`]): one
    /// check a bundle.
    pub(super) crossed: bool,
}

/// A bundle's fetch.
#[derive(Default)]
pub(super) struct FetchState {
    /// Fetched from memory that waits or the cache serves (`costs`); from memory that waits (`waits`: its set-up
    /// fetches are charged); the lines its own fetch takes (counted at its commit); the loop context's single repeat
    /// and the instruction buffer queue as it found them.
    pub(super) costs: bool,
    pub(super) waits: bool,
    pub(super) lines: i64,
    pub(super) single_before: bool,
    pub(super) ibq_before: [u32; 2],
    /// The bundle just committed owes a repeat's set-up fetches ([`Tx::setup_here`]).
    pub(super) setup_owed: bool,
    /// **Its own fetch's misses** (`fill_here`): whether its cache blocks were all found (0/1), until the commit fills
    /// a miss ([`Tx::fill_at_commit`]) or a bus access makes it a guard ([`Tx::fill_to_guard`]); its program bytes;
    /// after the commit, whether it may have filled ([`Tx::filled_exit`]).
    pub(super) fill_check: Option<Val>,
    pub(super) fill_range: (u32, u32),
    pub(super) fill_frozen: bool,
    pub(super) fill_cycles: Option<Val>,
    /// A plain fetch's wait ([`Tx::plain_fetch`]), charged at the commit.
    pub(super) plain_cycles: Option<Val>,
    /// What the wait is at most, where a loop's check reserves it; 0 where the budget is checked again after it.
    pub(super) plain_bound: i64,
}

impl BundleState {
    /// Which of its bundle's members `o` is, by the decoded op itself: a soft-dual packet's two members share one pc
    /// (the packet's), so the pc cannot tell them apart. Compared, never followed.
    pub(super) fn place<B: C55xBus>(o: &Op<B>) -> usize {
        core::ptr::from_ref(o).addr()
    }

    /// A bundle's state as it starts: `bd`'s addresses, the level `pre` ends, I/O inert under a false `verdict`.
    pub(super) fn start<B: C55xBus>(
        bd: &Bundle<B>,
        pre: Option<(Field, Val, Val)>,
        verdict: Option<(Val, bool)>,
        fetch: FetchState,
    ) -> BundleState {
        BundleState {
            bpc: bd.a.pc,
            first: BundleState::place(&bd.a),
            syntax: [bd.a.row().syntax, bd.b().map_or("", |o| o.row().syntax)],
            next: bd.next,
            loop_last: pre.map(|(f, _, _)| usize::from(f != Field::BRC0)),
            loop_on: pre.map(|(_, _, on)| on),
            io: IoState {
                inert: matches!(verdict, Some((Val::C(0), _))),
                ..IoState::default()
            },
            fetch,
            ..BundleState::default()
        }
    }
}

impl Tx {
    pub(super) fn new(opts: FrontOptions, facts: CoreFacts, snap: &Regs) -> Tx {
        Tx {
            b: Builder::new(&KEY_FIELDS),
            opts,
            facts,
            m: Vec::new(),
            cur: 0,
            op_pc: 0,
            bundle: BundleState::default(),
            bundles: 0,
            instrs: 0,
            rows: Vec::new(),
            key: Key::of(snap).unpack(),
            snap: *snap,
            local_check: None,
            age_reset: [false; 2],
            pre_extra: None,
            rets: Vec::new(),
            pre_view: Vec::new(),
            xcc_next: None,
            io_bundles: 0,
            io_loop: false,
            long_far: false,
            low_read: false,
            single_at_end: false,
            lasts_ahead: false,
            failing: None,
            budget_checks: Vec::new(),
            marks: Vec::new(),
            static_cycles: Vec::new(),
            waited_sites: Vec::new(),
            cache_on: false,
            setup_here: false,
            setup_guards: Vec::new(),
            resume_pcs: Vec::new(),
        }
    }

    // ---- registers through the member's view -------------------------------------------------------------------

    /// A field as the running member reads it: its own writes, then its view, then the value before the bundle.
    pub(super) fn rd(&mut self, f: Field) -> Val {
        self.rd_bits(f, u64::MAX)
    }

    /// [`Tx::rd`] for the bits `mask` alone (a mode's bit; `Builder::ld_bits`).
    fn rd_bits(&mut self, f: Field, mask: u64) -> Val {
        if let Some(m) = self.m.get(self.cur) {
            for w in m.writes.iter().rev() {
                if let Wr::Reg(g, v) = w
                    && *g == f
                {
                    return *v;
                }
            }
            for (g, v) in m.view.iter().rev() {
                if *g == f {
                    return *v;
                }
            }
        }
        if let Some(&(_, v)) = self.pre_view.iter().rev().find(|(g, _)| *g == f) {
            return v;
        }
        self.b.ld_bits(f, mask)
    }

    /// A field as the running member's address generation reads it: for a soft-dual member, the registers before the
    /// bundle plus its own address-phase writes; else [`Tx::rd`].
    pub(super) fn rd_ad(&mut self, f: Field) -> Val {
        if let Some(m) = self.m.get(self.cur)
            && m.ad_pre
        {
            for w in m.writes.iter().rev() {
                if let Wr::Reg(g, v) = w
                    && *g == f
                    && m.ad.contains(g)
                {
                    return *v;
                }
            }
            if let Some(&(_, v)) = self.pre_view.iter().rev().find(|(g, _)| *g == f) {
                return v;
            }
            return self.b.ld(f);
        }
        self.rd(f)
    }

    pub(super) fn member(&mut self) -> &mut Member {
        let i = self.cur.min(self.m.len().saturating_sub(1));
        if self.m.is_empty() {
            self.m.push(Member::default());
        }
        &mut self.m[i]
    }

    /// The running member writes `f` (an execute-phase write).
    pub(super) fn wr(&mut self, f: Field, v: Val) {
        // a copy: the value must not change when a variable it names is written later in the bundle
        let v = self.b.copy(v);
        self.member().writes.push(Wr::Reg(f, v));
    }

    /// An address-phase write (a pointer update, a stack move).
    pub(super) fn wr_ad(&mut self, f: Field, v: Val) {
        self.wr(f, v);
        let m = self.member();
        m.ad.push(f);
        m.ad_idx.push(m.writes.len() - 1);
    }

    // ---- modes and flags -----------------------------------------------------------------------------------------

    /// Whether the core is revision 2's ([`CoreModel`]).
    pub(super) const fn rev2(&self) -> bool {
        self.opts.model.is_rev2()
    }

    /// Where the core's status layout places mode `m`.
    pub(super) const fn place(&self, m: Mode) -> Place {
        status::place(self.opts.model.status(), m)
    }

    /// A mode the block is specialised under: known at translation time (its status register is in the key).
    pub(super) fn mode(&mut self, m: Mode) -> Translated<bool> {
        match self.place(m) {
            Place::Fixed(v) => Ok(v),
            Place::At { reg, bit } => {
                if reg == 0 {
                    return Err(no("a mode in ST0"));
                }
                match self.rd_bits(Field::ST[usize::from(reg & 3)], 1 << bit) {
                    Val::C(v) => Ok(v >> bit & 1 != 0),
                    Val::V(_) => Err(no("a mode not known at translation")),
                }
            }
        }
    }

    /// A flag (`ST0_55`'s TCx, CARRY, ACOVx; or any mode) as a 0/1 value.
    pub(super) fn flag(&mut self, m: Mode) -> Val {
        match self.place(m) {
            Place::Fixed(v) => Val::C(i64::from(v)),
            Place::At { reg, bit } => {
                let s = self.rd_bits(Field::ST[usize::from(reg & 3)], 1 << bit);
                let s = self.b.shru(s, i64::from(bit));
                self.b.and(s, Val::C(1))
            }
        }
    }

    /// Sets or clears flag `m` (a 0/1 value) in the running member's `ST0_55` (only its flags are written here).
    pub(super) fn set_flag(&mut self, m: Mode, v: Val) -> Translated<()> {
        let Place::At { reg, bit } = self.place(m) else {
            return Ok(());
        };
        if reg != 0 {
            return Err(no("a mode written"));
        }
        let s = self.rd(Field::ST0);
        let cleared = self.b.and(s, Val::C(!(1i64 << bit) & 0xFFFF));
        let v = self.b.shl(v, i64::from(bit));
        let n = self.b.or(cleared, v);
        self.wr(Field::ST0, n);
        self.member().st0_mask |= 1 << bit;
        Ok(())
    }

    /// Sets flag `m` when `c` (0/1), else leaves it (an overflow's ACOVx: never cleared).
    pub(super) fn set_flag_if(&mut self, m: Mode, c: Val) -> Translated<()> {
        if c == Val::C(0) {
            return Ok(());
        }
        let Place::At { reg, bit } = self.place(m) else {
            return Ok(());
        };
        if reg != 0 {
            return Err(no("a mode written"));
        }
        let s = self.rd(Field::ST0);
        let v = self.b.shl(c, i64::from(bit));
        let n = self.b.or(s, v);
        self.wr(Field::ST0, n);
        self.member().st0_mask |= 1 << bit;
        Ok(())
    }

    // ---- guards --------------------------------------------------------------------------------------------------

    /// A guard, checked with the bundle's others at its commit (one exit a bundle): nothing before the commit writes,
    /// and a read under a failing guard is in bounds and discarded.
    #[track_caller]
    pub(super) fn guard(&mut self, ok: Val) -> Translated<()> {
        let at = core::panic::Location::caller();
        if self.bundle.io.read_done && !matches!(ok, Val::C(x) if x != 0) {
            return Err(no("a guard after a port read (a side exit would read the port twice)"));
        }
        match ok {
            Val::C(0) => Err(no("a guard that always fails")),
            Val::C(_) => Ok(()),
            v @ Val::V(_) => {
                self.bundle.pending.push((v, at));
                Ok(())
            }
        }
    }

    /// The bundle's guards, checked: one exit to the bundle's start if any fails.
    pub(super) fn flush_guards(&mut self) -> Translated<()> {
        let ps = core::mem::take(&mut self.bundle.pending);
        let pc = i64::from(self.bundle.bpc);
        if self.opts.split_guards {
            // a diagnostic: an exit a guard, each telling where it was made
            for (p, at) in ps {
                self.b.guard_at(p, pc, at)?;
            }
            return Ok(());
        }
        self.guards_or(ps.iter().map(|(p, _)| *p).collect(), pc)
    }

    /// **The bundle's guards as one test of failure**: each guard becomes a value that is non-zero where it fails (`x`
    /// for a guard `x == 0`, the inverted comparison, else `ok == 0`), tests of one value's bits under masks merge into
    /// one mask, and the terms are or-ed into one exit taken where non-zero.
    fn guards_or(&mut self, ps: Vec<Val>, pc: i64) -> Translated<()> {
        let mut terms: Vec<Val> = Vec::new();
        // a value's bits under masks: (value, the masks' union)
        let mut masks: Vec<(Val, i64)> = Vec::new();
        for p in ps {
            match p {
                Val::C(x) if x != 0 => continue,
                Val::C(_) => return Err(no("a guard that always fails")),
                Val::V(v) => match self.b.def_here(v) {
                    Some(ngfxe_xlat::ir::Inst::Un(_, ngfxe_xlat::ir::Un::Eqz, x)) => match self.b.def_here_of(&x) {
                        Some(
                            ngfxe_xlat::ir::Inst::Bin(_, Bin::And, y, Val::C(m))
                            | ngfxe_xlat::ir::Inst::Bin(_, Bin::And, Val::C(m), y),
                        ) => match masks.iter_mut().find(|e| e.0 == y) {
                            Some(e) => e.1 |= m,
                            None => masks.push((y, m)),
                        },
                        _ => terms.push(x),
                    },
                    Some(ngfxe_xlat::ir::Inst::Bin(_, op, a, b)) if invert(op).is_some() => {
                        let inv = invert(op).unwrap_or(op);
                        let f = self.b.bin(inv, a, b);
                        terms.push(f);
                    }
                    _ => {
                        let f = self.b.eqz(p);
                        terms.push(f);
                    }
                },
            }
        }
        for (y, m) in masks {
            let f = self.b.and(y, Val::C(m));
            terms.insert(0, f);
        }
        let mut bad = Val::C(0);
        for f in terms {
            bad = if bad == Val::C(0) { f } else { self.b.or(bad, f) };
        }
        self.b.guard_bad(bad, pc)
    }

    /// Whether the running member wrote `f` in this bundle.
    pub(super) fn member_wrote(&self, f: Field) -> bool {
        self.m
            .get(self.cur)
            .is_some_and(|m| m.writes.iter().any(|w| matches!(w, Wr::Reg(g, _) if *g == f)))
    }

    /// Whether the running member wrote `f` in this bundle, or reads the value another one gave it.
    pub(super) fn bundle_wrote(&self, f: Field) -> bool {
        self.member_wrote(f)
            || self.pre_view.iter().any(|(g, _)| *g == f)
            || self
                .m
                .get(self.cur)
                .is_some_and(|m| m.view.iter().any(|(g, _)| *g == f))
    }

    /// Makes the running member's writes since `mark` conditional on `c` (0/1): a conditional call's or return's
    /// effects.
    pub(super) fn conditional_since(&mut self, mark: usize, c: Val) {
        self.reads_under(self.cur, mark, c);
        let ws: Vec<Wr> = {
            let m = self.member();
            let at = mark.min(m.writes.len());
            m.writes.drain(at..).collect()
        };
        for w in ws {
            let w = match w {
                Wr::Reg(f, v) => {
                    // the value before: an earlier write of this member's, else the live one
                    let old = self.rd(f);
                    Wr::Reg(f, self.b.select(c, v, old))
                }
                Wr::Mem(a, v, None) => Wr::Mem(a, v, Some(c)),
                Wr::Mem(a, v, Some(d)) => Wr::Mem(a, v, Some(self.b.and(c, d))),
                w @ Wr::Port(..) => {
                    self.bundle.io.fail = Some("a port write under a condition");
                    w
                }
                w @ (Wr::Far(..) | Wr::FarLong(..)) => {
                    self.bundle.io.fail = Some("another page's word written under a condition");
                    w
                }
            };
            self.member().writes.push(w);
        }
    }

    /// Makes member `k`'s reads since its `mark`-th write conditional on `c` (0/1).
    pub(super) fn reads_under(&mut self, k: usize, mark: usize, c: Val) {
        if c == Val::C(1) {
            return;
        }
        let Some(m) = self.m.get(k) else { return };
        let mut rs = m.reads.clone();
        for r in rs.iter_mut().filter(|r| r.0 >= mark) {
            r.1 = Some(match r.1 {
                None => c,
                Some(d) => self.b.and(c, d),
            });
        }
        if let Some(m) = self.m.get_mut(k) {
            m.reads = rs;
        }
    }

    /// The innermost call the block followed, taken by this bundle's return.
    pub(super) fn ret_top(&mut self) -> Option<(u32, i64)> {
        let top = self.rets.last().copied();
        self.bundle.ret_pop = top.is_some();
        top
    }

    /// How many writes the running member has made (a mark for [`Tx::conditional_since`]).
    pub(super) fn mark(&self) -> usize {
        self.m.get(self.cur).map_or(0, |m| m.writes.len())
    }
}
