// SPDX-License-Identifier: MPL-2.0

//! The links' rules: a check of the state on a register ([`KeyCheck`]), a link and its held form ([`Link`],
//! [`HeldLink`], [`LinkHead`]), whether a link holds (`holds_parts`) and whether a run follows it, the step crossed at
//! it if need be ([`LinkHead::follows`]).

use super::*;

/// A check of the state on a register, made by a link at run time (the guest's key, a resume point's checks): the
/// field's value (zero-extended) under `mask` equals `value`, or with `ne` differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyCheck {
    /// The register's field (an age's, [`Guest::AGES`], reads the run's age).
    pub field: Field,
    /// The bits compared.
    pub mask: u32,
    /// Their value.
    pub value: u32,
    /// The check holds when they differ (an age's saturation: not 255).
    pub ne: bool,
    /// The bits are the register's upper 32 (of one wider than 32 bits, checked in two halves).
    pub high: bool,
}

impl KeyCheck {
    /// A check that holds of every value (an unused place of a fixed list of checks).
    pub const NONE: KeyCheck = KeyCheck {
        field: Field::new(0),
        mask: 0,
        value: 0,
        ne: false,
        high: false,
    };

    /// Whether it holds of `v`, the field's value.
    #[must_use]
    pub const fn holds(self, v: u64) -> bool {
        let v = if self.high { (v >> 32) as u32 } else { v as u32 };
        ((v & self.mask) == self.value) != self.ne
    }
}

/// The most state checks a link in the blocks' code makes; a link needing more is left to the dispatcher.
pub const LINK_CHECKS: usize = 16;

/// The most cache blocks a link in the blocks' code checks ([`Link::fetched`]).
pub const LINK_FETCHED: usize = 4;

/// The most comparisons a held link's head makes ([`LinkHead::compares`]).
pub const LINK_COMPARES: usize = 4;

/// No state word ([`LinkHead::words`]).
const NO_WORD: u8 = u8::MAX;

/// A comparison of one state word ([`Guest::state_word`]), several registers at once: the word under `mask` equals `value`
/// (whose bits lie within the mask).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Compare {
    /// The bits compared.
    pub mask: u64,
    /// Their value.
    pub value: u64,
}

/// The checks `checks` as comparisons of the guest's state words, those of one word made at once: each word's number and
/// its comparison, the lowest word first, unused places [`NO_WORD`] at the end. `None` when a check reads no state word,
/// two ask for different values of a bit, or they need more than [`LINK_COMPARES`] words: the checks are then made one
/// by one.
fn compares<G: Guest>(checks: &[KeyCheck]) -> Option<([u8; LINK_COMPARES], [Compare; LINK_COMPARES])> {
    let mut held = [(NO_WORD, Compare::default()); LINK_COMPARES];
    for c in checks {
        let (word, new) = G::state_check(c)?;
        let k = held.iter().position(|h| h.0 == word || h.0 == NO_WORD)?;
        let (w, all) = held.get_mut(k)?;
        if new.value & !new.mask != 0 || all.mask & new.mask & (all.value ^ new.value) != 0 {
            return None;
        }
        *w = word;
        all.mask |= new.mask;
        all.value |= new.value;
    }
    held.sort_unstable_by_key(|h| h.0);
    Some((held.map(|h| h.0), held.map(|h| h.1)))
}

