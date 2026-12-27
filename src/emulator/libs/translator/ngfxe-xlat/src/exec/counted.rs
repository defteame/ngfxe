// SPDX-License-Identifier: MPL-2.0

//! An executor that tells how far its tables have grown ([`Counted`]), for a host that holds them to a limit.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use super::{Caps, Ctx, Executor, Job, Link, Made, MadeBack};
use crate::guest::{Block as _, Guest};
use crate::ir::Func;

/// The places an executor's tables have taken ([`Counted`]), read beside it.
#[derive(Clone, Debug, Default)]
pub struct Places(Arc<AtomicU32>);

impl Places {
    /// How many so far.
    #[must_use]
    pub fn taken(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }
}

/// An executor and the places its tables have taken. A block it compiled has one, and one for every link it may be given;
/// it keeps them when the block is dropped, so its tables grow with every block ever made and give nothing back before
/// the executor goes.
#[derive(Debug)]
pub struct Counted<E> {
    exec: E,
    /// The links a chain point holds ([`Caps::link_ways`]), once a block was compiled: they stay the executor's, and what
    /// else it says of itself may cost it a look at its host.
    ways: Option<u8>,
    places: Places,
}

impl<E> Counted<E> {
    /// `exec`, which has compiled nothing yet, and its places.
    #[must_use]
    pub fn new(exec: E) -> (Counted<E>, Places) {
        let places = Places::default();
        (
            Counted {
                exec,
                ways: None,
                places: places.clone(),
            },
            places,
        )
    }

    /// The places of `f`'s block taken.
    fn take<G: Guest>(&mut self, f: &Func)
    where
        E: Executor<G>,
    {
        let ways = *self.ways.get_or_insert_with(|| self.exec.caps().link_ways);
        let n = u32::try_from(1 + f.chains.len() * usize::from(ways)).unwrap_or(u32::MAX);
        self.places.0.fetch_add(n, Ordering::Relaxed);
    }
}

impl<G: Guest, E: Executor<G>> Executor<G> for Counted<E> {
    type Code = E::Code;
    #[inline]
    fn caps(&self) -> Caps {
        self.exec.caps()
    }
    fn compile(&mut self, f: &Func) -> E::Code {
        self.take::<G>(f);
        self.exec.compile(f)
    }
    #[inline]
    fn ready(&mut self, code: &E::Code) -> bool {
        self.exec.ready(code)
    }
    #[inline]
    fn run(&mut self, code: &E::Code, ctx: &mut Ctx<'_, G>) -> u16 {
        self.exec.run(code, ctx)
    }
    #[inline]
    fn handle(&self, code: &E::Code) -> u64 {
        self.exec.handle(code)
    }
    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        self.exec.report(out)
    }
    #[inline]
    fn set_link(&mut self, code: &E::Code, point: usize, way: usize, link: Option<Link<'_, E::Code>>) {
        self.exec.set_link(code, point, way, link);
    }
    fn make_away(&mut self, id: u64, job: Job<G::Block>) -> bool {
        self.exec.make_away(id, job)
    }
    fn made(&mut self, out: &mut Vec<MadeBack<G::Block, E::Code>>) {
        let n = out.len();
        self.exec.made(out);
        for m in &out[n..] {
            if let (_, Made::Block(b, _), Some(_)) = m {
                self.take::<G>(b.func());
            }
        }
    }
    #[inline]
    fn whole(&mut self, on: bool) {
        self.exec.whole(on);
    }
    fn make_copied(&mut self, id: u64, copied: &G::Copied, job: &dyn Fn() -> Made<G::Block>) -> bool {
        self.exec.make_copied(id, copied, job)
    }
    #[inline]
    fn in_flight(&self) -> usize {
        self.exec.in_flight()
    }
    fn settle(&mut self, budget_us: u64) -> usize {
        self.exec.settle(budget_us)
    }
}
