// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth module on the CBUS ([`Lrb5`]), where the board's point names its device and the GenIO pin its
//! interrupt output drives. The CBUS master's transfers to the device reach the module's registers
//! (`crate::devs::UemOnCbus`); after each device phase the node takes the module to its tick and drives the pin at its
//! line's level, which raises the GenIO interrupt line routed to the pin on a rise. The 6600's firmware routes its line
//! 4 there and leaves the line's mode 0 \[C:run: `PUPGENIOPISR2` and `PUPGENIOESR` as 5.53.0 leaves them\]; mode 0 as
//! the rise is read from the driver, which looks for the pin's low after it has served the module (`0x503E2F80`)
//! \[D\].
//!
//! Its voice comes over the accessory interface's third port ([`LVoice`], `crate::voice`).
//!
//! A chip behind a UART is [`uart`]'s.

pub(crate) mod uart;

/// What the air's port says waits while a frame does: as many bytes as a host link keeps ahead in a UART
/// (`ngfxe-emu-session`'s lead), so that it sends no more.
pub(crate) const AIR_WAITS: u32 = 64;

use ngfxe_ip_upp::accif::lvoice::LVoice;
use ngfxe_part_wireless::Lrb5;

use crate::fabric::Fab;

/// The module on its bus and its pin.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Bluetooth {
    /// Its CBUS device number: wiring.
    pub(crate) device: u8,
    /// The GenIO pin its interrupt output drives: wiring.
    pub(crate) pin: u32,
    /// The module.
    pub(crate) chip: Lrb5,
    /// Its voice's words on the accessory interface's third port.
    pub(crate) voice: LVoice,
}

impl Bluetooth {
    /// The module at power-on.
    pub(crate) const fn new(device: u8, pin: u32) -> Bluetooth {
        Bluetooth {
            device,
            pin,
            chip: Lrb5::new(crate::TIME_BASE.step_hz()),
            voice: LVoice::new(crate::TIME_BASE.step_hz()),
        }
    }

    /// The module taken to `now`; `line` is told its interrupt line's level twice: as the phone's accesses left it, then
    /// after the changes due. An event that comes at the very tick the phone read the last one is a rise of its own.
    fn tick(&mut self, now: u64, mut line: impl FnMut(bool)) {
        line(self.chip.interrupt());
        self.chip.advance(now);
        line(self.chip.interrupt());
        self.voice.follow(self.chip.voice(), now);
    }

    /// The next step the module or its voice has work at.
    pub(crate) fn due(&self) -> u64 {
        self.chip.due().min(self.voice.due())
    }
}

impl Fab {
    /// The module taken to `now`, its interrupt's pin with it.
    pub(crate) fn bluetooth_tick(&mut self, now: u64) {
        let d = &mut *self.d;
        let Some(b) = d.bluetooth.as_deref_mut() else {
            return;
        };
        let (pin, pup, fx) = (b.pin, &mut d.pup, &mut self.cx.fx);
        b.tick(now, |level| pup.drive(pin, level, fx));
        self.drain();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_part_wireless::lrb5::reg;

    /// The levels a tick at `now` tells.
    fn levels(b: &mut Bluetooth, now: u64) -> [bool; 2] {
        let mut told = [false; 2];
        let mut n = 0;
        b.tick(now, |level| {
            told[n] = level;
            n += 1;
        });
        assert_eq!(n, 2);
        told
    }

    /// The module's next event at the tick of the read that cleared the last: the line falls and rises.
    #[test]
    fn an_event_at_the_tick_of_a_read_is_a_rise() {
        let mut b = Bluetooth::new(5, 22);
        assert_eq!(levels(&mut b, 0), [false, false]);
        b.chip.write(reg::STATUS, 1, 0);
        let up = b.chip.due();
        assert_eq!(levels(&mut b, up), [false, true]);
        b.chip.write(reg::BUFFER, 0x8000, up);
        let answered = b.chip.due();
        b.chip.read(reg::STATUS, answered);
        assert_eq!(levels(&mut b, answered), [false, true]);
        assert_eq!(levels(&mut b, answered + 1), [true, true]);
    }
}
