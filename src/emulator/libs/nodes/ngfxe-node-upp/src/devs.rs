// SPDX-License-Identifier: MPL-2.0

//! The node's models (every UPP block, the companion and the board's parts) and the [`DeviceSet`]s the bus dispatches
//! through: a `match` on a [`DevId`], no `dyn` per access. [`CpuDevs`] serves the processor; `DmaDevs` serves BRAIN's
//! units and leaves BRAIN out (no firmware aims a DMA at BRAIN's window, and the model refuses one).
//!
//! The CTSI is the interrupt fabric (`docs/architecture/machine.md#effects`); raising a source it does not know prints
//! a stderr line, in order.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;

use ngfxe_bts::Network;
use ngfxe_emu_bus::{BusFault, BusFaultKind, DevId, Device, DeviceSet, Stores, View};
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::trace::tag;
use ngfxe_emu_core::{
    Access, AccessCtx, BusChange, Diag, EffectSink, Effects, NetId, StoreId, Stream, TraceRec, Width,
};
use ngfxe_ip_upp::accif::Accif;
use ngfxe_ip_upp::brain::Brain;
use ngfxe_ip_upp::ctsi::{self, Ctsi};
use ngfxe_ip_upp::dspmif::DspMif;
use ngfxe_ip_upp::ebusc::Ebusc;
use ngfxe_ip_upp::lead3mmi::Lead3Mmi;
use ngfxe_ip_upp::mdi::MdiWin;
use ngfxe_ip_upp::pll::Pll;
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_upp::pup::accline::AccLinePort;
use ngfxe_ip_upp::resetpath::ResetPath;
use ngfxe_ip_upp::simif::Simif;
use ngfxe_ip_upp::stwire::StWire;
use ngfxe_ip_upp::uif::wave::UifWave;
use ngfxe_ip_upp::uif::{Uif, UifPorts, codec};
use ngfxe_part_audio::{Audio, Mic};
use ngfxe_part_camera::CamHwa;
use ngfxe_part_display::Lcd;
use ngfxe_part_input::Cover;
use ngfxe_part_mem::nor::{NorAttach, NorDev};
use ngfxe_part_power::{Battery, BatteryWire, Zocus};
use ngfxe_part_trace::Osmo;
use ngfxe_pmic_uem::Uem;

use crate::inspect::Inject;
use crate::lle::one_fabric::banks::BankWindows;
use crate::lle::rhea::RheaBus;
use crate::outputs::Outputs;
use crate::ports::{Camera, Card, DspEvent, DspHook, KbdAck, Panel, PupPeers, SimClock, TunerPins, UemRegs, Wires};
use crate::scratch::Scratch;
use crate::slot::DspSlot;

