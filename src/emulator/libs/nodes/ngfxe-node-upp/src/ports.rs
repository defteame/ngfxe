// SPDX-License-Identifier: MPL-2.0

//! The port adapters (`docs/architecture/machine.md#ports`): each calling model defines the port it needs, and the node
//! wraps the concrete peer in a thin type that implements it, one call each, at its call point.

use core::fmt;
use core::marker::PhantomData;

use ngfxe_bts::Network;
use ngfxe_dsp::{
    Arrivals, DspPorts, MailboxModel, McuPeek, MdiPort, MicPort, SccRead, SleepPort, Tone, VoicePort, Wiring,
};
use ngfxe_emu_bus::{StoresExcept, View};
use ngfxe_emu_core::pins::three_wire::{Lines, Role};
use ngfxe_emu_core::{AccessCtx, Ctx, EffectSink, Effects, StoreId};
use ngfxe_emu_instruments::probe::Probe;
use ngfxe_ip_upp::accif::Accif;
use ngfxe_ip_upp::ctsi::{AckPort, CC1_SIM_CLOCK, Ctsi, RegEventPort, SimClockPort};
use ngfxe_ip_upp::mdi::MdiWin;
use ngfxe_ip_upp::pup::accline::AccLinePort;
use ngfxe_ip_upp::pup::{Pup, PupPorts};
use ngfxe_ip_upp::simif::{SimContacts, Simif, SimifCx};
use ngfxe_ip_upp::stwire::{StWire, UemPort};
use ngfxe_ip_upp::uif::cbus::{CbusTarget, CbusTransfer};
use ngfxe_ip_upp::uif::{CameraPort, PanelLink, Uif};
use ngfxe_mdi::{MdiResult, Ring};
use ngfxe_part_audio::{Audio, Mic, SourceId};
use ngfxe_part_camera::CamHwa;
use ngfxe_part_display::Lcd;
use ngfxe_part_input::{Cover, Pins};
use ngfxe_part_wireless::{Tea5767, TunerConfig, air, tea5757::Tea5757};

use crate::accline::{AccLineFit, Vout};
use crate::board::{FmFacts, FmModel};
use crate::headset::HeadsetAmp;
use ngfxe_part_power::{Battery, BatteryWire, Zocus};
use ngfxe_part_sim::{MiniSim, SimCard};
use ngfxe_pmic_uem::{ChargeSwitch, Transfer, Uem, UemPorts};

use crate::outputs::Outputs;
use crate::slot::DspSlot;

/// The SIM card the board fits (the built-in test card behind the T=0 engine).
pub type Card = SimCard<MiniSim>;

/// An acknowledge of CTSI group 2 bit 2 (interrupt `0x40D`) clears the UIF's keypad edge latches (ESIM's coupling)
/// \[S\].
pub struct KbdAck<'a>(pub &'a mut Uif);

impl AckPort for KbdAck<'_> {
    fn ack(&mut self, group: u32, bits: u16) {
        if group == 2 && bits & 0x0004 != 0 {
            self.0.kbd_ack();
        }
    }
}

/// The SIM UART's clock follows the CTSI's SFS and CC1 bit 9, inside the write's bracket.
pub struct SimClock<'a> {
    /// The UART.
    pub simif: &'a mut Simif,
    /// The card, when fitted.
    pub card: Option<&'a mut Card>,
}

impl SimClockPort for SimClock<'_> {
    fn sim_clock(&mut self, fx: &mut Effects, now: u64, sfs: u16, cc1: u16) {
        let mut c = SimifCx { fx, sched: None, now };
        let mut k = self.card.as_deref_mut().map(Contacts);
        self.simif.clock(&mut c, sfs, cc1 & CC1_SIM_CLOCK != 0, k.as_mut());
    }
}

/// The DSP's registered event: it only latches, in whatever the slot holds.
pub struct DspEvent<'a>(pub &'a mut DspSlot);

impl RegEventPort for DspEvent<'_> {
    fn regevent(&mut self, ret: u32) {
        MailboxModel::regevent(self.0, ret);
    }
}

/// The LCD on the UIF's 9-bit link.
pub struct Panel<'a>(pub &'a mut Lcd);

impl PanelLink for Panel<'_> {
    fn write(&mut self, dc_data: bool, byte: u8, _: &mut Effects) {
        self.0.write(dc_data, byte);
    }
    fn read(&mut self, fx: &mut Effects) -> Option<u8> {
        let (ok, b) = self.0.read(fx);
        ok.then_some(b)
    }
    fn peek(&self) -> Option<u8> {
        let (ok, b) = self.0.peek();
        ok.then_some(b)
    }
}

