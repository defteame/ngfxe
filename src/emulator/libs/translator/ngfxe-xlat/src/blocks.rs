// SPDX-License-Identifier: MPL-2.0

//! **The block table**: the translated blocks a guest's dispatcher keeps, each in a slot with a **generation**, found
//! by the identity the guest gives its code (the C55x's pc, its variants told apart by key and content in
//! `ngfxe-xlat-c55x`'s cache; the toy guest's physical address, so its blocks survive a TLB flush).
//!
//! - **A reference** ([`Ref`]) names a slot at a generation: its block while that block lives there, and nothing
//!   after. A link to a block ([`crate::exec::Link`]) dies with it and is never followed into whatever takes the slot
//!   next.
//! - **A live block's generation is never 0** ([`next_generation`]): a reference's [`Ref::bits`] is never 0 for a live
//!   block, the "none" of the frame's [`Head::last`](crate::frame::Head::last), an entry record's and the executors'
//!   slots.
//! - **Invalidation by generation** is two-level: a block dropped moves its slot's generation (its references die); a
//!   guest's dispatcher moves the frame's links' generation ([`Head::link_gen`](crate::frame::Head::link_gen)) whenever
//!   any link may have gone stale (a block dropped, the code changed, the guest's address translation changed), so the
//!   executors follow none set before.

use alloc::vec::Vec;

use crate::util::FxMap;

/// A slot and its generation: a block's name while it lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ref {
    slot: u32,
    generation: u32,
}

/// A slot's generation after `g`: the first is `next_generation(0)`, 1, and 0 is skipped where the count wraps, so
/// a live block's [`Ref::bits`] is never 0, which every reader takes for "none" ([`crate::frame::Head::last`]: the
/// block the dispatcher entered). A live block with bits 0 would make a chain into it read as still in the entered
/// block, and the dispatcher would take that block's exit (its pc, its counts).
#[must_use]
pub const fn next_generation(g: u32) -> u32 {
    match g.wrapping_add(1) {
        0 => 1,
        n => n,
    }
}

impl Ref {
    /// Its slot.
    #[must_use]
    pub const fn slot(self) -> u32 {
        self.slot
    }

    /// Its slot and generation as one word (an entry record's, a frame's): the slot in the low half, the generation in
    /// the high — never 0 for a live block ([`next_generation`]).
    #[must_use]
    pub const fn bits(self) -> u64 {
        self.slot as u64 | (self.generation as u64) << 32
    }

    /// The reference [`Ref::bits`] made `b` of (the table's generation check decides whether it still names a block).
    #[must_use]
    pub const fn from_bits(b: u64) -> Ref {
        Ref {
            slot: b as u32,
            generation: (b >> 32) as u32,
        }
    }
}

/// The block table: blocks of type `V` in slots with generations, found by their code identity `K`.
pub struct Blocks<K, V> {
    slots: Vec<Option<V>>,
    generations: Vec<u32>,
    /// The slots freed, the last freed taken first.
    free: Vec<u32>,
    /// The live slots under each identity, in the order placed.
    by: FxMap<K, Vec<u32>>,
}

impl<K, V> Default for Blocks<K, V> {
    fn default() -> Blocks<K, V> {
        Blocks {
            slots: Vec::new(),
            generations: Vec::new(),
            free: Vec::new(),
            by: FxMap::default(),
        }
    }
}

impl<K: Copy + Eq + core::hash::Hash, V> Blocks<K, V> {
    /// An empty table.
    #[must_use]
    pub fn new() -> Blocks<K, V> {
        Blocks::default()
    }

    /// The live slots under identity `k`, in the order placed (empty: none).
    #[must_use]
    pub fn slots_of(&self, k: &K) -> &[u32] {
        self.by.get(k).map_or(&[], Vec::as_slice)
    }

    /// Whether any block lives under identity `k`.
    #[must_use]
    pub fn has(&self, k: &K) -> bool {
        self.by.contains_key(k)
    }

    /// The block in slot `slot`, whatever its generation.
    #[must_use]
    pub fn at(&self, slot: u32) -> Option<&V> {
        self.slots.get(slot as usize)?.as_ref()
    }

    /// The reference to slot `slot` at its generation now (a slot that exists).
    ///
    /// # Panics
    /// On a slot the table never had.
    #[must_use]
    pub fn current(&self, slot: u32) -> Ref {
        Ref {
            slot,
            generation: self.generations[slot as usize],
        }
    }

    /// The live block in slot `slot`, if one lives there: its reference.
    #[must_use]
    pub fn at_slot(&self, slot: u32) -> Option<Ref> {
        self.at(slot)?;
        Some(Ref {
            slot,
            generation: *self.generations.get(slot as usize)?,
        })
    }

