// SPDX-License-Identifier: MPL-2.0

//! The node's models (the die's blocks by [`crate::map::BLOCKS`], the power chip, the memories) behind the bus's
//! [`DeviceSet`]. Dispatch is a `match` on the block a [`DevId`] names, with no `dyn` per access.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_bus::{BusFault, BusFaultKind, DevId, Device, DeviceSet, Le, Stores, View};
use ngfxe_emu_core::{Access, AccessCtx, BusChange, Diag, EffectSink, Effects, NetId, Stream, Width};
use ngfxe_ip_lead3::api::Api;
use ngfxe_ip_lead3::dspsio::DspSio;
use ngfxe_ip_lead3::dsptimer::DspTimer;
use ngfxe_ip_lead3::pcm::PcmPort;
use ngfxe_ip_lead3::rhea::Rhea;
use ngfxe_ip_tiku::funcif::Funcif;
use ngfxe_ip_tiku::gprscip::Gprscip;
use ngfxe_ip_tiku::hwe::Hwe;
use ngfxe_ip_tiku::tc::Tc;
use ngfxe_ip_tiku::unnamed_c349::C349;
use ngfxe_ip_tiku::xfer::Xfer;
use ngfxe_ip_upp::accif::Accif;
use ngfxe_ip_upp::ctsi::{self, tiku::TikuCtsi};
use ngfxe_ip_upp::dspmif::DspMif;
use ngfxe_ip_upp::lead3mmi::Lead3Mmi;
use ngfxe_ip_upp::mfi::{self, Mfi};
use ngfxe_ip_upp::pll::Pll;
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_upp::pup::accline::AccLinePort;
use ngfxe_ip_upp::reset_latch::ResetLatch;
use ngfxe_ip_upp::scu::Scu;
use ngfxe_ip_upp::simif::Simif;
use ngfxe_ip_upp::sti::tiku::TikuSti;
use ngfxe_ip_upp::uif::{Uif, UifPorts};
use ngfxe_ip_wd2::brain::Brain;
use ngfxe_ip_wd2::ccp::Ccp;
use ngfxe_ip_wd2::dif::Dif;
use ngfxe_ip_wd2::gpio::{self, Gpio};
use ngfxe_ip_wd2::icv::Icv;
use ngfxe_ip_wd2::mmc::Mmc;
use ngfxe_ip_wd2::sdma::Sdma;
use ngfxe_ip_wd2::timer::Counter;
use ngfxe_part_mem::nand::{NandAdapter, NandDev};
use ngfxe_part_mem::nor::{NorAttach, NorDev};
use ngfxe_part_power::Zocus;
use ngfxe_part_trace::Osmo;
use ngfxe_pmic_uem::Uem;
use ngfxe_pmic_uem::dbus::Dbus;

use crate::latches::Latches;
use crate::map::{Answer, BLOCKS};
use crate::ports::{Genio, IrPins, PanelOnDif, PanelPort, TunerPins};
use crate::wiring::{self, Net};

/// The device ids past the blocks': a block's id is its index in [`BLOCKS`].
pub mod id {
    use ngfxe_emu_bus::DevId;

    use crate::map::BLOCKS;

    /// The trace window.
    pub const OSMO: DevId = DevId(BLOCKS.len() as u16);
    /// The NOR die's window.
    pub const NOR: DevId = DevId(BLOCKS.len() as u16 + 1);
    /// The NAND adapter's window.
    pub const NAND: DevId = DevId(BLOCKS.len() as u16 + 2);
    /// The A-DSP's RHEA bridge, on its I/O view only (05.50's block table has no row for it).
    pub const RHEA_ADSP: DevId = DevId(BLOCKS.len() as u16 + 3);
    /// The MCU's windows onto the two API RAMs, C-DSP first (`ApiWindow`).
    pub const API_RAM: [DevId; 2] = [DevId(BLOCKS.len() as u16 + 4), DevId(BLOCKS.len() as u16 + 5)];
    /// The A-DSP's transfer block, on its I/O view only (`crate::xfer`; 05.50's block table has no row for it).
    pub const XFER_ADSP: DevId = DevId(BLOCKS.len() as u16 + 6);
}

/// The MCU's window onto an API RAM: MCU halfword `2w` is DSP word `w`, so MCU byte `x` is store byte `x ^ 1`; the
/// store keeps the DSP's big-endian order \[C:run: 05.50's MCU reads the A-DSP's first post at its descriptor's
/// cursors this way, and resets the phone through the windows' 32-bit crossing; C:fw: the descriptors name the
/// cursors at MCU bytes `2w` (`crate::mail`)\].
#[derive(Copy, Clone, Debug)]
pub struct ApiWindow;

impl ApiWindow {
    /// Reads `width` bytes at MCU byte `off` of store `s`, least significant first.
    #[must_use]
    pub fn read(s: &[u8], off: u32, width: Width) -> u32 {
        (0..u32::from(width.bytes())).fold(0, |v, i| {
            let b = s.get(((off + i) ^ 1) as usize).copied().unwrap_or(0);
            v | u32::from(b) << (8 * i)
        })
    }