/// The camera accelerator on the UIF's camera port.
pub struct Camera<'a>(pub &'a mut CamHwa);

impl CameraPort for Camera<'_> {
    fn command(&mut self, now: u64, byte: u8) {
        self.0.command(now, byte);
    }
    fn xfer_start(&mut self, now: u64) {
        self.0.xfer_start(now);
    }
    fn xfer_abort(&mut self, now: u64) {
        self.0.xfer_abort(now);
    }
    fn tx(&mut self, now: u64) -> Option<(u8, bool)> {
        self.0.tx(now)
    }
    fn attention(&mut self, now: u64) -> bool {
        self.0.attention(now)
    }
    fn attention_due(&self) -> u64 {
        self.0.attention_due()
    }
    fn tx_due(&self) -> u64 {
        self.0.tx_due()
    }
}

/// The SIM card's contacts.
pub struct Contacts<'a>(pub &'a mut Card);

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

/// The board's GenIO lines for its parts, each `None` when the part is not fitted.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Wires {
    /// The panel's reset line.
    pub lcd_reset: Option<u32>,
    /// The camera's CE.
    pub cam_ce: Option<u32>,
    /// The IrDA transceiver's SD line and whether SD = 1 shuts it down.
    pub ir_sd: Option<(u32, bool)>,
    /// The functional cover's contacts.
    pub cover: Option<CoverPins>,
}

/// The GenIO numbers of a functional cover's contacts (the board's connector `cover`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CoverPins {
    /// SCL.
    pub scl: u8,
    /// SDA.
    pub sda: u8,
    /// FCINT, the interrupt.
    pub int: u8,
    /// VOUT, the supply switch.
    pub vout: u8,
}

impl CoverPins {
    /// The four as the PUP numbers its pins.
    #[must_use]
    pub const fn pins(self) -> (u32, u32, u32, u32) {
        (self.scl as u32, self.sda as u32, self.int as u32, self.vout as u32)
    }
}

/// Updates the cover's lines after the phone's drive changed or the cover was fitted: reads each pin's drive off the
/// PUP ([`Pup::driven`]) and drives the cover's levels back (FCINT through [`Pup::drive`], which raises its GenIO
/// interrupt line on a change).
pub fn cover_lines(c: &mut Cover, p: CoverPins, pup: &mut Pup, now: u64, fx: &mut Effects) {
    let (scl, sda, int, vout) = p.pins();
    let l = c.lines(
        Pins {
            scl: pup.driven(scl),
            sda: pup.driven(sda),
            fcint: pup.driven(int),
            vout: pup.driven(vout) == Some(true),
        },
        now,
    );
    pup.set_input(scl, true, l.scl);
    pup.set_input(sda, true, l.sda);
    pup.drive(int, l.fcint, fx);
}

/// The FM tuner on the board's GenIO pins.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TunerPins {
    /// The part.
    pub(crate) tuner: FmTuner,
    /// W/R's GenIO pin.
    pub wr: u32,
    /// CLOCK's.
    pub clk: u32,
    /// DATA's.
    pub data: u32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum FmTuner {
    Tea5757 { tuner: Tea5757, status: u32 },
    Tea5767(Tea5767),
}

impl TunerPins {
    /// The tuner of `f` on `pup`'s pins, its registers cleared and DATA driven into `pup`.
    #[must_use]
    pub(crate) fn new(f: FmFacts, pup: &mut Pup) -> TunerPins {
        let (wr, clk, data) = (u32::from(f.wr), u32::from(f.clk), u32::from(f.data));
        let lines = Lines {
            wr: pup.out(wr),
            clk: pup.out(clk),
            data: pup.out(data),
        };
        let tuner = match f.model {
            FmModel::Tea5757 {
                status_pin,
                reference_hz,
            } => {
                let mut tuner = Tea5757::new(reference_hz);
                tuner.observe(lines);
                FmTuner::Tea5757 {
                    tuner,
                    status: u32::from(status_pin),
                }
            }
            FmModel::Tea5767 { write_level, status } => {
                let cfg = TunerConfig {
                    write_level,
                    enable_level: true,
                    status,
                    air: air::read_frame,
                };
                FmTuner::Tea5767(Tea5767::new(&cfg, lines, cfg.enable_level))
            }
        };
        let t = TunerPins { tuner, wr, clk, data };
        t.drive(pup);
        t
    }

