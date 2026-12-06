// SPDX-License-Identifier: MPL-2.0

//! The voices' lists and the allocation: the free and active lists (`0x044609`, `0x044847`, `0x0446FF`, `0x044661`,
//! `0x044790`), the choice of a voice for a note (`0x045666`) and SP-MIDI's choice (`0x0472F3`) — transcribed with
//! their quirks \[C\]:
//!
//! - the pedal's steal moves the node whose index is the voice's **position** in the active list, not the voice's;
//! - the pedal's walk reads one node past the list's length: past its end it reads through a null link, and a null
//!   node's fields are the memory-mapped registers: its next is IFR0 (0: nothing pending), its index ST0_55
//!   (`0x1000`: TC2 set, TC1 clear) **\[S\]** (measured at both occurrences on 03.10, slices 204 and 236 of the
//!   start-up tune); the voice pointer at that index reads 0 **\[S\]** (`G + 0x100E` on 03.10), and a null voice's
//!   pedal bits are AC3's low word — the last division's normaliser (`fixed::norm_ac3`). When they are set the note
//!   is dropped and the list is left with a null tail: the next allocations read through it.
//!
//! Nodes are `i ↔ voice i`; a link is a node or null.

use super::Synth;
use super::fixed::{dbl, mul32, udbl};
use super::song::{MIP, MIP_CH, MIP_VAL, SW};
use super::voice as vo;

/// A link: a node (`0..16`), or [`NIL`].
type Link = u8;
/// The null link.
pub(crate) const NIL: Link = 0xFF;

/// ST0_55 as a null node's index reads it \[S\].
const NULL_INDEX: u16 = 0x1000;

/// The lists (G's words `0x436..0x44B` on 03.10). A null node's fields are registers: its next reads IFR0 (0: null),
/// a write to it is dropped \[S: a write of 1s would clear pending interrupts, and none is pending while the
/// synthesiser runs\], its index reads ST0_55 ([`NULL_INDEX`]).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Lists {
    /// Voices allocated.
    pub(crate) count: u16,
    /// The free list's head.
    pub(crate) free: Link,
    /// The active list, oldest first.
    pub(crate) head: Link,
    pub(crate) tail: Link,
    /// Each node's links and index.
    pub(crate) next_free: [Link; 16],
    pub(crate) next_active: [Link; 16],
    pub(crate) index: [u16; 16],
    /// Initialised since the play (G's `0x44A`).
    pub(crate) ready: bool,
}

impl Default for Lists {
    fn default() -> Self {
        Lists {
            count: 0,
            free: NIL,
            head: NIL,
            tail: NIL,
            next_free: [NIL; 16],
            next_active: [NIL; 16],
            index: [0; 16],
            ready: false,
        }
    }
}

impl Lists {
    fn index_of(&self, l: Link) -> u16 {
        self.index.get(usize::from(l)).copied().unwrap_or(NULL_INDEX)
    }

    fn next_of(&self, l: Link) -> Link {
        self.next_active.get(usize::from(l)).copied().unwrap_or(NIL)
    }

    fn set_next(&mut self, l: Link, v: Link) {
        if let Some(x) = self.next_active.get_mut(usize::from(l)) {
            *x = v;
        }
    }
}

impl Synth {
    /// The node count: the build's voices (the lists' code is compiled for it: 4 or 16).
    fn nodes(&self) -> usize {
        usize::from(self.max_voices).min(16)
    }

    /// 0x044609.
    #[cold]
    fn lists_init(&mut self) {
        let n = self.nodes();
        let l = &mut self.g.lists;
        for i in 0..n {
            l.index[i] = i as u16;
            l.next_free[i] = if i + 1 < n { (i + 1) as u8 } else { NIL };
            l.next_active[i] = NIL;
        }
        l.free = 0;
        l.count = 0;
    }

    /// 0x044847: a node from the free list to the active list's tail; its index, or `None` when all are taken.
    fn lists_alloc(&mut self) -> Option<usize> {
        let n = self.nodes();
        let l = &mut self.g.lists;
        let fh = l.free;
        // [D] an empty free list with nodes to spare only follows a corruption; the DSP would read and clear IER0
        if usize::from(l.count) >= n || fh >= 16 {
            return None;
        }
        if l.head == NIL {
            l.head = fh;
        } else {
            let t = l.tail;
            l.set_next(t, fh);
        }
        l.tail = fh;
        let nxt = l.next_free[usize::from(fh)];
        l.next_free[usize::from(fh)] = NIL;
        l.free = nxt;
        l.count = l.count.wrapping_add(1);
        Some(usize::from(l.index[usize::from(fh)]))
    }