/// The device ids the node's regions carry.
pub mod id {
    use ngfxe_emu_bus::DevId;
    /// CTSI.
    pub const CTSI: DevId = DevId(0);
    /// The three PLLs: DSPPLL, MCUPLL, ACCPLL.
    pub const PLL: [DevId; 3] = [DevId(1), DevId(2), DevId(3)];
    /// UIF (and its CBUS master).
    pub const UIF: DevId = DevId(4);
    /// PUP.
    pub const PUP: DevId = DevId(5);
    /// TESTIF, with the self-test wiring.
    pub const TESTIF: DevId = DevId(6);
    /// SIMIF.
    pub const SIMIF: DevId = DevId(7);
    /// BRAIN.
    pub const BRAIN: DevId = DevId(8);
    /// STI (the reset path).
    pub const STI: DevId = DevId(9);
    /// ACCIF.
    pub const ACCIF: DevId = DevId(10);
    /// EBUSC.
    pub const EBUSC: DevId = DevId(11);
    /// LEAD3MMI.
    pub const LEAD3MMI: DevId = DevId(12);
    /// DSPMIF.
    pub const DSPMIF: DevId = DevId(13);
    /// The NOR die (both windows).
    pub const NOR: DevId = DevId(14);
    /// OSMO.
    pub const OSMO: DevId = DevId(15);
    /// The first scratch block; block `k` is `SCRATCH0 + k`.
    pub const SCRATCH0: u16 = 16;
    /// LLE mode's RHEA bus: gap `k` of the DSP's I/O view is `RHEA_GAP0 + k`, answered by the bus's latch
    /// (`crate::lle::rhea`).
    pub const RHEA_GAP0: u16 = 0x0100;
    /// The number of gap ids.
    pub const RHEA_GAPS: u16 = 64;
    /// The one fabric's MCU window onto the big banks it shares with the DSP (`crate::lle::one_fabric::banks`).
    pub const DSP_BANKS_BIG: DevId = DevId(0x0200);
    /// Its window onto the small banks' run.
    pub const DSP_BANKS_SMALL: DevId = DevId(0x0201);
    /// LLE mode's blocks (`crate::lle::LleDevs`): the RHEA bridge at `0x06000000`...
    pub const LLE_RHEA: DevId = DevId(0x0300);
    /// ... CODER, ...
    pub const LLE_CODER: DevId = DevId(0x0301);
    /// ... RxM (`0x06010600`, \[S\]: `ngfxe_ip_upp::scu`'s assignment), ...
    pub const LLE_RXM: DevId = DevId(0x0302);
    /// ... SCU (`0x06010700`), ...
    pub const LLE_SCU: DevId = DevId(0x0303);
    /// ... MFI, ...
    pub const LLE_MFI: DevId = DevId(0x0304);
    /// ... the `0x06011000` block, ...
    pub const LLE_CDMA: DevId = DevId(0x0305);
    /// ... TESTIF's DSP side on a board without the self-test wiring, ...
    pub const LLE_TESTIF: DevId = DevId(0x0306);
    /// ... the megacell's private latch pages, page `k` at `LLE_PAGE0 + k` (`crate::lle::LATCH_PAGES`), ...
    pub const LLE_PAGE0: u16 = 0x0308;
    /// The number of latch pages.
    pub const LLE_PAGES: u16 = 3;
    /// ... and the megacell's DMA, private page `0x1800` (`ngfxe_ip_lead3::dma`).
    pub const LLE_DMA: DevId = DevId(LLE_PAGE0 + LLE_PAGES);
    /// Whether `d` is one of LLE mode's blocks.
    #[must_use]
    pub const fn is_lle(d: DevId) -> bool {
        d.0 >= LLE_RHEA.0 && d.0 <= LLE_DMA.0
    }
    /// No model: a region a test points here returns only its injected lie (`crate::inspect::Inject`), else reads 0;
    /// writes land nowhere.
    pub const INJECT: DevId = DevId(0xFFFF);
}