    /// Writes the low `width` bytes of `value` at MCU byte `off` of store `s`.
    pub fn write(s: &mut [u8], off: u32, width: Width, value: u32) {
        for i in 0..u32::from(width.bytes()) {
            if let Some(b) = s.get_mut(((off + i) ^ 1) as usize) {
                *b = (value >> (8 * i)) as u8;
            }
        }
    }
}

/// The counters: Timer0–4, RTC0 and RTC1.
pub const COUNTERS: usize = 7;

/// An access to a block no driver reaches; it stops the run ([`crate::fabric::Fab`]'s `stop`).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct RefusedAccess {
    /// The block.
    pub name: &'static str,
    /// Its crate's description of the block.
    pub what: &'static str,
    /// The offset.
    pub off: u32,
    /// The pc.
    pub pc: u32,
    /// Whether it wrote.
    pub write: bool,
}

/// Every model of the node (boxed by its holder: no frame holds them by value). The gauge, tuner, IrDA and panel are
/// `None` where the board fits none.
pub struct Devs {
    /// The 2G body's interrupt and clock block.
    pub ctsi: TikuCtsi,
    /// The reset latch: CTSIARR writes set it, the step's tail takes it.
    pub latch: ResetLatch,
    /// DSPPLL, MCUPLL, ACCPLL.
    pub pll: [Pll; 3],
    /// UIF with its CBUS master.
    pub uif: Uif,
    /// The GenIO banks.
    pub pup: Pup,
    /// The SIM UART.
    pub simif: Simif,
    /// The accessory interface.
    pub accif: Accif,
    /// STI.
    pub sti: TikuSti,
    /// The two DSPs' memory interfaces.
    pub dspmif: [DspMif; 2],
    /// The two DSPs' LEAD3 MMIs.
    pub mmi: [Lead3Mmi; 2],
    /// The two DSPs' doorbell words.
    pub api: [Api; 2],
    /// The two DSPs' RHEA bridges.
    pub rhea: [Rhea; 2],
    /// The A-DSP's transfer block (`crate::xfer`).
    pub xfer: Xfer,
    /// The A-DSP's hardware extensions for image and video, the coprocessor its `copr()` instructions drive
    /// (`crate::dsp_bus`).
    pub hwe: Hwe,
    /// The C-DSP's timer.
    pub dsptimer: DspTimer,
    /// The C-DSP's serial port.
    pub dspsio: DspSio,
    /// The A-DSP's, with its frames: a Bluetooth headset's voice (`crate::voice`).
    pub pcm: PcmPort,
    /// The pin functions.
    pub funcif: Funcif,
    /// The memory controller.
    pub tc: Tc,
    /// The unnamed 16-bit block.
    pub c349: Box<C349>,
    /// The packet cipher.
    pub gprscip: Gprscip,
    /// BRAIN (PDA).
    pub brain: Brain,
    /// The interrupt controller on the IRQ line.
    pub icv: Icv,
    /// The interrupt controller on the FIQ line.
    pub ficv: Icv,
    /// SDMA.
    pub sdma: Sdma,
    /// Timer0–4, RTC0, RTC1.
    pub counters: [Counter; COUNTERS],
    /// The two GPIO banks.
    pub gpio: [Gpio; 2],
    /// The card port.
    pub mmc: Mmc,
    /// The camera port.
    pub ccp: Ccp,
    /// The display port.
    pub dif: Dif,
    /// MFI, the C-DSP's modem front end: the UPP's model (`ngfxe_ip_upp::mfi`), 92 bytes at the 2G body's `+0x900`
    /// \[D: ESIM's size; the C-DSP polls `MFISIOAAR` bit 12, the UPP's idle flag, before each SIO-A transfer (05.50
    /// `0x020435`) \[C:fw\]\]. SIO-A reaches [`Devs::dbus`]; its receive and transmit paths and FSMs run on the
    /// timing engine's windows (`crate::radio`).
    pub mfi: Box<Mfi>,
    /// The power chip's DBUS target behind MFI's SIO-A: the UPP's model (`ngfxe_pmic_uem::dbus`) \[S\].
    pub dbus: Dbus,
    /// SCU, the C-DSP's RF-bus master: the UPP's model (`ngfxe_ip_upp::scu`) at the 2G body's `+0x700`, beside RXM at
    /// `+0x600` as on the UPP \[D: the C-DSP polls `+0x002` bit 12, the UPP's ready flag, before its first RF frame
    /// (05.50 `0x806220`) \[C:fw\]\]. Its frames reach the board's RF die (`crate::radio`).
    pub scu: Scu,
    /// CODER, the C-DSP's coder: the UPP's model (`ngfxe_ip_upp::coder`), its fire code both ways, at the 2G body's
    /// `+0x300` \[C:run: 05.50's C-DSP writes `CODERCR` at `0x800DF2` and codes its uplink blocks through it; with a
    /// latch block every SDCCH block the network heard failed its check\].
    pub coder: ngfxe_ip_upp::coder::Coder,
    /// The radio beside the 2G body's blocks: the RF die, the noise floor, the cell's air (`crate::radio`).
    pub radio: Box<crate::radio::Radio>,
    /// The network the radio camps on: the world's, handed to the node as the radio layer's port. Whether the radio
    /// hears a cell is [`Devs::on_air`]'s: `--net off` still builds the network.
    pub net: Box<dyn ngfxe_bts::Network>,
    /// The built-in sounds the host gave (`crate::sounds`): never state.
    pub sounds: ngfxe_emu_core::surface::SoundStore,
    /// The two API RAMs' stores, C-DSP first ([`ApiWindow`]).
    pub api_ram: [ngfxe_emu_core::StoreId; 2],
    /// Each DSP's mail lines (`crate::mail`).
    pub mail: [crate::mail::MailLines; 2],
    /// The lines each DSP's runs raised on the DSPs' mailbox (`crate::mail::DSPS`).
    pub dsps_mail: [crate::mail::DspsLines; 2],
    /// The latch blocks.
    pub(crate) latches: Vec<Latches>,
    /// The power chip.
    pub uem: Uem,
    /// The battery behind it (`crate::battery`).
    pub pack: ngfxe_part_power::Pack,
    /// The board's lights on the power chip's outputs (`crate::outputs`): wiring, not state.
    pub(crate) lights: crate::outputs::Lights,
    /// How loud the sounds play (`ngfxe_pmic_uem::level::Volume`): the board's, not state.
    pub(crate) volume: ngfxe_pmic_uem::level::Volume,
    /// The FM radio at the volume it starts with, on the ways out through the power chip's microphone input
    /// (`crate::fm`): the board's, not state.
    pub(crate) fm_starts: Box<[ngfxe_pmic_uem::level::RadioRef]>,
    /// The current gauge on the power chip's CBUS lines.
    pub zocus: Option<Zocus>,
    /// The FM tuner on the GPIO pins.
    pub tuner: Option<TunerPins>,
    /// The IrDA transceiver's shutdown line.
    pub ir: Option<IrPins>,
    /// The Bluetooth module on the accessory block's third port and its GenIO lines (`crate::bluetooth`).
    pub bt: Option<Box<crate::bluetooth::Bt>>,
    /// The vibra as last printed (`crate::outputs`).
    pub vibra: crate::outputs::VibraLine,
    /// The Pop-Port's accessory line and the accessory on it, where one is fitted (`crate::accline`).
    pub accline: Option<Box<crate::accline::AccLineFit>>,
    /// The USB controller and its connector (`crate::usb`).
    pub(crate) usb: Box<crate::usb::Usb>,
    /// The camera's sensor on its pins (`crate::camera`).
    pub(crate) camera: crate::camera::Fitted,
    /// The panel on the display port.
    pub panel: Option<Box<PanelOnDif>>,
    /// The panel's frame pulse (`crate::tearing`).
    pub(crate) tearing: crate::tearing::Tearing,
    /// The UIF's codec interface (`ngfxe_ip_upp::uif::codec`): audio words between the power chip's codec and the
    /// A-DSP, in frames whose end raises `HW_AudioInt` \[C:fw: 05.50's A-DSP starts it with `UIFCTDB` … `UIFCRCR`
    /// (ports `0x421B`–`0x421D`); its vector 4 handler acknowledges `CTSIIIDR5` bit 5 and reads `UIFCSTR` (`0x421F`),
    /// as on the UPP\].
    pub codec: ngfxe_ip_upp::uif::codec::UifCodec,
    /// The A-DSP's stereo pairs, their mean the codec interface's words (`crate::codec`).
    pub stereo: crate::codec::Stereo,
    /// The mixer the host hears (`ngfxe_part_audio::Audio`), the mean of the two channels: the codec interface
    /// (`crate::codec`) and the FM radio (`crate::fm`).
    pub audio: Box<ngfxe_part_audio::Audio>,
    /// Half the two channels' difference, on a mixer with the same sources (`ngfxe_part_audio::render_pairs`).
    pub side: Box<ngfxe_part_audio::Audio>,
    /// The microphone (`crate::codec`): a `--mic` file, the built-in sample, the host's live sound, or silence. Not
    /// state: a file or the sample is heard by the codec's frame count, a live sound as it comes.
    pub mic: ngfxe_part_audio::Mic,
    /// The microphone's default is the built-in sample (`crate::config::TikuOptions::mic_sample`).
    pub mic_default: bool,
    /// The power-up loop tests' wiring (`ngfxe_ip_upp::stwire`), where the board has its nets. Its line latches follow
    /// `FIFCTLR` (`Devs::mirror_lines`); its read filter covers PUP's status reads and the MBUS pad's pin-direct reads.
    pub stwire: Option<Box<ngfxe_ip_upp::stwire::StWire>>,
    /// The SIM card in the holder, where the run fits one (`--sim`).
    pub(crate) card: Option<Box<crate::ports::Card>>,
    /// The memory card in its slot, where the session lays one (`crate::card`).
    pub(crate) slot: Option<Box<crate::card::CardSlot>>,
    /// The NOR die.
    pub nor: NorAttach,
    /// The NAND's adapter.
    pub nand: NandAdapter,
    /// The trace window.
    pub osmo: Option<Osmo>,
    /// The first access to a refused block; the run stops at the step's tail.
    pub refused: Option<RefusedAccess>,
    /// Lines a sink printed with no `Effects` at hand, in order.
    pub lines: Vec<Diag>,
    /// The fabric's selector, copied for the DSPs' bus (`crate::dsp_bus`): not state.
    pub running: u8,
    /// The MCU's quiet accesses' rows that are on (`crate::mcu_quiet`, the switch `mcu-quiet`); none: off. Not state.
    pub(crate) mcu_quiet: u8,
    /// While that rule is on: the device accesses taken, those of them declared quiet, and the CTSI's among those. Not
    /// state.
    pub(crate) quiet_counts: (u32, u32, u32),
    /// The row of the last access declared quiet. Not state.
    pub(crate) quiet_row: crate::mcu_quiet::Row,
    /// The blocks whose due the accesses since the window was last weighed may have moved (`crate::dues`). Not state.
    pub(crate) due_moved: u16,
}

