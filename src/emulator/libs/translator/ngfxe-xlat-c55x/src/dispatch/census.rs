// SPDX-License-Identifier: MPL-2.0

//! **The diagnostics** ([`DispatchOptions::diag_ends`], [`DispatchOptions::diag_sides`]): why a chain ended, why the
//! dispatcher followed a link itself, why a pc holds no block, the frontend's census of the bundles it gave up and the
//! chain starts by cause. Counts for the report, not state.

use super::*;
use crate::field::C55xFields as _;

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// A chain's end at `r`'s exit `site` to `pc`, where variants lie but none for the exit's key: whether one runs the
    /// core's state now (its key matching on its mask), and which of its mask's key fields the exit leaves open (a
    /// diagnostic, [`DispatchOptions::diag_ends`]).
    pub(super) fn diag_key<B: C55xBus>(&mut self, r: Ref, site: u16, pc: u32, core: &Lead3<B>) {
        let regs = core.regs();
        let key = Key::of(regs);
        let Some(fixed) = self
            .cache
            .get(r)
            .and_then(|v| v.exit_keys.get(usize::from(site)).copied().flatten())
            .map(|k| k.1)
        else {
            return;
        };
        match self.cache.find(pc, key, regs).and_then(|t| self.cache.get(t)) {
            Some(t) => {
                let missing = t.mask.without(fixed).fields();
                *self
                    .end_whys
                    .entry("  .. one runs the state now (a link checked at run time would hold)")
                    .or_insert(0) += 1;
                for (i, f) in front::KEY_FIELDS.iter().enumerate() {
                    if missing >> i & 1 != 0 {
                        *self.end_whys.entry(f.name()).or_insert(0) += 1;
                    }
                }
            }
            None => {
                *self.end_whys.entry("  .. none runs the state now").or_insert(0) += 1;
            }
        }
    }

    /// Why the dispatcher followed `r`'s link from `site` to `n` itself rather than the blocks' code (a diagnostic,
    /// [`DispatchOptions::diag_ends`]): `before` the link the exit held, `past` the chain past the step's edge.
    pub(super) fn why_followed(&self, r: Ref, site: u16, n: Entry, before: Option<Entry>, past: bool) -> &'static str {
        let Some(v) = self.cache.get(r) else {
            return "its block gone";
        };
        let t = self.cache.get(n.0);
        let point = v.chains.binary_search(&site).ok();
        let kind = v.exits.get(usize::from(site)).map(|e| e.kind);
        let Some(p) = point else {
            return match kind {
                Some(ExitKind::Recheck) => "not a chain point: an end after a bundle that changed the entry's checks",
                _ if v.io => "not a chain point: an end of a block that reaches the I/O space",
                _ => "not a chain point",
            };
        };
        if !v
            .code_links
            .get(p)
            .is_some_and(|c| c.ways[..self.ways()].iter().any(|w| w.0 == self.link_gen))
        {
            return if before == Some(n) {
                "not in the code: the same target"
            } else {
                "not in the code: another target (the exit's successor changed)"
            };
        }
        if t.is_some_and(|t| t.io) && n.1 == 0 && past {
            return "in the code: into a block that reaches the I/O space, past the step's edge";
        }
        if before != Some(n) {
            return "in the code: another target (the exit's successor changed)";
        }
        let checks = v.link_checks.get(usize::from(site)).map_or(0, Vec::len);
        let rp = if n.1 == 0 {
            None
        } else {
            t.and_then(|t| t.resumes.get(usize::from(n.1) - 1))
                .and_then(Option::as_ref)
        };
        if t.is_some_and(|t| t.io) || v.io {
            "the code's refusal: a block that reaches the I/O space at either end"
        } else if checks + rp.map_or(0, |p| p.checks.len()) > LINK_CHECKS {
            "the code's refusal: more checks than a link holds"
        } else if rp.is_some_and(|p| p.fetched.len() > LINK_FETCHED) {
            "the code's refusal: a resume point's cache blocks"
        } else {
            "in the code: a check that failed there"
        }
    }

    /// **The frontend's census** (a diagnostic, [`DispatchOptions::diag_ends`]): where `pc`'s translation failed for
    /// `why`, the reason with the rows of the bundle there (decoded quietly: `Lead3::decode_quiet`).
    pub(super) fn census_line<B: C55xBus>(
        &self,
        why: &'static str,
        pc: u32,
        core: &mut Lead3<B>,
        bus: &mut B,
    ) -> Option<CensusLine> {
        if !self.opts.diag_ends || !(self.cache.failure(pc) == Some(why) || self.cache.given_up(pc)) {
            return None;
        }
        let bd = core.decode_quiet(bus, pc);
        let b = bd.b().map_or("", |o| o.row().syntax);
        Some((why, bd.a.row().syntax, b))
    }

    /// Counts the offer refused for `why` at the core's pc in the frontend's census, when a translation failure there
    /// was the reason ([`Dispatcher::census_line`]).
    #[inline]
    pub(super) fn census_offer<B: C55xBus>(&mut self, why: &'static str, core: &mut Lead3<B>, bus: &mut B) {
        if self.opts.diag_ends {
            let pc = core.regs().pc;
            if let Some(c) = self.census_line(why, pc, core, bus) {
                *self.census.offer_rows.entry(c).or_insert(0) += 1;
            }
        }
    }

    /// **Counts a chain start by cause** (the census, [`DispatchOptions::diag_ends`]): the run's start when the bus
    /// names a new run ([`Ram::run_start`]), else how the chain before it in this run ended; keeps `end` for the next.
    pub(super) fn census_start<B: Ram>(&mut self, bus: &B, end: CensusStart) {
        let c = &mut *self.census;
        let cause = match bus.run_start() {
            Some((run, why)) if run != c.last_run => {
                c.last_run = run;
                (RUN_START, why)
            }
            _ => c.last_end,
        };
        *c.starts.entry(cause).or_insert(0) += 1;
        c.last_end = end;
    }

    /// Why `pc` holds no block for a chain to go on to (a diagnostic, [`DispatchOptions::diag_ends`]).
    pub(super) fn why_none(&self, pc: u32) -> &'static str {
        if self.cache.given_up(pc) {
            return self.cache.failure(pc).unwrap_or("given up");
        }
        if self.cache.variants_at(pc) != 0 {
            return "variants there, none for the exit's key";
        }
        match self.filter.cold[cold_slot(pc)] {
            HOT_PC | BLOCK_PC => self.cache.failure(pc).unwrap_or("hot, no block made there yet"),
            MAKING_PC => MAKING,
            _ => "cold (not hot yet)",
        }
    }

    /// Why `r`'s exit `site` led to no successor ([`ENDS`]' index; a diagnostic, at a chain's end).
    pub(super) fn why_unlinked(&self, r: Ref, site: u16, left: u64) -> usize {
        let Some(v) = self.cache.get(r) else { return 10 };
        let Some(ex) = v.exits.get(usize::from(site)) else {
            return 0;
        };
        match ex.kind {
            ExitKind::Side | ExitKind::Variant => return 0,
            ExitKind::Recheck => return 1,
            ExitKind::End => {}
        }
        let Some(pc) = ex.pc else { return 2 };
        let Some((key, fixed)) = v.exit_keys.get(usize::from(site)).copied().flatten() else {
            return 3;
        };
        let t = self.cache.find_within(pc, key, Some(fixed), |_| None).map(|t| (t, 0));
        let t = t.or_else(|| {
            self.opts
                .front
                .resumes
                .then(|| self.cache.find_resume(pc, key, Some(fixed), |_| None, |_| true))
                .flatten()
        });
        match t {
            None => 4,
            Some(t)
                if self
                    .cache
                    .get(t.0)
                    .and_then(|v| v.need_at(t.1))
                    .is_none_or(|n| u64::from(n) > left) =>
            {
                5
            }
            Some(_) => 4,
        }
    }
}
