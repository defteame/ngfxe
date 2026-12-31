// SPDX-License-Identifier: MPL-2.0

//! The network's clock (`Vnet::now`, advanced only by `AirL2::clock`) as seconds for time stamps and the operator's
//! network, and timer milliseconds as ticks. The host may give the clock anew while the phone runs ([`Vnet::time_to_ms`]).

use crate::{Effects, Vnet, vout};

/// Seconds from 1970-01-01 to 2000-01-01, both 00:00 UTC.
const UNIX_AT_2000: u64 = 946_684_800;

/// The clock and the zone as the host gave them while the phone ran (`--time-in`). The run's input, as the script it
/// came in: never saved, and a restore to before `at` has the clock of before until the event fires again.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Given {
    /// The network's clock as it was given, in ticks.
    at: u64,
    /// The time then, in seconds after 2000-01-01 00:00 UTC.
    seconds: u64,
    /// The zone in quarter hours east of UTC, daylight saving included.
    zone_q: i8,
    /// The hours of daylight saving in it.
    dst: u8,
    /// The phone is paged for it. Otherwise it hears it on the connection it has next.
    page: bool,
    /// When the phone was told of it, in ticks.
    told: Option<u64>,
}

impl Vnet {
    /// The time given last while the phone ran, if any.
    fn given(&self) -> Option<&Given> {
        self.given.iter().rev().find(|g| g.at <= self.now)
    }

    /// The network's zone now, in quarter hours east of UTC, and the hours of daylight saving in it.
    pub(crate) fn zone(&self) -> (i8, u8) {
        self.given()
            .map_or((self.cell.zone_q, self.cell.dst), |g| (g.zone_q, g.dst))
    }

    /// The host gives the network the time anew, `seconds` after 2000-01-01 00:00 UTC in `zone_q` and `dst`, as after a
    /// time in which the phone stood still. A phone in the network is told: MM INFORMATION goes to it before the release
    /// of the next connection that ends (24.008 s4.3.6: "at any time during an RR connection"), and with `page` it is
    /// paged for one, or told at once on its data connection where it has one (s4.7.12). A phone that isn't hears it as it
    /// registers. Nothing goes out with `time=off`.
    pub(crate) fn time_to_ms(&mut self, fx: &mut Effects, seconds: u64, (zone_q, dst): (i8, u8), page: bool) {
        let at = self.now;
        self.given.retain(|g| g.at < at); // what a restore to before it left
        self.given.push(Given {
            at,
            seconds,
            zone_q,
            dst,
            page,
            told: None,
        });
        vout!(self, fx, "NET  the network's clock is set anew");
        if page && self.cell.time && self.user_plane.sm.any_active() {
            self.gmm_information(fx);
        } else if page && self.page_left == 0 {
            self.page(fx);
        }
    }

    /// The phone has a time to be told of that was given while it ran.
    pub(crate) fn time_due(&self) -> bool {
        self.cell.time && self.given().is_some_and(|g| g.told.is_none_or(|t| t > self.now))
    }

    /// The phone is to be paged for that time.
    pub(crate) fn time_pages(&self) -> bool {
        self.time_due() && self.given().is_some_and(|g| g.page)
    }

    /// The phone was told the time.
    pub(crate) fn time_told(&mut self) {
        let now = self.now;
        if let Some(g) = self.given.iter_mut().rev().find(|g| g.at <= now) {
            g.told = Some(now);
        }
    }

    /// The network's clock in seconds after 2000-01-01 00:00 UTC: the cell's start plus the machine clock's whole
    /// seconds, from tick 0 for the epoch, from the run's first tick for a clock given (the computer's in the apps), so
    /// a run restored from a snapshot reads the given clock as it begins. Given anew while the phone ran, it counts from
    /// there.
    pub(crate) fn seconds(&self) -> u64 {
        if let Some(g) = self.given() {
            return g.seconds.wrapping_add((self.now - g.at) / self.machine_hz);
        }
        let ticks = if self.cell.start_given {
            self.now.saturating_sub(self.run_from.unwrap_or(self.now))
        } else {
            self.now
        };
        self.cell.start.wrapping_add(ticks / self.machine_hz)
    }

    /// The operator's IP network and the clock's ticks, the MMSC's and the mail service's clocks first set to the
    /// network's seconds since 1970, as the MMS format counts them (a message's `Date`, a notification's due time), for
    /// calls that may reach either.
    pub(crate) fn ip_now(&mut self) -> (&mut ngfxe_ipnet::Network, u64) {
        let given = self.cell.start_given || self.given().is_some();
        let (s, now) = (self.seconds(), self.now);
        let ip = self.ip_out();
        ip.mms_clock(s.wrapping_add(UNIX_AT_2000), given);
        ip.mail_clock(s.wrapping_add(UNIX_AT_2000));
        (ip, now)
    }

    /// `ms` milliseconds in machine ticks (wrapping at 2^64, as the clock's sums do).
    pub(crate) fn ms_ticks(&self, ms: u64) -> u64 {
        ms.wrapping_mul(self.machine_hz / 1000)
    }
}

#[cfg(test)]
mod tests {
    use crate::{AirL2, NetConfig, Vnet, VnetCell};

    const HZ: u64 = 26_000_000;

    /// A run restored at 90 s on the machine's clock: from the epoch the network reads 90 s past it, as the boot did;
    /// from a clock given, it reads that clock as the run begins, and runs on with the machine's.
    #[test]
    fn a_given_clock_counts_from_the_run_s_first_tick() {
        let restored = |cell: VnetCell| {
            let mut n = Vnet::new(&NetConfig::new(cell, HZ));
            n.now = 90 * HZ; // as the snapshot restores it
            n.clock(90 * HZ + 5);
            n
        };
        let mut n = restored(VnetCell::default());
        assert_eq!(n.seconds(), 9497 * 86400 + 90);
        n.clock(95 * HZ);
        assert_eq!(n.seconds(), 9497 * 86400 + 95);
        let given = VnetCell {
            start: 1_000_000,
            start_given: true,
            ..VnetCell::default()
        };
        let mut n = restored(given);
        assert_eq!(n.seconds(), 1_000_000);
        n.clock(95 * HZ);
        assert_eq!(n.seconds(), 1_000_005);
        // from a boot, the first reading is tick 0
        let mut n = Vnet::new(&NetConfig::new(given, HZ));
        n.clock(3 * HZ);
        assert_eq!((n.run_from, n.seconds()), (Some(0), 1_000_003));
    }
}