impl Devs {
    /// `net` raised.
    pub fn raise(&mut self, net: NetId) {
        raise_into(&mut self.ctsi, &mut self.icv, &mut self.ficv, &mut self.lines, net);
    }

    /// `net` lowered.
    pub fn lower(&mut self, net: NetId) {
        lower_into(&mut self.ctsi, &mut self.icv, &mut self.ficv, net);
    }

    /// Whether the firmware waits for the panel's next frame: its tearing line on, and that interrupt enabled.
    pub(crate) fn waits_for_tearing(&self) -> bool {
        let (bank, bit) = wiring::TEARING_LINE;
        (self.icv.mask[bank as usize] >> bit) & 1 != 0 && self.panel.as_deref().is_some_and(|p| p.lcd.tearing())
    }

    /// The camera port's line into the FIQ controller as it stands: after every access to the port and every picture,
    /// as the dispatcher reads the controller right after the port's handler.
    pub(crate) fn camera_line(&mut self) {
        let (bank, bit) = wiring::CCP_LINE;
        if self.ccp.asserted() {
            let _ = self.ficv.raise(bank, bit);
        } else {
            self.ficv.lower(bank, bit);
        }
    }

    /// Copies `FIFCTLR` into the loop wiring's connection-test latches: bits 0–9 to lines 0–9 (TESTIF's `TIFCTLPC`),
    /// bits 10–12 to lines 12–14 (`TIFCTHPC` bits 0–2) \[C:fw: 05.50's per-pin tables at `0x74309C` give the FIFCTLR
    /// bit per pin, rows 10 and 11 empty\].
    pub(crate) fn mirror_lines(&mut self) {
        let Some(w) = self.stwire.as_deref_mut() else { return };
        let ctl = self.funcif.reg[(ngfxe_ip_tiku::funcif::FIFCTLR / 2) as usize];
        let t = &mut w.testif.tif;
        t[(ngfxe_ip_upp::testif::TIFCTLPC / 2) as usize] = ctl & 0x03FF;
        t[(ngfxe_ip_upp::testif::TIFCTHPC / 2) as usize] = (ctl >> 10) & 0x0007;
    }

