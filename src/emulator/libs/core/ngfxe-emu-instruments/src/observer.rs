// SPDX-License-Identifier: MPL-2.0

//! The bus observer a node plugs into its bus (`ngfxe_emu_bus::BusObserver`). In the order of one bus access:
//!
//! - an MMIO read, after the device and its drain: the probe ([`Observer::probe`]), the DR4T record into `fx`'s trace
//!   channel, then [`PollDet::read`] (the access's pc, fold 0), whose `POLL` line goes into `fx`'s diagnostics;
//! - a write to any region, before the device or the memory: the probe, then the DR4T record;
//! - a read of backed memory, a fetch, a refused access, the CBUS retirement into the UEM: nothing.
//!
//! The probe runs first, and only for a region of MMIO kind at that moment; the record is tagged MMIO or MEM by the
//! same kind. The probe slot holds `--mmio-hist`, `--mmio-log` and `--coverage` ([`crate::probe::Probes`]).

use alloc::vec::Vec;

use ngfxe_emu_bus::kind;
use ngfxe_emu_bus::{BusObserver, NoObserver, Region};
use ngfxe_emu_core::trace::tag;
use ngfxe_emu_core::{AccessCtx, Diag, Effects, TraceRec};

use crate::polldet::PollDet;

/// Where an instrument's lines go: the context's effects (in order with the device's lines) or a plain list.
pub trait Lines {
    /// Adds one line (or other diagnostic).
    fn line(&mut self, d: Diag);
}

impl Lines for Vec<Diag> {
    fn line(&mut self, d: Diag) {
        self.push(d);
    }
}

impl Lines for Effects {
    fn line(&mut self, d: Diag) {
        self.diag(d);
    }
}

/// The DR4T trace, the poll detector and the probe slot, as one bus observer.
#[derive(Clone, Debug, Default)]
pub struct Observer<P = NoObserver> {
    /// The poll detector: every MMIO read.
    pub poll: PollDet,
    /// The probes, called first.
    pub probe: P,
    /// The access at hand is of memory its master holds, which a window shows as a device: no register, so the poll
    /// detector is not told of a read. Set around the access; not state.
    pub held: bool,
}

impl Observer<NoObserver> {
    /// The poll detector at its defaults, no probe. Tracing is switched on the context ([`Effects::set_tracing`]).
    #[must_use]
    pub fn new() -> Observer<NoObserver> {
        Observer {
            poll: PollDet::new(),
            probe: NoObserver,
            held: false,
        }
    }
}

impl<P> Observer<P> {
    /// The defaults, with `probe` in the probe slot.
    #[must_use]
    pub fn with_probe(probe: P) -> Observer<P> {
        Observer {
            poll: PollDet::new(),
            probe,
            held: false,
        }
    }
}

/// The DR4T record of an access: `ts` the node's time, pc and lr of the access context, tagged MMIO or MEM by the
/// region's kind at that moment.
#[inline]
#[must_use]
pub fn access_record(
    now: u64,
    ac: &AccessCtx,
    region: &Region,
    addr: u32,
    value: u32,
    size: u8,
    write: bool,
) -> TraceRec {
    TraceRec {
        ts: now,
        pc: ac.origin.pc,
        addr,
        value,
        size,
        is_write: write,
        tag: if region.kind == kind::MMIO { tag::MMIO } else { tag::MEM },
        flags: 0,
        aux: 0,
        lr: ac.origin.lr,
        master: ac.master,
    }
}

impl<P: BusObserver> BusObserver for Observer<P> {
    #[inline]
    fn mmio_read(
        &mut self,
        fx: &mut Effects,
        now: u64,
        ac: &AccessCtx,
        region: &Region,
        addr: u32,
        value: u32,
        size: u8,
    ) {
        if region.kind == kind::MMIO {
            self.probe.mmio_read(fx, now, ac, region, addr, value, size);
        }
        if fx.tracing() {
            fx.trace(access_record(now, ac, region, addr, value, size, false));
        }
        if !self.held {
            self.poll.read(fx, ac.origin.pc, addr, value, size, 0);
        }
    }

    #[inline]
    fn write(&mut self, fx: &mut Effects, now: u64, ac: &AccessCtx, region: &Region, addr: u32, value: u32, size: u8) {
        if region.kind == kind::MMIO {
            self.probe.write(fx, now, ac, region, addr, value, size);
        }
        if fx.tracing() {
            fx.trace(access_record(now, ac, region, addr, value, size, true));
        }
    }

    #[inline]
    fn undecoded(
        &mut self,
        fx: &mut Effects,
        now: u64,
        ac: &AccessCtx,
        at: (ngfxe_emu_core::ViewId, u64),
        addr: u32,
        size: u8,
        is_write: bool,
    ) {
        self.probe.undecoded(fx, now, ac, at, addr, size, is_write);
    }
}