/// Every model of the node but the CPU and BRAIN (kept apart for the DMA path).
pub struct Devs {
    /// The interrupt controller and system timer.
    pub(crate) ctsi: Ctsi,
    /// The PLLs.
    pub(crate) pll: [Pll; 3],
    /// UIF with its CBUS master.
    pub(crate) uif: Uif,
    /// The GenIO banks.
    pub(crate) pup: Pup,
    /// The self-test wiring (with TESTIF), when given.
    pub(crate) stwire: Option<StWire>,
    /// The SIM UART.
    pub(crate) simif: Simif,
    /// STI and the CTSIARR decode.
    pub(crate) resetpath: ResetPath,
    /// The accessory interface (FBUS UART, IrDA).
    pub(crate) accif: Accif,
    /// The external bus controller.
    pub(crate) ebusc: Ebusc,
    /// The DSP's memory interface.
    pub(crate) mmi: Lead3Mmi,
    /// The MCU's side of the DSP.
    pub(crate) dspmif: DspMif,
    /// The inter-processor UART at the links, on a board that wires it here ([`crate::xbus`]).
    pub(crate) xbus: Option<Box<crate::xbus::Xbus>>,
    /// The unmodelled blocks, in the block table's order.
    pub(crate) scratch: Vec<Scratch>,
    /// The NOR die and its two windows.
    pub(crate) nor: NorAttach,
    /// The OSMO trace sink (`--no-osmo` removes it).
    pub(crate) osmo: Option<Osmo>,
    /// The companion.
    pub(crate) uem: Uem,
    /// The panel on the 9-bit link, when fitted.
    pub(crate) lcd: Option<Lcd>,
    /// The camera accelerator, when fitted.
    pub(crate) cam: Option<CamHwa>,
    /// The functional cover, if fitted.
    pub(crate) cover: Option<Box<Cover>>,
    /// The identified accessory at the Pop-Port and the line's engine, if fitted (`crate::accline`).
    pub(crate) accline: Option<Box<crate::accline::AccLineFit>>,
    /// The compass's converter on the CBUS, if fitted.
    pub(crate) magic: Option<Box<ngfxe_part_sensor::Magic>>,
    /// The current gauge on the CBUS, if fitted.
    pub(crate) gauge: Option<Box<Zocus>>,
    /// The FM tuner, if fitted.
    pub(crate) tuner: Option<TunerPins>,
    /// The SIM card, in the holder or out of it.
    pub(crate) card: Option<Box<Card>>,
    /// The cell, with `--battery`.
    pub(crate) battery: Option<Battery>,
    /// How the cell is wired.
    pub(crate) bwire: BatteryWire,
    /// The DSP slot behind the MDI (the DCT-4 HLE by default).
    pub(crate) dsp: DspSlot,
    /// The MDI window over the API RAM store.
    pub(crate) mdi: MdiWin,
    /// The API RAM's store.
    pub(crate) mdi_store: StoreId,
    /// The network the radio camps on (the radio layer's port).
    pub(crate) net: Box<dyn Network>,
    /// Whether the DSP's radio hears the network ([`Network::on_air`] at build; false with `--net off`).
    pub(crate) net_on: bool,
    /// The mixer.
    pub(crate) audio: Box<Audio>,
    /// What plays the FM radio in stereo beside it, with the accessory line fitted (`crate::headset`).
    pub(crate) stereo: Option<Box<crate::headset::Stereo>>,
    /// The outputs binding.
    pub(crate) outputs: Outputs,
    /// The microphone.
    pub(crate) mic: Mic,
    /// The microphone's default is the built-in sample ([`crate::config::UppOptions::mic_sample`]).
    pub(crate) mic_default: bool,
    /// The built-in sounds the host gave, by SHA-256, and those the node asked for (`crate::sounds`). Not state.
    pub(crate) sounds: ngfxe_emu_core::surface::SoundStore,
    /// The board's GenIO lines.
    pub(crate) wires: Wires,
    /// Lines a sink printed with no `Effects` at hand, in order.
    pub(crate) lines: Vec<Diag>,
    /// A test's declared lie about a block (`crate::inspect::Inject`).
    pub(crate) inject: Option<Box<dyn Inject + Send>>,
    /// LLE mode's RHEA bus: the DSP's I/O map and its gaps' latch (`crate::lle::rhea`).
    pub(crate) rhea: Option<LlePart<RheaBus>>,
    /// The one fabric's MCU windows onto the shared banks and the MCU's half of their ownership monitor; `None` on
    /// `MemoryMap::Hle`.
    pub(crate) banks: Option<LlePart<BankWindows>>,
    /// LLE mode's blocks and the MDI's interrupt logic ([`crate::lle::LleDevs`]).
    pub(crate) lle: Option<LlePart<crate::lle::LleDevs>>,
    /// The codec interface fed by the MCU, on a die whose main processor sends sound (either mode).
    pub(crate) wave: Option<Box<UifWave>>,
    /// The loudspeaker amplifier whose level the mix plays while its GenIO line is high (wiring, not state).
    pub(crate) speaker_amp: Option<crate::board::SpeakerAmp>,
    /// The phone's sounds at their default settings, against which the mix plays the codec's sound
    /// ([`crate::sounds::volume_q16`]): the board's, not state.
    pub(crate) volume: Box<[ngfxe_pmic_uem::level::SoundOut]>,
    /// The FM radio at the volume it starts with ([`crate::sounds::fm_level`]): the board's, not state.
    pub(crate) radio: Box<[ngfxe_pmic_uem::level::RadioRef]>,
}