    /// Records `a` in [`Devs::refused`] unless an access is already held; reads 0.
    fn refuse(&mut self, name: &'static str, what: &'static str, a: &Access, write: bool) -> u32 {
        if self.refused.is_none() {
            self.refused = Some(RefusedAccess {
                name,
                what,
                off: a.off,
                pc: a.origin.pc,
                write,
            });
        }
        0
    }

    /// The CTSI's access `a` with its ports (keyboard acknowledge, SIM UART clock, reset latch): writes `value`, or
    /// reads. Returns the value read, 0 for a write.
    #[inline(always)]
    fn ctsi_io(&mut self, a: &Access, value: Option<u32>, fx: &mut Effects) -> u32 {
        let mut p = ctsi::Ports {
            ack: crate::ports::KbdAck(&mut self.uif),
            sim_clock: crate::ports::SimClock(&mut self.simif, self.card.as_deref_mut()),
            regevent: (),
            resetpath: &mut self.latch,
        };
        match value {
            Some(v) => {
                self.ctsi.write_with(a, v, fx, &mut p);
                0
            }
            None => self.ctsi.read_with(a, fx, &mut p),
        }
    }

    /// PUP's access `a` with the GenIO pins' board, as [`Devs::ctsi_io`].
    #[inline(always)]
    fn pup_io(&mut self, a: &Access, value: Option<u32>, fx: &mut Effects) -> u32 {
        let mut b = Genio {
            accif: &mut self.accif,
            ir: self.ir,
            panel: self.panel.as_deref_mut(),
            stwire: self.stwire.as_deref_mut(),
            uem: &self.uem,
            radio: &mut self.radio,
            camera: self.camera.as_deref_mut(),
            bt: self.bt.as_deref().map(|b| b.pins),
            accline: self.accline.as_deref_mut(),
        };
        match value {
            Some(v) => {
                self.pup.write_with(a, v, fx, &mut b);
                0
            }
            None => self.pup.read_with(a, fx, &mut b),
        }
    }

