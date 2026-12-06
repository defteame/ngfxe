// SPDX-License-Identifier: MPL-2.0

//! What is on the far side of an access in a test: the fabric a bracket drains into, recording or not, and a bus with
//! no device.

use ngfxe_emu_bus::{DevId, DeviceSet, Stores};
use ngfxe_emu_core::{Access, BusChange, EffectSink, Effects, NetId};

/// A fabric that takes every command and keeps none (a model that raises nothing a test reads).
#[derive(Copy, Clone, Default, Debug)]
pub struct NullSink;

impl EffectSink for NullSink {
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
    fn bus_change(&mut self, _: BusChange) {}
}

/// One command that reached the fabric.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Cmd {
    /// A raise of the net.
    Raise(u16),
    /// A lower of the net.
    Lower(u16),
}

/// The recording fabric: every raise and lower, in order, and a pending latch per net (a CTSI-like latch: a raise ORs,
/// a lower clears); the bus changes counted.
#[derive(Default, Debug)]
pub struct Recorder {
    /// Every command, in order.
    pub log: Vec<Cmd>,
    /// Nets pending (raised and not lowered since).
    pub pending: Vec<u16>,
    /// Bus changes seen.
    pub changes: usize,
}

impl Recorder {
    /// How many raises of `net` reached the fabric.
    pub fn raises(&self, net: u16) -> usize {
        self.log.iter().filter(|c| **c == Cmd::Raise(net)).count()
    }

    /// How many lowers of `net` reached the fabric.
    pub fn lowers(&self, net: u16) -> usize {
        self.log.iter().filter(|c| **c == Cmd::Lower(net)).count()
    }

    /// The nets raised, in order (the lowers left out).
    pub fn raised(&self) -> Vec<u16> {
        self.log
            .iter()
            .filter_map(|c| match *c {
                Cmd::Raise(n) => Some(n),
                Cmd::Lower(_) => None,
            })
            .collect()
    }

    /// Whether `net` is latched.
    pub fn is_pending(&self, net: u16) -> bool {
        self.pending.contains(&net)
    }

    /// Acknowledge `net` (clear its latch).
    pub fn ack(&mut self, net: u16) {
        self.pending.retain(|n| *n != net);
    }
}

impl EffectSink for Recorder {
    fn raise(&mut self, net: NetId) {
        self.log.push(Cmd::Raise(net.0));
        if !self.pending.contains(&net.0) {
            self.pending.push(net.0);
        }
    }
    fn lower(&mut self, net: NetId) {
        self.log.push(Cmd::Lower(net.0));
        self.pending.retain(|n| *n != net.0);
    }
    fn bus_change(&mut self, _: BusChange) {
        self.changes += 1;
    }
}

/// A bus with no device behind it: its regions are stores alone, a device access reads 0 and a write goes nowhere,
/// and the nets the bus applies reach nothing.
#[derive(Copy, Clone, Default, Debug)]
pub struct NoDevices;

impl DeviceSet for NoDevices {
    fn read(&mut self, _: DevId, _: &Access, _: &mut Stores, _: &mut Effects) -> u32 {
        0
    }
    fn write(&mut self, _: DevId, _: &Access, _: u32, _: &mut Stores, _: &mut Effects) {}
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}
