// SPDX-License-Identifier: MPL-2.0

//! **The block** ([`Block`]): a translation's result, its resume points ([`ResumeSite`]), the key it assumes, the
//! roll-back to a bundle's start, the budget's checks and each segment's need.

use super::*;

impl ngfxe_xlat::guest::Block for Block {
    fn func(&self) -> &Func {
        &self.func
    }

    fn func_mut(&mut self) -> &mut Func {
        &mut self.func
    }

    fn exits(&self) -> &[ExitSite] {
        &self.exits
    }

    fn need(&self) -> u64 {
        u64::from(self.need)
    }
}

/// One translated block.
#[derive(Clone, Debug)]
pub struct Block {
    /// Its code.
    pub func: Func,
    /// Its exit sites (site 0 the entry checks').
    pub exits: Vec<ExitSite>,
    /// Its first bundle's address.
    pub pc: u32,
    /// The program bytes its bundles' decodes read, as ranges `[lo, hi)`, merged (invalidation, the content hash).
    pub span: Vec<(u32, u32)>,
    /// Its bundles, each counted once.
    pub bundles: u32,
    /// The instructions of its bundles, each counted once.
    pub instrs: u64,
    /// Why it ended.
    pub end: &'static str,
    /// Its rows, in order (statistics, diagnostics).
    pub rows: Vec<u16>,
    /// The budget it needs to be entered ([`FrontOptions::unit`]'s): what its first segment may run before its first
    /// check ([`FrontOptions::segment`]).
    pub need: u32,
    /// It reaches the I/O space (the dispatcher bounds it by the step's edge).
    pub io: bool,
    /// The entry values it takes as constants beyond its key, checked at its entry (site 0): part of the variant's
    /// identity with the pc and the key.
    pub checks: Vec<(Field, i64)>,
    /// Its resume points, in [`ngfxe_xlat::ir::Func::resumes`]' order (entry `n` the `n`-th): where a run may begin, or
    /// `None` where the code there cannot be entered (a key field not known there).
    pub resumes: Vec<Option<ResumeSite>>,
    /// The registers of [`HINT_FIELDS`] it was made from, which with its pc, key and checks make it again
    /// ([`state_of`]).
    pub hints: Vec<(Field, i64)>,
    /// The key's bits its code depends on ([`Key::mask_from`]): a state whose key differs only outside them runs it
    /// too.
    pub mask: Key,
    /// Each exit site's key as far as it is determined there, and the mask of those bits ([`Key::partial`]); a
    /// successor is linked there only when its own mask is within it.
    pub exit_keys: Vec<(Key, Key)>,
}

/// **A resume point** of a block: where a run may begin instead of at the block's start, in the state the code from
/// there takes as known, so the bundles after a side exit need no block of their own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeSite {
    /// The bundle's address there.
    pub pc: u32,
    /// The state's key there, on [`ResumeSite::mask`]'s bits.
    pub key: Key,
    /// The key's bits the code from there depends on.
    pub mask: Key,
    /// The other fields the code from there takes as known, each checked before a run begins there.
    pub checks: Vec<(Field, i64)>,
    /// The counters' straight-line part there: what the bundles before it ran, which a run from there did not.
    pub counts: [i64; ngfxe_xlat::frame::NCTR],
    /// The budget a run from there needs at its entry ([`FrontOptions::unit`]'s).
    pub need: u32,
    /// The instruction cache's blocks (block, tag, lines) the code from there takes as held, made by a check before the
    /// point (`Tx::relied`); the dispatcher checks them against the cache before a run begins there.
    pub fetched: Vec<(u8, u16, u8)>,
}

