// SPDX-License-Identifier: MPL-2.0

//! The run report's lines.

use super::*;

impl Uem {
    /// One line per state the UEM is in, for the run report, each ending in a newline.
    ///
    /// Kept as recorded: a power mode past the backend's names (only a crafted section holds one) prints as `(null)`.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report<W: fmt::Write + ?Sized>(&self, f: &mut W) -> fmt::Result {
        writeln!(
            f,
            "uem-power mode {}  last power-up by {}  power-ons {}  power-offs {}{}{}  charger {}",
            self.power_mode_name(self.power_mode).unwrap_or("(null)"),
            self.on_cause_str(),
            self.n_power_ons,
            self.n_power_offs,
            if self.off_cause != 0 { "  last off: " } else { "" },
            self.off_cause_str(),
            if self.charger_present { "IN" } else { "out" },
        )?;
        let (on, avg) = self.charge_switch_at(None);
        writeln!(
            f,
            "uem-cha   CharCtrlR={:02X} CharPWMR={:02X}  switch {}, {}/256 of the time  1 Hz cycles {}",
            self.reg[0x0D],
            self.reg[0x0E],
            if on { "CLOSED" } else { "open" },
            avg,
            self.n_pwm_cycles,
        )?;
        let sdr = self.reg[0x09] & 0x00FF;
        writeln!(
            f,
            "uem-adc   ADCSDR={:02X}{}  tx bursts reported {}, burst samples taken {} (UEMID1R bit 12)",
            sdr,
            if self.adc_sample_at != NEVER {
                " (set for a burst)"
            } else if sdr != 0 {
                " (armed)"
            } else {
                ""
            },
            self.n_tx_bursts,
            self.n_adc_samples,
        )?;
        let p = self.int_pending();
        writeln!(
            f,
            "uem-int   UEMINT={}  ID1R={:04X}/raw {:04X} IM1R={:04X}  ID2R={:02X}/raw {:02X} IM2R={:02X}  raised={} \
             lowered={}{}",
            u8::from(self.int_line),
            p & 0xFFFF,
            self.int_raw1,
            self.reg[0x16],
            p >> 16,
            self.int_raw2,
            self.reg[0x06],
            self.n_int_raise,
            self.n_int_lower,
            if self.int_wired { "" } else { "  (UEMINT not connected)" },
        )?;
        writeln!(
            f,
            "uem-int   events: rtc-sec={} rtc-min={} rtc-day={} rtc-alarm={} power-key={}  (key {})",
            self.n_int_events[0],
            self.n_int_events[1],
            self.n_int_events[2],
            self.n_int_events[3],
            self.n_int_events[9],
            if self.power_key_down { "held" } else { "up" },
        )?;
        let s = self.rtc_seen;
        if let Some(ek) = &self.uemek {
            ek.report(f)?;
        }
        writeln!(
            f,
            "uem-rtc   counter day {} {:02}:{:02}:{:02}  alarm {:02}:{:02}{}  loads {}/{} requested",
            s / SECONDS_PER_DAY,
            s % SECONDS_PER_DAY / 3600,
            s / 60 % 60,
            s % 60,
            self.reg[0x03] & 0x1F,
            self.reg[0x02] & 0x3F,
            if self.reg[0x03] & RTCHAR_LOAD != 0 {
                " (LOAD PENDING)"
            } else {
                ""
            },
            self.n_rtc_loads,
            self.n_rtc_load_requests,
        )
    }
}
