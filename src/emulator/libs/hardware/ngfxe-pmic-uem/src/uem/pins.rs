// SPDX-License-Identifier: MPL-2.0

//! The world at the pins: the power key, the charger, the SIM card, the headset and its hook, the burst, the
//! ADC's inputs.

use super::*;

impl Uem {
    /// The power key: `down` is the key, not the pin (`UEMStatusR` bit 1 reads 1 while held). A press latches `UEMID1R`
    /// bit 9 while on, and is a power-on trigger while off. A release latches the same bit while on: the firmware's
    /// start-up records the key as held \[C:fw\], and its handler (the 1100's 08.11 at `0x010CCDAA`) learns of the
    /// release only from an event; without one, the first key pressed after a start is lost \[C:run\]. Whether the
    /// silicon raises an event on the release edge is not known \[U\].
    pub fn power_key(&mut self, cx: &mut Ctx, down: bool) {
        let was = self.power_key_down;
        self.power_key_down = down;
        if down == was {
            return;
        }
        if !down {
            if self.power_mode == mode::PWR_ON {
                self.int_event(&mut cx.fx, int::PWRONX);
            }
            return;
        }
        if self.power_mode == mode::PWR_ON {
            self.int_event(&mut cx.fx, int::PWRONX);
        } else {
            self.power_up(cx.now, on_cause::POWER_KEY);
        }
    }

    /// The key's level with no edge: the machine starts inside the press that switched the phone on.
    pub fn power_key_level(&mut self, down: bool) {
        self.power_key_down = down;
    }

    /// The charger socket: `UEMStatusR` bit 3, VCHAR from the board's levels, and `UEMID1R` bit 4 (EM) on both edges
    /// while on; while off a connection is a power-on trigger. The battery hears of a change first
    /// (`UemPorts::charge_note`).
    pub fn set_charger<P: UemPorts + ?Sized>(&mut self, cx: &mut Ctx, ports: &mut P, present: bool) {
        let now = cx.now;
        let was = self.charger_present;
        if present != was {
            self.charge_note(now);
        }
        self.charger_present = present;
        let vchar = if present { self.vchar_present } else { self.vchar_absent };
        if vchar != 0 {
            self.adc[usize::from(ADC_CH_VCHAR)] = vchar;
        }
        if present != was {
            if self.power_mode == mode::PWR_ON {
                self.int_event(&mut cx.fx, int::EM);
            } else if present {
                self.power_up(now, on_cause::CHARGER);
            }
        }
        self.flush(cx, ports);
    }

    /// The SIM card-detect line: `UEMStatusR` bit 2, and `UEMID1R` bit 6 on either edge while on.
    pub fn set_sim_card(&mut self, cx: &mut Ctx, present: bool) {
        let was = self.sim_card_det;
        self.sim_card_det = present;
        self.input_event(&mut cx.fx, present != was, int::SIM);
    }

    /// HookInt follows the headset and its button.
    fn hook_level(&mut self) {
        if self.hook_open != 0 || self.hook_up != 0 || self.hook_down != 0 {
            self.adc[usize::from(ADC_CH_HOOK)] = if !self.headset_present {
                self.hook_open
            } else if self.hook_pressed {
                self.hook_down
            } else {
                self.hook_up
            };
        }
    }

    /// A basic headset in or out: ADC channels 5 and 13 from the board's levels, `UEMID1R` bit 13 (HEAD) on the change.
    /// Pulled out with its button held, the button is released too, with its HOOK edge.
    pub fn set_headset(&mut self, cx: &mut Ctx, present: bool) {
        let was = self.headset_present;
        let held = self.hook_pressed && !present;
        self.headset_present = present;
        if held {
            self.hook_pressed = false;
        }
        if self.headset_in != 0 || self.headset_out != 0 {
            self.adc[usize::from(ADC_CH_HEAD)] = if present { self.headset_in } else { self.headset_out };
        }
        self.hook_level();
        self.input_event(&mut cx.fx, present != was, int::HEAD);
        self.input_event(&mut cx.fx, held, int::HOOK);
    }

    /// An identified accessory put in or pulled out at the Pop-Port moved the accessory line: `UEMID1R` bit 13 (HEAD)
    /// while on, as for a basic headset \[S\]. The line is HEADINT's (channel 5); the node answers channel 5's reading
    /// for it.
    pub fn accessory_line_event(&mut self, cx: &mut Ctx) {
        self.input_event(&mut cx.fx, true, int::HEAD);
    }