/// The fabric a drain applies to: the CTSI's latch and the MCU's view (which the NOR flips).
pub struct Fabric<'a> {
    /// The controller.
    pub ctsi: &'a mut Ctsi,
    /// The MCU's view.
    pub view: &'a mut View,
    /// Where an unknown source's line goes.
    pub lines: &'a mut Vec<Diag>,
}

pub(crate) fn raise_into(ctsi: &mut Ctsi, lines: &mut Vec<Diag>, net: NetId) {
    if let Err(e) = ctsi.raise_source(u32::from(net.0)) {
        lines.push(Diag::Line {
            stream: Stream::Stderr,
            text: format!("{e}"),
        });
    }
}

impl EffectSink for Fabric<'_> {
    fn raise(&mut self, net: NetId) {
        raise_into(self.ctsi, self.lines, net);
    }
    fn lower(&mut self, net: NetId) {
        self.ctsi.lower_source(u32::from(net.0));
    }
    fn bus_change(&mut self, change: BusChange) {
        self.view.apply(&change);
    }
}

/// The DR4T record of a message a write to the OSMO window closed, written from inside that write ([`Effects::trace`]).
fn osmo_record(o: &mut Osmo, fx: &mut Effects) {
    let tracing = fx.tracing();
    let window = o.config();
    if let Some(m) = o.take_closed()
        && tracing
    {
        fx.trace(TraceRec {
            ts: m.ts,
            pc: m.pc,
            addr: m.trace_addr(&window),
            value: u32::from(m.len),
            size: 0,
            is_write: true,
            tag: tag::OSMO,
            flags: m.trace_flags(),
            aux: u32::from(m.channel),
            lr: m.lr,
            master: ngfxe_emu_core::MasterId::MCU,
        });
    }
}

/// The processor's device set: every block, BRAIN's registers included.
pub struct CpuDevs<'a> {
    /// The models.
    pub d: &'a mut Devs,
    /// BRAIN.
    pub brain: &'a mut Brain,
}

/// BRAIN's units' device set: every block but BRAIN.
pub(crate) struct DmaDevs<'a> {
    /// The models.
    pub d: &'a mut Devs,
}

impl Devs {
    /// One read of device `dev`, through a test's declared lie if set. `brain` is `None` on the DMA path.
    #[inline]
    pub(crate) fn read(
        &mut self,
        brain: Option<&mut Brain>,
        dev: DevId,
        a: &Access,
        stores: &mut Stores,
        fx: &mut Effects,
    ) -> u32 {
        let v = self.read_dev(brain, dev, a, stores, fx);
        match self.inject.as_deref_mut() {
            None => v,
            Some(i) => i.read(dev, a, v),
        }
    }

    /// One write to device `dev`, unless a test's declared lie swallows it. `brain` is `None` on the DMA path.
    #[inline]
    pub(crate) fn write(
        &mut self,
        brain: Option<&mut Brain>,
        dev: DevId,
        a: &Access,
        value: u32,
        stores: &mut Stores,
        fx: &mut Effects,
    ) {
        if let Some(i) = self.inject.as_deref_mut()
            && !i.write(dev, a, value)
        {
            return;
        }
        self.write_dev(brain, dev, a, value, stores, fx);
    }

    /// The CTSI's access `a` with its ports: a write of `value`, or a read.
    #[inline(always)]
    fn ctsi_io(&mut self, a: &Access, value: Option<u32>, fx: &mut Effects) -> u32 {
        let serial_compares = self.ctsi.serial_compares();
        let mut p = ctsi::Ports {
            ack: KbdAck(&mut self.uif),
            sim_clock: SimClock {
                simif: &mut self.simif,
                card: self.card.as_deref_mut(),
            },
            regevent: DspEvent(&mut self.dsp),
            resetpath: &mut self.resetpath.latch,
        };
        let value = match value {
            Some(v) => {
                self.ctsi.write_with(a, v, fx, &mut p);
                // the MBUS USART's lines are levels: one still high is pending again after its acknowledge
                if a.off == ctsi::iidr_off(0) || a.off == ctsi::iidr_off(2) {
                    self.pup.mbus_hold(fx);
                }
                0
            }
            None => self.ctsi.read_with(a, fx, &mut p),
        };
        self.after_ctsi_serial_compare(serial_compares, ngfxe_ip_upp::clock::ticks(a.time), fx);
        value
    }

