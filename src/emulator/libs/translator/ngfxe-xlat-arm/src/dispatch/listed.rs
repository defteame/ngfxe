// SPDX-License-Identifier: MPL-2.0

//! **The list of the blocks a session made**, kept for a later one ([`Dispatcher::keep_list`], [`Dispatcher::list`]): each
//! block's key, a hash of the code at its start, and the sessions since one last made it. It holds no code. A key on it
//! has its block made at its first meeting instead of its [`hot`](super::DispatchOptions::hot)-th, from the code as it
//! stands and checked like any other, so a list says when a block is made, never what it does.
//!
//! **Made ahead** ([`Dispatcher::ahead`]): a machine with time to spare hands the entries' makings away before their first
//! meetings, in the list's order.
//!
//! Code that is gone at the next start, a program loaded into the RAM, is on no list ([`Src::lasts`]): another one can lie
//! at its address then.
//!
//! An entry is asked only where a key starts to be counted, so a list costs a meeting nothing after that. Where the code at
//! the key's start hashes otherwise the entry goes, and the key is counted as if it had never been there. A key inside a
//! live block is entered at its resume point and never asks. Once every block is dropped ([`Dispatcher::flush`]) the
//! session's own keys are as good as an earlier one's: their next meeting makes them again.
//!
//! **Its bound** ([`MOST`]): where a session leaves more, the keys last made in the latest sessions stay, and of those of
//! one session the ones it made first, which are the phone's start.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64_u32_le};
use ngfxe_xlat::exec::Executor;
use ngfxe_xlat::util::FxMap;

use super::Dispatcher;
use crate::copies::Copier;
use crate::front::Src;
use crate::guests::ArmGuest;

/// The most entries of a list.
pub const MOST: usize = 12_288;
/// The halfwords at a block's start its entry's hash covers.
const HEAD: usize = 8;

/// The entries [`Dispatcher::ahead`] looks at in one go.
const LOOKS: usize = 16;

const TAG: &[u8; 4] = b"XLM1";

/// A block on a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its key ([`super::key`]).
    pub key: u32,
    /// The hash of the code at its start.
    pub head: u32,
    /// The sessions since one last made it.
    pub age: u8,
}

/// What the dispatcher knows of a key.
struct Known {
    head: u32,
    age: u8,
    /// Its place among those of its age.
    order: u32,
    /// This session made its block.
    made: bool,
    /// The next meeting that starts its count makes its block.
    asks: bool,
}

/// The list as a dispatcher has it.
#[derive(Default)]
pub(super) struct List {
    known: FxMap<u32, Known>,
    next: u32,
    /// The key whose first meeting was just hot ([`List::first`]).
    asked: Option<u32>,
    /// The keys to make ahead, in the list's order, and those put off to the next time round ([`Dispatcher::ahead`]).
    ahead: VecDeque<u32>,
    later: Vec<u32>,
}

/// The hash of the code at `pc`, as far as its window goes.
fn head(src: &dyn Src, pc: u32) -> u32 {
    let end = src.window(pc).map_or(pc, |w| w.end);
    let h = (pc..end)
        .step_by(2)
        .take(HEAD)
        .fold(FNV1A64_OFFSET, |h, a| fnv1a64_u32_le(h, u32::from(src.code16(a))));
    (h ^ h >> 32) as u32
}

impl List {
    fn place(&mut self) -> u32 {
        self.next = self.next.saturating_add(1);
        self.next
    }

    /// Whether key `k`, met for the first time in a while, is hot at once.
    pub(super) fn first(&mut self, k: u32) -> bool {
        let asks = self.known.get(&k).is_some_and(|e| e.asks);
        if asks {
            self.asked = Some(k);
        }
        asks
    }

    /// Whether key `k` is hot by the list alone ([`List::first`]'s answer just now).
    pub(super) fn asked(&mut self, k: u32) -> bool {
        self.asked.take() == Some(k)
    }

