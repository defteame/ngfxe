// SPDX-License-Identifier: MPL-2.0

//! The chip's reset, and the phone's power off and on again: what each leaves of the devices and the memories. The
//! cores are the node's (`crate::node`).
//!
//! | | A chip reset (`CTSIARR` ← 4 or 8) | Off, then on again |
//! |---|---|---|
//! | the chip's blocks | at reset, every line of theirs low | at reset |
//! | `CTSIARR` bits 3:2 | the value stored | 0 |
//! | the SDRAM, the on-chip and the DSP's RAMs | kept | lost, zero here |
//! | the flash | its array kept, its dies in read mode | the same |
//! | the power chip | runs on, its clock and its watchdog too | its power-up sequence's (`ngfxe_pmic_uem`), its clock running on |
//! | the panel, the camera module, the current gauge, the Bluetooth module, the RF die | run on; the camera's enable is a GPIO's, so it falls | at power-on |
//! | the memory card, the SIM card | their supplies follow the lines that switch them | off |
//! | the USB controller | its reset input is a GenIO's, so it is held in reset | held in reset, the cable's voltage as it is |
//! | the keys held, what is plugged in, the network | as they are | as they are |
//!
//! The boot tells the two apart by `CTSIARR`: with a bit of 3:1 set it goes on at once, without one it looks for what
//! switched the phone on, the power key first, then the power chip's latched events of the clock's alarm and the
//! charger, and switches the phone off where it finds none \[C:fw: both phones' boot, `0x36C0`-`0x3A6C`\]. The parts
//! beside the chip hang on the power chip's reset output, PURX, or on its supplies, which a reset of the chip alone does
//! not move \[C: the two phones' schematics\]. What an SDRAM keeps while the chip is in reset is read from the boot
//! alone, whose memory test puts back what it found \[D\].

use alloc::format;
use alloc::string::String;

use ngfxe_emu_bus::{Device, DeviceSet};
use ngfxe_emu_core::{Diag, ResetKind, ResetNote};
use ngfxe_emu_instruments::panic;
use ngfxe_ip_upp::dspmif::wd2::McuCtrl2;
use ngfxe_ip_upp::reset_latch;
use ngfxe_part_power::zocus::Period;
use ngfxe_pmic_uem::{UemPorts, reg};

use super::{Fab, FetchCache, RESET_REASON};
use crate::devs::ChipReset;
use crate::sim::SimSide;
use crate::wiring;

impl Fab {
    /// Whether the step in progress runs no further instruction: a stop is set, or the software asked a reset of the
    /// chip, which the step's tail makes.
    #[inline]
    #[must_use]
    pub fn halted(&self) -> bool {
        self.stop.is_some() || self.d.chip_reset.asked
    }

    /// The reset `r` in words: `CTSIARR`'s value, its store placed by the core's state at it (`thumb`; the access's pc
    /// is the PC the store reads, its address plus 4 in Thumb and 8 in ARM), and the reason the software left in on-chip
    /// RAM ([`RESET_REASON`]), named by DCT-4's reset codes (their meanings on WD2 \[D\]: the same cellular software's
    /// codes).
    #[must_use]
    pub fn reset_note(&self, r: &ChipReset, thumb: bool) -> ResetNote {
        let code = self.peek(RESET_REASON, 1).and_then(|b| b.first().copied());
        ResetNote {
            what: reset_latch::code_str(r.value as u16),
            pc: u64::from(r.pc.wrapping_sub(if thumb { 4 } else { 8 })),
            reason: code.map(u32::from).map(|c| (c, panic::ftd_reason_str(c))),
        }
    }

    /// Hands the reset `note` tells of to the rewind ring, where one is armed: a failure the ring can go back before,
    /// unless its reason is one of the resets the software plans. It is the kernel's fault or a failed assertion, which
    /// this family says by its reset alone: so no reset an app starts the phone anew for (`reset`), as the phone's own
    /// restart goes on.
    pub(crate) fn rewind_reset(&mut self, note: &ResetNote) {
        let planned = note.reason.is_some_and(|(code, _)| panic::reset_is_planned(code));
        if !self.rewind || planned {
            return;
        }
        let mut what = String::from("reset");
        if let Some((code, name)) = note.reason {
            what.push_str(&format!(" 0x{code:02X}"));
            if let Some(name) = name {
                what.push(' ');
                what.push_str(name);
            }
        }
        let step = self.cx.steps;
        self.cx.fx.diag(Diag::Rewind {
            what,
            step,
            reset: false,
            restarts: false,
        });
    }