    /// One read of device `dev`.
    pub(crate) fn read_dev(&mut self, dev: DevId, a: &Access, stores: &mut Stores, fx: &mut Effects) -> u32 {
        match dev {
            id::OSMO => return self.osmo.as_mut().map_or(0, |o| Device::read(o, a, fx)),
            id::NOR => {
                return Device::read(
                    &mut NorDev {
                        att: &mut self.nor,
                        stores,
                    },
                    a,
                    fx,
                );
            }
            d if d == id::API_RAM[0] || d == id::API_RAM[1] => {
                let s = self.api_ram[usize::from(d != id::API_RAM[0])];
                return ApiWindow::read(stores.bytes(s), a.off, a.width);
            }
            id::NAND => {
                return Device::read(
                    &mut NandDev {
                        nand: &mut self.nand,
                        stores,
                    },
                    a,
                    fx,
                );
            }
            id::RHEA_ADSP => return Device::read(&mut self.rhea[1], a, fx),
            id::XFER_ADSP => return Device::read(&mut self.xfer, a, fx),
            _ => {}
        }
        let Some(b) = BLOCKS.get(usize::from(dev.0)) else {
            return 0;
        };
        match b.answer {
            Answer::Ctsi => self.ctsi_io(a, None, fx),
            Answer::Pup => self.pup_io(a, None, fx),
            // the TIKU revision: `UIFCSTR` bit 0 is set while the interface runs
            Answer::Uif if ngfxe_ip_upp::uif::codec::owns(a.off) => {
                ngfxe_ip_upp::uif::codec::tiku::read(&mut self.codec, a, crate::masters::ADSP)
            }
            Answer::Uif => self.uif.read_with(a, fx, &mut UifPorts::none()),
            Answer::Accif => crate::bluetooth::read(self.bt.as_deref_mut(), a, fx)
                .unwrap_or_else(|| crate::infrared::read(&mut self.accif, a, fx)),
            Answer::Simif => Device::read(&mut self.simif, a, fx),
            Answer::Pll(k) => Device::read(&mut self.pll[usize::from(k)], a, fx),
            Answer::Sti => Device::read(&mut self.sti, a, fx),
            Answer::DspMif(k) => Device::read(&mut self.dspmif[usize::from(k)], a, fx),
            Answer::Mmi(k) => Device::read(&mut self.mmi[usize::from(k)], a, fx),
            Answer::Api(k) => Device::read(&mut self.api[usize::from(k)], a, fx),
            Answer::Rhea(k) => Device::read(&mut self.rhea[usize::from(k)], a, fx),
            Answer::DspTimer => Device::read(&mut self.dsptimer, a, fx),
            Answer::DspSio => Device::read(&mut self.dspsio, a, fx),
            Answer::Pcm => Device::read(&mut self.pcm, a, fx),
            Answer::Funcif => Device::read(&mut self.funcif, a, fx),
            Answer::Tc => Device::read(&mut self.tc, a, fx),
            Answer::Brain => Device::read(&mut self.brain, a, fx),
            Answer::Icv => Device::read(&mut self.icv, a, fx),
            Answer::Ficv => Device::read(&mut self.ficv, a, fx),
            Answer::Sdma => Device::read(&mut self.sdma, a, fx),
            Answer::Counter(k) => Device::read(&mut self.counters[usize::from(k)], a, fx),
            Answer::Gpio(k) => self.gpio[usize::from(k)].read_with(a, fx, &mut gpio::NoBoard),
            Answer::Mmc => self.mmc_read(a, fx),
            Answer::Ccp => {
                let v = Device::read(&mut self.ccp, a, fx);
                self.camera_line();
                v
            }
            Answer::Dif => self.dif.read_with(a, fx, &mut PanelPort(self.panel.as_deref_mut())),
            Answer::Usb => {
                let v = Device::read(&mut self.usb.chip, a, fx);
                self.usb.lines(&mut self.icv);
                v
            }
            Answer::Gprscip => Device::read(&mut self.gprscip, a, fx),
            Answer::C349 => Device::read(&mut *self.c349, a, fx),
            Answer::Mfi => Device::read(&mut *self.mfi, a, fx),
            Answer::Scu => Device::read(&mut self.scu, a, fx),
            Answer::Coder => Device::read(&mut self.coder, a, fx),
            Answer::Latches(k) => Device::read(&mut self.latches[usize::from(k)], a, fx),
            Answer::Refused(what) => self.refuse(b.name, what, a, false),
        }
    }