    /// The PUP's second pin observer: GenIO `pin`'s latch moved. A move of one of the tuner's pins is an edge on its
    /// bus (the PUP reports a write's pins in ascending order: W/R, CLOCK, DATA on these boards); other pins are
    /// ignored.
    pub(crate) fn pin(&mut self, pin: u32, pup: &mut Pup, fx: &mut Effects) {
        let role = if pin == self.wr {
            Role::WriteRead
        } else if pin == self.clk {
            Role::Clock
        } else if pin == self.data {
            Role::Data
        } else {
            return;
        };
        let lines = Lines {
            wr: pup.out(self.wr),
            clk: pup.out(self.clk),
            data: pup.out(self.data),
        };
        match &mut self.tuner {
            FmTuner::Tea5757 { tuner, .. } => tuner.observe(lines),
            FmTuner::Tea5767(tuner) => tuner.edge(role, lines, fx),
        };
        self.drive(pup);
    }

    /// DATA into the PUP: driven while the chip answers a read frame, released in a write frame, at the level of the
    /// bit the decoder holds.
    fn drive(&self, pup: &mut Pup) {
        match &self.tuner {
            FmTuner::Tea5757 { tuner, status } => {
                let data = tuner.data();
                pup.set_input(self.data, data.is_some(), data.unwrap_or(false));
                pup.set_input(*status, true, tuner.mo_st());
            }
            FmTuner::Tea5767(tuner) => pup.set_input(self.data, tuner.drive().is_some(), tuner.bus.out),
        }
    }

    /// The programme index of the currently audible station.
    pub(crate) fn playing(&self) -> Option<usize> {
        match &self.tuner {
            FmTuner::Tea5757 { tuner, .. } => tuner.playing(),
            FmTuner::Tea5767(tuner) => air::playing_at(tuner.registers()),
        }
    }

    /// Whether the receiver has station `i` in both channels ([`air::in_stereo`]). The TEA5757's left and right leave on
    /// no board that has the accessory line.
    pub(crate) fn in_stereo(&self, i: usize) -> bool {
        match &self.tuner {
            FmTuner::Tea5757 { .. } => false,
            FmTuner::Tea5767(tuner) => air::in_stereo(tuner.registers(), i),
        }
    }

    /// The tuner's `fm3wire:` report line: frames, registers and, tuned to a station, which one and whether it plays.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub(crate) fn report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let station = match &self.tuner {
            FmTuner::Tea5757 { tuner, .. } => {
                let (reg, writes, reads) = tuner.report();
                write!(
                    f,
                    "fm3wire: TEA5757 write-frames={writes} read-frames={reads} reg={reg:07X}"
                )?;
                tuner.station().map(|(_, station)| station)
            }
            FmTuner::Tea5767(tuner) => {
                let b = &tuner.bus;
                let r = tuner.registers();
                write!(
                    f,
                    "fm3wire: write-frames={} short={} read-frames={} reg={:02X} {:02X} {:02X} {:02X} {:02X}",
                    b.n_write_frames, b.n_short_frames, b.n_read_frames, r[0], r[1], r[2], r[3], r[4]
                )?;
                air::station_at(r, air::pll(r))
            }
        };
        if let Some(st) = station {
            write!(
                f,
                " on the air: {}.{} MHz, level {}{}",
                st.khz / 1000,
                st.khz % 1000 / 100,
                st.level,
                if self.playing().is_some() { "" } else { ", muted" }
            )?;
        }
        writeln!(f)
    }
}

/// The PUP's peers: the GenIO observer (panel reset, camera CE, IrDA SD, lights on pins), the FM tuner (the second
/// observer) and the self-test wiring's read filter.
pub struct PupPeers<'a> {
    /// The FM tuner, when fitted.
    pub tuner: Option<&'a mut TunerPins>,
    /// The self-test wiring, when fitted.
    pub stwire: Option<&'a mut StWire>,
    /// The UEM's registers, for the wiring's loops.
    pub uem: UemRegs<'a>,
    /// The panel.
    pub lcd: Option<&'a mut Lcd>,
    /// The camera.
    pub cam: Option<&'a mut CamHwa>,
    /// The accessory interface (the transceiver's power).
    pub accif: &'a mut Accif,
    /// The board's GenIO lines.
    pub wires: Wires,
    /// LLE mode's RF front end (`crate::lle::rf`).
    pub rf: Option<&'a mut crate::lle::rf::LleRf>,
    /// The outputs binding: the board's lights on GenIO pins.
    pub outputs: &'a mut Outputs,
    /// The access's time, in node ticks.
    pub now: u64,
    /// The functional cover, when fitted ([`Wires::cover`]).
    pub cover: Option<&'a mut Cover>,
    /// The identified accessory at the Pop-Port, when fitted.
    pub accline: Option<&'a mut AccLineFit>,
    /// The headset's amplifier, when fitted.
    pub amp: Option<&'a mut HeadsetAmp>,
}

