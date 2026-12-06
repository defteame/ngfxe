// SPDX-License-Identifier: MPL-2.0

//! A translator's offers counted by the path each took through the DSP core's run loop
//! (`ngfxe_cpu_c55x::xlat::Blocks`).
//!
//! `xlat_offers` and `xlat_synth` count through [`Counted`] to hold the loop that asks the lent filter itself to the
//! translator called for every offer.

use core::fmt::Write;

use ngfxe_cpu_c55x::xlat::{Blocks, OfferFilter};
use ngfxe_cpu_c55x::{C55xBus, Lead3};

/// A translator's own lines in a [`Counted`] report, after the counts.
pub type Lines<T> = fn(&T, &mut dyn Write) -> core::fmt::Result;

/// The translator `inner` with its offers counted by path. Without lending (`Blocks::lend_filter`'s default) every
/// offer is a `run_blocks` call.
pub struct Counted<T> {
    /// The translator counted.
    pub inner: T,
    lend: bool,
    poll: bool,
    lines: Option<Lines<T>>,
    /// The calls of `run_blocks`.
    pub calls: u64,
    /// The offers past the lent filter (`run_offered`).
    pub offered: u64,
    /// The times the filter was lent.
    pub lent: u64,
    /// The offers the lent filter refused in the core's loop: how far its refusal counts moved while it was lent.
    pub refused: u64,
    at_lend: u64,
}

/// A filter's refusals so far: not hot yet, a block being made, short of the run's limit.
fn refusals(f: &OfferFilter) -> u64 {
    f.quick[0] + f.quick[1] + f.short
}

impl<T> Counted<T> {
    /// `inner` counted, its filter lent to the core's runs when `lend`. The polled port is not passed on
    /// (`Blocks::poll_port`'s default) and the report is `inner`'s.
    #[must_use]
    pub fn new(inner: T, lend: bool) -> Counted<T> {
        Counted::with(inner, lend, false, None)
    }

    /// `inner` counted as a node's translator, its filter lent when `lend`. The polled port is passed on, as a node
    /// does, and the report is the `offers` and `paths` counts followed by `lines` of `inner`.
    #[must_use]
    pub fn node(inner: T, lend: bool, lines: Lines<T>) -> Counted<T> {
        Counted::with(inner, lend, true, Some(lines))
    }

    fn with(inner: T, lend: bool, poll: bool, lines: Option<Lines<T>>) -> Counted<T> {
        Counted {
            inner,
            lend,
            poll,
            lines,
            calls: 0,
            offered: 0,
            lent: 0,
            refused: 0,
            at_lend: 0,
        }
    }

    /// Every offer: the calls, the offers past the lent filter and those it refused.
    #[must_use]
    pub fn offers(&self) -> u64 {
        self.calls + self.offered + self.refused
    }
}

impl<B: C55xBus, T: Blocks<B>> Blocks<B> for Counted<T> {
    fn run_blocks(&mut self, core: &mut Lead3<B>, bus: &mut B, limit: u64, edge: u64) -> u64 {
        self.calls += 1;
        self.inner.run_blocks(core, bus, limit, edge)
    }

    fn lend_filter(&mut self) -> Option<Box<OfferFilter>> {
        if !self.lend {
            return None;
        }
        let f = self.inner.lend_filter()?;
        self.lent += 1;
        self.at_lend = refusals(&f);
        Some(f)
    }

    fn return_filter(&mut self, filter: Box<OfferFilter>) {
        self.refused += refusals(&filter) - self.at_lend;
        self.inner.return_filter(filter);
    }

    fn run_offered(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        limit: u64,
        edge: u64,
        filter: &mut Box<OfferFilter>,
    ) -> u64 {
        self.offered += 1;
        self.inner.run_offered(core, bus, limit, edge, filter)
    }

    fn poll_port(&mut self, port: Option<u16>, head: u32) {
        if self.poll {
            self.inner.poll_port(port, head);
        }
    }

    fn report(&self, out: &mut dyn Write) -> core::fmt::Result {
        let Some(lines) = self.lines else {
            return self.inner.report(out);
        };
        writeln!(out, "offers    {}", self.offers())?;
        writeln!(
            out,
            "paths     {} call(s), {} past the lent filter, {} refused in the loop; lent {} time(s)",
            self.calls, self.offered, self.refused, self.lent
        )?;
        lines(&self.inner, out)
    }

    fn profile(&self) -> Vec<u8> {
        self.inner.profile()
    }
}