    /// One write to device `dev`.
    pub(crate) fn write_dev(&mut self, dev: DevId, a: &Access, value: u32, stores: &mut Stores, fx: &mut Effects) {
        match dev {
            id::OSMO => {
                if let Some(o) = self.osmo.as_mut() {
                    // the window takes a wide store MSB first (the UPP's big-endian order); this MCU stores LSB
                    // first \[C:run: the firmware's texts read correctly so\]
                    let bytes = match a.width {
                        Width::W8 => value,
                        Width::W16 => u32::from((value as u16).swap_bytes()),
                        Width::W32 => value.swap_bytes(),
                    };
                    Device::write(o, a, bytes, fx);
                    let _ = o.take_closed();
                }
                return;
            }
            id::NOR => {
                Device::write(
                    &mut NorDev {
                        att: &mut self.nor,
                        stores,
                    },
                    a,
                    value,
                    fx,
                );
                return;
            }
            d if d == id::API_RAM[0] || d == id::API_RAM[1] => {
                let k = usize::from(d != id::API_RAM[0]);
                let s = self.api_ram[k];
                ApiWindow::write(stores.bytes_mut(s), a.off, a.width, value);
                // the DSP will read it
                fx.touch();
                // a post raises the DSP's "there is mail" while mail waits (`crate::mail`)
                let m = crate::mail::MAIL[k];
                if crate::mail::covers(a.off, u32::from(a.width.bytes()), m.cursors + crate::mail::POST) {
                    let api = stores.bytes(s);
                    let head = crate::mail::cursor(api, m.cursors, crate::mail::POST);
                    if head < m.rings.0 && head != crate::mail::cursor(api, m.cursors, crate::mail::TOOK) {
                        let _ = self.ctsi.raise_at(m.dsp_in.0, m.dsp_in.1);
                        self.mail[k].n_in += 1;
                    }
                }
                return;
            }
            id::NAND => {
                Device::write(
                    &mut NandDev {
                        nand: &mut self.nand,
                        stores,
                    },
                    a,
                    value,
                    fx,
                );
                return;
            }
            id::RHEA_ADSP => {
                ngfxe_ip_lead3::rhea::tiku::write(&mut self.rhea[1], a, value, fx);
                return;
            }
            id::XFER_ADSP => {
                Device::write(&mut self.xfer, a, value, fx);
                return;
            }
            _ => {}
        }
        let Some(b) = BLOCKS.get(usize::from(dev.0)) else {
            return;
        };
        match b.answer {
            Answer::Ctsi => {
                // a DSP taking the doorbell its peer rang on their mailbox: the peer's answer (`crate::mail::DSPS`)
                let k = usize::from(a.master == crate::masters::ADSP);
                let d = crate::mail::DSPS.side(k);
                let taken = a.off & !1 == ctsi::tiku::IIDR9
                    && (k == 1 || a.master == crate::masters::CDSP)
                    && u32::from(self.ctsi.pending_word(d.own_in.0 as usize)) & value & (1 << d.own_in.1) != 0;
                self.ctsi_io(a, Some(value), fx);
                if taken {
                    let _ = self.ctsi.raise_at(d.peer_took.0, d.peer_took.1);
                    self.dsps_mail[k].n_took += 1;
                    fx.touch();
                }
            }
            Answer::Pup => {
                self.pup_io(a, Some(value), fx);
                if let Some(p) = self.panel.as_deref() {
                    p.drive_tearing(&mut self.gpio);
                }
                self.usb_follow();
            }
            Answer::Uif if ngfxe_ip_upp::uif::codec::owns(a.off) => {
                // A-DSP earpiece words come in pairs; the codec takes each pair's mean (`crate::codec`)
                if a.off & !1 == ngfxe_ip_upp::uif::codec::CRDB && a.master == crate::masters::ADSP {
                    if let Some(w) = self.stereo.word(value as u16) {
                        self.codec.write(a, u32::from(w), crate::masters::ADSP);
                    }
                    return;
                }
                self.codec.write(a, value, crate::masters::ADSP);
                // a start or a stop moves the interface's due
                fx.touch();
            }
            Answer::Uif => self.uif.write_with(a, value, fx, &mut UifPorts::none()),
            Answer::Accif => crate::bluetooth::write(self.bt.as_deref_mut(), &mut self.accif, a, value, fx),
            Answer::Simif => Device::write(&mut self.simif, a, value, fx),
            Answer::Pll(k) => Device::write(&mut self.pll[usize::from(k)], a, value, fx),
            Answer::Sti => Device::write(&mut self.sti, a, value, fx),
            Answer::DspMif(k) => Device::write(&mut self.dspmif[usize::from(k)], a, value, fx),
            Answer::Mmi(k) => Device::write(&mut self.mmi[usize::from(k)], a, value, fx),
            Answer::Api(k) => Device::write(&mut self.api[usize::from(k)], a, value, fx),
            Answer::Rhea(k) => ngfxe_ip_lead3::rhea::tiku::write(&mut self.rhea[usize::from(k)], a, value, fx),
            Answer::DspTimer => Device::write(&mut self.dsptimer, a, value, fx),
            Answer::DspSio => Device::write(&mut self.dspsio, a, value, fx),
            Answer::Pcm => Device::write(&mut self.pcm, a, value, fx),
            Answer::Funcif => {
                Device::write(&mut self.funcif, a, value, fx);
                self.mirror_lines();
                self.usb_follow();
            }
            Answer::Tc => Device::write(&mut self.tc, a, value, fx),
            Answer::Brain => Device::write(&mut self.brain, a, value, fx),
            Answer::Icv => {
                Device::write(&mut self.icv, a, value, fx);
                if self.waits_for_tearing() {
                    // the panel's next pulse is due
                    fx.touch();
                }
            }
            Answer::Ficv => Device::write(&mut self.ficv, a, value, fx),
            Answer::Sdma => Device::write(&mut self.sdma, a, value, fx),
            Answer::Counter(k) => Device::write(&mut self.counters[usize::from(k)], a, value, fx),
            Answer::Gpio(k) => {
                self.gpio[usize::from(k)].write_with(a, value, fx, &mut gpio::NoBoard);
                crate::ports::after_gpio(self.tuner.as_mut(), &mut self.gpio, fx);
                self.card_supply();
            }
            Answer::Mmc => self.mmc_write(a, value, fx),
            Answer::Ccp => {
                Device::write(&mut self.ccp, a, value, fx);
                self.camera_line();
            }
            Answer::Dif => {
                self.dif
                    .write_with(a, value, fx, &mut PanelPort(self.panel.as_deref_mut()));
                if let Some(p) = self.panel.as_deref() {
                    p.drive_tearing(&mut self.gpio);
                }
            }
            Answer::Usb => {
                Device::write(&mut self.usb.chip, a, value, fx);
                self.usb.lines(&mut self.icv);
            }
            Answer::Gprscip => Device::write(&mut self.gprscip, a, value, fx),
            Answer::C349 => Device::write(&mut *self.c349, a, value, fx),
            // a SIO-A frame to the power chip's DBUS target, or a write the FSMs see: hear up to the write first and
            // take the transmit window's samples before it
            Answer::Mfi => {
                let now = ngfxe_ip_upp::clock::ticks(a.time);
                self.before_rf_write(now, fx);
                self.radio_tx_take(now.saturating_sub(1));
                self.mfi.write_bus(a, value, fx, &mut DbusPort(&mut self.dbus));
            }
            // a frame on the RF bus to the board's RF die: hear up to the write first
            Answer::Scu => {
                self.before_rf_write(ngfxe_ip_upp::clock::ticks(a.time), fx);
                self.scu
                    .write_bus(a, value, fx, &mut crate::radio::RfPort(self.radio.helgo.as_mut()));
            }
            Answer::Coder => Device::write(&mut self.coder, a, value, fx),
            Answer::Latches(k) => Device::write(&mut self.latches[usize::from(k)], a, value, fx),
            Answer::Refused(what) => {
                self.refuse(b.name, what, a, true);
            }
        }
    }