impl PupPorts for PupPeers<'_> {
    fn on_pin(&mut self, pin: u32, level: bool, _: &mut Effects) {
        if let Some(r) = self.rf.as_deref_mut() {
            r.genio(pin, level);
        }
        if let Some(l) = self.lcd.as_deref_mut()
            && self.wires.lcd_reset == Some(pin)
        {
            l.reset_pin(level);
        }
        if let Some(c) = self.cam.as_deref_mut()
            && self.wires.cam_ce == Some(pin)
        {
            c.ce(level);
        }
        if let Some((sd, high)) = self.wires.ir_sd
            && sd == pin
        {
            self.accif.ir_power(level != high);
        }
        self.outputs.on_pin(pin, level, self.uem.0, self.now);
    }
    fn on_pin_wiring(&mut self, pin: u32, _: bool, pup: &mut Pup, fx: &mut Effects) {
        if let Some(t) = self.tuner.as_deref_mut() {
            t.pin(pin, pup, fx);
        }
        if let Some(a) = self.amp.as_deref_mut() {
            a.pin(pin, pup);
        }
    }
    fn rd_filter(&mut self, off: u32, v: u16, pup: &Pup) -> Option<u16> {
        let uem = self.uem;
        self.stwire.as_deref_mut().map(|w| w.read_filter(off, v, pup, &uem))
    }
    fn after_write(&mut self, pup: &mut Pup, fx: &mut Effects) {
        if let (Some(c), Some(p)) = (self.cover.as_deref_mut(), self.wires.cover) {
            cover_lines(c, p, pup, self.now, fx);
        }
        // the accessory's supply where a GenIO pin switches it: on while driven high
        if let Some(a) = self.accline.as_deref_mut()
            && let Vout::Pin(pin) = a.vout()
        {
            a.supply(pup.driven(u32::from(pin)) == Some(true), self.now);
        }
    }
    fn accline(&mut self) -> Option<&mut dyn AccLinePort> {
        self.accline.as_deref_mut().map(|a| a as &mut dyn AccLinePort)
    }
}

/// The UEM's registers, a UEMEK's second device's included, as the self-test wiring's loops read them
/// (`stwire::UemPort`).
#[derive(Copy, Clone)]
pub struct UemRegs<'a>(pub &'a Uem);

impl UemPort for UemRegs<'_> {
    fn reg(&self, reg: u32) -> u16 {
        self.0.reg.get(reg as usize).copied().unwrap_or(0)
    }
    fn reg_at(&self, device: u8, reg: u32) -> u16 {
        self.0.device_reg(device, reg)
    }
}

/// The UEM's peers behind its ports.
pub struct UemPeers<'a> {
    /// The cell, with `--battery`.
    pub cell: Option<&'a mut Battery>,
    /// How the cell is wired.
    pub wire: &'a BatteryWire,
    /// The SIM UART.
    pub simif: &'a mut Simif,
    /// The card, when fitted.
    pub card: Option<&'a mut Card>,
    /// The outputs binding and the mixer it drives.
    pub outputs: Option<(&'a mut Outputs, &'a mut Audio)>,
    /// The probes, for `--uem-log`; `None` outside the CBUS retirement. The UEM's observer sees the context read-only,
    /// so a line waits in the probe until the outputs' signal or the retirement's end, which keeps the lines in order.
    pub probe: Option<&'a mut Probe>,
    /// The identified accessory at the Pop-Port, when fitted: its line's reading, and its supply where the UEMEK
    /// switches it.
    pub accline: Option<&'a mut AccLineFit>,
}

/// The UEM's peers out of the node's devices `$d` (a `Devs`), with the probes `$probe` (`Some` for the CBUS
/// retirement's `--uem-log`, `None` elsewhere). A macro, not a method of `Devs`: the CBUS retirement borrows the CTSI
/// and the UIF beside the peers, which a `&mut self` method would hold.
macro_rules! uem_peers {
    ($d:expr, $probe:expr) => {
        $crate::ports::UemPeers {
            cell: $d.battery.as_mut(),
            wire: &$d.bwire,
            simif: &mut $d.simif,
            card: $d.card.as_deref_mut(),
            outputs: Some((&mut $d.outputs, &mut *$d.audio)),
            probe: $probe,
            accline: $d.accline.as_deref_mut(),
        }
    };
}
pub(crate) use uem_peers;