    /// A CTSI tick or access can bring the TDMA engine to a serial compare.
    pub(crate) fn after_ctsi_serial_compare(&mut self, before: u32, now: u64, fx: &mut Effects) {
        if self.ctsi.serial_compares() != before
            && let Some(lle) = self.lle.as_deref_mut()
        {
            lle.scheduled_rf_write(now, fx);
        }
    }

    /// The UIF's access `a` with its panel and camera, as [`Devs::ctsi_io`].
    #[inline(always)]
    fn uif_io(&mut self, a: &Access, value: Option<u32>, fx: &mut Effects) -> u32 {
        let mut lcd = self.lcd.as_mut().map(Panel);
        let mut cam = self.cam.as_mut().map(Camera);
        let mut p = UifPorts {
            lcd: lcd.as_mut(),
            cam: cam.as_mut(),
        };
        match value {
            Some(v) => {
                self.uif.write_with(a, v, fx, &mut p);
                0
            }
            None => self.uif.read_with(a, fx, &mut p),
        }
    }

    /// PUP's access `a` with the GenIO pins' peers, as [`Devs::ctsi_io`].
    #[inline(always)]
    fn pup_io(&mut self, a: &Access, value: Option<u32>, fx: &mut Effects) -> u32 {
        let mut b = PupPeers {
            tuner: self.tuner.as_mut(),
            stwire: self.stwire.as_mut(),
            uem: UemRegs(&self.uem),
            lcd: self.lcd.as_mut(),
            cam: self.cam.as_mut(),
            accif: &mut self.accif,
            wires: self.wires,
            rf: self.lle.as_deref_mut().map(|l| &mut l.rf),
            outputs: &mut self.outputs,
            now: ngfxe_ip_upp::clock::ticks(a.time),
            cover: self.cover.as_deref_mut(),
            accline: self.accline.as_deref_mut(),
            amp: self.stereo.as_deref_mut().and_then(|s| s.amp.as_mut()),
        };
        match value {
            Some(v) => {
                self.pup.write_with(a, v, fx, &mut b);
                0
            }
            None => self.pup.read_with(a, fx, &mut b),
        }
    }

    /// Whether LLE mode's fitted codec interface answers the UIF's register at `off`.
    #[inline(always)]
    fn lle_codec_owns(&self, off: u32) -> bool {
        self.lle.as_deref().is_some_and(|l| !l.codec_unfitted) && codec::owns(off)
    }