    /// Whether the code at key `k` is what its entry says; else the entry goes.
    pub(super) fn holds(&mut self, k: u32, src: &dyn Src) -> bool {
        let same = src.lasts(k & !1) && self.known.get(&k).is_some_and(|e| e.head == head(src, k & !1));
        if !same {
            self.known.remove(&k);
        }
        same
    }

    /// The block of key `k` is made. One of code that is gone at the next start is on no list ([`Src::lasts`]).
    pub(super) fn made(&mut self, k: u32, src: &dyn Src) {
        if !src.lasts(k & !1) {
            self.known.remove(&k);
            return;
        }
        let head = head(src, k & !1);
        let old = self.known.get(&k).filter(|e| e.made).map(|e| e.order);
        let order = old.unwrap_or_else(|| self.place());
        self.known.insert(
            k,
            Known {
                head,
                age: 0,
                order,
                made: true,
                asks: false,
            },
        );
    }

    /// Every block is gone: each key asks again.
    pub(super) fn flushed(&mut self) {
        for e in self.known.values_mut() {
            e.asks = true;
        }
    }
}

impl<E: Executor<G>, G: ArmGuest> Dispatcher<E, G> {
    /// Keeps the list of the blocks made from here on, `entries` (earlier sessions' lists, one behind the other) on it
    /// already. A key named twice counts as made in the later of its sessions; one this session made a block of is left
    /// alone.
    pub fn keep_list(&mut self, entries: &[Entry]) {
        let list = self.list.get_or_insert_default();
        for e in entries {
            let age = e.age.saturating_add(1);
            let old = list.known.get(&e.key);
            if old.is_some_and(|o| o.age <= age) {
                continue;
            }
            let order = list.place();
            list.known.insert(
                e.key,
                Known {
                    head: e.head,
                    age,
                    order,
                    made: false,
                    asks: true,
                },
            );
        }
        let mut keys: Vec<(u8, u32, u32)> = list
            .known
            .iter()
            .filter(|(_, e)| e.asks)
            .map(|(&k, e)| (e.age, e.order, k))
            .collect();
        keys.sort_unstable();
        list.later.clear();
        list.ahead = keys.into_iter().map(|k| k.2).collect();
    }

    /// Hands off the making of the list's next block before its key's first meeting, where fewer than `most` makings are
    /// away and the executor makes blocks away: whether one went. Its code is checked as at a first meeting. One in no
    /// window as they are now comes up again after all the others, as does one just past a making in flight, whose block
    /// may hold it.
    pub fn ahead(&mut self, src: &dyn Copier, most: usize) -> bool {
        // the executor isn't asked where the list has no more
        let more = |l: &List| !(l.ahead.is_empty() && l.later.is_empty());
        if self.away.len() >= most || !self.list.as_deref().is_some_and(more) {
            return false;
        }
        let caps = self.asked();
        if !caps.makes_away {
            return false;
        }
        for _ in 0..LOOKS {
            let Some(l) = self.list.as_deref_mut() else {
                return false;
            };
            let Some(k) = l.ahead.pop_front() else {
                l.ahead.extend(l.later.drain(..));
                return false;
            };
            if self.failed.contains_key(&k)
                || self.awaiting.contains_key(&k)
                || self.resume_at.contains_key(&k)
                || !self.blocks.slots_of(&k).is_empty()
                || !l.known.get(&k).is_some_and(|e| e.asks)
            {
                continue;
            }
            if src.window(k & !1).is_none() || self.behind_one_away(k) {
                if let Some(l) = self.list.as_deref_mut() {
                    l.later.push(k);
                }
                continue;
            }
            if self.list.as_deref_mut().is_some_and(|l| l.holds(k, src)) {
                self.stats.listed += 1;
                self.stats.ahead += 1;
                let _ = self.make_away(k, src, caps);
                return true;
            }
            self.stats.unlike += 1;
        }
        false
    }