/// A link in a block's code ([`Executor::set_link`]): what a chain point ([`Func::chains`]) checks and does to
/// enter its successor itself, as the dispatcher would, within the same frame.
///
/// The code follows the link only when it was set at the frame's [`Head::link_gen`], its [`Link::checks`] hold and the
/// budget holds the successor's first segment (the frame's counter [`Func::unit`] plus [`Link::need`] within
/// [`Head::budget`]). It then adds [`Link::delta`] to the frame's counters, sets the frame's `entry` to [`Link::entry`]
/// and its `link` to [`Link::token`] plus one, counts a hop and runs the successor. Otherwise the block leaves at the
/// chain point's exit site.
#[derive(Clone, Copy, Debug)]
pub struct Link<'a, C> {
    /// The successor's code.
    pub to: &'a C,
    /// Where it is entered (0 its start, `n` its `n`-th resume point).
    pub entry: u16,
    /// The budget the chain point needs: the exit's straight-line part of the budget's counter plus the successor's
    /// need.
    pub need: u64,
    /// What the frame's counters take: the exit's straight-line part ([`crate::build::ExitSite::counts`]) less what a
    /// resume point's entry counts without having run it (`ResumeSite::counts`).
    pub delta: [i64; crate::frame::NCTR],
    /// The links' generation it is set at ([`Head::link_gen`]).
    pub generation: u64,
    /// For a successor with I/O entered at its start: the exit's straight-line part of the budget's counter plus one.
    /// The link is followed only while the frame's counter plus this is within the step's edge ([`Head::edge`]), as the
    /// dispatcher enters such a block only before the edge. 0 for any other successor.
    pub edge_need: u64,
    /// The dispatcher's name for the link: the frame's `link` once it is followed, less one.
    pub token: u64,
    /// The successor's variant ([`crate::blocks::Ref::bits`]): the frame's [`Head::last`] once the link is
    /// followed, so the frame names the block that left.
    pub target: u64,
    /// What the link checks before it is followed (at most [`LINK_CHECKS`], each on a register of at most 32 bits): the
    /// key bits its target depends on that the exit does not fix, and a resume point's checks.
    pub checks: &'a [KeyCheck],
    /// The cache blocks (block, tag, lines) a resume point's code relies on, at most [`LINK_FETCHED`], each checked in
    /// the frame's mirror ([`Guest::fetched`]).
    pub fetched: &'a [(u8, u16, u8)],
    /// The exit's straight-line instruction count ([`crate::build::ExitSite::counts`]), which an age check
    /// ([`Guest::AGES`]) adds to the frame's count to read the age at the chain point ([`Head::age`]).
    pub instr: u64,
}

/// A link as an executor holds it: [`Link`] kept for a chain point, its target by the executor's own name
/// ([`HeldLink::to`]). The run checks it when a block leaves at that chain point and runs the successor without the
/// dispatcher. Shared by the executors that follow links between their blocks' calls (desktop and browser).
///
/// A run reads its [`LinkHead`] at a hop, and the link itself only for a check the head cannot hold.
#[derive(Clone, Debug, PartialEq, Eq)]
#[repr(C, align(64))]
pub struct HeldLink {
    /// [`Link::generation`] (0: none held — never followed, the frame's generation starting at 1).
    pub generation: u64,
    /// [`Link::target`].
    pub target: u64,
    /// [`Link::need`] (one beyond 32 bits: the link not held).
    pub need: u32,
    /// [`Link::edge_need`] (one beyond 32 bits: the link not held).
    pub edge_need: u32,
    /// [`Link::delta`] (a delta outside 32 bits: the link not held).
    pub delta: [i32; crate::frame::NCTR],
    /// [`Link::token`] plus one: the frame's `link` once it is followed.
    pub link: u32,
    /// The successor's code by the executor's own name for it (its index), which the executor sets ([`HeldLink::of`]
    /// leaves 0).
    pub to: u32,
    /// [`Link::entry`].
    pub entry: u16,
    /// How many checks the link makes.
    pub n: u8,
    /// How many of the cache's blocks the link checks.
    pub nf: u8,
    /// [`Link::instr`].
    pub instr: u64,
    /// [`Link::checks`], the first [`HeldLink::n`] of these (held in place: a link set allocates nothing).
    pub checks: [KeyCheck; LINK_CHECKS],
    /// [`Link::fetched`], the first [`HeldLink::nf`] of these.
    pub fetched: [(u8, u16, u8); LINK_FETCHED],
}

const _: () = assert!(core::mem::offset_of!(HeldLink, nf) < 64);

impl Default for HeldLink {
    /// None held.
    fn default() -> HeldLink {
        HeldLink {
            generation: 0,
            target: 0,
            need: 0,
            edge_need: 0,
            delta: [0; crate::frame::NCTR],
            link: 0,
            to: 0,
            entry: 0,
            n: 0,
            nf: 0,
            instr: 0,
            checks: [KeyCheck::NONE; LINK_CHECKS],
            fetched: [(0, 0, 0); LINK_FETCHED],
        }
    }
}