    /// One read of device `dev`.
    fn read_dev(
        &mut self,
        brain: Option<&mut Brain>,
        dev: DevId,
        a: &Access,
        stores: &mut Stores,
        fx: &mut Effects,
    ) -> u32 {
        match dev {
            id::CTSI => self.ctsi_io(a, None, fx),
            DevId(1..=3) => Device::read(&mut self.pll[usize::from(dev.0 - 1)], a, fx),
            // LLE mode's codec interface takes its five registers
            id::UIF if self.lle_codec_owns(a.off) => self
                .lle
                .as_deref_mut()
                .map_or(0, |l| l.codec.read(a, crate::masters::DSP)),
            id::UIF => self.uif_io(a, None, fx),
            // the accessory line's engine serves its registers, if fitted (`accline`)
            id::PUP => self.pup_io(a, None, fx),
            id::TESTIF => self.stwire.as_mut().map_or(0, |w| Device::read(&mut w.testif, a, fx)),
            id::SIMIF => Device::read(&mut self.simif, a, fx),
            id::BRAIN => brain.map_or(fx.fault_value(a.width.bytes()), |b| Device::read(b, a, fx)),
            id::STI => Device::read(&mut self.resetpath.sti, a, fx),
            id::ACCIF => Device::read(&mut self.accif, a, fx),
            id::EBUSC => Device::read(&mut self.ebusc, a, fx),
            id::LEAD3MMI => Device::read(&mut self.mmi, a, fx),
            id::DSPMIF => Device::read(&mut self.dspmif, a, fx),
            id::NOR => Device::read(
                &mut NorDev {
                    att: &mut self.nor,
                    stores,
                },
                a,
                fx,
            ),
            id::OSMO => self.osmo.as_mut().map_or(0, |o| Device::read(o, a, fx)),
            DevId(k) if (id::RHEA_GAP0..id::RHEA_GAP0 + id::RHEA_GAPS).contains(&k) => self
                .rhea
                .as_deref_mut()
                .map_or(0, |r| r.gap_read(k - id::RHEA_GAP0, a, fx)),
            id::DSP_BANKS_BIG | id::DSP_BANKS_SMALL => match self.banks.as_deref_mut() {
                Some(b) => b.access(usize::from(dev == id::DSP_BANKS_SMALL), a, None, stores, fx, &|bank| {
                    self.dspmif.dsp_owns(u32::from(bank))
                }),
                None => 0,
            },
            d if id::is_lle(d) => self.lle.as_deref_mut().map_or(0, |l| l.read(d, a, fx)),
            DevId(k) => match self.scratch.get_mut(usize::from(k.wrapping_sub(id::SCRATCH0))) {
                Some(s) => Device::read(s, a, fx),
                None => 0,
            },
        }
    }

    /// One write to device `dev`.
    fn write_dev(
        &mut self,
        brain: Option<&mut Brain>,
        dev: DevId,
        a: &Access,
        value: u32,
        stores: &mut Stores,
        fx: &mut Effects,
    ) {
        match dev {
            id::CTSI => {
                self.ctsi_io(a, Some(value), fx);
            }
            DevId(1..=3) => Device::write(&mut self.pll[usize::from(dev.0 - 1)], a, value, fx),
            id::UIF => {
                // LLE mode's codec interface, as for a read
                if self.lle_codec_owns(a.off) {
                    if let Some(l) = self.lle.as_deref_mut() {
                        l.codec.write(a, value, crate::masters::DSP);
                    }
                } else {
                    self.uif_io(a, Some(value), fx);
                }
                // the MCU's words, on a die that takes them
                if let Some(w) = self.wave.as_deref_mut() {
                    w.write(a, value, crate::masters::DSP);
                }
            }
            // the accessory line's engine takes its registers, as for a read
            id::PUP => {
                self.pup_io(a, Some(value), fx);
            }
            id::TESTIF => {
                if let Some(w) = self.stwire.as_mut() {
                    Device::write(&mut w.testif, a, value, fx);
                }
            }
            id::SIMIF => Device::write(&mut self.simif, a, value, fx),
            id::BRAIN => {
                if let Some(b) = brain {
                    Device::write(b, a, value, fx);
                }
            }
            id::STI => Device::write(&mut self.resetpath.sti, a, value, fx),
            id::ACCIF => Device::write(&mut self.accif, a, value, fx),
            id::EBUSC => Device::write(&mut self.ebusc, a, value, fx),
            id::LEAD3MMI => Device::write(&mut self.mmi, a, value, fx),
            id::DSPMIF => {
                let air = if self.net_on { Some(&mut *self.net) } else { None };
                let mut hook = DspHook {
                    dsp: &mut self.dsp,
                    mdi: &mut self.mdi,
                    ram: stores.bytes_mut(self.mdi_store),
                    ctsi: &mut self.ctsi,
                    air,
                    audio: &mut self.audio,
                    mic: &self.mic,
                };
                self.dspmif.write_with(a, value, fx, &mut hook);
            }
            id::NOR => Device::write(
                &mut NorDev {
                    att: &mut self.nor,
                    stores,
                },
                a,
                value,
                fx,
            ),
            id::OSMO => {
                if let Some(o) = self.osmo.as_mut() {
                    Device::write(o, a, value, fx);
                    osmo_record(o, fx);
                }
            }
            DevId(k) if (id::RHEA_GAP0..id::RHEA_GAP0 + id::RHEA_GAPS).contains(&k) => {
                if let Some(r) = self.rhea.as_deref_mut() {
                    r.gap_write(k - id::RHEA_GAP0, a, value, fx);
                }
            }
            id::DSP_BANKS_BIG | id::DSP_BANKS_SMALL => {
                if let Some(b) = self.banks.as_deref_mut() {
                    b.access(
                        usize::from(dev == id::DSP_BANKS_SMALL),
                        a,
                        Some(value),
                        stores,
                        fx,
                        &|bank| self.dspmif.dsp_owns(u32::from(bank)),
                    );
                }
            }
            d if id::is_lle(d) => {
                if let Some(l) = self.lle.as_deref_mut() {
                    l.write(d, a, value, fx);
                }
            }
            DevId(k) => {
                if let Some(s) = self.scratch.get_mut(usize::from(k.wrapping_sub(id::SCRATCH0))) {
                    Device::write(s, a, value, fx);
                }
            }
        }
    }