    /// The keys the list knows, those too that a full one has no room for ([`MOST`]).
    #[must_use]
    pub fn listed_keys(&self) -> usize {
        self.list.as_deref().map_or(0, |l| l.known.len())
    }

    /// The list for a later session: the blocks this one made in the order it made them, then the entries it was given
    /// and made none of, by their sessions; at most [`MOST`]. Empty where none is kept.
    #[must_use]
    pub fn list(&self) -> Vec<Entry> {
        let mut v: Vec<(u8, u32, Entry)> = self
            .list
            .iter()
            .flat_map(|l| &l.known)
            .map(|(&key, e)| {
                let entry = Entry {
                    key,
                    head: e.head,
                    age: e.age,
                };
                (e.age, e.order, entry)
            })
            .collect();
        v.sort_unstable_by_key(|e| (e.0, e.1));
        v.truncate(MOST);
        v.into_iter().map(|e| e.2).collect()
    }
}

/// The lists of a machine's dispatchers as bytes: `XLM1`, the keys `known` to them all ([`Dispatcher::listed_keys`]), the
/// lists, each one's entries, then the entries (key, hash, age). Little-endian.
///
/// A host writes a profile again once it counts other entries. The keys known grow with each new block where the entries of a
/// full list stay [`MOST`].
#[must_use]
pub fn lists_bytes(lists: &[Vec<Entry>], known: usize) -> Vec<u8> {
    let all: usize = lists.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(12 + 4 * lists.len() + ENTRY * all);
    out.extend_from_slice(TAG);
    out.extend_from_slice(&(known as u32).to_le_bytes());
    out.extend_from_slice(&(lists.len() as u32).to_le_bytes());
    for l in lists {
        out.extend_from_slice(&(l.len() as u32).to_le_bytes());
    }
    for e in lists.iter().flatten() {
        out.extend_from_slice(&e.key.to_le_bytes());
        out.extend_from_slice(&e.head.to_le_bytes());
        out.push(e.age);
    }
    out
}

/// An entry's bytes.
const ENTRY: usize = 9;

/// The lists of `N` dispatchers from what [`lists_bytes`] gave, once or several times back to back; reading stops at bytes
/// that are not a whole one of `N` lists.
#[must_use]
pub fn lists_of<const N: usize>(mut bytes: &[u8]) -> [Vec<Entry>; N] {
    let mut out = [const { Vec::new() }; N];
    while let Some((lists, rest)) = read::<N>(bytes) {
        for (o, l) in out.iter_mut().zip(lists) {
            o.extend(l.chunks_exact(ENTRY).filter_map(entry));
        }
        bytes = rest;
    }
    out
}

/// `part` ([`lists_bytes`]' of `N` lists, once) written again from what its entries say: the form a flash image brings
/// one in. `None` for bytes that are not one and nothing else.
#[must_use]
pub fn plain<const N: usize>(part: &[u8]) -> Option<Vec<u8>> {
    read::<N>(part).filter(|(_, rest)| rest.is_empty())?;
    let lists = lists_of::<N>(part);
    Some(lists_bytes(&lists, lists.iter().map(Vec::len).sum()))
}

fn entry(b: &[u8]) -> Option<Entry> {
    Some(Entry {
        key: word(b, 0)?,
        head: word(b, 4)?,
        age: *b.get(8)?,
    })
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The lists `bytes` begins with, each one's entries still as bytes, and what follows them.
fn read<const N: usize>(bytes: &[u8]) -> Option<([&[u8]; N], &[u8])> {
    if bytes.get(..4)? != TAG || word(bytes, 8)? as usize != N {
        return None;
    }
    let mut at = 12 + 4 * N;
    let mut out = [&[][..]; N];
    for (i, o) in out.iter_mut().enumerate() {
        let n = (word(bytes, 12 + 4 * i)? as usize).checked_mul(ENTRY)?;
        let end = at.checked_add(n)?;
        *o = bytes.get(at..end)?;
        at = end;
    }
    Some((out, bytes.get(at..)?))
}

#[cfg(test)]
mod tests;