impl HeldLink {
    /// `l` as held.
    #[must_use]
    pub fn of<C>(l: &Link<'_, C>) -> HeldLink {
        let mut checks = [KeyCheck::NONE; LINK_CHECKS];
        let n = l.checks.len().min(checks.len());
        checks[..n].copy_from_slice(&l.checks[..n]);
        let mut fetched = [(0, 0, 0); LINK_FETCHED];
        let nf = l.fetched.len().min(fetched.len());
        fetched[..nf].copy_from_slice(&l.fetched[..nf]);
        let mut delta = [0i32; crate::frame::NCTR];
        let mut fits = true;
        for (d, &x) in delta.iter_mut().zip(&l.delta) {
            match i32::try_from(x) {
                Ok(v) => *d = v,
                Err(_) => fits = false,
            }
        }
        let link = u32::try_from(l.token + 1);
        let (need, edge_need) = (u32::try_from(l.need), u32::try_from(l.edge_need));
        HeldLink {
            // more checks than it holds, a delta, a need or a token it cannot hold (the dispatcher sets none such):
            // never followed
            generation: if l.checks.len() > n
                || l.fetched.len() > nf
                || !fits
                || link.is_err()
                || need.is_err()
                || edge_need.is_err()
            {
                0
            } else {
                l.generation
            },
            target: l.target,
            need: need.unwrap_or(0),
            edge_need: edge_need.unwrap_or(0),
            delta,
            link: link.unwrap_or(0),
            to: 0,
            entry: l.entry,
            n: n as u8,
            nf: nf as u8,
            instr: l.instr,
            checks,
            fetched,
        }
    }

    /// Whether a block that left at the link's chain point goes on to the successor now, its checks made one by one:
    /// the link is of the frame's generation, its checks hold, the frame's counter `unit` ([`Func::unit`]) plus its
    /// need is within the budget, for a successor with I/O plus its edge need within the step's edge
    /// ([`Link::edge_need`]), and the cache blocks a resume point relies on are in the frame's mirror
    /// ([`Link::fetched`]). [`LinkHead::holds`] is the same rule, the checks of one state word made at once.
    #[inline(always)]
    #[must_use]
    pub fn holds<G: Guest>(&self, regs: &G::Regs, frame: &Frame<G::Part>, unit: u8) -> bool {
        self.holds_with::<G>(regs, frame, unit, true)
    }

    /// [`HeldLink::holds`] but for the step's edge: whether the link would be followed were the step crossed
    /// ([`Guest::cross`]); off the hot path.
    #[cold]
    #[inline(never)]
    #[must_use]
    pub fn holds_beyond_edge<G: Guest>(&self, regs: &G::Regs, frame: &Frame<G::Part>, unit: u8) -> bool {
        self.holds_with::<G>(regs, frame, unit, false)
    }

    /// [`HeldLink::holds`], the step's edge checked when `edge`.
    #[inline(always)]
    fn holds_with<G: Guest>(&self, regs: &G::Regs, frame: &Frame<G::Part>, unit: u8, edge: bool) -> bool {
        within(
            self.generation,
            self.need,
            if edge { self.edge_need } else { 0 },
            &frame.head,
            unit,
        ) && self.checks_hold::<G>(regs, frame)
            && self.fetched_hold::<G>(frame)
    }

    /// Whether its checks hold, one by one.
    #[inline]
    fn checks_hold<G: Guest>(&self, regs: &G::Regs, frame: &Frame<G::Part>) -> bool {
        self.checks[..usize::from(self.n)].iter().all(|c| {
            let v = match G::age_index(c.field) {
                // the age the run has made here, as the dispatcher writes it back
                Some(k) => frame.head.age(k, self.instr),
                _ => G::get(regs, frame, c.field),
            };
            c.holds(v as u64)
        })
    }

    /// Whether the cache blocks it checks are in the frame's mirror.
    #[inline]
    fn fetched_hold<G: Guest>(&self, frame: &Frame<G::Part>) -> bool {
        self.fetched[..usize::from(self.nf)]
            .iter()
            .all(|&(i, tag, lines)| G::fetched(frame, i, tag, lines))
    }
}

/// Whether a link of generation `generation` may be followed by the frame's counters: of the frame's generation, the
/// counter `unit` plus `need` within the budget and, for an `edge_need` other than 0, plus that within the step's edge.
#[inline(always)]
fn within(generation: u64, need: u32, edge_need: u32, head: &Head, unit: u8) -> bool {
    let counter = head.counter(usize::from(unit));
    generation == head.link_gen
        && counter.wrapping_add(u64::from(need)) <= head.budget
        && (edge_need == 0 || counter.wrapping_add(u64::from(edge_need)) <= head.edge)
}