    /// 0x0446FF: the node whose index is `idx` to the active list's tail. The walk's trailing pointer is the link
    /// field it would write — through a null node, a register (dropped).
    #[cold]
    fn list_steal(&mut self, idx: u16) {
        let n = self.nodes();
        let l = &mut self.g.lists;
        let ar2 = l.head;
        if l.index_of(ar2) == idx {
            l.head = l.next_of(ar2);
            // the head case addresses node `idx` directly; `idx` is a node's index here
            let k = usize::from(idx).min(15) as u8;
            l.next_active[usize::from(k)] = NIL;
            let t = l.tail;
            l.set_next(t, k);
            l.tail = k;
            return;
        }
        let mut cur = l.next_of(ar2);
        let mut field = ar2;
        for _ in 0..n {
            if l.index_of(cur) == idx {
                break;
            }
            cur = l.next_of(cur);
            field = l.next_of(field);
        }
        if cur == l.tail {
            return;
        }
        let nx = l.next_of(cur);
        l.set_next(field, nx);
        l.set_next(cur, NIL);
        let t = l.tail;
        l.set_next(t, cur);
        l.tail = cur;
    }

    /// 0x044661: node `t1` out of the active list.
    #[cold]
    fn list_remove(&mut self, t1: u16) {
        let n = self.nodes();
        let l = &mut self.g.lists;
        let mut prev = l.head;
        if l.index_of(prev) == t1 {
            if prev == l.tail {
                l.head = NIL;
                l.tail = NIL;
            } else {
                l.head = l.next_of(prev);
            }
            if let Some(x) = l.next_active.get_mut(usize::from(t1)) {
                *x = NIL;
            }
            return;
        }
        let mut cur = l.next_of(prev);
        for _ in 0..n {
            if l.index_of(cur) == t1 {
                break;
            }
            cur = l.next_of(cur);
            prev = l.next_of(prev);
        }
        if cur == l.tail {
            l.set_next(prev, NIL);
            l.tail = prev;
        } else {
            let nx = l.next_of(cur);
            l.set_next(prev, nx);
            l.set_next(cur, NIL);
        }
    }

    /// A voice has ended (0x044790): out of the active list, into the free list in index order. Nothing in SP-MIDI
    /// mode, whose allocation keeps no lists.
    #[cold]
    pub(crate) fn voice_done(&mut self, vi: usize) {
        if self.s[MIP] != 0 || vi >= 16 {
            return;
        }
        self.g.lists.count = self.g.lists.count.wrapping_sub(1);
        self.list_remove(vi as u16);
        let l = &mut self.g.lists;
        let node = vi as u8;
        let mut ar3 = l.free;
        if ar3 >= 16 {
            l.free = node;
            return;
        }
        let t1 = l.index[vi];
        if t1 < l.index[usize::from(ar3)] {
            l.next_free[vi] = ar3;
            l.free = node;
            return;
        }
        loop {
            let nx = l.next_free[usize::from(ar3)];
            if nx >= 16 || l.index[usize::from(nx)] >= t1 {
                break;
            }
            ar3 = nx;
        }
        l.next_free[vi] = l.next_free[usize::from(ar3)];
        l.next_free[usize::from(ar3)] = node;
    }

    /// The voice at a node's index (G's voice table): past the voices, the word the DSP reads there — 0 \[S\].
    fn voice_at(&self, idx: u16) -> Option<usize> {
        let i = usize::from(idx);
        (i < self.nodes()).then_some(i)
    }

    /// A voice's pedal bits, a null voice's being AC3's low word.
    fn pedal_bits(&self, v: Option<usize>) -> u16 {
        v.map_or(self.ac3, |i| self.v[i & 0xF][vo::PEDAL]) & 0xF000
    }

    /// A voice for a note (0x045666): a free one; else the first released; else the quietest decaying voice of the
    /// same instrument and channel when it is below `0x2000`; else one the pedal holds (the walk above); else the
    /// quietest by volume, or by volume times level, when an eighth of it is below the note's; else the oldest.
    #[cold]
    pub(crate) fn find_voice(&mut self, ch: usize, iid: u16, vol: i32) -> Option<usize> {
        let nv = self.nv();
        if self.s[MIP] != 0 {
            if let Some(i) = (0..nv).find(|&i| self.v[i][vo::MODE] == 0) {
                return Some(i);
            }
            return self.mip_steal(ch);
        }
        if !self.g.lists.ready {
            self.lists_init();
            self.g.lists.ready = true;
        }
        if let Some(i) = self.lists_alloc() {
            return (i < usize::from(self.max_voices)).then_some(i);
        }
        let mut best = 0x1_0000u32;
        for i in 0..nv {
            let w = &self.v[i];
            if w[vo::MODE] == 3 {
                self.list_steal(i as u16);
                return Some(i);
            }
            if w[vo::MODE] == 4
                && w[vo::IID] == iid
                && usize::from(w[vo::CH]) == ch
                && udbl(w, vo::ADSR + vo::E_SUSTAIN) < best
            {
                best = udbl(w, vo::ADSR + vo::E_SUSTAIN);
                if best <= 0x2000 {
                    self.list_steal(i as u16);
                    return Some(i);
                }
            }
        }
        // the pedal's walk: the list's length, then one node more
        let head = self.g.lists.head;
        let mut at = head;
        for pos in 0..=nv {
            let idx = self.g.lists.index_of(at);
            let v = self.voice_at(idx);
            if self.pedal_bits(v) != 0 {
                self.list_steal(pos as u16);
                return v;
            }
            if pos < nv {
                at = self.g.lists.next_of(at);
            }
        }
        let mut mi = None;
        for i in 0..nv {
            let x = udbl(&self.v[i], vo::NOTE_VOL);
            if x < best {
                best = x;
                mi = Some(i);
            }
        }
        if best.wrapping_shl(3) < vol.cast_unsigned() {
            let i = mi.unwrap_or(0);
            self.list_steal(i as u16);
            return mi;
        }
        let mut low = 0x2000u32;
        let mut fi = None;
        for i in 0..nv {
            let w = &self.v[i];
            let x = mul32(dbl(w, vo::NOTE_VOL), i32::from(w[vo::ENV].cast_signed())).cast_unsigned() >> 6;
            if x < low {
                low = x;
                fi = Some(i);
            }
        }
        if low.wrapping_shl(3) < vol.cast_unsigned() {
            let i = fi.unwrap_or(0);
            self.list_steal(i as u16);
            return fi;
        }
        let idx = self.g.lists.index_of(head);
        let v = self.voice_at(idx);
        self.list_steal(idx);
        v
    }

