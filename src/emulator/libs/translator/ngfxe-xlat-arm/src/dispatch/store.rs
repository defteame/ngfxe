// SPDX-License-Identifier: MPL-2.0

//! **A store's records**: the blocks a run made, kept between runs and taken into a later run's dispatcher before its
//! machine meets their code. A record is the block as the front end made it, in the wire's form (its IR, exits, spans,
//! flips and resume points: [`Wire::put_block`]), with what the dispatcher keeps beside it: its key, the hash of its
//! bytes, the windows it was made under, and its place in the order the run first used its blocks.
//!
//! Taken in ([`Dispatcher::preload`]), the records are compiled a few at a time between runs, in the order of first
//! use, as blocks made here would be ([`Executor::compile`]: natively on the compiler's thread, in the browser lowered
//! into the next module), and held unchecked: at its first entry a block's bytes are hashed against the code as it
//! stands, its windows held against the source's and its instructions' leave asked ([`Dispatcher::enter`]), as for a
//! block kept across a load. A record of other code, or one the code no longer matches, costs its compile, never
//! exactness; one another build wrote reads as nothing ([`Dispatcher::preload`]'s check).

use alloc::vec::Vec;

use ngfxe_xlat::exec::Executor;
use ngfxe_xlat::guest::{Block as _, Guest};
use ngfxe_xlat::wire::{self, Got, In, Out, Reasons, Wire};

use ngfxe_xlat::blocks::Ref;
use ngfxe_xlat::util::FxMap;

use super::{Dispatcher, key};
use crate::front::{Block, Window};
use crate::guests::ArmGuest;

/// The records taken in at a time, at a run's top ([`Dispatcher::collect`]) ...
const FEED: usize = 16;
/// ... while fewer than this many compiles are in flight.
const FEED_AHEAD: usize = 64;

/// Writes a block's wire form (guest `G`'s [`Wire::put_block`]).
pub(super) type PutBlock = fn(&Block, &mut Vec<u8>);
/// Reads a block back from its wire form; `None` where the bytes are not one.
pub(super) type GetBlock = fn(&[u8], &mut Reasons) -> Option<Block>;

/// A block as a store keeps it ([`Dispatcher::records`], [`Dispatcher::preload`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Its key ([`key`]).
    pub key: u32,
    /// The hash of its spans' bytes as made ([`crate::copies::Copies::hash`]).
    pub hash: u64,
    /// The windows it was made under.
    pub wins: Vec<Window>,
    /// Its place in the order the run that kept it first used its blocks (`u32::MAX`: not used there).
    pub first: u32,
    /// The block in the wire's form ([`Wire::put_block`] of the guest whose dispatcher kept it).
    pub block: Vec<u8>,
}

impl Record {
    /// Appends it to `out`.
    pub fn put(&self, out: &mut Vec<u8>) {
        let o = &mut Out(out);
        o.u32(self.key);
        o.u64(self.hash);
        o.list(&self.wins, |o, w| {
            o.u32(w.base);
            o.u32(w.end);
            for b in w.ws {
                o.u8(b);
            }
        });
        o.u32(self.first);
        o.bytes(&self.block);
    }

    /// One read from `i` ([`Record::put`]'s).
    ///
    /// # Errors
    /// [`wire::BAD`] where the bytes are not a record.
    pub fn get(i: &mut In<'_>) -> Got<Record> {
        let key = i.u32()?;
        let hash = i.u64()?;
        let wins = i.list(|i| {
            Ok(Window {
                base: i.u32()?,
                end: i.u32()?,
                ws: [i.u8()?, i.u8()?, i.u8()?, i.u8()?],
            })
        })?;
        let first = i.u32()?;
        let block = i.bytes()?.to_vec();
        Ok(Record {
            key,
            hash,
            wins,
            first,
            block,
        })
    }
}

/// Block `b` in guest `G`'s wire form, appended to `out`.
fn put_block<G: ArmGuest + Wire>(b: &Block, out: &mut Vec<u8>) {
    G::put_block(&mut Out(out), b);
}

/// The block guest `G`'s wire form `bytes` holds, whole; `None` where they are not one.
fn get_block<G: ArmGuest + Wire>(bytes: &[u8], reasons: &mut Reasons) -> Option<Block> {
    let i = &mut In(bytes);
    let b = G::get_block(i, reasons).ok()?;
    i.0.is_empty().then_some(b)
}

/// The records of `bytes` ([`records_bytes`]'s) for guest `G`; `None` where they are another build's (another wire
/// version, another guest) or not records.
#[must_use]
pub fn records_of<G: Guest>(bytes: &[u8]) -> Option<Vec<Record>> {
    let i = &mut In(bytes);
    wire::check_header::<G>(i).ok()?;
    let v = i.list(Record::get).ok()?;
    i.0.is_empty().then_some(v)
}

/// `records` as bytes for guest `G`: the wire's version and the guest's tag first, so another build's or another
/// guest's are refused when read ([`records_of`]).
#[must_use]
pub fn records_bytes<G: Guest>(records: &[Record]) -> Vec<u8> {
    let mut out = Vec::new();
    let o = &mut Out(&mut out);
    wire::header::<G>(o);
    o.list(records, |o, r| r.put(o.0));
    out
}