    /// A side-effect-free read for debuggers.
    fn peek_dev(&self, dev: DevId, off: u32, w: Width) -> Option<u32> {
        match dev {
            id::OSMO => return self.osmo.as_ref().and_then(|o| Device::peek(o, off, w)),
            id::NOR => return None,
            id::NAND => return self.nand.peek(off, w),
            id::RHEA_ADSP => return Device::peek(&self.rhea[1], off, w),
            id::XFER_ADSP => return Device::peek(&self.xfer, off, w),
            _ => {}
        }
        match BLOCKS.get(usize::from(dev.0))?.answer {
            Answer::Ctsi => self
                .ctsi
                .part
                .peek(off)
                .or_else(|| Device::peek(&self.ctsi.ctsi, off, w)),
            Answer::Pup => {
                let line = self.accline.as_deref().map(|l| l as &dyn AccLinePort);
                Some(self.pup.peek_with(off, line))
            }
            Answer::Uif if ngfxe_ip_upp::uif::codec::owns(off) => Some(self.codec.peek(off)),
            Answer::Uif => Some(self.uif.peek_with::<ngfxe_ip_upp::uif::NoPanel>(off, None)),
            Answer::Accif => {
                crate::bluetooth::peek(self.bt.as_deref(), off).or_else(|| Device::peek(&self.accif, off, w))
            }
            Answer::Simif => Device::peek(&self.simif, off, w),
            Answer::Pll(k) => Device::peek(&self.pll[usize::from(k)], off, w),
            Answer::Sti => Device::peek(&self.sti, off, w),
            Answer::DspMif(k) => Device::peek(&self.dspmif[usize::from(k)], off, w),
            Answer::Mmi(k) => Device::peek(&self.mmi[usize::from(k)], off, w),
            Answer::Api(k) => Device::peek(&self.api[usize::from(k)], off, w),
            Answer::Rhea(k) => Device::peek(&self.rhea[usize::from(k)], off, w),
            Answer::DspTimer => Device::peek(&self.dsptimer, off, w),
            Answer::DspSio => Device::peek(&self.dspsio, off, w),
            Answer::Pcm => Device::peek(&self.pcm, off, w),
            Answer::Funcif => Device::peek(&self.funcif, off, w),
            Answer::Tc => Device::peek(&self.tc, off, w),
            Answer::Brain => Device::peek(&self.brain, off, w),
            Answer::Icv => Device::peek(&self.icv, off, w),
            Answer::Ficv => Device::peek(&self.ficv, off, w),
            Answer::Sdma => Device::peek(&self.sdma, off, w),
            Answer::Counter(k) => Device::peek(&self.counters[usize::from(k)], off, w),
            Answer::Gpio(k) => Device::peek(&self.gpio[usize::from(k)], off, w),
            Answer::Mmc => Device::peek(&self.mmc, off, w),
            Answer::Ccp => Device::peek(&self.ccp, off, w),
            Answer::Dif => Device::peek(&self.dif, off, w),
            Answer::Usb => Device::peek(&self.usb.chip, off, w),
            Answer::Gprscip => Device::peek(&self.gprscip, off, w),
            Answer::C349 => Device::peek(&*self.c349, off, w),
            Answer::Mfi => Device::peek(&*self.mfi, off, w),
            Answer::Scu => Device::peek(&self.scu, off, w),
            Answer::Coder => Device::peek(&self.coder, off, w),
            Answer::Latches(k) => Device::peek(&self.latches[usize::from(k)], off, w),
            Answer::Refused(_) => None,
        }
    }
}

