// SPDX-License-Identifier: MPL-2.0

//! The ports to the CTSI's four peers: one trait per peer, each method doing nothing by default and `()` the unbound
//! peer (`docs/architecture/machine.md#ports`).

use super::*;

// --- the ports -------------------------------------------------------------------------------------------------------

/// The acknowledge observer: the UIF's keypad edge latches clear on an ack of group 2 bit 2, interrupt `0x40D`.
pub trait AckPort {
    /// A `CTSIIIDR<group+1>` write and its bits, as the handler's last act, inside the write's bracket.
    fn ack(&mut self, group: u32, bits: u16) {
        let _ = (group, bits);
    }
}

/// The SIM UART's clock: the node hands the SIM UART the SIM clock divider (SFS) and CC1 bit 9 (the SIM clock runs).
pub trait SimClockPort {
    /// SFS or CC1 changed at tick `now`, after the call timer took the change. It runs inside the write's bracket, so
    /// the callee's raises go through `fx`, deferred and counted.
    fn sim_clock(&mut self, fx: &mut Effects, now: u64, sfs: u16, cc1: u16) {
        let _ = (fx, now, sfs, cc1);
    }
}

/// The DSP's registered event: each `SCC == RET` arrival, to the DSP.
pub trait RegEventPort {
    /// SCC arrived at RET, once per arrival, right after its `0x407` raise.
    fn regevent(&mut self, ret: u32) {
        let _ = ret;
    }
}

/// The reset path's CTSIARR decode, which latches a request the machine takes at the next instruction boundary.
/// [`ResetLatch`](crate::reset_latch::ResetLatch) implements it.
pub trait ResetPathPort {
    /// A CTSIARR store and the storing access's pc, as the handler's last act.
    fn arr_write(&mut self, pc: u32, value: u32) {
        let _ = (pc, value);
    }
}

/// No acknowledge observer.
impl AckPort for () {}
/// No SIM UART.
impl SimClockPort for () {}
/// No DSP.
impl RegEventPort for () {}
/// No reset path.
impl ResetPathPort for () {}

impl<T: AckPort + ?Sized> AckPort for &mut T {
    fn ack(&mut self, group: u32, bits: u16) {
        (**self).ack(group, bits);
    }
}

impl<T: SimClockPort + ?Sized> SimClockPort for &mut T {
    fn sim_clock(&mut self, fx: &mut Effects, now: u64, sfs: u16, cc1: u16) {
        (**self).sim_clock(fx, now, sfs, cc1);
    }
}

impl<T: RegEventPort + ?Sized> RegEventPort for &mut T {
    fn regevent(&mut self, ret: u32) {
        (**self).regevent(ret);
    }
}

impl<T: ResetPathPort + ?Sized> ResetPathPort for &mut T {
    fn arr_write(&mut self, pc: u32, value: u32) {
        (**self).arr_write(pc, value);
    }
}

/// Everything the CTSI calls, as a single generic for its operations. [`Ports`] implements it from four adapters, and
/// `()` with nothing bound (the block alone, as [`Device`] and [`Timed`] use it); a type standing for all four (a
/// test's recorder) may implement it directly. Every method defaults to doing nothing.
pub trait CtsiPorts {
    /// [`AckPort::ack`].
    fn ack(&mut self, group: u32, bits: u16) {
        let _ = (group, bits);
    }

    /// [`SimClockPort::sim_clock`].
    fn sim_clock(&mut self, fx: &mut Effects, now: u64, sfs: u16, cc1: u16) {
        let _ = (fx, now, sfs, cc1);
    }

    /// [`RegEventPort::regevent`].
    fn regevent(&mut self, ret: u32) {
        let _ = ret;
    }

    /// [`ResetPathPort::arr_write`].
    fn arr_write(&mut self, pc: u32, value: u32) {
        let _ = (pc, value);
    }
}

/// The block alone: nothing bound.
impl CtsiPorts for () {}

/// The CTSI's four peers, each behind its port: what the node hands a CTSI operation (a thin adapter per model, `()`
/// for an unbound peer, or `&mut` to an adapter it keeps).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Ports<A, C, R, P> {
    /// The acknowledge observer ([`AckPort`]).
    pub ack: A,
    /// The SIM UART's clock ([`SimClockPort`]).
    pub sim_clock: C,
    /// The DSP's registered event ([`RegEventPort`]).
    pub regevent: R,
    /// The reset path ([`ResetPathPort`]).
    pub resetpath: P,
}

impl<A: AckPort, C: SimClockPort, R: RegEventPort, P: ResetPathPort> CtsiPorts for Ports<A, C, R, P> {
    fn ack(&mut self, group: u32, bits: u16) {
        self.ack.ack(group, bits);
    }

    fn sim_clock(&mut self, fx: &mut Effects, now: u64, sfs: u16, cc1: u16) {
        self.sim_clock.sim_clock(fx, now, sfs, cc1);
    }

    fn regevent(&mut self, ret: u32) {
        self.regevent.regevent(ret);
    }

    fn arr_write(&mut self, pc: u32, value: u32) {
        self.resetpath.arr_write(pc, value);
    }
}

/// SCC arrivals at RET that a call found, for a caller that cannot take [`RegEventPort::regevent`] while it calls in:
/// the DSP's own calls ([`Ctsi::dsp_read_scc`], [`Ctsi::dsp_write_ret`]) return them. The DSP only latches them, and
/// RET cannot change inside one sync, so taking them on return looks to any observer like a call from inside the sync.
/// The fields are those of `ngfxe-dsp`'s sleep-port `Arrivals`. It is also a port that collects them.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct RegEvents {
    /// How many arrivals.
    pub count: u32,
    /// The RET they arrived at.
    pub ret: u32,
}

impl RegEventPort for RegEvents {
    fn regevent(&mut self, ret: u32) {
        self.count = self.count.wrapping_add(1);
        self.ret = ret;
    }
}

impl CtsiPorts for RegEvents {
    fn regevent(&mut self, ret: u32) {
        RegEventPort::regevent(self, ret);
    }
}

impl RegEvents {
    /// Hands the arrivals to `ports`, one call each (RET is the same for all).
    pub(super) fn deliver<P: CtsiPorts + ?Sized>(self, ports: &mut P) {
        for _ in 0..self.count {
            ports.regevent(self.ret);
        }
    }
}
