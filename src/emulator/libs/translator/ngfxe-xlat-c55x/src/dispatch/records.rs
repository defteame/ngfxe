// SPDX-License-Identifier: MPL-2.0

//! **The entry records** ([`Rec`]) and the run loop's lookup over them ([`Looker`]).

use super::{Found, Seen};
use crate::C55x;
use crate::cache::{Cache, Ref};
use crate::field::C55xFields as _;
use crate::frame::{Frame, Geometry};
use crate::front::Key;
use ngfxe_xlat::build::ExitKind;
use ngfxe_xlat::exec::{Left, Lookup};
use ngfxe_xlat::field::Field;
use ngfxe_xlat::frame::{INSTR, STEPS};
use ngfxe_xlat::guest::Guest as _;

/// The entry records' index bits (4 MB, of which a chain's start reads only its own lines): 2^16 records leave a third
/// as many first looks with no record as 2^14.
pub(crate) const REC_BITS: u32 = 16;
/// The entry records' room.
pub(crate) const RECS: usize = 1 << REC_BITS;

/// The entry record of (`pc`, `key`) among [`RECS`].
#[inline]
pub(crate) const fn rec_slot(pc: u32, key: Key) -> usize {
    (((pc as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ key.hash()) >> (64 - REC_BITS)) as usize
}

/// [`Rec::kind`]: none.
pub(crate) const K_EMPTY: u8 = 0;
/// [`Rec::kind`]: [`Seen::Block`].
pub(crate) const K_BLOCK: u8 = 1;
/// [`Rec::kind`]: [`Seen::Cold`].
pub(crate) const K_COLD: u8 = 2;
/// [`Rec::kind`]: [`Seen::Direct`].
pub(crate) const K_DIRECT: u8 = 3;
/// [`Rec::kind`]: [`Seen::Failed`].
pub(crate) const K_FAILED: u8 = 4;
/// [`Rec::kind`]: [`Seen::Making`].
pub(crate) const K_MAKING: u8 = 5;
/// [`Rec::flags`]: the variant has entry checks of its own, checked by the dispatcher at entry.
pub(crate) const R_CHECKS: u8 = 1;
/// [`Rec::flags`]: the variant reaches the I/O space.
pub(crate) const R_IO: u8 = 2;

/// An entry record: what a (pc, key) met last led to, in one cache line, tagged with the whole pair. A record that does
/// not match costs the slow path, never a wrong block or a wrong refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C, align(64))]
pub(crate) struct Rec {
    /// The (pc, key) whole ([`Key::tag`]).
    pub(crate) tag: [u64; 5],
    /// [`K_BLOCK`]: the variant ([`Ref::bits`]); [`K_FAILED`]: the reason's index, and the code epoch's writes above
    /// bit 16.
    pub(crate) target: u64,
    /// [`K_BLOCK`] at a block's start: the pair's other variant (0 none), tried and swapped in when the target's own
    /// entry checks refuse the state (two variants of one key that each took a circular buffer's size as a constant).
    pub(crate) alt: u64,
    /// The executor's handle of the block's code once the dispatcher has run it (0: not yet).
    pub(crate) handle: u32,
    /// [`K_BLOCK`]: the entry (0 the block's start, `n` its `n`-th resume point).
    pub(crate) at: u16,
    /// What it is ([`K_EMPTY`] … [`K_MAKING`]).
    pub(crate) kind: u8,
    /// [`K_BLOCK`]: [`R_CHECKS`], [`R_IO`].
    pub(crate) flags: u8,
}

const _: () = assert!(size_of::<Rec>() == 64);

impl Rec {
    pub(crate) const EMPTY: Rec = Rec {
        tag: [0; 5],
        target: 0,
        alt: 0,
        handle: 0,
        at: 0,
        kind: K_EMPTY,
        flags: 0,
    };

    /// What it records.
    #[inline]
    pub(crate) const fn seen(&self) -> Seen {
        match self.kind {
            K_BLOCK => Seen::Block(Ref::from_bits(self.target), self.at),
            K_COLD => Seen::Cold,
            K_DIRECT => Seen::Direct,
            K_FAILED => Seen::Failed(self.target as u16, (self.target >> 16) as u32),
            K_MAKING => Seen::Making,
            _ => Seen::Empty,
        }
    }

    /// Whether it is the record of (`pc`, `key`) ([`Key::tag`]), the words compared by or'ed differences (array equality
    /// compiles to a `memcmp` call). The key's words are taken one by one, as they were written: a tag made of them first
    /// is copied in pairs, which waits for the key's writes.
    #[inline(always)]
    pub(crate) fn is(&self, pc: u32, key: &Key) -> bool {
        let (s, w) = (&self.tag, key.words_ref());
        self.kind != K_EMPTY
            && (w[2] | w[3]) >> 48 == 0
            && ((w[0] ^ s[0])
                | (w[1] ^ s[1])
                | (w[2] ^ u64::from(pc & 0xFFFF) << 48 ^ s[2])
                | (w[3] ^ u64::from(pc >> 16) << 48 ^ s[3])
                | (w[4] ^ s[4]))
                == 0
    }
}

/// The run loop's lookup ([`Lookup`]): at a chain point none of whose links in the code holds, or at a side exit, the
/// executor's run reads the entry record of the state's (pc, key) and runs the block it names, without a way out to the
/// dispatcher.
pub(crate) struct Looker<'a, C> {
    /// The cache.
    pub(crate) cache: &'a Cache<C>,
    /// The entry records.
    pub(crate) recs: &'a [Rec],
    /// The block the dispatcher entered (the one that left while the frame names none), and where.
    pub(crate) first: Found,
    /// The code epoch's writes now (a block verified at another is left to the dispatcher).
    pub(crate) writes: u64,
    /// The budget counter's index.
    pub(crate) unit: usize,
    /// The dispatcher's further ways on too ([`crate::dispatch::DispatchOptions::look_far`]).
    pub(crate) far: bool,
    /// Only a block's first bundle is held to the step's edge ([`crate::dispatch::DispatchOptions::edge_first`]).
    pub(crate) first_only: bool,
    /// The blocks it found.
    pub(crate) found: core::cell::Cell<u64>,
    /// Those after a side exit.
    pub(crate) aside: core::cell::Cell<u64>,
}

