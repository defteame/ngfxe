// SPDX-License-Identifier: MPL-2.0

//! The RTC: its counter, derived from virtual time and the backup domain's anchor, and its outside view (setting the
//! time, saving and restoring the backup cell, the alarm).

use ngfxe_emu_core::surface::RtcBackup;

use super::*;

/// The backup cell as a node hands it to its host.
impl From<RtcState> for RtcBackup {
    fn from(r: RtcState) -> Self {
        RtcBackup {
            seconds: r.seconds,
            mar: r.mar,
            har: r.har,
            cal: r.cal,
        }
    }
}

impl Uem {
    // --- the RTC's counter ------------------------------------------------------------------------------------

    /// The whole counter in seconds, days included, derived from virtual time: the UEM's 32.768 kHz oscillator never
    /// stops.
    pub(super) fn rtc_total(&self, now: u64) -> u64 {
        let delta = now.saturating_sub(self.rtc_anchor);
        self.rtc_base_s.wrapping_add(delta / self.ticks_per_second)
    }

    pub(super) fn rtc_seconds(&self, now: u64) -> u32 {
        (self.rtc_total(now) % SECONDS_PER_DAY) as u32
    }

    /// The machine time of the counter's next second boundary.
    pub(super) fn rtc_next_boundary(&self, now: u64) -> u64 {
        let tps = self.ticks_per_second;
        let delta = now.saturating_sub(self.rtc_anchor);
        self.rtc_anchor
            .wrapping_add((delta / tps).wrapping_add(1).wrapping_mul(tps))
    }

    /// The counter was loaded, not advanced: the event bookkeeping follows without an event.
    pub(super) fn rtc_resync(&mut self, now: u64) {
        self.rtc_seen = self.rtc_total(now);
        self.rtc_next = self.rtc_next_boundary(now);
    }

    /// Loads the counter with `total`, keeping the running second's phase.
    pub(super) fn rtc_rebase(&mut self, now: u64, total: u64) {
        let delta = now.saturating_sub(self.rtc_anchor);
        self.rtc_base_s = total;
        self.rtc_anchor = now.wrapping_sub(delta % self.ticks_per_second);
        self.rtc_resync(now);
    }

    /// The time of day `RTCHAR[4:0]:RTCMAR[5:0]` hold, in seconds: both what a pending `RTCHAR` bit-7 load puts on the
    /// counter and the alarm's time, which share the registers. `None` when they hold no time of day (an hour past 23
    /// or a minute past 59).
    pub(super) fn rtc_reg_tod(&self) -> Option<u64> {
        let h = u64::from(self.reg[0x03] & 0x1F);
        let m = u64::from(self.reg[0x02] & 0x3F);
        (h < 24 && m < 60).then_some(h * 3600 + m * 60)
    }

    // --- the RTC from outside ---------------------------------------------------------------------------------

    /// Sets the time of day, day 0: a load, not a count, so no event.
    pub fn set_rtc(&mut self, now: u64, hours: u8, minutes: u8, seconds: u8) {
        self.rtc_base_s = (u64::from(hours) * 3600 + u64::from(minutes) * 60 + u64::from(seconds)) % SECONDS_PER_DAY;
        self.rtc_anchor = now;
        self.rtc_resync(now);
    }

    /// The backup cell as it will be: a load still pending lands within the second, so it is saved as done.
    #[must_use]
    pub fn rtc_save(&self, now: u64) -> RtcState {
        let mut out = RtcState {
            seconds: self.rtc_total(now),
            mar: self.reg[0x02] as u8,
            har: self.reg[0x03] as u8,
            cal: self.reg[0x04] as u8,
        };
        if u16::from(out.har) & RTCHAR_LOAD != 0 {
            out.har &= !(RTCHAR_LOAD as u8);
            if let Some(tod) = self.rtc_reg_tod() {
                out.seconds = out
                    .seconds
                    .wrapping_sub(out.seconds % SECONDS_PER_DAY)
                    .wrapping_add(tod);
            }
        }
        out
    }

    /// Restores the backup cell and marks the domain started, so a later power-on reset keeps it.
    pub fn rtc_restore(&mut self, now: u64, st: &RtcState) {
        self.rtc_base_s = st.seconds;
        self.rtc_anchor = now;
        self.rtc_started = true;
        self.reg[0x02] = u16::from(st.mar);
        self.reg[0x03] = u16::from(st.har);
        self.reg[0x04] = u16::from(st.cal);
        self.rtc_resync(now);
    }

    /// The counter's time of day at `now`.
    #[must_use]
    pub fn rtc_now(&self, now: u64) -> (u8, u8, u8) {
        let s = self.rtc_seconds(now);
        ((s / 3600) as u8, ((s / 60) % 60) as u8, (s % 60) as u8)
    }

    /// Whether the alarm registers hold a time of day the counter will reach, and the seconds to it: a pending load or
    /// an hour that never comes (30:00, the firmware's "no alarm") is not armed.
    #[must_use]
    pub fn alarm_armed(&self, now: u64) -> Option<u32> {
        if self.reg[0x03] & RTCHAR_LOAD != 0 {
            return None;
        }
        let at = self.rtc_reg_tod()? as u32;
        let now_tod = self.rtc_seconds(now);
        Some(if at > now_tod {
            at - now_tod
        } else {
            SECONDS_PER_DAY as u32 - now_tod + at
        })
    }

    /// The machine tick at which the counter reaches the armed alarm.
    #[must_use]
    pub fn alarm_next(&self, now: u64) -> Option<u64> {
        let s = self.alarm_armed(now)?;
        Some(
            self.rtc_next_boundary(now)
                .wrapping_add(u64::from(s.wrapping_sub(1)).wrapping_mul(self.ticks_per_second)),
        )
    }
}