/// What a drain applies to: the models the nets reach (a split borrow) and the node's view (the space the NOR flips).
pub struct Fabric<'a> {
    /// The CTSI.
    pub ctsi: &'a mut TikuCtsi,
    /// The IRQ controller.
    pub icv: &'a mut Icv,
    /// The FIQ controller.
    pub ficv: &'a mut Icv,
    /// The MCU's view.
    pub view: &'a mut View<Le>,
    /// Where an unknown net's line goes.
    pub lines: &'a mut Vec<Diag>,
}

impl EffectSink for Fabric<'_> {
    fn raise(&mut self, net: NetId) {
        raise_into(self.ctsi, self.icv, self.ficv, self.lines, net);
    }
    fn lower(&mut self, net: NetId) {
        lower_into(self.ctsi, self.icv, self.ficv, net);
    }
    fn bus_change(&mut self, change: BusChange) {
        self.view.apply(&change);
    }
}

/// Sets the bit `net` names in its bank; an unknown net or line queues a stderr line.
fn raise_into(ctsi: &mut TikuCtsi, icv: &mut Icv, ficv: &mut Icv, lines: &mut Vec<Diag>, net: NetId) {
    let r = match wiring::net(net) {
        Net::Source(id) => ctsi.ctsi.raise_source(id).map_err(|e| alloc::format!("{e}")),
        Net::Icv(bank, bit) => raise_line(icv, bank, bit),
        Net::Ficv(bank, bit) => raise_line(ficv, bank, bit),
    };
    if let Err(text) = r {
        lines.push(Diag::Line {
            stream: Stream::Stderr,
            text,
        });
    }
}

/// Raises a controller's line. An edge line's block raises a command, so the line is raised and lowered at once and
/// each raise latches its request; a level line stays high until its block lowers it (the timers',
/// [`wiring::timer`]). The CTSI's cascades are levels too, driven by `Fab::lines`.
fn raise_line(c: &mut Icv, bank: u32, bit: u32) -> Result<(), alloc::string::String> {
    c.raise(bank, bit).map_err(|e| alloc::format!("{e}"))?;
    if c.edge[bank as usize] & (1 << bit) != 0 {
        c.lower(bank, bit);
    }
    Ok(())
}

/// `net` lowered.
fn lower_into(ctsi: &mut TikuCtsi, icv: &mut Icv, ficv: &mut Icv, net: NetId) {
    match wiring::net(net) {
        Net::Source(id) => ctsi.ctsi.lower_source(id),
        Net::Icv(bank, bit) => icv.lower(bank, bit),
        Net::Ficv(bank, bit) => ficv.lower(bank, bit),
    }
}

/// The part's bus errors: an undecoded address aborts \[S\], a fetch nothing backs aborts; a read-only or width fault
/// is counted, not refused \[U\].
#[must_use]
pub fn bus_fault(kind: BusFaultKind) -> Option<BusFault> {
    match kind {
        BusFaultKind::Undecoded => Some(BusFault {
            abort: true,
            source: "no block or memory of the TIKU line decodes it",
        }),
        BusFaultKind::Fetch => Some(BusFault {
            abort: true,
            source: "a fetch nothing executable decodes",
        }),
        BusFaultKind::ReadOnly | BusFaultKind::Width => None,
    }
}

impl DeviceSet for Devs {
    /// One read, declared quiet where it is (`crate::mcu_quiet`), the blocks whose due it may move marked
    /// (`crate::dues`).
    fn read(&mut self, dev: DevId, a: &Access, stores: &mut Stores, fx: &mut Effects) -> u32 {
        self.due_moved |= crate::dues::of(dev, false);
        let Some(b) = self.quiet_before(dev, a, fx) else {
            return self.read_dev(dev, a, stores, fx);
        };
        let v = self.read_dev(dev, a, stores, fx);
        self.quiet_after(b, fx);
        v
    }
    /// One write, declared quiet where it is (`crate::mcu_quiet`), the blocks whose due it may move marked
    /// (`crate::dues`).
    fn write(&mut self, dev: DevId, a: &Access, value: u32, stores: &mut Stores, fx: &mut Effects) {
        self.due_moved |= crate::dues::of(dev, true);
        let b = self.quiet_before(dev, a, fx);
        self.write_dev(dev, a, value, stores, fx);
        if let Some(b) = b {
            self.quiet_after(b, fx);
        }
    }
    fn raise(&mut self, net: NetId) {
        Devs::raise(self, net);
    }
    fn lower(&mut self, net: NetId) {
        Devs::lower(self, net);
    }
    fn bus_fault(&mut self, kind: BusFaultKind, _: &AccessCtx, _: u32, _: u8, _: bool) -> Option<BusFault> {
        bus_fault(kind)
    }
    fn peek(&self, dev: DevId, off: u32, width: Width) -> Option<u32> {
        self.peek_dev(dev, off, width)
    }
}

/// MFI's SIO-A port: the power chip's DBUS target.
struct DbusPort<'a>(&'a mut Dbus);

impl mfi::DbusTarget for DbusPort<'_> {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.0.transfer(addr, bits, data)
    }
}