/// A held link as a run reads it at a hop: all of [`HeldLink`] that is not a check in the first cache line, its checks
/// as comparisons of the state's words in the second. An executor keeps a block's heads side by side and reads the
/// link itself only for what a head cannot hold ([`LinkHead::holds`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C, align(64))]
pub struct LinkHead {
    /// [`HeldLink::generation`].
    pub generation: u64,
    /// [`HeldLink::target`].
    pub target: u64,
    /// [`HeldLink::need`].
    pub need: u32,
    /// [`HeldLink::edge_need`].
    pub edge_need: u32,
    /// [`HeldLink::delta`].
    pub delta: [i32; crate::frame::NCTR],
    /// [`HeldLink::link`].
    pub link: u32,
    /// [`HeldLink::to`].
    pub to: u32,
    /// [`HeldLink::entry`].
    pub entry: u16,
    /// The checks left to the link ([`HeldLink::n`]; 0 when the comparisons make them all).
    pub n: u8,
    /// [`HeldLink::nf`].
    pub nf: u8,
    /// The state words compared, in the comparisons' order; from the first `NO_WORD` on, none.
    pub words: [u8; LINK_COMPARES],
    /// The comparisons of the words.
    pub compares: [Compare; LINK_COMPARES],
}

const _: () = assert!(size_of::<LinkHead>() == 128);
const _: () = assert!(core::mem::offset_of!(LinkHead, compares) == 64);

impl Default for LinkHead {
    /// None held.
    fn default() -> LinkHead {
        LinkHead {
            generation: 0,
            target: 0,
            need: 0,
            edge_need: 0,
            delta: [0; crate::frame::NCTR],
            link: 0,
            to: 0,
            entry: 0,
            n: 0,
            nf: 0,
            words: [NO_WORD; LINK_COMPARES],
            compares: [Compare::default(); LINK_COMPARES],
        }
    }
}

impl LinkHead {
    /// `h`'s head.
    #[must_use]
    pub fn of<G: Guest>(h: &HeldLink) -> LinkHead {
        let all = compares::<G>(&h.checks[..usize::from(h.n)]);
        let n = if all.is_some() { 0 } else { h.n };
        let (words, compares) = all.unwrap_or(([NO_WORD; LINK_COMPARES], [Compare::default(); LINK_COMPARES]));
        LinkHead {
            generation: h.generation,
            target: h.target,
            need: h.need,
            edge_need: h.edge_need,
            delta: h.delta,
            link: h.link,
            to: h.to,
            entry: h.entry,
            n,
            nf: h.nf,
            words,
            compares,
        }
    }

    /// [`HeldLink::holds`] of the link `rest` whose head this is: the checks by the comparisons, `rest` read only for
    /// what they leave.
    #[inline(always)]
    #[must_use]
    pub fn holds<G: Guest>(&self, rest: &HeldLink, regs: &G::Regs, frame: &Frame<G::Part>, unit: u8) -> bool {
        within(self.generation, self.need, self.edge_need, &frame.head, unit)
            && self.words_hold::<G>(rest, regs, frame)
            && (self.n == 0 || rest.checks_hold::<G>(regs, frame))
            && (self.nf == 0 || rest.fetched_hold::<G>(frame))
    }

    /// Whether the comparisons hold: a plain loop, which a build for size takes into the hop's own code (the iterators'
    /// form stayed a call a hop in the browser).
    #[inline(always)]
    fn words_hold<G: Guest>(&self, rest: &HeldLink, regs: &G::Regs, frame: &Frame<G::Part>) -> bool {
        for (w, c) in self.words.iter().zip(&self.compares) {
            if *w == NO_WORD {
                break;
            }
            if G::state_word(regs, frame, *w, c.mask, &rest.instr) != c.value {
                return false;
            }
        }
        true
    }

    /// Whether the executor's run follows the link now (every linking executor's rule; `rest` is read only for what
    /// the head cannot hold): it holds ([`LinkHead::holds`]); or, past the step's edge into a successor with I/O
    /// ([`Link::edge_need`]), the run may cross the step ([`Guest::may_cross`]), the link would hold beyond the edge,
    /// and it holds once the step is crossed here as the dispatcher would between runs ([`Guest::cross`]).
    #[inline(always)]
    #[must_use]
    pub fn follows<G: Guest>(
        &self,
        rest: &HeldLink,
        regs: &G::Regs,
        frame: &mut Frame<G::Part>,
        ports: &mut G::Ports<'_>,
        unit: u8,
    ) -> bool {
        self.holds::<G>(rest, regs, frame, unit)
            || (self.edge_need != 0
                && G::may_cross(frame)
                && rest.holds_beyond_edge::<G>(regs, frame, unit)
                && G::cross(frame, ports, rest, unit)
                && self.holds::<G>(rest, regs, frame, unit))
    }

    /// The successor entered: the frame's counters take the delta, its `entry`, `link` and `last` the link's, a hop
    /// counted.
    #[inline]
    pub fn enter(&self, frame: &mut Head) {
        frame.enter_hop(
            self.delta.map(i64::from),
            u64::from(self.entry),
            u64::from(self.link),
            self.target,
        );
    }
}
