// SPDX-License-Identifier: MPL-2.0

//! The ticks: the RTC's events, the charger's, the ADC's sample, and the model's due time.

use super::*;

impl Uem {
    /// The RTC's four sources, advanced to `cx.now`: a second event as the counter passes each second, a minute event
    /// at `hh:mm:00`, a day event at midnight (`RTCDR` steps), the alarm when `hh:mm:00` equals
    /// `RTCHAR[4:0]:RTCMAR[5:0]`; each latched once however many boundaries passed. A pending `RTCHAR` bit-7 load
    /// takes this tick instead (the counter becomes `hh:mm:00` on its day, bit 7 clears, only the second event). While
    /// off nothing latches and the alarm starts the power-up sequence.
    pub fn rtc_events(&mut self, cx: &mut Ctx) {
        let now = cx.now;
        let was = self.rtc_seen;
        let now_s = self.rtc_total(now);
        let on = self.power_mode == mode::PWR_ON;
        self.rtc_next = self.rtc_next_boundary(now);
        self.rtc_seen = now_s;
        if now_s <= was {
            return;
        }
        if self.reg[0x03] & RTCHAR_LOAD != 0 {
            let tod = self.rtc_reg_tod();
            self.reg[0x03] &= !RTCHAR_LOAD;
            if let Some(tod) = tod {
                self.rtc_rebase(now, now_s.wrapping_sub(now_s % SECONDS_PER_DAY).wrapping_add(tod));
                self.n_rtc_loads = self.n_rtc_loads.wrapping_add(1);
            }
            if on {
                self.int_event(&mut cx.fx, int::RTC_SEC);
            }
            return;
        }
        let mut ev = int::RTC_SEC;
        if now_s / 60 != was / 60 {
            ev |= int::RTC_MIN;
        }
        if now_s / SECONDS_PER_DAY != was / SECONDS_PER_DAY {
            ev |= int::RTC_DAY;
        }
        if let Some(tod) = self.rtc_reg_tod() {
            let mut at = was.wrapping_sub(was % SECONDS_PER_DAY).wrapping_add(tod);
            if at <= was {
                at = at.wrapping_add(SECONDS_PER_DAY);
            }
            if at <= now_s {
                ev |= int::RTC_ALARM;
            }
        }
        if on {
            self.int_event(&mut cx.fx, ev);
        } else if ev & int::RTC_ALARM != 0 {
            self.power_up(now, on_cause::RTC_ALARM);
        }
    }

    /// The RTC's events when a second boundary has passed.
    pub fn tick_rtc(&mut self, cx: &mut Ctx) {
        if cx.now >= self.rtc_next {
            self.rtc_events(cx);
        }
    }

    /// The 1 Hz charging PWM's cycle events: `UEMID1R` bit 5 as each cycle's on-phase starts, while on.
    fn charger_events(&mut self, cx: &mut Ctx) {
        if !self.pwm_1hz {
            self.pwm_next = NEVER;
            return;
        }
        let tps = self.ticks_per_second;
        let k = cx.now.wrapping_sub(self.pwm_start) / tps;
        self.pwm_next = self.pwm_start.wrapping_add(k.wrapping_add(1).wrapping_mul(tps));
        if self.power_mode != mode::PWR_ON {
            return;
        }
        self.n_pwm_cycles = self.n_pwm_cycles.wrapping_add(1);
        self.int_event(&mut cx.fx, int::PWM_CYCLE);
    }

    /// The charging PWM's cycle events when the next cycle is due.
    pub fn tick_charger(&mut self, cx: &mut Ctx) {
        if cx.now >= self.pwm_next {
            self.charger_events(cx);
        }
    }

    /// Takes the armed burst sample: `ADCSDR` returns to 0 \[S\] and `UEMID1R` bit 12 latches, while on.
    fn adc_sample_due(&mut self, cx: &mut Ctx) {
        self.adc_sample_at = NEVER;
        if self.power_mode != mode::PWR_ON || self.reg[0x09] & 0x00FF == 0 {
            return;
        }
        self.reg[0x09] = 0;
        self.n_adc_samples = self.n_adc_samples.wrapping_add(1);
        self.int_event(&mut cx.fx, int::ADC);
    }

    /// The armed burst sample when it is due.
    pub fn tick_adc(&mut self, cx: &mut Ctx) {
        if cx.now >= self.adc_sample_at {
            self.adc_sample_due(cx);
        }
    }

    /// The node's three UEM calls in order: the RTC, the charger's PWM, the burst sample. In tick context every raise
    /// is queued on `cx.fx` for its holder to apply at once.
    pub fn tick(&mut self, cx: &mut Ctx) {
        self.tick_rtc(cx);
        self.tick_charger(cx);
        self.tick_adc(cx);
    }

    /// The earliest `now` at which [`Uem::tick`] does anything: its three compares. The watchdog (a scheduler event)
    /// and the PURX release (the runner's off branch) are deliberately not in it.
    #[must_use]
    pub const fn tick_due(&self) -> u64 {
        let due = if self.rtc_next < self.pwm_next {
            self.rtc_next
        } else {
            self.pwm_next
        };
        if self.adc_sample_at < due {
            self.adc_sample_at
        } else {
            due
        }
    }
}