/// The UEM's charge switch as the battery wire takes it.
pub(crate) const fn switch(c: ChargeSwitch) -> ngfxe_part_power::ChargeSwitch {
    ngfxe_part_power::ChargeSwitch {
        closed: c.closed,
        avg_q8: c.avg_q8,
        powered_on: c.powered_on,
    }
}

impl UemPorts for UemPeers<'_> {
    fn adc_input(&mut self, cx: &Ctx, channel: u8, stored: u16, charge: ChargeSwitch) -> u16 {
        let stored = match self.accline.as_deref() {
            Some(a) => a.adc(channel, stored, cx.now),
            None => stored,
        };
        match self.cell.as_deref_mut() {
            Some(cell) => self.wire.adc(
                cell,
                cx.now,
                channel,
                ngfxe_pmic_uem::ADC_CH_VBAT,
                stored,
                switch(charge),
            ),
            None => stored,
        }
    }
    fn charge_note(&mut self, cx: &Ctx, charge: ChargeSwitch) {
        if let Some(cell) = self.cell.as_deref_mut() {
            self.wire.on_charge(cell, cx.now, switch(charge));
        }
    }
    fn sim_supply(&mut self, cx: &mut Ctx, sugr: u16, cbcreg: u16) {
        let mut k = self.card.as_deref_mut().map(Contacts);
        self.simif.supply(cx, sugr, cbcreg, k.as_mut());
    }
    fn output(&mut self, cx: &mut Ctx, uem: &Uem, _reg: u8) {
        if let Some(p) = self.probe.as_deref_mut() {
            p.flush(&mut cx.fx);
        }
        if let Some((o, audio)) = self.outputs.as_mut() {
            o.on_uem(uem, cx.now, cx.steps, Some(&mut **audio), &mut cx.fx);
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
        // the accessory's supply where the UEMEK's output switches it
        if write
            && usize::from(reg) == ngfxe_pmic_uem::uemek::VOUT_REG
            && let Some(a) = self.accline.as_deref_mut()
            && a.vout() == Vout::Uemek
        {
            a.supply(value & u32::from(ngfxe_pmic_uem::uemek::VOUT_BIT) != 0, cx.now);
        }
    }
}

/// The UEM as CBUS device 1 and a UEMEK's second device as device 2, and a compass's converter at its own device where
/// the board fits one (the 5140's MagIC at device 7), which answers before the UEM; so does a current gauge at its own
/// (the 9500's, at device 4).
pub struct UemOnCbus<'a> {
    /// The UEM.
    pub uem: &'a mut Uem,
    /// Its peers.
    pub ports: UemPeers<'a>,
    /// The compass's converter, where the board fits one.
    pub magic: Option<&'a mut ngfxe_part_sensor::Magic>,
    /// The current gauge, where the board fits one.
    pub gauge: Option<&'a mut Zocus>,
}

const fn transfer(t: &CbusTransfer) -> Transfer {
    Transfer {
        origin: t.origin,
        device: t.device,
        reg: t.reg,
        bits: t.bits,
    }
}

impl UemOnCbus<'_> {
    /// The compass's converter, where it answers at `device`.
    fn magic_at(&mut self, device: u8) -> Option<&mut ngfxe_part_sensor::Magic> {
        self.magic.as_deref_mut().filter(|m| m.device() == device)
    }

    /// The current gauge, where it answers at `device`.
    fn gauge_at(&mut self, device: u8) -> Option<&mut Zocus> {
        self.gauge.as_deref_mut().filter(|z| z.device() == device)
    }
}

impl CbusTarget for UemOnCbus<'_> {
    fn attached(&self, device: u8) -> bool {
        self.magic.as_deref().is_some_and(|m| m.device() == device)
            || self.gauge.as_deref().is_some_and(|z| z.device() == device)
            || self.uem.answers(device)
    }
    fn read<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer) -> u32 {
        if let Some(m) = self.magic_at(t.device) {
            return u32::from(m.read(t.reg));
        }
        if let Some(z) = self.gauge_at(t.device) {
            // the node gives the gauge no current: 0 mA
            return u32::from(z.read(t.reg, 0));
        }
        self.uem.cbus_read(cx, sink, &mut self.ports, &transfer(t))
    }
    fn write<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer, value: u32) {
        let now = cx.now;
        if let Some(m) = self.magic_at(t.device) {
            m.write(t.reg, value as u16, now);
            return;
        }
        if let Some(z) = self.gauge_at(t.device) {
            z.write(t.reg, value as u16);
            return;
        }
        self.uem.cbus_write(cx, sink, &mut self.ports, &transfer(t), value);
    }
}