/// The resume point the builder kept as its `k`-th mark `m` (`points`: each mark's pc, static bundle and budget;
/// `entry`: the block's entry checks; `total`: its static bundles): its pc, the key there and what the code from there
/// takes as known beyond it. `None` where a key field is not known there or no bundle follows.
pub(super) fn resume_site(
    points: &[(u32, u32, i64)],
    k: usize,
    m: &ngfxe_xlat::build::ResumeMark<COUNT>,
    entry: &[(Field, i64)],
    total: u32,
    deps: &[u64; COUNT],
) -> Option<ResumeSite> {
    let &(pc, s, need) = points.get(k)?;
    if s >= total {
        return None;
    }
    let known: Vec<Option<i64>> = KEY_FIELDS.iter().map(|f| m.known[f.index()]).collect();
    // a key field the bundles before the point wrote is the code's from there whole; one they left, as far as the
    // block depends on it; one unknown there, not at all (the code reads it)
    let fixed: [u64; 21] = core::array::from_fn(|i| {
        let f = KEY_FIELDS[i];
        if m.dirty[f.index()] { u64::MAX } else { deps[f.index()] }
    });
    let (key, mask) = Key::partial(&known, &fixed);
    let block = m.known[Field::LOOP_CTX.index()].is_some_and(|lc| lc & i64::from(BLOCK) != 0);
    // what the key match does not hold whole: an age short of saturation, a block repeat's addresses while none runs,
    // a key field's bits the code from there does not depend on (not checked: the code takes none of them)
    let in_key = |f: Field, v: i64| {
        if !KEY_FIELDS.contains(&f) {
            false
        } else if f == Field::BRC_AGE0 || f == Field::BRC_AGE1 || f == Field::MPNMC_AGE {
            v == 255 || (!m.dirty[f.index()] && deps[f.index()] == 0)
        } else if f == Field::RSA0 || f == Field::RSA1 || f == Field::REA0 || f == Field::REA1 {
            block || (!m.dirty[f.index()] && deps[f.index()] == 0)
        } else {
            true
        }
    };
    let f_of = Field::from_index;
    let mut checks = Vec::new();
    for (i, v) in m.known.iter().enumerate() {
        // the steady state every entry is checked for ([`entry_state`]) holds these
        let steady = matches!(
            (f_of(i), v),
            (Some(Field::RPT_NEW | Field::IDLE | Field::NMI_PENDING), Some(0))
                | (Some(Field::SP_INIT | Field::SSP_INIT), Some(1))
        );
        if let (Some(v), Some(f)) = (*v, Field::from_index(i))
            && !steady
            && !f.in_frame()
            && f != Field::PC
            && !in_key(f, v)
        {
            checks.push((f, v));
        }
    }
    // an entry check the bundles before the point left alone holds there too (one made after it, the code from there
    // takes as known)
    for &(f, v) in entry {
        if !m.dirty[f.index()] && m.known[f.index()].is_none() {
            checks.push((f, v));
        }
    }
    checks.sort_unstable();
    checks.dedup();
    Some(ResumeSite {
        pc,
        key,
        mask,
        checks,
        counts: m.counts,
        need: u32::try_from(need).unwrap_or(u32::MAX),
        fetched: m.fetched.clone(),
    })
}

/// Assumes the key's values (the dispatcher enters the block only under them) and the steady state's fields.
pub(super) fn assume_key(t: &mut Tx) {
    let k = &t.key;
    let (st, dph, mdp05, mdp67, sph, stack, lc, rsa, rea, ibq, brc_sat, mpnmc_sat, mpnmc) = (
        k.st,
        k.dph,
        k.mdp05,
        k.mdp67,
        k.sph,
        k.stack,
        k.loop_ctx,
        k.rsa,
        k.rea,
        k.ibq,
        k.brc_sat,
        k.mpnmc_sat,
        k.mpnmc,
    );
    for f in [Field::RPT_NEW, Field::IDLE, Field::NMI_PENDING] {
        t.b.assume(f, 0);
    }
    // the key's fields the frontend reads from its own copy rather than the builder's: the stack's configuration (the
    // pushes' and pops' form), a standalone XCC's verdict, a single repeat entered between iterations
    for f in [Field::STACK, Field::XCC, Field::LOOP_CTX] {
        t.b.depend(f, u64::MAX);
    }
    // a standalone XCC's verdict pending (`FlowState::xcc`: 1 runs, 2 skipped, 3 the address phase alone): the
    // block's first bundle is translated under it
    let xcc = t.key.xcc;
    t.b.assume(Field::XCC, i64::from(xcc));
    if xcc != 0 {
        t.xcc_next = Some((Val::C(i64::from(xcc == 1)), xcc == 3));
    }
    t.b.assume(Field::INTM_WINDOW, i64::from(t.key.intm_window));
    t.b.assume(Field::SP_INIT, 1);
    t.b.assume(Field::SSP_INIT, 1);
    for (l, &sat) in brc_sat.iter().enumerate() {
        if sat {
            t.b.assume(Field::BRC_AGE[l], 255);
        }
    }
    if mpnmc_sat {
        t.b.assume(Field::MPNMC_AGE, 255);
    }
    t.b.assume(Field::MPNMC_SEEN, i64::from(mpnmc));
    for (i, &s) in st.iter().enumerate() {
        t.b.assume(Field::ST[i + 1], i64::from(s));
    }
    t.b.assume(Field::DPH, i64::from(dph));
    t.b.assume(Field::MDP05, i64::from(mdp05));
    t.b.assume(Field::MDP67, i64::from(mdp67));
    t.b.assume(Field::SPH, i64::from(sph));
    t.b.assume(Field::STACK, stack as i64);
    t.b.assume(Field::LOOP_CTX, i64::from(lc));
    if lc & BLOCK != 0 {
        for l in 0..2 {
            t.b.assume(Field::RSA[l], i64::from(rsa[l]));
            t.b.assume(Field::REA[l], i64::from(rea[l]));
        }
    }
    t.b.assume(Field::IBQ0, i64::from(ibq[0]));
    t.b.assume(Field::IBQ1, i64::from(ibq[1]));
}

