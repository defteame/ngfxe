// SPDX-License-Identifier: MPL-2.0

//! Port adapters between the node's models: each calling model defines the port it needs, and the node wraps the peer
//! in a thin type that implements it, as the UPP node does.

use ngfxe_emu_core::pins::three_wire::Lines;
use ngfxe_emu_core::{AccessCtx, Ctx, EffectSink, Effects};
use ngfxe_emu_instruments::probe::Probe;
use ngfxe_ip_upp::accif::Accif;
use ngfxe_ip_upp::ctsi::{AckPort, CC1_SIM_CLOCK, SimClockPort};
use ngfxe_ip_upp::pup::accline::AccLinePort;
use ngfxe_ip_upp::pup::{Pup, PupPorts};
use ngfxe_ip_upp::simif::{SimContacts, Simif, SimifCx};
use ngfxe_ip_upp::uif::Uif;
use ngfxe_ip_upp::uif::cbus::{CbusTarget, CbusTransfer};
use ngfxe_ip_wd2::dif::DifPorts;
use ngfxe_ip_wd2::gpio::{self, Gpio};
use ngfxe_part_display::{Lcd, Parallel8080};
use ngfxe_part_power::Zocus;
use ngfxe_part_sim::{MiniSim, SimCard};
use ngfxe_part_wireless::{Cim50m5a, Tea5767};
use ngfxe_pmic_uem::{Transfer, Uem, UemPorts};

/// The keypad lines whose edge latches the acknowledge clears: all six of each port, matrix and direct keys (port 0's
/// lines 4 and 5, port 1's line 5) \[D: 05.50 neither reads nor writes the ports' `ISR`; its keypad handler masks the
/// ports and restores the masks each pass (`IMR` `0x3000`/`0x0030`, `0x3F00`/`0x003F`), so a latch left set would
/// re-raise the interrupt at every restore. With the UPP's lines 0–4 only, a press of down or select left the keyboard
/// task scanning for the rest of the run \[C:run\]\].
pub(crate) const KBD_ACK_LINES: [u8; 2] = [0x3F; 2];

/// An acknowledge of CTSI bank 2 bit 2 clears the UIF's keypad edge latches on [`KBD_ACK_LINES`], as on the UPP.
pub(crate) struct KbdAck<'a>(pub &'a mut Uif);

impl AckPort for KbdAck<'_> {
    fn ack(&mut self, group: u32, bits: u16) {
        if group == 2 && bits & 0x0004 != 0 {
            self.0.kbd_ack();
        }
    }
}

/// The SIM card in the holder (`--sim`).
pub(crate) type Card = SimCard<MiniSim>;

/// The SIM card's contacts, one call each.
pub(crate) struct Contacts<'a>(pub &'a mut Card);

impl SimContacts for Contacts<'_> {
    fn power(&mut self, on: bool) {
        self.0.power(on);
    }
    fn rx(&mut self, b: u8) {
        self.0.rx(b);
    }
    fn out_pending(&self) -> u32 {
        self.0.out_pending()
    }
    fn out_pop(&mut self) -> u8 {
        self.0.out_pop()
    }
}

/// The SIM UART's clock, and the card's if one is in the holder, follows the CTSI's SFS and CC1 bit 9.
pub(crate) struct SimClock<'a>(pub &'a mut Simif, pub Option<&'a mut Card>);

impl SimClockPort for SimClock<'_> {
    fn sim_clock(&mut self, fx: &mut Effects, now: u64, sfs: u16, cc1: u16) {
        let mut c = SimifCx { fx, sched: None, now };
        let mut k = self.1.as_deref_mut().map(Contacts);
        self.0.clock(&mut c, sfs, cc1 & CC1_SIM_CLOCK != 0, k.as_mut());
    }
}

/// The power chip's peers: the SIM UART's supply, the card, the battery, and the `--uem-log` probe on the CBUS path.
pub(crate) struct UemPeers<'a> {
    /// The UART.
    pub simif: &'a mut Simif,
    /// The card, if any.
    pub card: Option<&'a mut Card>,
    /// The battery (`crate::battery`).
    pub pack: &'a mut ngfxe_part_power::Pack,
    /// The vibra as last printed (`crate::outputs`).
    pub vibra: &'a mut crate::outputs::VibraLine,
    /// The Pop-Port's accessory line, where one is fitted (`crate::accline`): its level at a conversion, its supply's
    /// switch.
    pub accline: Option<&'a mut crate::accline::AccLineFit>,
    /// The probe, for accesses from the CBUS.
    pub probe: Option<&'a mut Probe>,
}