// --- the DSP's ports (ngfxe_dsp) ---------------------------------------------------------------------------------

/// The node's concrete DSP port types, monomorphic (`ngfxe_dsp::Wiring`).
pub struct UppWiring<'a>(PhantomData<&'a ()>);

impl<'a> Wiring for UppWiring<'a> {
    type Mdi = MdiRam<'a>;
    type Sleep = CtsiSleep<'a>;
    type Air = dyn Network;
    type Voices = Voices<'a>;
    type Peek = ViewPeek<'a>;
    type Mic = MicIn<'a>;
}

/// The mailbox: the MDI window over the API RAM store, which the HLE also reads and writes directly (the API-RAM back
/// door; the frame counter at `+0x650/+0x652`).
pub struct MdiRam<'a> {
    /// The window.
    pub win: &'a mut MdiWin,
    /// The whole `0x800`-byte API RAM store (mask `0x7FF`).
    pub ram: &'a mut [u8],
}

impl MdiPort for MdiRam<'_> {
    fn ram(&self) -> &[u8] {
        self.ram
    }
    fn ram_mut(&mut self) -> &mut [u8] {
        self.ram
    }
    fn mask(&self) -> u32 {
        self.win.window.mask
    }
    fn m2d(&self) -> Ring {
        self.win.window.m2d
    }
    fn d2m(&self) -> Ring {
        self.win.window.d2m
    }
    fn m2d_take(&mut self, fx: &mut Effects, dst: &mut [u8]) -> (MdiResult, usize) {
        self.win.m2d_take(self.ram, dst, Some(fx))
    }
    fn d2m_post(&mut self, fx: &mut Effects, msg: &[u8]) -> MdiResult {
        self.win.d2m_post(self.ram, msg, Some(fx))
    }
}

/// The CTSI's sleep controller as the DSP calls it (the sleep-port back door): the arrivals a sync found are returned,
/// not called back.
pub struct CtsiSleep<'a>(pub &'a mut Ctsi);

impl SleepPort for CtsiSleep<'_> {
    fn read_scc(&mut self, now: u64, fx: &mut Effects) -> SccRead {
        let (scc, ev) = self.0.dsp_read_scc(now, fx);
        SccRead {
            scc,
            arrivals: Arrivals {
                count: ev.count,
                ret: ev.ret,
            },
        }
    }
    fn write_ret(&mut self, now: u64, fx: &mut Effects, ret: u32) -> Arrivals {
        let ev = self.0.dsp_write_ret(now, fx, ret);
        Arrivals {
            count: ev.count,
            ret: ev.ret,
        }
    }
}

/// The mixer's voices; results are ignored.
pub struct Voices<'a>(pub &'a mut Audio);

const fn tone(t: &Tone) -> ngfxe_part_audio::Tone {
    ngfxe_part_audio::Tone {
        freq_mhz: t.freq_mhz,
        level: t.level,
        wave: t.wave,
        duty: t.duty,
    }
}

impl VoicePort for Voices<'_> {
    fn tone(&mut self, src: u32, voice: u32, at: u64, t: &Tone) {
        let _ = self.0.tone(SourceId(src), voice, at, &tone(t));
    }
    fn off(&mut self, src: u32, voice: u32, at: u64) {
        let _ = self.0.off(SourceId(src), voice, at);
    }
    fn silence(&mut self, src: u32, at: u64) {
        let _ = self.0.silence(SourceId(src), at);
    }
    fn pcm(&mut self, src: u32, at: u64, rate: u32, samples: &[i16]) {
        let _ = self.0.pcm(SourceId(src), at, rate, samples);
    }
}

/// What the microphone hears, lent at machine tick `now` (a `--mic` file is heard from its start each time).
pub struct MicIn<'a> {
    /// The microphone.
    pub mic: &'a Mic,
    /// The machine tick the port is lent at.
    pub now: u64,
}

impl MicPort for MicIn<'_> {
    fn read(&self, from: u32, pcm: &mut [i16]) {
        self.mic.read_heard(self.now, from, pcm);
    }
}

/// The DSP's peek of the MCU's view (the bank-peek back door): no counter, no device, no trace. The mailbox store is
/// lent to [`MdiRam`] in the same call, so a peek of the API RAM answers `false` (the DSP's banks are PDRAM,
/// `0x000C_0120..0x000D_0000`).
pub struct ViewPeek<'a> {
    /// The MCU's view.
    pub view: &'a View,
    /// Every store but the mailbox's.
    pub stores: StoresExcept<'a>,
}

