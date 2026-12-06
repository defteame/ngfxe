// SPDX-License-Identifier: MPL-2.0

//! Recursive descent over the DSP's program view: from the vector targets, every instruction statically reachable
//! through fall-through and static branch and call targets, at run-time program addresses (a copied section's code at
//! its destination, the flash window in place), each decoded from the flash bytes that hold it.
//!
//! The flow classifier is the row's [`Flow`] (`ngfxe-isa-c55x`): unconditional branches, returns and indirect
//! branches end a path; conditional branches, calls, `INTR`/`TRAP` and repeats fall through; a static target is
//! followed. Parallel pairs: an instruction whose parallel-enable bit is set runs with the one before it, so the
//! pair is one step: both halves are decoded even when the first ends the path, and a relative label counts from the
//! end of the pair \[D: `ngfxe-fw-mcu::dsp::boot`'s pair note; on 04.08, of the 145 relative branches that open a
//! pair, every `CALL` lands on a prologue so counted and on the previous function's `RET` counted from its own end\].
//!
//! The earlier rules ([`Rules::EARLIER`]) are an earlier analysis's own classifier (the crate's README, "The
//! earlier analysis"): no pair handling (a label counts from the end of its own instruction), `BCC L8, src RELOP K8`
//! not followed, `RESET` falling through. They exist to reconcile this descent with its numbers, never as the
//! analysis.

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_fw_mcu::dsp::Program;
use ngfxe_isa_c55x::decode::{Form, Insn, Unknown};
use ngfxe_isa_c55x::table::Flow;

/// A DSP's program as the descent reads it: run-time program addresses, each to the image's bytes that hold it. A UPP
/// image's [`Program`] is one (its copied sections and the flash in place); TIKU's program view is another
/// ([`super::tiku::TikuView`]: the loads its loaders make, and the window in place).
pub trait View {
    /// The image address of the byte that holds run-time program address `prog`, if any store holds it.
    fn to_flash(&self, prog: u32) -> Option<u32>;
    /// The bytes at run-time program address `prog`, in the DSP's order, to the end of the store that holds it.
    fn code(&self, prog: u32) -> Option<&[u8]>;
}

impl View for Program<'_> {
    fn to_flash(&self, prog: u32) -> Option<u32> {
        Program::to_flash(self, prog)
    }

    fn code(&self, prog: u32) -> Option<&[u8]> {
        Program::code(self, prog)
    }
}

/// How the descent reads control flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rules {
    /// A relative label counts from the end of the parallel pair its instruction is in (not from its own end).
    pub pair_base: bool,
    /// The second half of a pair is decoded with the first, even when the first ends the path.
    pub pair_partner: bool,
    /// `BCC L8, src RELOP K8` (the compare-and-branch) is followed.
    pub compare_branches: bool,
    /// `RESET` ends a path.
    pub reset_stops: bool,
}

impl Rules {
    /// The Lead3 as the manuals and the firmware show it.
    pub const LEAD3: Rules = Rules {
        pair_base: true,
        pair_partner: true,
        compare_branches: true,
        reset_stops: true,
    };

    /// The earlier analysis's classifier.
    pub const EARLIER: Rules = Rules {
        pair_base: false,
        pair_partner: false,
        compare_branches: false,
        reset_stops: false,
    };
}

/// How the descent decodes and reads flow.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The flow rules.
    pub rules: Rules,
    /// The decoder (the table's, [`ngfxe_isa_c55x::decode::decode`]; a trial may substitute another to reconcile).
    pub decode: fn(&[u8]) -> Insn,
}

impl Options {
    /// The Lead3 rules with the table's decoder.
    pub const LEAD3: Options = Options {
        rules: Rules::LEAD3,
        decode: ngfxe_isa_c55x::decode::decode,
    };
}

/// One decoded site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    /// The flash program address holding its bytes.
    pub flash: u32,
    /// The instruction, or why none.
    pub insn: Insn,
}

impl Site {
    /// Whether it decoded.
    #[must_use]
    pub const fn known(&self) -> bool {
        matches!(self.insn.form, Form::Known(_))
    }
}

/// What the descent reached.
#[derive(Clone, Debug, Default)]
pub struct Reach {
    /// Every decoded site at its run-time program address, stops included.
    pub sites: BTreeMap<u32, Site>,
    /// Static targets and the sites that name them.
    pub xrefs: BTreeMap<u32, BTreeSet<u32>>,
    /// Targets no store holds (outside every section and the flash window) and the sites that name them.
    pub unmapped: BTreeMap<u32, BTreeSet<u32>>,
}

impl Reach {
    /// Instructions that decoded.
    #[must_use]
    pub fn instructions(&self) -> usize {
        self.sites.values().filter(|s| s.known()).count()
    }