impl UemPorts for UemPeers<'_> {
    fn adc_input(&mut self, cx: &Ctx, channel: u8, stored: u16, charge: ngfxe_pmic_uem::ChargeSwitch) -> u16 {
        let stored = match self.accline.as_deref() {
            Some(a) => a.adc(channel, stored, cx.now),
            None => stored,
        };
        if channel == ngfxe_pmic_uem::ADC_CH_VBAT {
            self.pack.vbat(cx.now, stored, crate::battery::switch(charge))
        } else {
            stored
        }
    }
    fn charge_note(&mut self, cx: &Ctx, charge: ngfxe_pmic_uem::ChargeSwitch) {
        self.pack.note(cx.now, crate::battery::switch(charge));
    }
    fn sim_supply(&mut self, cx: &mut Ctx, sugr: u16, cbcreg: u16) {
        let mut k = self.card.as_deref_mut().map(Contacts);
        self.simif.supply(cx, sugr, cbcreg, k.as_mut());
    }
    fn output(&mut self, cx: &mut Ctx, uem: &Uem, reg: u8) {
        let _ = reg;
        self.vibra.follow(uem, cx.steps, &mut cx.fx);
        if let Some(p) = self.probe.as_deref_mut() {
            p.flush(&mut cx.fx);
        }
    }
    fn observe(&mut self, cx: &Ctx, origin: &AccessCtx, reg: u8, value: u32, write: bool) {
        if let Some(p) = self.probe.as_deref_mut() {
            p.uem_reg(cx.steps, origin, reg, ngfxe_pmic_uem::reg_name(reg), value, write);
        }
    }
    fn observe_second(
        &mut self,
        cx: &Ctx,
        origin: &AccessCtx,
        reg: u8,
        name: Option<&'static str>,
        value: u32,
        write: bool,
    ) {
        if let Some(p) = self.probe.as_deref_mut() {
            p.uem_reg(cx.steps, origin, reg, name, value, write);
        }
        // the accessory's supply, which the UEMEK's output switches
        if write
            && usize::from(reg) == ngfxe_pmic_uem::uemek::VOUT_REG
            && let Some(a) = self.accline.as_deref_mut()
        {
            a.supply(value & u32::from(ngfxe_pmic_uem::uemek::VOUT_BIT) != 0, cx.now);
        }
    }
}

const fn transfer(t: &CbusTransfer) -> Transfer {
    Transfer {
        origin: t.origin,
        device: t.device,
        reg: t.reg,
        bits: t.bits,
    }
}

/// The power chip as CBUS devices 1 and 2, plus the current gauge at its device where the board fits one.
pub(crate) struct UemOnCbus<'a> {
    /// The chip.
    pub uem: &'a mut Uem,
    /// Its peers.
    pub ports: UemPeers<'a>,
    /// The current gauge on the same lines.
    pub gauge: Option<&'a mut Zocus>,
}

impl UemOnCbus<'_> {
    /// The gauge, if `device` is its.
    fn gauge_at(&mut self, device: u8) -> Option<&mut Zocus> {
        self.gauge.as_deref_mut().filter(|z| z.device() == device)
    }
}

impl CbusTarget for UemOnCbus<'_> {
    fn attached(&self, device: u8) -> bool {
        self.uem.answers(device) || self.gauge.as_deref().is_some_and(|z| z.device() == device)
    }
    fn read<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer) -> u32 {
        // the battery's current at the moment of the read
        let ma = self
            .ports
            .pack
            .out_ma(crate::battery::switch(self.uem.charge_switch(cx.now)));
        if let Some(z) = self.gauge_at(t.device) {
            return u32::from(z.read(t.reg, ma));
        }
        self.uem.cbus_read(cx, sink, &mut self.ports, &transfer(t))
    }
    fn write<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer, value: u32) {
        if let Some(z) = self.gauge_at(t.device) {
            z.write(t.reg, value as u16);
            return;
        }
        self.uem.cbus_write(cx, sink, &mut self.ports, &transfer(t), value);
    }
}

/// The FM tuner on the PDA GPIO pins; its lines are numbered across both banks (bank × 32 + line).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TunerPins {
    /// The part.
    pub tuner: Tea5767,
    /// W/R's line.
    pub wr: u32,
    /// CLOCK's line.
    pub clk: u32,
    /// DATA's line.
    pub data: u32,
    /// The bus enable's line.
    pub enable: u32,
}

/// A GPIO line's level as the chip leaves it: the latch for an output, 0 for an undriven input (as `DATAIN` reads).
pub(crate) fn left(banks: &[Gpio; 2], line: u32) -> bool {
    banks
        .get((line / gpio::LINES) as usize)
        .and_then(|g| g.driven(line))
        .unwrap_or(false)
}