impl<C> Looker<'_, C> {
    /// **The dispatcher's own rule** after an end or a side exit ([`crate::dispatch::Dispatcher::next_linked`]), exact by
    /// construction: it goes on only to a block the dispatcher's own lookup could have chosen. The block that left
    /// reaches no I/O; the budget is not spent; the state's key (with the tripwires' ages as the run made them) and pc
    /// match the record whole; the record names a live block with a ready handle, verified at this code epoch, not on
    /// trial, its need within the budget. Without [`Looker::far`] the block that left did so at an end and the record
    /// names a block's start with no entry checks of its own and no I/O; with it, the entry checks are made here
    /// ([`Looker::holds`]), a resume point is entered as a link enters it, and a block that reaches the I/O space before
    /// the step's edge.
    fn after<R: Geometry>(
        &self,
        left: Left,
        site: u16,
        regs: &mut ngfxe_cpu_c55x::Regs,
        frame: &mut Frame<R>,
        ready: &mut dyn FnMut(u64) -> bool,
    ) -> Option<u64> {
        let (src, from) = if frame.head.last != 0 {
            (Ref::from_bits(frame.head.last), frame.head.entry as u16)
        } else {
            self.first.entry()
        };
        let v = self.cache.get(src)?;
        if v.io {
            return None;
        }
        let ex = v.exits.get(usize::from(site))?;
        if left == Left::Aside {
            if !self.far {
                return None;
            }
            // a side exit the block reached past the bundle it was entered at: it ran a bundle, so a chain of them ends
            let ran = match from {
                0 => ex.counts[STEPS] != 0,
                e => matches!(v.resumes.get(usize::from(e) - 1), Some(Some(p)) if ex.pc != Some(p.pc)),
            };
            if ex.kind != ExitKind::Side || ex.pc.is_none() || !ran {
                return None;
            }
        } else if ex.kind != ExitKind::End {
            return None;
        } else if left == Left::Free {
            // a way free: the dispatcher sets the link, unless it tried one there and the code can't hold it
            let point = v.chains.binary_search(&site).ok()?;
            if !self.far || v.code_links.get(point)?.tried.0 != frame.head.link_gen {
                return None;
            }
        }
        let counter = frame
            .head
            .counter(self.unit)
            .wrapping_add(u64::from(ex.counts[self.unit]));
        if counter >= frame.head.budget {
            return None;
        }
        let pc = ex.pc.unwrap_or(regs.pc);
        let n = u64::from(ex.counts[INSTR]);
        let key = {
            let age = |k: usize| frame.head.age(k, n) as u8;
            Key::of_ages(regs, [age(0), age(1), age(2)])
        };
        let s = self.recs.get(rec_slot(pc, key))?;
        if !(s.is(pc, &key) && s.kind == K_BLOCK && s.handle != 0) {
            return None;
        }
        let t = Ref::from_bits(s.target);
        let tv = self.cache.get(t)?;
        if tv.verified != self.writes {
            return None;
        }
        let (need, owed) = if s.at == 0 {
            let plain = s.flags == 0 && !tv.io;
            if tv.trial || !(plain || self.far) {
                return None;
            }
            if tv.io && !(self.first_only && counter < frame.head.edge) {
                return None;
            }
            if s.flags & R_CHECKS != 0 && !self.holds(&tv.checks, regs, frame, n) {
                return None;
            }
            (tv.need, None)
        } else {
            let Some(Some(p)) = tv.resumes.get(usize::from(s.at) - 1) else {
                return None;
            };
            if !self.far
                || (tv.io && !self.first_only)
                || !p.key.matches(key, p.mask)
                || !super::holds(frame, &p.fetched)
                || !self.holds(&p.checks, regs, frame, n)
            {
                return None;
            }
            (p.need, Some(&p.counts))
        };
        if counter.wrapping_add(u64::from(need)) > frame.head.budget || !ready(u64::from(s.handle)) {
            return None;
        }
        regs.pc = pc;
        let mut delta = ex.counts.map(i64::from);
        for (d, o) in delta.iter_mut().zip(owed.into_iter().flatten()) {
            *d -= o;
        }
        frame.head.enter_hop(delta, u64::from(s.at), 0, t.bits());
        self.found.set(self.found.get() + 1);
        self.aside.set(self.aside.get() + u64::from(left == Left::Aside));
        Some(u64::from(s.handle))
    }

    /// Whether the state passes `checks`, a block's or a resume point's own: the ages as the run has made them, `n`
    /// instructions past its counter; a field held in the frame otherwise is the dispatcher's to read.
    fn holds<R: Geometry>(
        &self,
        checks: &[(Field, i64)],
        regs: &ngfxe_cpu_c55x::Regs,
        frame: &Frame<R>,
        n: u64,
    ) -> bool {
        checks.iter().all(|&(f, x)| match C55x::<R>::age_index(f) {
            Some(k) => frame.head.age(k, n) == x,
            None => !f.in_frame() && crate::field::get(regs, frame, f) == x,
        })
    }
}

impl<C, R: Geometry> Lookup<C55x<R>> for Looker<'_, C> {
    fn next(
        &self,
        left: Left,
        site: u16,
        regs: &mut ngfxe_cpu_c55x::Regs,
        frame: &mut Frame<R>,
        ready: &mut dyn FnMut(u64) -> bool,
    ) -> Option<u64> {
        self.after(left, site, regs, frame, ready)
    }
}
