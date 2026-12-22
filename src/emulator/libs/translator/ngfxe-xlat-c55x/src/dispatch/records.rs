// SPDX-License-Identifier: MPL-2.0

//! **The entry records** ([`Rec`]) and the run loop's lookup over them ([`Looker`]).

use super::Seen;
use crate::C55x;
use crate::cache::{Cache, Ref};
use crate::frame::{Frame, Geometry};
use crate::front::Key;
use ngfxe_xlat::build::ExitKind;
use ngfxe_xlat::exec::Lookup;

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

    /// Whether it is the record of tag `tag`, the words compared by or'ed differences (array equality compiles to a
    /// `memcmp` call).
    #[inline]
    pub(crate) fn is(&self, tag: Option<[u64; 5]>) -> bool {
        let Some(t) = tag else { return false };
        let s = &self.tag;
        self.kind != K_EMPTY && ((t[0] ^ s[0]) | (t[1] ^ s[1]) | (t[2] ^ s[2]) | (t[3] ^ s[3]) | (t[4] ^ s[4])) == 0
    }
}

/// The run loop's lookup ([`Lookup`]): at a chain point none of whose links in the code holds, the executor's run reads
/// the entry record of the state's (pc, key) and runs the block it names, without a way out to the dispatcher.
pub(crate) struct Looker<'a, C> {
    /// The cache.
    pub(crate) cache: &'a Cache<C>,
    /// The entry records.
    pub(crate) recs: &'a [Rec],
    /// The block the dispatcher entered (the one that left while the frame names none).
    pub(crate) first: Ref,
    /// The code epoch's writes now (a block verified at another is left to the dispatcher).
    pub(crate) writes: u64,
    /// The budget counter's index.
    pub(crate) unit: usize,
    /// The blocks it found.
    pub(crate) found: core::cell::Cell<u64>,
}

impl<C, R: Geometry> Lookup<C55x<R>> for Looker<'_, C> {
    /// The dispatcher's own rule after an end ([`crate::dispatch::Dispatcher::next_linked`]), **exact by construction**:
    /// it goes on only to a block the dispatcher's own lookup could have chosen. The block that left reaches no I/O and
    /// left at an end; the budget is not spent; the state's key (with the tripwires' ages as the run made them) and
    /// pc match the record whole; the record names a live block's start with no entry checks of its own, no I/O, a
    /// ready handle, verified at this code epoch, its need within the budget. Entered as a link enters it.
    fn next(
        &self,
        site: u16,
        regs: &mut ngfxe_cpu_c55x::Regs,
        frame: &mut Frame<R>,
        ready: &mut dyn FnMut(u64) -> bool,
    ) -> Option<u64> {
        let src = if frame.head.last != 0 {
            Ref::from_bits(frame.head.last)
        } else {
            self.first
        };
        let v = self.cache.get(src)?;
        if v.io {
            return None;
        }
        let ex = v.exits.get(usize::from(site))?;
        if ex.kind != ExitKind::End {
            return None;
        }
        let counter = frame
            .head
            .counter(self.unit)
            .wrapping_add(u64::from(ex.counts[self.unit]));
        if counter >= frame.head.budget {
            return None;
        }
        let pc = ex.pc.unwrap_or(regs.pc);
        let key = {
            let n = u64::from(ex.counts[ngfxe_xlat::frame::INSTR]);
            let age = |k: usize| frame.head.age(k, n) as u8;
            Key::of_ages(regs, [age(0), age(1), age(2)])
        };
        let s = self.recs.get(rec_slot(pc, key))?;
        if !(s.is(key.tag(pc)) && s.kind == K_BLOCK && s.at == 0 && s.flags == 0 && s.handle != 0) {
            return None;
        }
        let t = Ref::from_bits(s.target);
        let tv = self.cache.get(t)?;
        if tv.verified != self.writes
            || tv.io
            || tv.trial
            || counter.wrapping_add(u64::from(tv.need)) > frame.head.budget
        {
            return None;
        }
        if !ready(u64::from(s.handle)) {
            return None;
        }
        regs.pc = pc;
        frame.head.enter_hop(ex.counts.map(i64::from), 0, 0, t.bits());
        self.found.set(self.found.get() + 1);
        Some(u64::from(s.handle))
    }
}