impl McuPeek for ViewPeek<'_> {
    fn peek(&self, mcu_addr: u32, out: &mut [u8]) -> bool {
        peek(self.view, |s| self.stores.bytes(s), mcu_addr, out)
    }
}

/// A peek of `view`: `out.len()` bytes from `addr` through aliases, from the stores `bytes_of` gives; `false` at the
/// first byte with no backing. No counter, no device, no trace.
#[inline]
pub(crate) fn peek<'s>(view: &View, bytes_of: impl Fn(StoreId) -> &'s [u8], addr: u32, out: &mut [u8]) -> bool {
    for (i, o) in out.iter_mut().enumerate() {
        match peek_byte(view, &bytes_of, addr.wrapping_add(i as u32)) {
            Some(b) => *o = b,
            None => return false,
        }
    }
    true
}

/// One byte of [`peek`].
#[inline]
fn peek_byte<'s>(view: &View, bytes_of: &impl Fn(StoreId) -> &'s [u8], at: u32) -> Option<u8> {
    let ri = view.region_at(at)?;
    let r = view.region(ri)?;
    let eff = at.wrapping_add(r.alias_delta as u32);
    let t = if r.alias_delta != 0 {
        view.region(view.region_at(eff)?)?
    } else {
        r
    };
    let b = t.backing?;
    let off = b.offset.wrapping_add(eff.wrapping_sub(t.base)) as usize;
    bytes_of(b.store).get(off).copied()
}

/// What `Shadow`'s predictor is lent beside its records (the system-select latch, the bank, the microphone), for the
/// tap around agent 1's run and for DSPMIF's control writes.
pub(crate) struct ShadowLend<'a> {
    sssr: u16,
    peek: ViewPeek<'a>,
    mic: MicIn<'a>,
}

impl<'a> ShadowLend<'a> {
    /// The lend at machine tick `now`; `stores` is every store but the mailbox's.
    pub(crate) const fn new(sssr: u16, view: &'a View, stores: StoresExcept<'a>, mic: &'a Mic, now: u64) -> Self {
        ShadowLend {
            sssr,
            peek: ViewPeek { view, stores },
            mic: MicIn { mic, now },
        }
    }

    /// The reads, as the predictor takes them.
    pub(crate) const fn reads(&self) -> ngfxe_dsp_hle_mdi::predict::Reads<'_, ViewPeek<'a>, MicIn<'a>> {
        ngfxe_dsp_hle_mdi::predict::Reads {
            sssr: self.sssr,
            mcu_peek: Some(&self.peek),
            mic: Some(&self.mic),
        }
    }
}

/// The DSPMIF write hook (the DSPMIF-hook back door): the DSP sees CTRL1..CTRL3 writes inside the MCU's access, before
/// its drain, with its ports lent. Not the bank peek: the hook never reads a bank, and the view is the bus's during the
/// access.
pub struct DspHook<'a> {
    /// The DSP slot.
    pub dsp: &'a mut DspSlot,
    /// The mailbox window.
    pub mdi: &'a mut MdiWin,
    /// The API RAM.
    pub ram: &'a mut [u8],
    /// The CTSI (the SSSR latch, the sleep controller).
    pub ctsi: &'a mut Ctsi,
    /// The network, when its cell is on the air.
    pub air: Option<&'a mut dyn Network>,
    /// The mixer.
    pub audio: &'a mut Audio,
    /// The microphone.
    pub mic: &'a Mic,
}