    /// Resets the chip: its blocks, and the lines they drove. `cause`, the reset command the software stored, is what
    /// the next boot reads in `CTSIARR`; 0 after a power-up.
    pub(crate) fn chip_reset(&mut self, cause: u32) {
        let kind = ResetKind::PowerOn;
        self.d.chip_reset = ChipReset::default();
        Device::reset(&mut *self.d.ctsi, kind, &mut self.cx);
        self.drain();
        {
            let (d, cx) = (&mut *self.d, &mut self.cx);
            for pll in [&mut d.pll, &mut d.dsppll, &mut d.accpll] {
                Device::reset(pll, kind, cx);
            }
            d.uif.reset_with(cx);
        }
        self.drain();
        {
            let (d, cx) = (&mut *self.d, &mut self.cx);
            Device::reset(&mut *d.pup, kind, cx);
            Device::reset(&mut d.simif, kind, cx);
            Device::reset(&mut *d.accif, kind, cx);
            if let Some(b) = d.bluetooth_uart.as_deref_mut() {
                b.port.reset_state();
            }
            d.sti.reset_state();
            Device::reset(&mut d.testif, kind, cx);
            if let Some(w) = d.stwire.as_deref_mut() {
                d.testif.mirror(&mut w.testif);
            }
            Device::reset(&mut d.dspmif, kind, cx);
            d.dsp_hold = McuCtrl2::AT_RESET;
            Device::reset(&mut d.lead3mmi, kind, cx);
            Device::reset(&mut d.tc, kind, cx);
            d.sysctl.reset_state();
        }
        self.drain();
        Device::reset(&mut self.d.timers, kind, &mut self.cx);
        self.drain();
        // a channel's completion is a level the node holds (`Fab::sdma_store`)
        self.d.sdma.reset_state();
        for ch in 0..ngfxe_ip_wd2::sdma::CHANNELS {
            self.d.lower(wiring::sdma_line(ch));
        }
        self.d.icv.reset_state();
        self.d.ficv.reset_state();
        {
            let (d, cx) = (&mut *self.d, &mut self.cx);
            Device::reset(&mut *d.gpio, kind, cx);
            Device::reset(&mut d.mmc, kind, cx);
            d.slot.run.reset();
            Device::reset(&mut d.ccp, kind, cx);
            Device::reset(&mut d.dif, kind, cx);
            // the display port's chunk in progress is the port's
            (d.panel.bus.setup, d.panel.bus.left) = (0, 0);
            d.sound.reset(cx.now);
        }
        self.drain();
        self.dsp_side_reset();
        for att in &mut self.d.nor {
            att.reset(&mut self.cx.fx);
        }
        self.drain();
        self.lines_after_reset();
        self.d.ctsi.set_reset_cause(cause as u16);
        self.d.cascade();
        self.obs.poll.reset();
        self.poll.clear();
        self.fetch = FetchCache::NONE;
        self.quiet_until = 0;
    }

    /// The blocks only the DSP reaches, at reset. The network does not reset with the phone; the receive block staged
    /// for the window, and those on their way through the receive chain, go with the MFI's window.
    fn dsp_side_reset(&mut self) {
        let kind = ResetKind::PowerOn;
        let (d, cx) = (&mut *self.d, &mut self.cx);
        if let Some(l) = d.lle.as_deref_mut() {
            Device::reset(&mut l.rhea, kind, cx);
            Device::reset(&mut l.dma, kind, cx);
            Device::reset(&mut l.pcm, kind, cx);
            Device::reset(&mut l.coder, kind, cx);
            Device::reset(&mut l.scu, kind, cx);
            Device::reset(&mut l.mfi, kind, cx);
            if let Some(sm) = l.sm.as_mut() {
                sm.resync(self.mem.stores.bytes(d.api_ram));
            }
            if let Some(c) = l.cell.as_deref_mut() {
                c.rx.n_staged = 0;
            }
            if let Some(r) = l.rx_delay.as_deref_mut() {
                r.drop_all();
            }
        }
        self.drain();
    }