    /// A side-effect-free read for debuggers.
    pub(crate) fn peek(&self, brain: Option<&Brain>, dev: DevId, off: u32, width: Width) -> Option<u32> {
        match dev {
            id::CTSI => Device::peek(&self.ctsi, off, width),
            DevId(1..=3) => Device::peek(&self.pll[usize::from(dev.0 - 1)], off, width),
            id::UIF if self.lle_codec_owns(off) => self.lle.as_deref().map(|l| l.codec.peek(off)),
            id::UIF => {
                let lcd = self.lcd.as_ref();
                Some(match lcd {
                    Some(l) => {
                        // the UIF peeks its panel for UISTR
                        struct P<'b>(&'b Lcd);
                        impl ngfxe_ip_upp::uif::PanelLink for P<'_> {
                            fn write(&mut self, _: bool, _: u8, _: &mut Effects) {}
                            fn read(&mut self, _: &mut Effects) -> Option<u8> {
                                None
                            }
                            fn peek(&self) -> Option<u8> {
                                let (ok, b) = self.0.peek();
                                ok.then_some(b)
                            }
                        }
                        self.uif.peek_with(off, Some(&P(l)))
                    }
                    None => self.uif.peek_with::<ngfxe_ip_upp::uif::NoPanel>(off, None),
                })
            }
            id::PUP => Some(
                self.pup
                    .peek_with(off, self.accline.as_deref().map(|l| l as &dyn AccLinePort)),
            ),
            id::TESTIF => self.stwire.as_ref().and_then(|w| Device::peek(&w.testif, off, width)),
            id::SIMIF => Device::peek(&self.simif, off, width),
            id::BRAIN => brain.and_then(|b| Device::peek(b, off, width)),
            id::STI => Device::peek(&self.resetpath.sti, off, width),
            id::ACCIF => Device::peek(&self.accif, off, width),
            id::EBUSC => Device::peek(&self.ebusc, off, width),
            id::LEAD3MMI => Device::peek(&self.mmi, off, width),
            id::DSPMIF => Device::peek(&self.dspmif, off, width),
            id::NOR => None,
            id::OSMO => self.osmo.as_ref().and_then(|o| Device::peek(o, off, width)),
            DevId(k) if (id::RHEA_GAP0..id::RHEA_GAP0 + id::RHEA_GAPS).contains(&k) => {
                self.rhea.as_deref().and_then(|r| r.gap_peek(k - id::RHEA_GAP0, off))
            }
            // a debugger reads the windows' backing through the bus's peek, not `BankWindows::peek`
            id::DSP_BANKS_BIG | id::DSP_BANKS_SMALL => None,
            d if id::is_lle(d) => self.lle.as_deref().and_then(|l| l.peek(d, off, width)),
            DevId(k) => self
                .scratch
                .get(usize::from(k.wrapping_sub(id::SCRATCH0)))
                .and_then(|s| Device::peek(s, off, width)),
        }
    }
}

