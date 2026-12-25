// SPDX-License-Identifier: MPL-2.0

//! The charge switch (the software PWM's duty and phase), the SIM supply's note, and the flush of the port calls a
//! handler recorded.

use super::*;

impl Uem {
    /// `CharCtrlR` as the charge switch takes it: with the 1 Hz bit set on a part that has that rate alone
    /// ([`Backend::slow_pwm_only`]).
    pub(super) fn char_ctrl(&self) -> u16 {
        let c = self.reg[0x0D];
        if self.backend.slow_pwm_only() { c | cha::HZ1 } else { c }
    }

    pub(super) fn charge_switch_at(&self, now: Option<u64>) -> (bool, u32) {
        let c = self.char_ctrl();
        let mut avg = 0u32;
        let mut on = false;
        let held_open = self.reg[0x0D] & (cha::SWOFF | cha::HZ1) == cha::SWOFF;
        if self.charger_present && self.power_mode == mode::PWR_ON && c & cha::PWM != 0 && !held_open {
            if c & cha::HZ1 != 0 {
                let duty = u32::from(self.reg[0x0E] & 0xFF);
                let tps = self.ticks_per_second;
                let ph = match now {
                    Some(n) if n > self.pwm_start => (n - self.pwm_start) % tps,
                    _ => 0,
                };
                avg = (duty * 256 + 127) / 255;
                on = ph.wrapping_mul(255) < u64::from(duty).wrapping_mul(tps);
            } else {
                avg = 256;
                on = true;
            }
        }
        (on, avg)
    }

    /// The charge switch at `now`. It conducts with a charger in, the UEM on and the software PWM on (`CharCtrlR` bit
    /// 3): in 1 Hz mode for `CharPWMR/255` of each second from each cycle's start, in 32 Hz mode all the time unless it
    /// is forced open (bit 1). `powered_on` is whether the UEM is in `PWR_ON`.
    #[must_use]
    pub fn charge_switch(&self, now: u64) -> ChargeSwitch {
        let (closed, avg_q8) = self.charge_switch_at(Some(now));
        ChargeSwitch {
            closed,
            avg_q8,
            powered_on: self.power_mode == mode::PWR_ON,
        }
    }

    /// The charge current is about to change: records the battery's note (`UemPorts::charge_note`).
    pub(super) fn charge_note(&mut self, now: u64) {
        let sw = self.charge_switch(now);
        self.calls.push(PortCall::Charge(sw));
    }

    /// SUGR and CBCRegR to the SIM UART: records its supply (`UemPorts::sim_supply`).
    pub(super) fn sim_notify(&mut self) {
        self.calls.push(PortCall::Sim {
            sugr: self.reg[crate::reg::SUGR],
            cbcreg: self.reg[crate::reg::CBCREG],
        });
    }

    /// Applies the port calls the operation recorded, in order (`crate::ports`).
    pub(super) fn flush<P: UemPorts + ?Sized>(&mut self, cx: &mut Ctx, ports: &mut P) {
        if self.calls.is_empty() {
            return;
        }
        let (calls, overflow) = self.calls.take();
        for call in calls.into_iter().flatten() {
            match call {
                PortCall::Charge(sw) => ports.charge_note(cx, sw),
                PortCall::Adc {
                    channel,
                    stored,
                    charge,
                } => {
                    let v = ports.adc_input(cx, channel, stored, charge);
                    self.adc_result = v & ADC_MASK;
                }
                PortCall::Sim { sugr, cbcreg } => ports.sim_supply(cx, sugr, cbcreg),
            }
        }
        if overflow {
            cx.fx
                .invariant("uem: more port calls in one operation than its queue holds (a call was dropped)");
        }
    }
}
