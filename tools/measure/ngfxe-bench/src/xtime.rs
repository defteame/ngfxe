// SPDX-License-Identifier: MPL-2.0

//! `run --xlat native` with `NGFXE_XLAT_TIME=1` (a measurement aid): where the translated run's time
//! goes — the translator's calls from the core's run (each a try: a chain of blocks, or a refusal) and, inside them,
//! the executor's runs of compiled code; the rest is the dispatcher's. Host clocks around every call: the timed run is
//! slower than the untimed one, its shares are what it says.

use std::time::Instant;

use ngfxe_cpu_c55x::xlat::Blocks;
use ngfxe_cpu_c55x::{C55xBus, Lead3};
use ngfxe_xlat::exec::{Caps, Executor, Link};
use ngfxe_xlat::ir::Func;
use ngfxe_xlat_c55x::{C55x, Ctx};

/// An executor whose runs are timed.
pub(crate) struct TimedExec<E> {
    inner: E,
    runs: u64,
    ns: u64,
}

impl<E> TimedExec<E> {
    pub(crate) fn new(inner: E) -> TimedExec<E> {
        TimedExec { inner, runs: 0, ns: 0 }
    }
}

impl<E: Executor<C55x>> Executor<C55x> for TimedExec<E> {
    type Code = E::Code;

    fn caps(&self) -> Caps {
        self.inner.caps()
    }

    fn compile(&mut self, f: &Func) -> E::Code {
        self.inner.compile(f)
    }

    fn ready(&mut self, code: &E::Code) -> bool {
        self.inner.ready(code)
    }

    fn run(&mut self, code: &E::Code, ctx: &mut Ctx<'_>) -> u16 {
        let t = Instant::now();
        let s = self.inner.run(code, ctx);
        self.ns += u64::try_from(t.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.runs += 1;
        s
    }

    fn handle(&self, code: &E::Code) -> u64 {
        self.inner.handle(code)
    }

    fn set_link(&mut self, code: &E::Code, point: usize, way: usize, link: Option<Link<'_, E::Code>>) {
        self.inner.set_link(code, point, way, link);
    }

    fn make_away(&mut self, id: u64, job: ngfxe_xlat_c55x::Job) -> bool {
        self.inner.make_away(id, job)
    }

    fn made(&mut self, out: &mut Vec<(u64, ngfxe_xlat_c55x::Made, Option<E::Code>)>) {
        self.inner.made(out);
    }

    fn make_copied(
        &mut self,
        id: u64,
        copied: &ngfxe_xlat_c55x::wire::Copied,
        job: &dyn Fn() -> ngfxe_xlat_c55x::Made,
    ) -> bool {
        self.inner.make_copied(id, copied, job)
    }

    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            out,
            "xtime     the executor: {} run(s) of compiled code, {:.3} s ({:.1} ns a run)",
            self.runs,
            self.ns as f64 * 1e-9,
            self.ns as f64 / self.runs.max(1) as f64
        )?;
        self.inner.report(out)
    }
}

/// The translator's calls from the core's run, timed — every offer a call: its filter never lent to the core's loop
/// (refused offers on their old path, so each is timed).
pub(crate) struct TimedBlocks<T> {
    inner: Box<T>,
    calls: u64,
    ran: u64,
    ns: u64,
    ns_ran: u64,
}

impl<T> TimedBlocks<T> {
    pub(crate) fn new(inner: Box<T>) -> TimedBlocks<T> {
        TimedBlocks {
            inner,
            calls: 0,
            ran: 0,
            ns: 0,
            ns_ran: 0,
        }
    }
}

impl<B: C55xBus, T: Blocks<B>> Blocks<B> for TimedBlocks<T> {
    fn run_blocks(&mut self, core: &mut Lead3<B>, bus: &mut B, limit: u64, edge: u64) -> u64 {
        let t = Instant::now();
        let n = self.inner.run_blocks(core, bus, limit, edge);
        let d = u64::try_from(t.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.calls += 1;
        self.ns += d;
        if n != 0 {
            self.ran += 1;
            self.ns_ran += d;
        }
        n
    }

    // the poll wait's port: the translator's own switch, as without the timing
    fn poll_port(&mut self, port: Option<u16>, head: u32) {
        self.inner.poll_port(port, head);
    }

    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let fail = self.calls - self.ran;
        writeln!(
            out,
            "xtime     the translator's calls: {} ({:.3} s), {} ran blocks ({:.3} s, {:.1} ns a call), {} refused ({:.3} s, \
             {:.1} ns a call)",
            self.calls,
            self.ns as f64 * 1e-9,
            self.ran,
            self.ns_ran as f64 * 1e-9,
            self.ns_ran as f64 / self.ran.max(1) as f64,
            fail,
            (self.ns - self.ns_ran) as f64 * 1e-9,
            (self.ns - self.ns_ran) as f64 / fail.max(1) as f64
        )?;
        self.inner.report(out)
    }
}
