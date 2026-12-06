// SPDX-License-Identifier: MPL-2.0

//! The network's clock (`Vnet::now`, advanced only by `AirL2::clock`) as seconds for time stamps and the operator's
//! network, and timer milliseconds as ticks.

use crate::Vnet;

/// Seconds from 1970-01-01 to 2000-01-01, both 00:00 UTC.
const UNIX_AT_2000: u64 = 946_684_800;

impl Vnet {
    /// The network's clock in seconds after 2000-01-01 00:00 UTC: the cell's epoch plus the machine clock's whole
    /// seconds.
    pub(crate) fn seconds(&self) -> u64 {
        self.cell.epoch.wrapping_add(self.now / self.machine_hz)
    }

    /// The operator's IP network and the clock's ticks, the MMSC's clock first set to the network's seconds since 1970,
    /// as the MMS format counts them (a message's `Date`, a notification's due time), for calls that may reach the MMSC.
    pub(crate) fn ip_now(&mut self) -> (&mut ngfxe_ipnet::Network, u64) {
        let (s, now) = (self.seconds(), self.now);
        let ip = &mut self.user_plane.ip;
        ip.mms_clock(s.wrapping_add(UNIX_AT_2000));
        (ip, now)
    }

    /// `ms` milliseconds in machine ticks (wrapping at 2^64, as the clock's sums do).
    pub(crate) fn ms_ticks(&self, ms: u64) -> u64 {
        ms.wrapping_mul(self.machine_hz / 1000)
    }
}