impl ngfxe_ip_upp::dspmif::DspMifHook for DspHook<'_> {
    fn dspmif_write(&mut self, off: u32, val: u32, _size: u8, now: u64, fx: &mut Effects) {
        let sys = self.ctsi.sssr;
        let mut mdi = MdiRam {
            win: self.mdi,
            ram: self.ram,
        };
        let mut sleep = CtsiSleep(self.ctsi);
        let mut voices = Voices(self.audio);
        let mic = MicIn { mic: self.mic, now };
        let mut p = DspPorts::<UppWiring<'_>> {
            mdi: &mut mdi,
            sys_select: Some(sys),
            sleep: Some(&mut sleep),
            air: self.air.as_deref_mut(),
            voices: Some(&mut voices),
            mcu_peek: None,
            mic: Some(&mic),
            fx,
        };
        let _ = MailboxModel::dspmif_write(self.dsp, off, val, now, &mut p);
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;

    use ngfxe_part_wireless::tea5767::PRESENCE;

    use super::*;

    /// The 6220's tuner: GenIO 8, 11 and 12, written at W/R high, its read frame's status bytes off the air zero.
    const FM: FmFacts = FmFacts {
        wr: 8,
        clk: 11,
        data: 12,
        model: FmModel::Tea5767 {
            write_level: true,
            status: [0, 0],
        },
    };

    /// Moves GenIO `pin`'s latch to `level` and tells the tuner, as the PUP tells its second pin observer.
    fn set(t: &mut TunerPins, pup: &mut Pup, pin: u32, level: bool, fx: &mut Effects) {
        let (bank, bit) = ((pin / 16) as usize, pin % 16);
        let now = (pup.out[bank] & !(1 << bit)) | (u16::from(level) << bit);
        if now != pup.out[bank] {
            pup.out[bank] = now;
            t.pin(pin, pup, fx);
        }
    }

    /// The tuner on the GenIO pins answers a read frame at once, takes the presence test's five bytes in a write frame,
    /// reads the PLL word back, ignores other pins and reports its frames and registers.
    #[test]
    fn the_tuner_answers_on_its_genio_pins() {
        let mut pup = Pup::new();
        let mut fx = Effects::default();
        let mut t = TunerPins::new(FM, &mut pup);
        assert_eq!(
            pup.in_mask[0] & (1 << 12),
            1 << 12,
            "DATA driven: the read frame at the build"
        );
        assert!(pup.level(12), "its first bit, the ready flag");
        set(&mut t, &mut pup, 8, true, &mut fx);
        assert_eq!(pup.in_mask[0] & (1 << 12), 0, "a write frame: DATA let go");
        for byte in PRESENCE {
            for k in (0..8).rev() {
                set(&mut t, &mut pup, 12, (byte >> k) & 1 != 0, &mut fx);
                set(&mut t, &mut pup, 11, true, &mut fx);
                set(&mut t, &mut pup, 11, false, &mut fx);
            }
        }
        set(&mut t, &mut pup, 12, false, &mut fx);
        set(&mut t, &mut pup, 8, false, &mut fx);
        let FmTuner::Tea5767(tuner) = &t.tuner else {
            panic!("wrong tuner")
        };
        assert_eq!(tuner.registers(), &PRESENCE);
        let mut read = [0u8; 5];
        for k in 0..40 {
            read[k / 8] = (read[k / 8] << 1) | u8::from(pup.level(12));
            set(&mut t, &mut pup, 11, true, &mut fx);
            set(&mut t, &mut pup, 11, false, &mut fx);
        }
        assert_eq!(read, air::read_frame(&PRESENCE, [0, 0]));
        assert_eq!((read[0] & 0x3F, read[1]), (0x3A, 0xAA), "the PLL word back");
        let before = t.clone();
        set(&mut t, &mut pup, 9, true, &mut fx);
        assert_eq!(t, before, "another pin");
        let mut s = String::new();
        t.report(&mut s).unwrap();
        assert_eq!(s, "fm3wire: write-frames=1 short=0 read-frames=1 reg=3A AA 60 10 00\n");
    }

    /// The TEA5757's line names the station its word tunes, and says so when the write line mutes it.
    #[test]
    fn the_report_names_the_station_on_the_air() {
        let fm = FmFacts {
            model: FmModel::Tea5757 {
                status_pin: 13,
                reference_hz: core::num::NonZeroU32::new(75_000).unwrap(),
            },
            ..FM
        };
        let mut pup = Pup::new();
        let mut fx = Effects::default();
        let mut t = TunerPins::new(fm, &mut pup);
        set(&mut t, &mut pup, 8, true, &mut fx);
        // 87.5 MHz and the 10.7 MHz intermediate frequency, in steps of a sixth of the reference
        for k in (0..25).rev() {
            set(&mut t, &mut pup, 12, (7_856 >> k) & 1 != 0, &mut fx);
            set(&mut t, &mut pup, 11, true, &mut fx);
            set(&mut t, &mut pup, 11, false, &mut fx);
        }
        let line = |t: &TunerPins| {
            let mut s = String::new();
            t.report(&mut s).unwrap();
            s
        };
        assert_eq!(
            line(&t),
            "fm3wire: TEA5757 write-frames=0 read-frames=0 reg=0000000\n",
            "taken when the write ends"
        );
        set(&mut t, &mut pup, 8, false, &mut fx);
        let tuned = "fm3wire: TEA5757 write-frames=1 read-frames=0 reg=0001EB0 on the air: 87.5 MHz, level 12";
        assert_eq!(line(&t), alloc::format!("{tuned}\n"));
        set(&mut t, &mut pup, 8, true, &mut fx);
        assert_eq!(line(&t), alloc::format!("{tuned}, muted\n"));
    }
}