/// **A roll-back point** ([`Tx::save_point`], [`Tx::roll`]): the builder's checkpoint, the bundles, instructions and rows
/// counted there, and the standalone verdict pending there.
pub(super) struct SavePoint {
    cp: ngfxe_xlat::build::Checkpoint<COUNT>,
    bundles: u32,
    instrs: u64,
    rows: usize,
    xcc_next: Option<(Val, bool)>,
}

impl Tx {
    /// The point the translation stands at, to roll back to.
    pub(super) fn save_point(&self) -> SavePoint {
        SavePoint {
            cp: self.b.checkpoint(),
            bundles: self.bundles,
            instrs: self.instrs,
            rows: self.rows.len(),
            xcc_next: self.xcc_next,
        }
    }

    /// The builder and the counters rolled back to `sp`, between two bundles: the writes a refused bundle's members hold
    /// go too, for a read would find them ([`Tx::rd`]), and so does a verdict noted since, which the next bundle would
    /// take; one that `sp` had pending is pending again.
    pub(super) fn roll(&mut self, sp: &SavePoint) {
        self.b.rollback(&sp.cp);
        self.m.clear();
        self.cur = 0;
        self.pre_view.clear();
        self.xcc_next = sp.xcc_next;
        (self.bundles, self.instrs) = (sp.bundles, sp.instrs);
        self.rows.truncate(sp.rows);
        let b = self.bundles;
        self.marks.retain(|&m| m < b);
        self.static_cycles.truncate(b as usize);
    }
}

/// A budget check at the block's static bundle `t.bundles` (a segment's mark, or a loop's head): whether the bundles
/// run so far plus those the block may run before its next check (a placeholder, [`ngfxe_xlat::build::BUDGET_MARK`])
/// are within the budget.
pub(super) fn budget_ok(t: &mut Tx) -> Val {
    let mark = budget_mark(t);
    let unit = t.opts.unit;
    budget_holds(&mut t.b, unit, mark, Val::C(0))
}

/// The placeholder of a budget check at the block's static bundle `t.bundles`.
pub(super) fn budget_mark(t: &mut Tx) -> Val {
    let id = i64::try_from(t.budget_checks.len()).unwrap_or(i64::MAX);
    t.budget_checks.push(t.bundles);
    Val::C(ngfxe_xlat::build::BUDGET_MARK + id)
}

/// The budget check of placeholder `mark` once `more` of the budget's units have run.
pub(super) fn budget_holds(b: &mut Builder, unit: Unit, mark: Val, more: Val) -> Val {
    let s = match unit {
        Unit::Bundles => b.steps_now(),
        Unit::Cycles => b.cycles_now(),
    };
    let s = b.add(s, more);
    let need = b.bin(Bin::Add, s, mark);
    let budget = Val::V(b.budget);
    b.bin(Bin::LeU, need, budget)
}

/// The placeholders' values: for each check, what the bundles to the next mark need ([`segment_need`]). Marks are
/// never inside a loop, so a loop's head reaches past the loop.
pub(super) fn budget_marks(t: &Tx, total: u32) -> Vec<i64> {
    t.budget_checks.iter().map(|&s| segment_need(t, s, total)).collect()
}

/// What the static bundles from `s` to the next mark (or `total`) need of the budget: their count, or the cycles
/// before the last of them starts plus one.
pub(super) fn segment_need(t: &Tx, s: u32, total: u32) -> i64 {
    let next = t
        .marks
        .iter()
        .copied()
        .filter(|&m| m > s)
        .min()
        .unwrap_or(total)
        .min(total);
    match t.opts.unit {
        Unit::Bundles => i64::from(next.saturating_sub(s).max(1)),
        Unit::Cycles => {
            let (a, b) = (s as usize, (next as usize).saturating_sub(1).max(s as usize));
            t.static_cycles.get(a..b).map_or(0, |c| c.iter().sum::<i64>()) + 1
        }
    }
}