    /// Whether the phone has the accessory line off HEADINT, for the UPP's serial engine that reads an identified
    /// accessory: a UEMEK's second device's register `0x19` bit 10, else CBCtrl3R (the write side of `0x1B`) bit 13
    /// \[C:run: 05.50 and the released builds set it before the engine's first measurement and clear it once the
    /// accessory has answered, the 6220, the 6610i and the 7250i in CBCtrl3R, the 5140 and the 3220 in the UEMEK\].
    ///
    /// An accessory holds the line low, so its coming back is an edge of HEADINT
    /// ([`Uem::accessory_line_event`]) \[D: the phone's server marks the next HEAD event as its own doing just before it
    /// clears the bit, and drops that one; without the edge it drops the accessory's button or its pulling out
    /// instead\]. None comes as the bit is set \[D: the server would begin the identification again for ever\].
    #[must_use]
    pub fn line_taken(&self) -> bool {
        match self.uemek() {
            Some(ek) => ek.reg[uemek::VOUT_REG] & uemek::LINE_TAKEN != 0,
            None => self.reg[0x1B] & 0x2000 != 0,
        }
    }

    /// The headset's button: channel 13 and `UEMID1R` bit 14 (HOOK) on the change; with no headset in, nothing.
    pub fn set_hook(&mut self, cx: &mut Ctx, pressed: bool) {
        let pressed = pressed && self.headset_present;
        let was = self.hook_pressed;
        self.hook_pressed = pressed;
        self.hook_level();
        self.input_event(&mut cx.fx, pressed != was, int::HOOK);
    }

    /// The transmitter sent a burst starting at `start` (LLE mode's TX window, the node's RF wire): counts it, and sets
    /// an armed sample not yet set for a burst. It only records, so it may be called from anywhere.
    pub fn tx_burst(&mut self, start: u64) {
        self.n_tx_bursts = self.n_tx_bursts.wrapping_add(1);
        let code = (self.reg[0x09] & 0x00FF) as u8;
        if self.power_mode != mode::PWR_ON || code == 0 || self.adc_sample_at != NEVER {
            return;
        }
        let us = u64::from(adc_sample_delay_us(code));
        self.adc_sample_at = start.wrapping_add(us.wrapping_mul(self.ticks_per_second) / 1_000_000);
    }

    /// Channel `channel`'s reading, ten bits; 0 past the multiplexer. On a UEMEK, channels 14 and 15 are its own
    /// inputs ([`Uemek::input`]).
    #[must_use]
    pub fn adc_read(&self, channel: u8) -> u16 {
        self.adc_stored(channel) & ADC_MASK
    }

    /// Sets channel `channel`'s input, unmasked (the converter truncates it to ten bits); a channel past the
    /// multiplexer is ignored. On a UEMEK, channels 14 and 15 are its own inputs ([`Uemek::set_input`]).
    pub fn set_adc(&mut self, channel: u8, value: u16) {
        if let Some(a) = self.adc.get_mut(usize::from(channel)) {
            *a = value;
        } else if let Some(ek) = self.uemek.as_mut() {
            let _ = ek.set_input(channel, value);
        }
    }

    /// The input a conversion of slot `slot` reads: the slot's own, or on a UEMEK the auxiliary input
    /// ([`uemek::ADC_CH_AUX`]) when the slot is [`uemek::AUX_SLOT`] and device 2's selector chooses it (counted by the
    /// UEMEK, as a conversion of slot 14 is).
    pub(super) fn adc_input_on(&mut self, slot: u8) -> u8 {
        let Some(ek) = self.uemek.as_mut() else {
            return slot;
        };
        let ch = if slot == uemek::AUX_SLOT && ek.aux_selected() {
            uemek::ADC_CH_AUX
        } else {
            slot
        };
        ek.count_conversion(ch);
        ch
    }

    /// Input `channel` as stored, unmasked: the UEM's fourteen, then a UEMEK's own; 0 past them.
    pub(super) fn adc_stored(&self, channel: u8) -> u16 {
        match self.adc.get(usize::from(channel)) {
            Some(&v) => v,
            None => self.uemek.as_ref().and_then(|ek| ek.input(channel)).unwrap_or(0),
        }
    }
}