    /// The board on the chip's pins as the reset left them, and the levels into the chip from what runs on beside it: as
    /// the build leaves them.
    fn lines_after_reset(&mut self) {
        let now = self.cx.now;
        {
            let d = &mut *self.d;
            // the SIM UART's clock by the CTSI's reset values, its supply by the power chip's registers
            let (sfs, cc1) = (d.ctsi.sfs, d.ctsi.cc1);
            let (sugr, cbcreg) = (d.uem.reg[reg::SUGR], d.uem.reg[reg::CBCREG]);
            let mut sim = SimSide {
                simif: &mut d.simif,
                card: d.card.as_deref_mut(),
            };
            sim.clock(&mut self.cx.fx, now, sfs, cc1);
            sim.sim_supply(&mut self.cx, sugr, cbcreg);
        }
        self.drain();
        {
            let (d, fx) = (&mut *self.d, &mut self.cx.fx);
            crate::card::lines(&d.mmc, fx);
            d.card_supply();
            d.infrared_power();
            d.camera_enable(fx);
            if let Some(c) = d.camera.as_deref_mut() {
                c.follow(&mut d.pup, fx);
            }
            if let Some(u) = d.usb.as_deref_mut() {
                u.follow(&mut d.pup, fx);
            }
            d.camera_line(fx);
            crate::keys::join(&d.cols, &d.pins, &mut d.gpio, &mut d.uif, fx);
        }
        self.drain();
        // the power chip holds its interrupt line through the reset
        if self.d.uem.int_line() {
            self.d.raise(wiring::UEM_INT);
        }
    }

    /// The supplies gone: the glass dark, the camera module and the memory card unpowered, no sound. The SIM card's
    /// supply went with the power chip's.
    pub(crate) fn power_off(&mut self) {
        if self.levers.ctsi_edges {
            self.settle_ctsi();
        }
        self.on = false;
        let d = &mut *self.d;
        d.panel.lcd.reset(ResetKind::PowerOn);
        if let Some(c) = d.camera.as_deref_mut() {
            c.unpowered();
        }
        if let Some(c) = d.slot.card.as_mut() {
            c.supply(false);
        }
        if let Some(u) = d.usb.as_deref_mut() {
            u.chip.set_reset_n(false);
        }
        d.sound.reset(self.cx.now);
    }

    /// The power-up sequence over: the volatile memories zero, the parts beside the chip at power-on, the chip out of
    /// reset.
    pub(crate) fn power_up(&mut self) {
        self.on = true;
        self.zero_rams();
        {
            let d = &mut *self.d;
            d.panel.lcd.reset(ResetKind::PowerOn);
            if let Some(l) = d.lle.as_deref_mut() {
                if let Some(rf) = l.rf.as_mut() {
                    rf.set_reset(true);
                    rf.set_reset(false);
                }
                l.dbus.power_on();
            }
            if let Some(z) = d.zocus.as_mut() {
                z.reset();
            }
            if let Some(g) = d.gauge_irq.as_mut() {
                g.period = Period::new();
                d.gpio.drive(u32::from(g.line), Some(false));
            }
            if let Some(b) = d.bluetooth.as_deref_mut() {
                b.chip.power_on();
                b.voice.follow(false, 0);
                d.pup.set_input(b.pin, true, false);
            }
            if let Some(b) = d.bluetooth_uart.as_deref_mut() {
                b.power_on(&mut d.pup);
            }
        }
        self.chip_reset(0);
    }

    /// Zeroes the memories the power-off lost: the SDRAM, the on-chip RAM, the DSP's three.
    fn zero_rams(&mut self) {
        let dsp = self.dsp.as_deref().map(|d| [d.iram, d.banks]);
        let mcu = self.mem.rams.into_iter().chain([self.dsp_ram, self.d.api_ram]);
        for id in mcu.chain(dsp.into_iter().flatten()) {
            let bytes = self.mem.stores.bytes_mut(id);
            bytes.fill(0);
            let len = bytes.len() as u32;
            self.mem.stores.mark_dirty(id, 0, len);
        }
        self.note_code();
    }
}