/// After a write to either GPIO bank, tells the tuner its lines and enable, and drives DATA back with its answer
/// (`Tea5767::sense`).
pub(crate) fn after_gpio(tuner: Option<&mut TunerPins>, banks: &mut [Gpio; 2], fx: &mut Effects) {
    let Some(t) = tuner else { return };
    let now = Lines {
        wr: left(banks, t.wr),
        clk: left(banks, t.clk),
        data: left(banks, t.data),
    };
    let drive = t.tuner.sense(now, left(banks, t.enable), fx);
    if let Some(g) = banks.get_mut((t.data / gpio::LINES) as usize) {
        g.drive(t.data, drive);
    }
}

/// The IrDA transceiver on its GENIO shutdown line.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct IrPins {
    /// The part.
    pub part: Cim50m5a,
    /// The shutdown's GENIO line.
    pub sd: u32,
}

impl IrPins {
    /// Powers the controller's infrared as the shutdown line stands in `pup`'s latch.
    pub(crate) fn apply(&self, pup: &Pup, accif: &mut Accif) {
        accif.ir_power(self.part.powered(pup.out(self.sd)));
    }
}

/// The panel on the display port (its controller per the board's fitted maker): the controller, the 8080 transport,
/// its reset on a GENIO line and its tearing line on a GPIO line \[C: the schematics' 'LCD Reset' on GENIO4, 'LCDTear'
/// on GPIO21\]. Being off the die, it is reset only by its own reset line.
#[derive(Clone, Debug)]
pub struct PanelOnDif {
    /// The controller.
    pub lcd: Lcd,
    /// The 8080 transport.
    pub bus: Parallel8080,
    /// The reset's GENIO line.
    pub reset: u32,
    /// The tearing GPIO line, numbered across both banks.
    pub tearing: u32,
}

impl PanelOnDif {
    /// Drives the controller's tearing level into its GPIO bank.
    pub(crate) fn drive_tearing(&self, banks: &mut [Gpio; 2]) {
        if let Some(g) = banks.get_mut((self.tearing / gpio::LINES) as usize) {
            g.drive(self.tearing, Some(self.lcd.tearing()));
        }
    }
}

/// The display port's panel: FIFO writes cross the transport to the controller, FIFO reads return its next byte.
pub(crate) struct PanelPort<'a>(pub Option<&'a mut PanelOnDif>);

impl DifPorts for PanelPort<'_> {
    fn on_word(&mut self, init1: u32, word: u32, _: &mut Effects) {
        if let Some(p) = self.0.as_deref_mut() {
            p.bus.write_word(&mut p.lcd, init1, word);
        }
    }
    fn read_word(&mut self, _: u32, fx: &Effects) -> Option<u32> {
        let p = self.0.as_deref_mut()?;
        Some(p.bus.read_word(&mut p.lcd, fx))
    }
}

/// The board on PUP's GENIO lines: the IrDA shutdown, which powers the controller's infrared, the panel's reset, and
/// the camera's bus and shutdown.
pub(crate) struct Genio<'a> {
    /// The controller.
    pub accif: &'a mut Accif,
    /// The transceiver, where the board fits one.
    pub ir: Option<IrPins>,
    /// The panel, where the board fits one.
    pub panel: Option<&'a mut PanelOnDif>,
    /// The loop tests' wiring, where the board has its nets.
    pub stwire: Option<&'a mut ngfxe_ip_upp::stwire::StWire>,
    /// The power chip, whose registers the loops' enables read.
    pub uem: &'a Uem,
    /// The radio: the RF die's reset and the amplifier's mode line (`crate::radio`).
    pub radio: &'a mut crate::radio::Radio,
    /// The camera's sensor, where the board fits one (`crate::camera`).
    pub camera: Option<&'a mut crate::camera::CameraPins>,
    /// The Bluetooth module's pins, where the board fits one: a write moving the host's lines to it touches the node,
    /// so the module sees them at once (`crate::bluetooth`).
    pub bt: Option<crate::bluetooth::BtPins>,
    /// The Pop-Port's accessory line, where one is fitted: PUP's engine for it (`crate::accline`).
    pub accline: Option<&'a mut crate::accline::AccLineFit>,
}

/// The power chip's registers for the loops' enables (`stwire::UemPort`): its own file and a UEMEK's second device.
#[derive(Copy, Clone)]
pub(crate) struct UemRegs<'a>(pub &'a Uem);