/// The OSMO trace window (base, size): decoded on the silicon, so an unanswered access there is lost, not refused. It
/// is the only range an LST1 replay bus must treat as decoded but silent.
pub const OSMO_TRACE_WINDOW: (u32, u32) = (crate::node::OSMO.base(), crate::node::OSMO.window_size());

/// The part's bus errors: an address nothing decodes aborts \[S\], except in the OSMO trace window, whose unanswered
/// writes are lost \[D\]; a fetch nothing backs aborts; a read-only or width fault is counted, not refused \[U\].
#[must_use]
pub fn upp8m_bus_fault(kind: BusFaultKind, addr: u32) -> Option<BusFault> {
    const TRACE_BASE: u32 = OSMO_TRACE_WINDOW.0;
    const TRACE_SIZE: u32 = OSMO_TRACE_WINDOW.1;
    const PERIPH_BASE: u32 = 0x0600_0000;
    const PERIPH_SIZE: u32 = 0x0002_0000;
    let periph = addr.wrapping_sub(PERIPH_BASE) < PERIPH_SIZE;
    match kind {
        BusFaultKind::Undecoded => {
            if addr.wrapping_sub(TRACE_BASE) < TRACE_SIZE {
                return Some(BusFault {
                    abort: false,
                    source: "the OSMO trace window, nothing answering",
                });
            }
            Some(BusFault {
                abort: true,
                source: if periph {
                    "no UPP block decodes it (MIf source [U])"
                } else {
                    "no memory or chip select decodes it (MIf source [U])"
                },
            })
        }
        BusFaultKind::Fetch => Some(BusFault {
            abort: true,
            source: if periph {
                "a fetch from the peripheral bus (MIf source [U])"
            } else {
                "a fetch nothing executable decodes (MIf source [U])"
            },
        }),
        BusFaultKind::ReadOnly | BusFaultKind::Width => None,
    }
}

impl DeviceSet for CpuDevs<'_> {
    fn read(&mut self, dev: DevId, a: &Access, stores: &mut Stores, fx: &mut Effects) -> u32 {
        self.d.read(Some(self.brain), dev, a, stores, fx)
    }
    fn write(&mut self, dev: DevId, a: &Access, value: u32, stores: &mut Stores, fx: &mut Effects) {
        self.d.write(Some(self.brain), dev, a, value, stores, fx);
    }
    fn raise(&mut self, net: NetId) {
        raise_into(&mut self.d.ctsi, &mut self.d.lines, net);
    }
    fn lower(&mut self, net: NetId) {
        self.d.ctsi.lower_source(u32::from(net.0));
    }
    fn bus_fault(&mut self, kind: BusFaultKind, _: &AccessCtx, addr: u32, _: u8, _: bool) -> Option<BusFault> {
        upp8m_bus_fault(kind, addr)
    }
    fn peek(&self, dev: DevId, off: u32, width: Width) -> Option<u32> {
        self.d.peek(Some(self.brain), dev, off, width)
    }
}

impl DeviceSet for DmaDevs<'_> {
    fn read(&mut self, dev: DevId, a: &Access, stores: &mut Stores, fx: &mut Effects) -> u32 {
        self.d.read(None, dev, a, stores, fx)
    }
    fn write(&mut self, dev: DevId, a: &Access, value: u32, stores: &mut Stores, fx: &mut Effects) {
        self.d.write(None, dev, a, value, stores, fx);
    }
    fn raise(&mut self, net: NetId) {
        raise_into(&mut self.d.ctsi, &mut self.d.lines, net);
    }
    fn lower(&mut self, net: NetId) {
        self.d.ctsi.lower_source(u32::from(net.0));
    }
    fn bus_fault(&mut self, kind: BusFaultKind, _: &AccessCtx, addr: u32, _: u8, _: bool) -> Option<BusFault> {
        upp8m_bus_fault(kind, addr)
    }
    fn peek(&self, dev: DevId, off: u32, width: Width) -> Option<u32> {
        self.d.peek(None, dev, off, width)
    }
}
