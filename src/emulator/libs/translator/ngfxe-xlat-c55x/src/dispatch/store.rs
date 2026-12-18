// SPDX-License-Identifier: MPL-2.0

//! **A store's records**: the blocks a run made, kept between runs and taken into a later run's dispatcher before its
//! DSP meets their code. A record is the block as the front end made it, in the wire's form (its IR, exits, span,
//! checks, resume points and keys: the C55x's `put_block`), with the key it was made under, the hash of its bytes and
//! its place in the order the run first used its blocks.
//!
//! Taken in ([`Dispatcher::preload`]), the records are compiled a few at a time as the DSP is offered bundles, in the
//! order of first use, as blocks made here would be, their pages marked as code, and held unchecked
//! ([`crate::cache::UNVERIFIED`]): at its first entry a block's bytes are hashed against the program as it stands, as
//! after a restore. A record of other code costs its compile, never exactness; one another build wrote reads as
//! nothing.

use alloc::vec::Vec;

use ngfxe_cpu_c55x::{C55xBus, Lead3};
use ngfxe_xlat::exec::Executor;
use ngfxe_xlat::guest::Guest;
use ngfxe_xlat::util::FxMap;
use ngfxe_xlat::wire::{self, Got, In, Out, Reasons};

use super::{Dispatcher, Seen};
use crate::C55x;
use crate::cache::{Ref, UNVERIFIED};
use crate::frame::Geometry;
use crate::front::{Block, Key};

/// The records taken in at a time, at an offer that takes the makings back ...
const FEED: usize = 16;
/// ... while fewer than this many compiles are in flight.
const FEED_AHEAD: usize = 64;

/// Writes a block's wire form.
pub(super) type PutBlock = fn(&Block, &mut Vec<u8>);
/// Reads a block back from its wire form; `None` where the bytes are not one.
pub(super) type GetBlock = fn(&[u8], &mut Reasons) -> Option<Block>;

/// A block as a store keeps it ([`Dispatcher::records`], [`Dispatcher::preload`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Its first bundle's address.
    pub pc: u32,
    /// The key it was made under.
    pub key: Key,
    /// The hash of its span's bytes as made ([`crate::cache::span_hash`]).
    pub hash: u64,
    /// Its place in the order the run that kept it first used its blocks (`u32::MAX`: not used there).
    pub first: u32,
    /// The block in the wire's form.
    pub block: Vec<u8>,
}

impl Record {
    /// Appends it to `out`.
    pub fn put(&self, out: &mut Vec<u8>) {
        let o = &mut Out(out);
        o.u32(self.pc);
        crate::wire::put_key(o, self.key);
        o.u64(self.hash);
        o.u32(self.first);
        o.bytes(&self.block);
    }

    /// One read from `i` ([`Record::put`]'s).
    ///
    /// # Errors
    /// [`wire::BAD`] where the bytes are not a record.
    pub fn get(i: &mut In<'_>) -> Got<Record> {
        Ok(Record {
            pc: i.u32()?,
            key: crate::wire::get_key(i)?,
            hash: i.u64()?,
            first: i.u32()?,
            block: i.bytes()?.to_vec(),
        })
    }
}

/// Block `b` in the wire's form, appended to `out`.
fn put_block(b: &Block, out: &mut Vec<u8>) {
    crate::wire::put_block(&mut Out(out), b);
}