impl ngfxe_ip_upp::stwire::UemPort for UemRegs<'_> {
    fn reg(&self, reg: u32) -> u16 {
        self.0.reg.get(reg as usize).copied().unwrap_or(0)
    }
    fn reg_at(&self, device: u8, reg: u32) -> u16 {
        self.0.device_reg(device, reg)
    }
}

impl PupPorts for Genio<'_> {
    fn on_pin(&mut self, pin: u32, level: bool, fx: &mut Effects) {
        if let Some(bt) = self.bt
            && (pin == bt.reset || pin == bt.wake || pin == bt.rts)
        {
            fx.touch();
        }
        if let Some(ir) = self.ir
            && pin == ir.sd
        {
            self.accif.ir_power(ir.part.powered(level));
        }
        if let Some(p) = self.panel.as_deref_mut()
            && pin == p.reset
        {
            p.lcd.reset_pin(level);
        }
        self.radio.genio(pin, level);
    }
    fn on_pin_wiring(&mut self, _: u32, _: bool, _: &mut Pup, _: &mut Effects) {}
    fn rd_filter(&mut self, off: u32, v: u16, pup: &Pup) -> Option<u16> {
        let uem = UemRegs(self.uem);
        self.stwire.as_deref_mut().map(|w| w.read_filter(off, v, pup, &uem))
    }
    fn after_write(&mut self, pup: &mut Pup, fx: &mut Effects) {
        if let Some(c) = self.camera.as_deref_mut() {
            c.follow(pup, fx);
        }
    }
    fn accline(&mut self) -> Option<&mut dyn AccLinePort> {
        self.accline.as_deref_mut().map(|a| a as &mut dyn AccLinePort)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The transceiver's shutdown on GENIO23: high powers the controller's infrared down, low up; another line moves
    /// nothing.
    #[test]
    fn the_shutdown_line_powers_the_infrared() {
        let mut accif = Accif::new(&crate::wiring::accif(crate::TIME_BASE.step_hz()));
        let ir = IrPins {
            part: Cim50m5a::SD_HIGH,
            sd: 23,
        };
        let mut fx = Effects::default();
        let uem = Uem::new(ngfxe_pmic_uem::Backend::Uemek, crate::TIME_BASE.step_hz()).unwrap();
        let mut radio = crate::radio::Radio::new(None, None, None, None);
        let mut g = Genio {
            accif: &mut accif,
            ir: Some(ir),
            panel: None,
            stwire: None,
            uem: &uem,
            radio: &mut radio,
            camera: None,
            bt: None,
            accline: None,
        };
        g.on_pin(23, true, &mut fx);
        assert!(!g.accif.ir.powered);
        g.on_pin(22, false, &mut fx);
        assert!(!g.accif.ir.powered);
        g.on_pin(23, false, &mut fx);
        assert!(g.accif.ir.powered);
        // as the latch stands at the build
        let pup = Pup::new();
        g.accif.ir_power(false);
        ir.apply(&pup, g.accif);
        assert!(g.accif.ir.powered);
    }

    /// The tuner's lines span both banks (W/R, CLOCK and DATA in bank 0, the enable in bank 1); an undriven input
    /// reads 0, and the chip's DATA is driven back into its bank.
    #[test]
    fn the_tuner_senses_both_banks() {
        let cfg = ngfxe_part_wireless::TunerConfig {
            write_level: true,
            enable_level: true,
            status: [0, 0],
            air: |reg, st| [0x80 | (reg[0] & 0x3F), reg[1], st[0], st[1], 0],
        };
        let mut t = TunerPins {
            tuner: Tea5767::new(&cfg, Lines::default(), false),
            wr: 22,
            clk: 24,
            data: 25,
            enable: 40,
        };
        let mut banks = [Gpio::new(0), Gpio::new(1)];
        let mut fx = Effects::default();
        // W/R, CLOCK outputs; DATA an input; the enable an output, all latches low
        banks[0].dir = !((1 << 22) | (1 << 24));
        banks[1].dir = !(1 << 8);
        after_gpio(Some(&mut t), &mut banks, &mut fx);
        assert!(!t.tuner.enabled());
        // the enable up (bank 1): W/R low, so the chip answers its read frame on DATA, driven into bank 0
        banks[1].out |= 1 << 8;
        after_gpio(Some(&mut t), &mut banks, &mut fx);
        assert!(t.tuner.enabled());
        assert_eq!(banks[0].driven(25), None);
        assert!(banks[0].level(25), "the read frame's first bit, the ready flag");
        // the enable down: DATA released, reading 0
        banks[1].out &= !(1 << 8);
        after_gpio(Some(&mut t), &mut banks, &mut fx);
        assert!(!banks[0].level(25));
    }
}