    /// The block `r` names, while it is the one it named.
    #[inline]
    #[must_use]
    pub fn get(&self, r: Ref) -> Option<&V> {
        if self.generations.get(r.slot as usize) != Some(&r.generation) {
            return None;
        }
        self.slots.get(r.slot as usize)?.as_ref()
    }

    /// [`Blocks::get`], mutable.
    #[inline]
    pub fn get_mut(&mut self, r: Ref) -> Option<&mut V> {
        if self.generations.get(r.slot as usize) != Some(&r.generation) {
            return None;
        }
        self.slots.get_mut(r.slot as usize)?.as_mut()
    }

    /// Every live block, by slot.
    pub fn iter(&self) -> impl Iterator<Item = &V> + '_ {
        self.slots.iter().flatten()
    }

    /// Every live block, by slot, to change in place (its identity stays).
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut V> + '_ {
        self.slots.iter_mut().flatten()
    }

    /// How many blocks live.
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    /// Whether none lives.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Puts block `v` under identity `k` in a slot (the last freed, else a new one at generation `next_generation(0)`)
    /// and returns its reference.
    pub fn insert(&mut self, k: K, v: V) -> Ref {
        let slot = match self.free.pop() {
            Some(s) => {
                self.slots[s as usize] = Some(v);
                s
            }
            None => {
                self.slots.push(Some(v));
                self.generations.push(next_generation(0));
                (self.slots.len() - 1) as u32
            }
        };
        self.by.entry(k).or_default().push(slot);
        Ref {
            slot,
            generation: self.generations[slot as usize],
        }
    }

    /// Takes the block `r` names out of the table (its slot's generation moved: every reference to it dies; the slot
    /// freed), `key` its identity: the block, if `r` still named one.
    pub fn remove(&mut self, r: Ref, key: impl FnOnce(&V) -> K) -> Option<V> {
        if self.generations.get(r.slot as usize) != Some(&r.generation) {
            return None;
        }
        let v = self.slots[r.slot as usize].take()?;
        self.generations[r.slot as usize] = next_generation(self.generations[r.slot as usize]);
        self.free.push(r.slot);
        let k = key(&v);
        if let Some(list) = self.by.get_mut(&k) {
            list.retain(|&s| s != r.slot);
            if list.is_empty() {
                self.by.remove(&k);
            }
        }
        Some(v)
    }

    /// Takes out every block `drop` says (its slot's generation moved, its slot freed), `key` each one's identity: how
    /// many.
    pub fn remove_where(&mut self, mut drop: impl FnMut(&V) -> bool, key: impl Fn(&V) -> K) -> usize {
        let mut n = 0;
        for s in 0..self.slots.len() {
            if self.slots[s].as_ref().is_some_and(&mut drop) {
                let r = self.current(s as u32);
                if self.remove(r, &key).is_some() {
                    n += 1;
                }
            }
        }
        n
    }

    /// Takes every block out (each slot's generation moved, each freed), in slot order.
    pub fn clear(&mut self) -> Vec<V> {
        let mut out = Vec::new();
        for (i, s) in self.slots.iter_mut().enumerate() {
            if let Some(v) = s.take() {
                self.generations[i] = next_generation(self.generations[i]);
                self.free.push(i as u32);
                out.push(v);
            }
        }
        self.by.clear();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{Blocks, Ref, next_generation};

    /// A reference dies with its block; the freed slot is taken again at a new generation; no live reference's bits are
    /// 0; an identity's slots are the live ones, in order.
    #[test]
    fn references_die_with_their_blocks() {
        let mut t: Blocks<u32, &str> = Blocks::new();
        let a = t.insert(7, "a");
        let b = t.insert(7, "b");
        assert_ne!(a.bits(), 0);
        assert_eq!(t.slots_of(&7), &[0, 1]);
        assert_eq!(t.remove(a, |_| 7), Some("a"));
        assert_eq!(t.get(a), None);
        assert_eq!(t.slots_of(&7), &[1]);
        let c = t.insert(9, "c");
        assert_eq!(c.slot(), a.slot());
        assert_ne!(c, a);
        assert_eq!(t.get(Ref::from_bits(c.bits())), Some(&"c"));
        assert_eq!(t.at_slot(1), Some(b));
        assert_eq!(t.clear(), ["c", "b"]);
        assert!(t.is_empty() && !t.has(&7));
    }

    /// A slot's generations never come to 0, so no live block's reference is the bits 0 (the frame's, an entry
    /// record's and the executors' "none"): the first is 1, and the count skips 0 where it wraps.
    #[test]
    fn a_slots_generation_is_never_0() {
        assert_eq!(next_generation(0), 1);
        assert_eq!(next_generation(1), 2);
        assert_eq!(next_generation(u32::MAX), 1);
        let mut g = u32::MAX - 3;
        for _ in 0..8 {
            g = next_generation(g);
            assert_ne!(g, 0);
        }
    }
}