/// The block the wire's form `bytes` holds, whole; `None` where they are not one.
fn get_block(bytes: &[u8], reasons: &mut Reasons) -> Option<Block> {
    let i = &mut In(bytes);
    let b = crate::wire::get_block(i, reasons).ok()?;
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

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// Keeps a record of each block made from now on for a store (`true`), or stops (`false`): its wire bytes, kept
    /// with it ([`Dispatcher::records`]). Blocks made before are not recorded, nor are those taken from a store (they
    /// keep theirs).
    pub fn record(&mut self, on: bool) {
        self.recorder = on.then_some(put_block as PutBlock);
    }

    /// **Takes a store's records**: each is compiled as the DSP is offered bundles, a few at a time in the order of
    /// first use, unless the cache holds a block made under its key with its checks by then, and held to be checked at
    /// its first entry. Records whose bytes this build does not read are counted ([`super::Stats::unread`]) and left.
    pub fn preload(&mut self, mut records: Vec<Record>) {
        records.sort_by_key(|r| r.first);
        self.decoder = Some(get_block as GetBlock);
        for r in &records {
            *self.pending_at.entry(r.pc).or_insert(0) += 1;
            // past the cold filter: an offer there comes to the translator, which takes the record in
            let c = &mut self.filter.cold[super::cold_slot(r.pc)];
            if *c != super::HOT_PC {
                *c = super::BLOCK_PC;
            }
        }
        self.pending.extend(records);
        // the core's offers reach the translator every few, cold or not, while records wait, the first one at once
        if !self.pending.is_empty() {
            self.filter.away = true;
            self.filter.poll = 1;
        }
    }

    /// The records of the blocks it holds that it kept records of ([`Dispatcher::record`], or taken from a store), in
    /// the order of first use, those not used in this run last, then a store's records not taken in yet (not used in
    /// this run either): a store written early keeps what the one before it held.
    #[must_use]
    pub fn records(&self) -> Vec<Record> {
        let mut v: Vec<Record> = self
            .cache
            .variants()
            .filter_map(|x| {
                Some(Record {
                    pc: x.pc,
                    key: x.key,
                    hash: x.hash,
                    first: x.first,
                    block: x.wire.as_deref()?.to_vec(),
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
        self.cache.variants().filter(|x| x.wire.is_some()).count() + self.pending.len()
    }

    /// A store's records not taken in yet ([`Dispatcher::preload`]).
    #[must_use]
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// The next place in the order of first use ([`crate::cache::Variant::first`]).
    pub(super) fn next_first(&mut self) -> u32 {
        let f = self.first_seq;
        self.first_seq = self.first_seq.saturating_add(1).min(u32::MAX - 1);
        f
    }

    /// Puts block `b`, made in this run under `key`, in the cache (its code, its bytes' hash, the code epoch's writes
    /// it stands checked at), with its place in the order of first use and, while records are kept, its wire bytes.
    pub(super) fn insert_made(&mut self, b: Block, key: Key, code: E::Code, hash: u64, at: u64) -> Ref {
        let wire = self.recorder.map(|put| {
            let mut v = Vec::new();
            put(&b, &mut v);
            v.into_boxed_slice()
        });
        let first = self.next_first();
        let r = self.cache.insert(b, key, code, hash, at, self.opts.keep_ir);
        if let Some(v) = self.cache.get_mut(r) {
            v.first = first;
            v.wire = wire;
        }
        r
    }

    /// A block from a store or another run found unchanged at its first entry here: its place in the order of first
    /// use, where it has none yet.
    pub(super) fn first_used(&mut self, r: Ref) {
        if self.cache.get(r).is_some_and(|v| v.first == u32::MAX) {
            let f = self.next_first();
            if let Some(v) = self.cache.get_mut(r) {
                v.first = f;
            }
        }
    }

    /// Takes in the next few of a store's records, while few compiles are in flight: each compiled, its pages marked
    /// as code in `core` and held to be checked at its first entry.
    pub(super) fn feed<B: C55xBus>(&mut self, core: &mut Lead3<B>) {
        let mut fed = 0;
        while fed < FEED && self.exec.in_flight() < FEED_AHEAD {
            let Some(rec) = self.pending.pop_front() else {
                break;
            };
            self.unpend(rec.pc);
            if self.take_record(core, rec).is_some() {
                fed += 1;
            }
        }
        if fed != 0 {
            // the pages marked, and the frame given the marks before a block runs
            self.sync(core);
        }
        if self.pending.is_empty() {
            self.pending = alloc::collections::VecDeque::new();
            self.pending_at = FxMap::default();
        }
    }

    /// Whether a store's record waits at `pc`.
    #[inline]
    pub(super) fn pending_at(&self, pc: u32) -> bool {
        !self.pending_at.is_empty() && self.pending_at.contains_key(&pc)
    }

    /// The store's records for (`pc`, `key`), met before their turn, taken in now ahead of the others (their pages
    /// marked in `core` and the frame synced): whether any was.
    pub(super) fn take_pending<B: C55xBus>(&mut self, core: &mut Lead3<B>, pc: u32, key: Key) -> bool {
        let mut taken = false;
        while let Some(i) = self.pending.iter().position(|r| r.pc == pc && r.key == key) {
            let Some(rec) = self.pending.remove(i) else {
                break;
            };
            self.unpend(pc);
            taken |= self.take_record(core, rec).is_some();
        }
        if taken {
            self.sync(core);
        }
        taken
    }

    /// One record fewer waits at `pc`.
    fn unpend(&mut self, pc: u32) {
        if let Some(n) = self.pending_at.get_mut(&pc) {
            *n -= 1;
            if *n == 0 {
                self.pending_at.remove(&pc);
            }
        }
    }

    /// Record `rec` taken in: its block decoded, compiled, its pages marked as code in `core`, held unchecked with its
    /// entry record set; `None` where the cache holds a block made under its key with its checks, or it does not read.
    fn take_record<B: C55xBus>(&mut self, core: &mut Lead3<B>, rec: Record) -> Option<Ref> {
        let decode = self.decoder?;
        let Some(b) = decode(&rec.block, &mut self.reasons).filter(|b| b.pc == rec.pc) else {
            self.stats.unread += 1;
            return None;
        };
        if self.cache.holds(b.pc, rec.key, &b.checks) {
            return None;
        }
        for &(lo, hi) in &b.span {
            core.mark_code(lo, hi);
        }
        let (pc, key) = (b.pc, rec.key);
        let code = self.exec.compile(&b.func);
        let r = self.cache.insert(b, key, code, rec.hash, UNVERIFIED, self.opts.keep_ir);
        if let Some(v) = self.cache.get_mut(r) {
            v.wire = Some(rec.block.into_boxed_slice());
        }
        self.warm_pcs(r);
        self.put_entry(pc, key, Seen::Block(r, 0));
        self.stats.loaded += 1;
        Some(r)
    }
}