    /// Their bytes, summed.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.sites
            .values()
            .filter(|s| s.known())
            .map(|s| u64::from(s.insn.len))
            .sum()
    }

    /// The flash bytes they cover, each once (a flash byte reached through two run-time addresses counts once).
    #[must_use]
    pub fn covered(&self) -> BTreeSet<u32> {
        let mut out = BTreeSet::new();
        for s in self.sites.values().filter(|s| s.known()) {
            for k in 0..u32::from(s.insn.len) {
                out.insert(s.flash.wrapping_add(k));
            }
        }
        out
    }

    /// The reached instructions in flash-address order (the earlier analysis's order), stops included: what the ports'
    /// census reads ([`super::census::census`]).
    #[must_use]
    pub fn in_flash_order(&self) -> Vec<(u32, Insn)> {
        let mut v: Vec<(u32, Insn)> = self.sites.values().map(|s| (s.flash, s.insn)).collect();
        v.sort_by_key(|(a, _)| *a);
        v
    }

    /// The stops: sites that did not decode, with why.
    #[must_use]
    pub fn stops(&self) -> Vec<(u32, Unknown)> {
        self.sites
            .iter()
            .filter_map(|(&a, s)| match s.insn.form {
                Form::Unknown(u) => Some((a, u)),
                Form::Known(_) => None,
            })
            .collect()
    }

    /// Targets that land strictly inside another site's bytes.
    #[must_use]
    pub fn overlaps(&self) -> Vec<u32> {
        self.xrefs
            .keys()
            .copied()
            .filter(|&t| {
                self.sites
                    .range(..t)
                    .next_back()
                    .is_some_and(|(&a, s)| t < a.wrapping_add(u32::from(s.insn.len)))
            })
            .collect()
    }

    /// Sites that start inside another site's bytes (two decodes sharing bytes).
    #[must_use]
    pub fn shared_starts(&self) -> Vec<u32> {
        let mut out = Vec::new();
        let mut reach_end = 0u32;
        for (&a, s) in &self.sites {
            if a < reach_end {
                out.push(a);
            }
            reach_end = reach_end.max(a.wrapping_add(u32::from(s.insn.len)));
        }
        out
    }

    /// Targets that land on the second half of a parallel pair.
    #[must_use]
    pub fn into_pairs(&self) -> Vec<u32> {
        self.xrefs
            .keys()
            .copied()
            .filter(|t| self.sites.get(t).is_some_and(|s| s.insn.parallel()))
            .collect()
    }
}

/// Descends from `seeds` (run-time program addresses) over `program`.
#[must_use]
pub fn descend<P: View + ?Sized>(program: &P, seeds: &[u32], opts: &Options) -> Reach {
    descend_calls(program, seeds, opts, usize::MAX)
}

/// Descends from `seeds`, following calls at most `depth` deep (0: the seeds' own code, their calls not followed): a
/// handler's own code and its callees, level by level, each site at the shallowest depth that reaches it.
#[must_use]
pub fn descend_calls<P: View + ?Sized>(program: &P, seeds: &[u32], opts: &Options, depth: usize) -> Reach {
    let mut reach = Reach::default();
    let mut level: Vec<u32> = Vec::new();
    for s in seeds {
        if !level.contains(s) {
            level.push(*s);
        }
    }
    let mut d = 0usize;
    while !level.is_empty() {
        let mut calls = Vec::new();
        descend_level(program, opts, &mut reach, level, &mut calls);
        d = d.saturating_add(1);
        level = if d <= depth { calls } else { Vec::new() };
    }
    reach
}

/// One level: every site reachable from `work` without a call; the calls' targets go to `calls`.
fn descend_level<P: View + ?Sized>(
    program: &P,
    opts: &Options,
    reach: &mut Reach,
    mut work: Vec<u32>,
    calls: &mut Vec<u32>,
) {
    let decode_at = |a: u32| program.code(a).map(|c| (opts.decode)(c));
    while let Some(mut r) = work.pop() {
        while !reach.sites.contains_key(&r) {
            let (Some(flash), Some(insn)) = (program.to_flash(r), decode_at(r)) else {
                // a seed (or fall-through) into no store: kept with the sites that name it, if any
                reach.unmapped.entry(r).or_default();
                break;
            };
            reach.sites.insert(r, Site { flash, insn });
            if insn.row().is_none() {
                break;
            }
            let end = r.wrapping_add(u32::from(insn.len));
            // the pair: the next instruction, if it carries the parallel-enable bit
            let partner = if opts.rules.pair_partner || opts.rules.pair_base {
                decode_at(end).filter(|j| j.parallel() && j.row().is_some())
            } else {
                None
            };
            let pair_end = partner.map_or(end, |j| end.wrapping_add(u32::from(j.len)));
            let base = if opts.rules.pair_base { pair_end } else { end };
            let mut falls = true;
            let mut halves: Vec<(u32, Insn)> = vec![(r, insn)];
            if opts.rules.pair_partner
                && let Some(j) = partner
                && let Some(f) = program.to_flash(end)
            {
                reach.sites.entry(end).or_insert(Site { flash: f, insn: j });
                halves.push((end, j));
            }
            for (at, h) in &halves {
                let Some(hr) = h.row() else { continue };
                let mut flow = hr.flow;
                if !opts.rules.compare_branches && hr.bits.starts_with("01101111") {
                    flow = Flow::Seq;
                }
                if !opts.rules.reset_stops && flow == Flow::Reset {
                    flow = Flow::Seq;
                }
                if flow.has_target()
                    && let Some(t) = h.label(if *at == r { base } else { pair_end })
                {
                    if program.to_flash(t).is_none() {
                        reach.unmapped.entry(t).or_default().insert(*at);
                    } else {
                        reach.xrefs.entry(t).or_default().insert(*at);
                        if matches!(flow, Flow::Call | Flow::CondCall) {
                            calls.push(t);
                        } else {
                            work.push(t);
                        }
                    }
                }
                falls &= flow.falls_through();
            }
            if !falls {
                break;
            }
            r = if opts.rules.pair_partner && partner.is_some() {
                pair_end
            } else {
                end
            };
        }
    }
}
