// SPDX-License-Identifier: MPL-2.0

//! The network's clock (`Vnet::now`, advanced only by `AirL2::clock`) as seconds for time stamps and the operator's
//! network, and timer milliseconds as ticks.

use crate::Vnet;

/// Seconds from 1970-01-01 to 2000-01-01, both 00:00 UTC.
const UNIX_AT_2000: u64 = 946_684_800;

impl Vnet {
    /// The network's clock in seconds after 2000-01-01 00:00 UTC: the cell's start plus the machine clock's whole
    /// seconds, from tick 0 for the epoch, from the run's first tick for a clock given (the computer's in the apps), so
    /// a run restored from a snapshot reads the given clock as it begins.
    pub(crate) fn seconds(&self) -> u64 {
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
        let (s, now, given) = (self.seconds(), self.now, self.cell.start_given);
        let ip = &mut self.user_plane.ip;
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