impl<E: Executor<G>, G: ArmGuest + Wire> Dispatcher<E, G> {
    /// Keeps a record of each block made from now on for a store (`true`), or stops (`false`): its wire bytes, kept
    /// with it ([`Dispatcher::records`]). Blocks made before are not recorded, nor are those taken from a store (they
    /// keep theirs).
    pub fn record(&mut self, on: bool) {
        self.recorder = on.then_some(put_block::<G> as PutBlock);
    }

    /// **Takes a store's records**: each is compiled between runs, a few at a time in the order of first use
    /// ([`Dispatcher::collect`]), unless a block of its own stands at its key by then, and held to be checked at its
    /// first entry. Records whose bytes this build does not read are counted ([`super::Stats::unread`]) and left.
    pub fn preload(&mut self, mut records: Vec<Record>) {
        records.sort_by_key(|r| r.first);
        self.decoder = Some(get_block::<G> as GetBlock);
        for r in &records {
            self.pending_keys.insert(r.key, ());
        }
        self.pending.extend(records);
    }
}

impl<E: Executor<G>, G: ArmGuest> Dispatcher<E, G> {
    /// The records of the blocks it holds that it kept records of ([`Dispatcher::record`], or taken from a store), in
    /// the order of first use, those not used in this run last, then a store's records not taken in yet (not used in
    /// this run either): a store written early keeps what the one before it held.
    #[must_use]
    pub fn records(&self) -> Vec<Record> {
        let mut v: Vec<Record> = self
            .blocks
            .iter()
            .filter_map(|k| {
                let block = k.wire.as_deref()?.to_vec();
                Some(Record {
                    key: k.key,
                    hash: k.hash,
                    wins: self.win_sets.get(usize::from(k.wins)).cloned().unwrap_or_default(),
                    first: k.first,
                    block,
                })
            })
            .collect();
        v.sort_by_key(|r| r.first);
        v.extend(self.pending.iter().map(|r| Record {
            first: u32::MAX,
            ..r.clone()
        }));
        v
    }

    /// How many records [`Dispatcher::records`] gives, counted without copying any.
    #[must_use]
    pub fn record_count(&self) -> usize {
        self.blocks.iter().filter(|k| k.wire.is_some()).count() + self.pending.len()
    }

    /// A store's records not taken in yet ([`Dispatcher::preload`]).
    #[must_use]
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// Takes in the next few of a store's records where any wait ([`Dispatcher::collect`] does too): for the machine to
    /// call where a meeting goes no further (a cold key, a run before the translator's start), so records come in
    /// before any key turns hot.
    #[inline]
    pub fn take_in(&mut self) {
        if !self.pending.is_empty() {
            self.feed();
        }
    }

    /// Takes in the next few of a store's records, while few compiles are in flight: each compiled and held, to be
    /// checked at its first entry ([`Dispatcher::enter`]).
    pub(super) fn feed(&mut self) {
        let mut fed = 0;
        while fed < FEED && self.exec.in_flight() < FEED_AHEAD {
            let Some(rec) = self.pending.pop_front() else {
                break;
            };
            self.pending_keys.remove(&rec.key);
            if self.take_record(rec).is_some() {
                fed += 1;
            }
        }
        if self.pending.is_empty() {
            self.pending = alloc::collections::VecDeque::new();
            self.pending_keys = FxMap::default();
        }
    }

    /// The store's record for key `k`, met before its turn, taken in now ahead of the others; its block, `None` where
    /// none waits there or it does not read.
    pub(super) fn take_pending(&mut self, k: u32) -> Option<Ref> {
        self.pending_keys.remove(&k)?;
        let i = self.pending.iter().position(|r| r.key == k)?;
        let rec = self.pending.remove(i)?;
        self.take_record(rec)
    }

    /// Record `rec` taken in: its block decoded, compiled and held unchecked, its key's meetings so far its own; `None`
    /// where a block of its own stands at its key or is being made, or the record does not read.
    fn take_record(&mut self, rec: Record) -> Option<Ref> {
        let decode = self.decoder?;
        if self.blocks.has(&rec.key) || self.awaiting.contains_key(&rec.key) {
            return None;
        }
        let Some(b) = decode(&rec.block, &mut self.reasons).filter(|b| key(b.pc, b.thumb) == rec.key) else {
            self.stats.unread += 1;
            return None;
        };
        let code = self.exec.compile(b.func());
        let wins = self.win_set(rec.wins);
        // its key's meetings so far are the block's now (a counting slot would keep it cold)
        let hs = &mut self.hc[super::hc_slot(rec.key)];
        if hs.key == rec.key {
            *hs = super::NO_HEAT;
        }
        self.stats.loaded += 1;
        let wire = Some(rec.block.into_boxed_slice());
        Some(self.hold(rec.key, b, code, (rec.hash, wins, false), (u32::MAX, wire)))
    }
}