    /// SP-MIDI's choice when every voice plays (0x0472F3, 0x04726D): the lowest-priority channel past its polyphony
    /// gives up its oldest released voice, or its oldest; nothing when no channel is past (the note is dropped).
    #[cold]
    fn mip_steal(&mut self, ch: usize) -> Option<usize> {
        let nv = self.nv();
        let s = &self.s;
        let mut count = [0u16; 16];
        for w in &self.v[..nv] {
            count[usize::from(w[vo::CH] & 15)] += 1;
        }
        count[ch & 15] += 1;
        let (mut cum, mut ex) = (0u16, 0u16);
        let mut lim = [0xFFFFu16; 16];
        for k in 0..super::opaque(16) {
            let k = k & 0xF;
            let c = usize::from(s[MIP_CH + k] & 15);
            cum = cum.wrapping_add(count[c]);
            let t1 = cum.wrapping_sub(ex).cast_signed();
            let m = s[MIP_VAL + k].cast_signed();
            let t1 = if m < t1 { (t1 - m).cast_unsigned() } else { 0 };
            lim[c] = t1;
            ex = ex.wrapping_add(t1);
        }
        let pick: Option<u16> = if (nv as u16) < cum {
            let mut k = 15;
            while k > 0 && lim[usize::from(s[MIP_CH + k] & 15)] == 0 {
                k -= 1;
            }
            Some(s[MIP_CH + k])
        } else {
            None
        };
        let pick = pick?;
        // its oldest released voice, else its oldest (the first of the oldest)
        let (mut released, mut any) = (None, None);
        let (mut br, mut ba) = (0x7FFF_FFFFu32, 0x7FFF_FFFFu32);
        for (i, w) in self.v[..nv].iter().enumerate() {
            if w[vo::CH] != pick {
                continue;
            }
            let st = udbl(w, vo::STAMP);
            if w[vo::MODE] == 3 && st < br {
                br = st;
                released = Some(i);
            }
            if st < ba {
                ba = st;
                any = Some(i);
            }
        }
        released.or(any)
    }
}

/// The song record's length, for the module's words.
const _: () = assert!(SW > 0xC0E);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::fixed::set_dbl;

    /// Four voices playing, none released, none held, all loud: the pedal's walk reads one node past the list, and a
    /// null voice's pedal bits are AC3's. Set, the note is dropped and the list left with a null tail; clear, the
    /// oldest voice is taken and goes to the tail.
    #[test]
    fn the_pedal_walk_reads_one_node_past_the_list() {
        for (ac3, want, tail) in [(0x8101u16, None, NIL), (0x0201, Some(0), 0)] {
            let mut sy = Synth::open(3, 4, 4);
            for i in 0..4 {
                assert_eq!(sy.find_voice(0, 0, 100), Some(i));
                let w = &mut sy.v[i];
                w[vo::MODE] = 1;
                set_dbl(w, vo::NOTE_VOL, 0x1_0000);
                w[vo::ENV] = 0x7FFF;
            }
            assert_eq!((sy.g.lists.head, sy.g.lists.tail), (0, 3));
            sy.ac3 = ac3;
            assert_eq!(sy.find_voice(0, 0, 100), want, "AC3 {ac3:04X}");
            assert_eq!(sy.g.lists.tail, tail, "AC3 {ac3:04X}");
        }
    }

    /// A voice done goes back to the free list in index order.
    #[test]
    fn a_voice_done_is_free_again_in_index_order() {
        let mut sy = Synth::open(3, 4, 4);
        for i in 0..4 {
            assert_eq!(sy.find_voice(0, 0, 100), Some(i));
        }
        sy.voice_done(2);
        sy.voice_done(0);
        let l = &sy.g.lists;
        assert_eq!((l.count, l.free, l.next_free[0], l.next_free[2]), (2, 0, 2, NIL));
        assert_eq!((l.head, l.next_active[1], l.tail), (1, 3, 3));
        assert_eq!(sy.find_voice(0, 0, 100), Some(0));
    }
}
