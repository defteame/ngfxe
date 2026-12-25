// SPDX-License-Identifier: MPL-2.0

//! The node's devices: the models by the SoC table's rows ([`crate::answer`]), the NOR dies' attaches, and their
//! dispatch by device id.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_bts::Network;
use ngfxe_emu_bus::{BusFault, BusFaultKind, DevId, Device, DeviceSet, Fidelity, Rung, Stores};
use ngfxe_emu_core::trace::tag;
use ngfxe_emu_core::visit::visit_fact;
use ngfxe_emu_core::{Access, AccessCtx, BusChange, Ctx, EffectSink, Effects, NetId, StoreId, TraceRec, Width};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_ip_lead3::dma::{Dma, LocalMap};
use ngfxe_ip_lead3::pcm::PcmPort;
use ngfxe_ip_lead3::rhea::Rhea;
use ngfxe_ip_tiku::tc::Tc;
use ngfxe_ip_upp::accif::Accif;
use ngfxe_ip_upp::coder::Coder;
use ngfxe_ip_upp::ctsi::{self, Ctsi, CtsiPorts};
use ngfxe_ip_upp::dspmif::DspMif;
use ngfxe_ip_upp::dspmif::wd2::McuCtrl2;
use ngfxe_ip_upp::lead3mmi::Lead3Mmi;
use ngfxe_ip_upp::mdi::irq::MdiIrq;
use ngfxe_ip_upp::mdi::sm::MdiSm;
use ngfxe_ip_upp::mfi::Mfi;
use ngfxe_ip_upp::pll::Pll;
use ngfxe_ip_upp::pup::{Pup, PupPorts};
use ngfxe_ip_upp::scu::Scu;
use ngfxe_ip_upp::simif::Simif;
use ngfxe_ip_upp::sti::Sti;
use ngfxe_ip_upp::stwire::{StWire, UemPort};
use ngfxe_ip_upp::testif::wd2::TestIfWd2;
use ngfxe_ip_upp::uif::Uif;
use ngfxe_ip_upp::uif::cbus::{CbusTarget, CbusTransfer};
use ngfxe_ip_wd2::ccp::Ccp;
use ngfxe_ip_wd2::dif::Dif;
use ngfxe_ip_wd2::gpio::{self, Gpio};
use ngfxe_ip_wd2::mmc::Mmc;
use ngfxe_ip_wd2::sdma::Sdma;
use ngfxe_ip_wd2::sysctl::SysCtl;
use ngfxe_ip_wd2::sysicv::SysIcv;
use ngfxe_ip_wd2::systimer::SysTimers;
use ngfxe_part_mem::nor::{NorAttach, NorDev};
use ngfxe_part_power::Zocus;
use ngfxe_part_rf::RfDie;
use ngfxe_part_trace::Osmo;
use ngfxe_part_trace::osmo::CMD_PORT;
use ngfxe_part_wireless::controller::Controller;
use ngfxe_pmic_uem::Transfer;
use ngfxe_pmic_uem::Uem;
use ngfxe_pmic_uem::dbus::Dbus;
use ngfxe_subsys_lead3::rx::RxAir;
use ngfxe_subsys_radio::{CellAir, RxDelay};

use crate::answer::{Answer, of_row};
use crate::api::ApiWindow;
use crate::battery::PowerPeers;
use crate::catchall::CatchAll;
use crate::codec::Sound;
use crate::keys::{PinColumns, join};
use crate::map::BLOCKS;
use crate::outputs::Lights;
use crate::panel::PanelOnDif;
use crate::sim::{Card, SimSide};
use crate::wiring::{self, Net};

/// The devices' known-limitations rows: the order the trace window's bytes take from a wide store; the UPP's STI and PUP
/// on this die; the UPP's MFI on the DSP's side; the MCU's clock stop.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the UPP's MFI on the DSP's side, its SIO-A to the power chip's DBUS target: its paths and FSMs run by the UPP's
    // rules with TIKU's sequencer facts; in a call the transmit program's entry 0x58, a stack word, may retune the RF
    // die off the air
    Fidelity {
        device: "mfi",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the board's RF die behind the UPP's SCU, its reset line no GPIO's: out of reset from power-on; a frame the DSP
    // queues in SCU for a set time is not sent
    Fidelity {
        device: "rf-die",
        rung: Rung::L0,
        target: Rung::L1,
    },
    // the trace window takes a wide store least significant byte first: the text reads right, the cellular software's
    // byte-swapped binary blocks print word-reversed
    Fidelity {
        device: "trace-order",
        rung: Rung::L0,
        target: Rung::L1,
    },
    // the UPP's STI window as this die's: its registers stores, STICR0's bit 8 read set
    Fidelity {
        device: "sti",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // The UPP's PUP as the 2G body's. GenIO key inputs drive the routed edges. Other board inputs are incomplete.
    Fidelity {
        device: "pup",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the MCU's clock stop in the cellular software's sleeps (crate::idle), read from its code: restarted at once by an
    // interrupt, the other clocks the deep sleep names left running
    Fidelity {
        device: "idle-gate",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the accessory interface's third port: the 7610's Bluetooth chip's (crate::bluetooth::uart), a byte-time a byte,
    // its transmit interrupt after each count of bytes; the 6600's Bluetooth module's voice (crate::voice), a word
    // every 125 µs
    Fidelity {
        device: "lport",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The device id of the NOR die on bank `k`: past the rows', a row's id being its index in [`BLOCKS`].
#[must_use]
pub const fn nor_id(k: usize) -> DevId {
    DevId((BLOCKS.len() + k) as u16)
}

/// The models. Boxed by the fabric: no build frame holds them by value.
pub struct Devs {
    /// The NOR dies, one a bank, in base order.
    pub nor: Vec<NorAttach>,
    /// The memory controller.
    pub tc: Tc,
    /// The system controller.
    pub sysctl: SysCtl,
    /// The IRQ controller.
    pub icv: SysIcv,
    /// The FIQ controller.
    pub ficv: SysIcv,
    /// The six timers.
    pub timers: SysTimers,
    /// The 2G body's CTSI: its interrupt banks, MCU timer and sleep clock counter (boxed: the model is large).
    pub ctsi: Box<Ctsi>,
    /// A chip reset the software asked through CTSIARR and the step's tail has not yet made.
    pub chip_reset: ChipReset,
    /// The accessory interface: the FBUS UART and the IrDA path (boxed: the model is large).
    pub accif: Box<Accif>,
    /// SIMIF: the SIM UART, the UPP's block.
    pub simif: Simif,
    /// The SIM card in the holder, where the run fits one ([`crate::sim`]).
    pub card: Option<Box<Card>>,
    /// PUP: the GenIO pins' banks and the MBUS USART, the UPP's block (boxed: no build frame holds it by value).
    pub pup: Box<Pup>,
    /// TESTIF: WD2's revision of the UPP's test interface.
    pub testif: TestIfWd2,
    /// The power-up loop tests' wiring (`ngfxe_ip_upp::stwire`), where the board has its nets: its line latches follow
    /// TESTIF's ([`TestIfWd2::mirror`]), its read filter covers PUP's status reads and the MBUS pad's pin-direct reads.
    /// Boxed: no build frame holds it by value.
    pub stwire: Option<Box<StWire>>,
    /// STI: the UPP's window, `STICR0`'s bit 8 read set.
    pub sti: Sti,
    /// MCUPLL.
    pub pll: Pll,
    /// DSPPLL.
    pub dsppll: Pll,
    /// ACCPLL.
    pub accpll: Pll,
    /// DSPMIF.
    pub dspmif: DspMif,
    /// The MCU's last `DSP_DMIfCtrlR2` write, which holds or releases the DSP (`ngfxe_ip_upp::dspmif::wd2`).
    pub dsp_hold: McuCtrl2,
    /// LEAD3MMI's latches.
    pub lead3mmi: Lead3Mmi,
    /// UIF, with its CBUS master.
    pub uif: Box<Uif>,
    /// The phone's sound: UIF's codec interface in LLE mode, and the mixer ([`crate::codec`]).
    pub sound: Sound,
    /// The microphone (`crate::codec`): a `--mic` file, the built-in sample, the host's live sound, or silence. Not
    /// state: a file or the sample is heard by the codec's frame count, a live sound as it comes.
    pub mic: ngfxe_part_audio::Mic,
    /// The microphone's default is the built-in sample (`crate::config::Wd2Options::mic_sample`).
    pub mic_default: bool,
    /// The built-in sounds the host gave (`crate::sounds`): never state.
    pub sounds: ngfxe_emu_core::surface::SoundStore,
    /// The GenIO line that has the loudspeaker's amplifier on, where one is behind the power chip's HF output: wiring,
    /// not state.
    pub(crate) loudspeaker: Option<u32>,
    /// The power chip, on the CBUS.
    pub uem: Box<Uem>,
    /// The battery behind it ([`crate::battery`]).
    pub pack: ngfxe_part_power::Pack,
    /// The current gauge beside it on the CBUS, where the board fits one.
    pub zocus: Option<Zocus>,
    /// The gauge's interrupt, where the board wires its pin ([`crate::gauge`]).
    pub(crate) gauge_irq: Option<crate::gauge::GaugeIrq>,
    /// The Bluetooth module on the same lines, where the board fits one there ([`crate::bluetooth`]).
    pub(crate) bluetooth: Option<Box<crate::bluetooth::Bluetooth>>,
    /// The Bluetooth chip on the accessory interface's third port, where the board fits one there
    /// ([`crate::bluetooth::uart`]).
    pub(crate) bluetooth_uart: Option<Box<crate::bluetooth::uart::UartBluetooth>>,
    /// The USB controller on the flash bus and its connector, where the board fits one ([`crate::usb`]).
    pub(crate) usb: Option<Box<crate::usb::Usb>>,
    /// The board's lights on the power chip's outputs (`crate::outputs`): wiring, not state.
    pub(crate) lights: Lights,
    /// The DMA: its eight channels' registers; a channel the request select routes to the display port moves at once
    /// (`crate::fabric`). Boxed: no build frame holds it by value.
    pub sdma: Box<Sdma>,
    /// The display port.
    pub dif: Dif,
    /// The PDA GPIO's one bank (boxed: no build frame holds it by value).
    pub gpio: Box<Gpio>,
    /// The card port's registers.
    pub mmc: Mmc,
    /// The memory card's slot on the port's bus, and the card in it where the session lays one ([`crate::card`]).
    pub slot: Box<crate::card::CardSlot>,
    /// The camera port.
    pub ccp: Ccp,
    /// The camera module on its pins, where the board fits one and the run one (`crate::camera`).
    pub(crate) camera: crate::camera::Fitted,
    /// The IrDA transceiver's shutdown line, where the board fits one ([`crate::infrared`]): wiring.
    pub(crate) ir: Option<crate::infrared::Infrared>,
    /// The board's keys whose column is a GPIO line, and which are held ([`crate::keys`]).
    pub cols: PinColumns,
    /// The GPIO lines whose interrupt sources follow their levels: those the board's direct keys ground and the current
    /// gauge's interrupt line (wiring).
    pub pins: Vec<u8>,
    /// The panel behind it (boxed: its RAM and the transport).
    pub panel: Box<PanelOnDif>,
    /// The trace window's OSMO part, where the run maps it (`--no-osmo` leaves the row to the catch-all).
    pub osmo: Option<Osmo>,
    /// The API RAM's store, in the DSP's order ([`crate::api`]).
    pub api_ram: StoreId,
    /// The blocks only the DSP reaches (no MCU code does).
    pub lle: Option<Box<DspSide>>,
    /// The network the radio camps on: the world's, handed to the node as the radio layer's port. Whether the radio
    /// hears a cell is [`DspSide::cell`]'s: `--net off` still builds the network.
    pub net: Box<dyn Network>,
    /// The rows no model answers.
    pub catch: CatchAll,
}

/// The blocks only the DSP reaches, each the UPP's model of the 2G body's block at its offset on this die (built in
/// every build; without LLE mode no DSP reaches them, and no MCU code does):
///
/// - the modem front end (the UPP's MFI at its UPP8M offset), whose SIO-A the DSP's code polls and drives before its
///   `main` goes on, and the power chip's DBUS target behind it (`ngfxe_pmic_uem::dbus`) \[D: the same DSP program
///   family's SIO-A routines as the UPP's, polling `MFISIOAAR` bit 12; C:run: with a catch-all there the DSP's `main`
///   spins on the block\]; its receive and transmit paths and its FSMs run as the UPP's do (`crate::radio`), the
///   receiver hearing the cell's air through the radio's join, or the noise floor with no cell on the air
///   (known-limitations row `ngfxe-node-wd2::mfi`);
/// - the serial control unit (the UPP's SCU at TIKU's offset for it, which the UPP's model's own reading puts its
///   registers at), the RF bus's master, whose `SCUAR` bit 12 the DSP's `main` polls before its first transfer, and the
///   board's RF die behind it (`ngfxe-part-rf`'s Helgo or Mjoelner) \[D: the same RF initialisation as the
///   UPP's, polling `+0x002` bit 12; C:run: with a catch-all there `main` spins at `0x820999`\]; the die's reset line
///   (PUP's GenIO 6) is not wired: it is out of reset from power-on \[S\]. A frame the DSP queues for a set time
///   (`SCUSCLDR`, `SCUSCAR`, its time in the CTSI's `SCSBFTCR` \[C:fw: 4.0421.4's loader,
///   `0x8059DA`-`0x8059FE`\]) reaches a Mjoelner at the compare. It stays in the registers with a Helgo
///   (row `ngfxe-node-wd2::rf-die`);
/// - the burst coder (the UPP's CODER at its UPP8M offset, DSP ports `0x8180`-`0x8185`), the fire code's unit of
///   45.003 §4.1.2 the DSP checks each received block with and encodes each block it sends with \[C:run: with a
///   catch-all there every block the phone sent on the network carried forty parity bits of 1, the complement of the
///   zero words it read back, and every block it received read as good\];
/// - the megacell's RHEA bridge (`ngfxe-ip-lead3`'s latches at the UPP's offset, its row `RHEA`), whose idle
///   configuration the DSP's idle routine writes and reads back, and which the core reads as `IDLE` executes \[D: the
///   same idle routine as the UPP's; C:run: with a catch-all there the routine spins reading `RHEA_ICR` back at
///   `0x01B941`\];
/// - the megacell's DMA (`ngfxe-ip-lead3`'s at the UPP's ports), its words moved by the node (`crate::dma`) \[C:run:
///   with a catch-all there no transfer ends, so the DSP never idles again once it has started one: 4.0421.4 as the
///   phone first sends or receives packet data\];
/// - the megacell's serial port (`ngfxe-ip-lead3`'s with its frames), a Bluetooth headset's voice (`crate::voice`).
#[derive(Clone)]
pub struct DspSide {
    /// MFI.
    pub mfi: Mfi,
    /// The power chip's DBUS target.
    pub dbus: Dbus,
    /// SCU.
    pub scu: Scu,
    /// The burst coder.
    pub coder: Coder,
    /// The board's RF die, where it fits one.
    pub rf: Option<RfDie>,
    /// The noise floor MFI's receiver hears with no cell on the air.
    pub air: RxAir,
    /// The cell's air, with a cell on the air.
    pub cell: Option<Box<CellAir>>,
    /// The receive chain's delay line, on a board whose RF die names a delay.
    pub rx_delay: Option<Box<RxDelay>>,
    /// The RHEA bridge.
    pub rhea: Rhea,
    /// The DSP's own DMA (`crate::dma`).
    pub dma: Dma,
    /// The DSP's own serial port (`crate::voice`).
    pub pcm: PcmPort,
    /// The MDI's interrupt logic: the MCU's `0x405` and `0x406` from the DSP's cursors ([`crate::mdi`]).
    pub irq: MdiIrq,
    /// The MDI's state machines, in LLE mode: the DSP's m2d source from the MCU's posts ([`crate::mdi::sm`]).
    pub sm: Option<MdiSm>,
    /// The rings' layout (wiring).
    pub layout: ngfxe_mdi::Layout,
}

/// The board's radio chain as its RF die's part gives it.
pub(crate) struct RfChain {
    /// The die, where the board fits one.
    pub die: Option<RfDie>,
    /// MFI's transmit lead ([`ngfxe_ip_upp::mfi::tx`]), quarter bits.
    pub tx_lead: u64,
    /// The receive chain's delay, node ticks; `None`: none, and no delay line.
    pub rx_delay: Option<u64>,
}

impl DspSide {
    /// The blocks at reset, with the board's radio chain `rf`, the rings' `layout`, in LLE mode the MDI's state machines
    /// `sm`, and the die's `map` of the DMA's local port. MFI's clocks are the node's tick and the CTSI's system clock.
    pub(crate) fn new(
        rf: RfChain,
        cell: Option<Box<CellAir>>,
        layout: ngfxe_mdi::Layout,
        sm: Option<MdiSm>,
        map: LocalMap,
    ) -> DspSide {
        DspSide {
            mfi: Mfi::with_clocks(
                crate::masters::DSP,
                crate::TIME_BASE.step_hz(),
                u64::from(ctsi::SYS_HZ_DEFAULT),
                rf.tx_lead,
            )
            .with_fsm_facts(crate::radio::MFI_FSM),
            dbus: Dbus::new(),
            scu: Scu::new(crate::masters::DSP),
            coder: Coder::new(crate::masters::DSP),
            rf: rf.die,
            air: RxAir::default(),
            cell,
            rx_delay: rf.rx_delay.map(|ticks| Box::new(RxDelay::new(ticks))),
            rhea: Rhea::new(crate::masters::DSP),
            dma: Dma::with_map(crate::masters::DSP, crate::fabric::TPS, map),
            pcm: PcmPort::new(crate::masters::DSP, crate::TIME_BASE.step_hz(), crate::fabric::TPS),
            irq: crate::mdi::irq(layout),
            sm,
            layout,
        }
    }
}

/// The board on PUP's GenIO pins: the self-test wiring's read filter, where the board has its nets, and the camera
/// module's bus and the USB controller's inputs, which follow their pins after every write (`crate::camera`,
/// `crate::usb`). No other part on the pins follows them: the panel's reset, the RF die's lines and the Bluetooth chip's
/// are not wired.
struct Genio<'a> {
    /// The loop tests' wiring.
    stwire: Option<&'a mut StWire>,
    /// The power chip, whose registers the loops' enables read.
    uem: &'a Uem,
    /// The camera module, where one is fitted.
    camera: Option<&'a mut crate::camera::CameraPins>,
    /// The USB controller, where one is fitted.
    usb: Option<&'a mut crate::usb::Usb>,
}

/// The power chip's registers for the loops' enables (`stwire::UemPort`): its own file and its second device's.
#[derive(Copy, Clone)]
struct UemRegs<'a>(&'a Uem);

impl UemPort for UemRegs<'_> {
    fn reg(&self, reg: u32) -> u16 {
        self.0.reg.get(reg as usize).copied().unwrap_or(0)
    }
    fn reg_at(&self, device: u8, reg: u32) -> u16 {
        self.0.device_reg(device, reg)
    }
}

impl PupPorts for Genio<'_> {
    fn on_pin(&mut self, _: u32, _: bool, _: &mut Effects) {}
    fn on_pin_wiring(&mut self, _: u32, _: bool, _: &mut Pup, _: &mut Effects) {}
    fn rd_filter(&mut self, off: u32, v: u16, pup: &Pup) -> Option<u16> {
        let uem = UemRegs(self.uem);
        self.stwire.as_deref_mut().map(|w| w.read_filter(off, v, pup, &uem))
    }
    fn after_write(&mut self, pup: &mut Pup, fx: &mut Effects) {
        if let Some(c) = self.camera.as_deref_mut() {
            c.follow(pup, fx);
        }
        if let Some(u) = self.usb.as_deref_mut() {
            u.follow(pup, fx);
        }
    }
}

/// The CTSI's reset path as the node takes it: a store of a reset command to CTSIARR (4 or 8, as the UPP's decode takes
/// them, `ngfxe_ip_upp::reset_latch`) is kept, no instruction of either core's runs after it, and the step's tail resets
/// the chip (`crate::fabric`'s `reset`). Its fields are its section's: a machine saved before the reset was taken takes
/// it once restored. The CTSI's accesses take it with the keypad and the SIM UART beside it (`CtsiPeers`); the DSP's
/// registered event has no model on the node.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default, Visit)]
#[schema(prefix = "r->")]
pub struct ChipReset {
    /// A reset was asked.
    #[state]
    pub asked: bool,
    /// The access's pc: the PC the storing instruction reads (its address plus 4 in Thumb, 8 in ARM).
    #[state]
    pub pc: u32,
    /// The value stored.
    #[state]
    pub value: u32,
}

impl ChipReset {
    /// The reset asked, if one is, forgotten here.
    pub(crate) fn take(&mut self) -> Option<ChipReset> {
        self.asked.then(|| core::mem::take(self))
    }
}

/// STI's section on this node (`wd2.sti`): the UPP's window saves inside the UPP's reset path (`upp.resetpath`), so
/// this die's has one of its own, the window's rows in the UPP's order: its store, what bit 8 reads (a fact), its
/// counts. The window has no DSP side here.
pub struct StiSection<'a>(pub &'a mut Sti);

/// STI's section's version.
pub const STI_STATE_VERSION: u32 = 1;
/// STI's section's leaf (`wd2.sti`).
pub const STI_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("sti", STI_STATE_VERSION);

impl Visit for StiSection<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let s = &mut *self.0;
        v.field("s->store");
        s.store.visit(v);
        v.field("s->bit8");
        visit_fact(v, &s.bit8, "what STI bit 8 reads");
        v.field("s->n_sti_reads");
        s.n_sti_reads.visit(v);
        v.field("s->n_sti_reads_other");
        s.n_sti_reads_other.visit(v);
        v.field("s->n_sti_writes");
        s.n_sti_writes.visit(v);
    }
}

/// The section's version.
pub const CHIP_RESET_STATE_VERSION: u32 = 1;
/// The section's leaf (`wd2.chipreset`).
pub const CHIP_RESET_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("chipreset", CHIP_RESET_STATE_VERSION);

impl CtsiPorts for ChipReset {
    fn arr_write(&mut self, pc: u32, value: u32) {
        if ngfxe_ip_upp::reset_latch::is_code(value) && !self.asked {
            *self = ChipReset { asked: true, pc, value };
        }
    }
}

/// The CTSI's peers on this node: the chip reset; the UIF's keypad, whose edge latches an acknowledge of group 2 bit 2
/// (`0x40D`) clears, as on the UPP \[C:fw: the keyboard driver acknowledges group 2's bits 2 and 3 through
/// `CTSIIIDR3` and never writes the ports' `ISR`s; S: the coupling, the UPP's\]; the SIM UART's clock, as on the UPP
/// ([`crate::sim`]). An acknowledge of the power chip's source is noted for [`hold`].
struct CtsiPeers<'a> {
    /// The chip reset.
    reset: &'a mut ChipReset,
    /// The UIF.
    uif: &'a mut Uif,
    /// The SIM UART and its card.
    sim: SimSide<'a>,
    /// The access acknowledged the power chip's source ([`UEM_BIT`]).
    uem_acked: bool,
}

impl CtsiPorts for CtsiPeers<'_> {
    fn arr_write(&mut self, pc: u32, value: u32) {
        self.reset.arr_write(pc, value);
    }
    fn ack(&mut self, group: u32, bits: u16) {
        if group == 2 {
            if bits & 0x0004 != 0 {
                self.uif.kbd_ack();
            }
            self.uem_acked |= bits & UEM_BIT != 0;
        }
    }
    fn sim_clock(&mut self, fx: &mut Effects, now: u64, sfs: u16, cc1: u16) {
        self.sim.clock(fx, now, sfs, cc1);
    }
}

impl Devs {
    /// What the codec interface runs by, its clock and the power chip ([`crate::codec::control`]).
    pub(crate) fn codec_control(&self) -> Option<u16> {
        crate::codec::control(self.uem.codec_control(), &self.ctsi)
    }

    /// How the codec's sound leaves the power chip now, the loudspeaker's amplifier behind HF taken as its pin has it;
    /// `None` while nobody hears it: no output on, or HF alone with no headset in the connector. The phones leave HF
    /// selected as they switch their loudspeaker off at a sound's end, the 7610 the chip's own amplifier, the 6600 the
    /// one behind HF, and their DSP writes the rest of the sound some 50 ms longer \[C:run\].
    pub(crate) fn sound_out(&self) -> Option<ngfxe_pmic_uem::level::SoundOut> {
        let out = self.uem.sound_out()?;
        self.loudspeaker
            .map_or(out, |line| out.amplified(self.pup.out(line)))
            .with_headset(self.uem.headset_present)
    }

    /// The CTSI's two outputs as levels at their sources of both interrupt controllers (`cascade`).
    pub fn cascade(&mut self) {
        cascade(&self.ctsi, &mut self.icv, &mut self.ficv);
    }

    /// The Bluetooth controller of the board's module, where it fits one.
    pub(crate) fn controller(&self) -> Option<&Controller> {
        let uart = self.bluetooth_uart.as_deref().map(|b| &b.chip.controller);
        uart.or_else(|| self.bluetooth.as_deref().map(|b| &b.chip.controller))
    }

    /// [`Devs::controller`], to hand it what the air brings.
    pub(crate) fn controller_mut(&mut self) -> Option<&mut Controller> {
        let uart = self.bluetooth_uart.as_deref_mut().map(|b| &mut b.chip.controller);
        uart.or_else(|| self.bluetooth.as_deref_mut().map(|b| &mut b.chip.controller))
    }

    /// The camera port's line as it stands ([`wiring::CCP_STATUS`]): after every access to the port and every picture's
    /// start and end.
    pub(crate) fn camera_line(&mut self, fx: &mut Effects) {
        let net = wiring::source(wiring::CCP_STATUS);
        if self.ccp.asserted() {
            fx.raise(net);
        } else {
            fx.lower(net);
        }
    }

    /// After a write to the GPIO bank: the camera module's enable as its line leaves it, its bus's lines then as PUP
    /// leaves them.
    pub(crate) fn camera_enable(&mut self, fx: &mut Effects) {
        if let Some(c) = self.camera.as_deref_mut()
            && c.follow_enable(&self.gpio, fx)
        {
            c.follow(&mut self.pup, fx);
        }
    }

    /// PUP's access `a` with the board on its pins: writes `value`, or reads. Returns the value read, 0 for a write.
    fn pup_io(&mut self, a: &Access, value: Option<u32>, fx: &mut Effects) -> u32 {
        let mut b = Genio {
            stwire: self.stwire.as_deref_mut(),
            uem: &self.uem,
            camera: self.camera.as_deref_mut(),
            usb: self.usb.as_deref_mut(),
        };
        match value {
            Some(v) => {
                self.pup.write_with(a, v, fx, &mut b);
                if self.slot.interface.is_some() {
                    self.card_supply();
                }
                0
            }
            None => self.pup.read_with(a, fx, &mut b),
        }
    }

    /// The USB controller's access `a` in row `row`: writes `value`, or reads. Returns the value read, 0 for a write; a
    /// catch-all's on a board without the controller.
    fn usb_io(&mut self, row: usize, a: &Access, value: Option<u32>, fx: &mut Effects) -> u32 {
        match self.usb.as_deref_mut() {
            Some(u) => u.access(a, value, &mut self.pup, fx),
            None => self.catch.access(row, a, value.unwrap_or(0), fx),
        }
    }

    /// A store to TESTIF, its connection-test lines then copied into the self-test wiring's.
    fn testif_write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        Device::write(&mut self.testif, a, value, fx);
        if let Some(w) = self.stwire.as_deref_mut() {
            self.testif.mirror(&mut w.testif);
        }
    }

    /// A row's read.
    fn read_row(&mut self, row: usize, a: &Access, fx: &mut Effects) -> u32 {
        match of_row(row) {
            Some(Answer::Ctsi) => {
                let mut peers = CtsiPeers {
                    reset: &mut self.chip_reset,
                    uif: &mut self.uif,
                    sim: SimSide {
                        simif: &mut self.simif,
                        card: self.card.as_deref_mut(),
                    },
                    uem_acked: false,
                };
                let v = self.ctsi.read_with(a, fx, &mut peers);
                self.cascade();
                v
            }
            Some(Answer::Accif) => {
                let v = Device::read(&mut *self.accif, a, fx);
                match self.bluetooth_uart.as_deref_mut() {
                    Some(b) => b.read(a.off, v, &self.accif),
                    None => v,
                }
            }
            Some(Answer::Simif) => Device::read(&mut self.simif, a, fx),
            Some(Answer::Pup) => self.pup_io(a, None, fx),
            Some(Answer::TestIf) => Device::read(&mut self.testif, a, fx),
            Some(Answer::Sti) => Device::read(&mut self.sti, a, fx),
            Some(Answer::Tc) => Device::read(&mut self.tc, a, fx),
            Some(Answer::SysCtl) => Device::read(&mut self.sysctl, a, fx),
            Some(Answer::Icv) => Device::read(&mut self.icv, a, fx),
            Some(Answer::Ficv) => Device::read(&mut self.ficv, a, fx),
            Some(Answer::Timers) => Device::read(&mut self.timers, a, fx),
            Some(Answer::McuPll) => Device::read(&mut self.pll, a, fx),
            Some(Answer::DspPll) => Device::read(&mut self.dsppll, a, fx),
            Some(Answer::AccPll) => Device::read(&mut self.accpll, a, fx),
            Some(Answer::DspMif) => Device::read(&mut self.dspmif, a, fx),
            Some(Answer::Lead3Mmi) => Device::read(&mut self.lead3mmi, a, fx),
            Some(Answer::Uif) if crate::codec::owns(a.off) => self.sound.codec.read(a, crate::masters::DSP),
            Some(Answer::Uif) => Device::read(&mut *self.uif, a, fx),
            Some(Answer::Sdma) => Device::read(&mut *self.sdma, a, fx),
            Some(Answer::Dif) => self.dif.read_with(a, fx, &mut *self.panel),
            Some(Answer::Gpio) => self.gpio.read_with(a, fx, &mut gpio::NoBoard),
            Some(Answer::Mmc) => self.mmc_read(a, fx),
            Some(Answer::Ccp) => {
                let v = Device::read(&mut self.ccp, a, fx);
                self.camera_line(fx);
                v
            }
            Some(Answer::Usb) => self.usb_io(row, a, None, fx),
            Some(Answer::Trace) => match self.osmo.as_mut() {
                Some(o) => Device::read(o, a, fx),
                None => self.catch.access(row, a, 0, fx),
            },
            Some(Answer::Mfi) => match self.lle.as_deref_mut() {
                Some(l) => Device::read(&mut l.mfi, a, fx),
                None => self.catch.access(row, a, 0, fx),
            },
            Some(Answer::Scu) => match self.lle.as_deref_mut() {
                Some(l) => Device::read(&mut l.scu, a, fx),
                None => self.catch.access(row, a, 0, fx),
            },
            Some(Answer::Rhea) => match self.lle.as_deref_mut() {
                Some(l) => Device::read(&mut l.rhea, a, fx),
                None => self.catch.access(row, a, 0, fx),
            },
            Some(Answer::DspDma) => match self.lle.as_deref_mut() {
                Some(l) => Device::read(&mut l.dma, a, fx),
                None => self.catch.access(row, a, 0, fx),
            },
            Some(Answer::DspSio) => match self.lle.as_deref_mut() {
                Some(l) => Device::read(&mut l.pcm, a, fx),
                None => self.catch.access(row, a, 0, fx),
            },
            Some(Answer::Coder) => match self.lle.as_deref_mut() {
                Some(l) => Device::read(&mut l.coder, a, fx),
                None => self.catch.access(row, a, 0, fx),
            },
            _ => self.catch.access(row, a, 0, fx),
        }
    }

    /// A row's write.
    fn write_row(&mut self, row: usize, a: &Access, value: u32, fx: &mut Effects) {
        match of_row(row) {
            Some(Answer::Ctsi) => {
                let mut peers = CtsiPeers {
                    reset: &mut self.chip_reset,
                    uif: &mut self.uif,
                    sim: SimSide {
                        simif: &mut self.simif,
                        card: self.card.as_deref_mut(),
                    },
                    uem_acked: false,
                };
                self.ctsi.write_with(a, value, fx, &mut peers);
                if peers.uem_acked {
                    hold(&mut self.ctsi, self.uem.int_line());
                }
                // the MBUS USART's lines are levels too: one still high is pending again after its acknowledge
                if a.off == ctsi::iidr_off(0) || a.off == ctsi::iidr_off(2) {
                    self.pup.mbus_hold(fx);
                }
                self.cascade();
            }
            Some(Answer::Accif) => {
                Device::write(&mut *self.accif, a, value, fx);
                if let Some(b) = self.bluetooth_uart.as_deref_mut() {
                    b.port.write(a.off, value as u16, self.accif.lssr());
                }
            }
            Some(Answer::Simif) => Device::write(&mut self.simif, a, value, fx),
            Some(Answer::Pup) => {
                let _ = self.pup_io(a, Some(value), fx);
            }
            Some(Answer::TestIf) => self.testif_write(a, value, fx),
            Some(Answer::Sti) => Device::write(&mut self.sti, a, value, fx),
            Some(Answer::Tc) => Device::write(&mut self.tc, a, value, fx),
            Some(Answer::SysCtl) => Device::write(&mut self.sysctl, a, value, fx),
            Some(Answer::Icv) => Device::write(&mut self.icv, a, value, fx),
            Some(Answer::Ficv) => Device::write(&mut self.ficv, a, value, fx),
            Some(Answer::Timers) => Device::write(&mut self.timers, a, value, fx),
            Some(Answer::McuPll) => Device::write(&mut self.pll, a, value, fx),
            Some(Answer::DspPll) => Device::write(&mut self.dsppll, a, value, fx),
            Some(Answer::AccPll) => Device::write(&mut self.accpll, a, value, fx),
            Some(Answer::DspMif) => {
                Device::write(&mut self.dspmif, a, value, fx);
                // the hold reads the MCU's writes alone: the DSP's own reset handler writes the register too
                if ngfxe_emu_bus::Side::of(a, crate::masters::DSP) == ngfxe_emu_bus::Side::Mcu {
                    self.dsp_hold.mcu_write(a.off, value);
                }
            }
            Some(Answer::Lead3Mmi) => Device::write(&mut self.lead3mmi, a, value, fx),
            Some(Answer::Uif) if crate::codec::owns(a.off) => self.sound.codec.write(a, value, crate::masters::DSP),
            Some(Answer::Uif) => {
                Device::write(&mut *self.uif, a, value, fx);
                join(&self.cols, &self.pins, &mut self.gpio, &mut self.uif, fx);
            }
            Some(Answer::Gpio) => {
                self.gpio.write_with(a, value, fx, &mut gpio::NoBoard);
                join(&self.cols, &self.pins, &mut self.gpio, &mut self.uif, fx);
                self.card_supply();
                self.camera_enable(fx);
                self.infrared_power();
            }
            Some(Answer::Mmc) => self.mmc_write(a, value, fx),
            Some(Answer::Ccp) => {
                Device::write(&mut self.ccp, a, value, fx);
                self.camera_line(fx);
            }
            Some(Answer::Sdma) => Device::write(&mut *self.sdma, a, value, fx),
            Some(Answer::Dif) => self.dif.write_with(a, value, fx, &mut *self.panel),
            Some(Answer::Mfi) => match self.lle.as_deref_mut() {
                Some(l) => l.mfi_write(a, value, fx),
                None => {
                    let _ = self.catch.access(row, a, value, fx);
                }
            },
            Some(Answer::Scu) => match self.lle.as_deref_mut() {
                Some(l) => l.scu_write(a, value, fx),
                None => {
                    let _ = self.catch.access(row, a, value, fx);
                }
            },
            Some(Answer::Coder) => match self.lle.as_deref_mut() {
                Some(l) => Device::write(&mut l.coder, a, value, fx),
                None => {
                    let _ = self.catch.access(row, a, value, fx);
                }
            },
            Some(Answer::Rhea) => match self.lle.as_deref_mut() {
                Some(l) => Device::write(&mut l.rhea, a, value, fx),
                None => {
                    let _ = self.catch.access(row, a, value, fx);
                }
            },
            Some(Answer::DspDma) => match self.lle.as_deref_mut() {
                Some(l) => Device::write(&mut l.dma, a, value, fx),
                None => {
                    let _ = self.catch.access(row, a, value, fx);
                }
            },
            Some(Answer::DspSio) => match self.lle.as_deref_mut() {
                Some(l) => Device::write(&mut l.pcm, a, value, fx),
                None => {
                    let _ = self.catch.access(row, a, value, fx);
                }
            },
            Some(Answer::Usb) => {
                let _ = self.usb_io(row, a, Some(value), fx);
            }
            Some(Answer::Trace) => match self.osmo.as_mut() {
                Some(o) => trace_write(o, a, value, fx),
                None => {
                    let _ = self.catch.access(row, a, value, fx);
                }
            },
            _ => {
                let _ = self.catch.access(row, a, value, fx);
            }
        }
    }

    /// A row's peek: a model's, side-effect free; `None` for a catch-all.
    fn peek_row(&self, row: usize, off: u32, w: Width) -> Option<u32> {
        match of_row(row)? {
            Answer::Ctsi => Device::peek(&*self.ctsi, off, w),
            Answer::Accif => {
                let v = Device::peek(&*self.accif, off, w);
                match self.bluetooth_uart.as_deref() {
                    Some(b) => v.map(|v| b.peek(off, v, &self.accif)),
                    None => v,
                }
            }
            Answer::Simif => Device::peek(&self.simif, off, w),
            Answer::Pup => Device::peek(&*self.pup, off, w),
            Answer::TestIf => Device::peek(&self.testif, off, w),
            Answer::Sti => Device::peek(&self.sti, off, w),
            Answer::Tc => Device::peek(&self.tc, off, w),
            Answer::SysCtl => Device::peek(&self.sysctl, off, w),
            Answer::Icv => Device::peek(&self.icv, off, w),
            Answer::Ficv => Device::peek(&self.ficv, off, w),
            Answer::Timers => Device::peek(&self.timers, off, w),
            Answer::McuPll => Device::peek(&self.pll, off, w),
            Answer::DspPll => Device::peek(&self.dsppll, off, w),
            Answer::AccPll => Device::peek(&self.accpll, off, w),
            Answer::DspMif => Device::peek(&self.dspmif, off, w),
            Answer::Lead3Mmi => Device::peek(&self.lead3mmi, off, w),
            Answer::Uif if crate::codec::owns(off) => Some(self.sound.codec.peek(off)),
            Answer::Uif => Device::peek(&*self.uif, off, w),
            Answer::Sdma => Device::peek(&*self.sdma, off, w),
            Answer::Dif => Device::peek(&self.dif, off, w),
            Answer::Gpio => Device::peek(&*self.gpio, off, w),
            Answer::Mmc => Device::peek(&self.mmc, off, w),
            Answer::Ccp => Device::peek(&self.ccp, off, w),
            Answer::Usb => self.usb.as_deref().map(|u| u.peek(off)),
            Answer::Trace => self.osmo.as_ref().and_then(|o| Device::peek(o, off, w)),
            Answer::Mfi => self.lle.as_deref().and_then(|l| Device::peek(&l.mfi, off, w)),
            Answer::Scu => self.lle.as_deref().and_then(|l| Device::peek(&l.scu, off, w)),
            Answer::Rhea => self.lle.as_deref().and_then(|l| Device::peek(&l.rhea, off, w)),
            Answer::DspDma => self.lle.as_deref().and_then(|l| Device::peek(&l.dma, off, w)),
            Answer::DspSio => self.lle.as_deref().and_then(|l| Device::peek(&l.pcm, off, w)),
            Answer::Coder => self.lle.as_deref().and_then(|l| Device::peek(&l.coder, off, w)),
            // the API RAM's bytes are the store's, which a peek of a memory reads
            _ => None,
        }
    }

    /// The NOR die behind device id `dev`, if it is one.
    fn nor_at(&mut self, dev: DevId) -> Option<&mut NorAttach> {
        let k = usize::from(dev.0).checked_sub(BLOCKS.len())?;
        self.nor.get_mut(k)
    }
}

/// A store to the trace window: a payload store's bytes in address order, least significant first (the part takes a
/// wide store most significant first, so the node swaps it, as TIKU's node does), a close's port its value's low byte,
/// the byte at the port's address; then the DR4T record of the message it closed.
///
/// The order is chosen \[D\]: the kernel's text is stored byte by byte, and the cellular software's strings, which its
/// copier stores as plain words, read right only so \[C:run: the start-up line of its MTC server, three word stores and
/// two byte stores\]; its block writer swaps each aligned word before storing it, which reads right only most
/// significant first, so its binary blocks print word-reversed \[C:fw: `0x528ADD30` on 4.0421.4\]. The window's own
/// order on the chip is not known (known-limitations row `ngfxe-node-wd2::trace-order`).
fn trace_write(o: &mut Osmo, a: &Access, value: u32, fx: &mut Effects) {
    let bytes = if wiring::TRACE.port_of(a.off) == CMD_PORT {
        value
    } else {
        match a.width {
            Width::W8 => value,
            Width::W16 => u32::from((value as u16).swap_bytes()),
            Width::W32 => value.swap_bytes(),
        }
    };
    Device::write(o, a, bytes, fx);
    osmo_record(o, fx);
}

/// The DR4T record of a message a store to the trace window closed, written from inside that store
/// ([`Effects::trace`]), as the UPP's node writes it.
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
            master: crate::masters::MCU,
        });
    }
}

/// Whether row `row` of the SoC table is the API RAM.
fn is_api(row: usize) -> bool {
    of_row(row) == Some(Answer::Api)
}

/// The part's bus errors: an address nothing decodes aborts \[S\], as does a fetch nothing executable backs; a
/// read-only or width fault is counted, not refused \[U\].
#[must_use]
pub fn bus_fault(kind: BusFaultKind) -> Option<BusFault> {
    match kind {
        BusFaultKind::Undecoded => Some(BusFault {
            abort: true,
            source: "no block or memory of the WD2 line decodes it",
        }),
        BusFaultKind::Fetch => Some(BusFault {
            abort: true,
            source: "a fetch nothing executable decodes",
        }),
        BusFaultKind::ReadOnly | BusFaultKind::Width => None,
    }
}

impl DeviceSet for Devs {
    fn read(&mut self, dev: DevId, a: &Access, stores: &mut Stores, fx: &mut Effects) -> u32 {
        if let Some(att) = self.nor_at(dev) {
            return Device::read(&mut NorDev { att, stores }, a, fx);
        }
        let row = usize::from(dev.0);
        if is_api(row) {
            return ApiWindow::read(stores.bytes(self.api_ram), a.off, a.width);
        }
        self.read_row(row, a, fx)
    }

    fn write(&mut self, dev: DevId, a: &Access, value: u32, stores: &mut Stores, fx: &mut Effects) {
        if let Some(att) = self.nor_at(dev) {
            Device::write(&mut NorDev { att, stores }, a, value, fx);
            return;
        }
        let row = usize::from(dev.0);
        if is_api(row) {
            // a store the DSP reads: it ends the quiet window
            ApiWindow::write(stores.bytes_mut(self.api_ram), a.off, a.width, value);
            fx.touch();
            return;
        }
        self.write_row(row, a, value, fx);
    }

    /// A model's line: into both interrupt controllers, or into the CTSI, its outputs then cascaded.
    fn raise(&mut self, net: NetId) {
        line_into(&mut self.ctsi, [&mut self.icv, &mut self.ficv], net, true);
    }

    fn lower(&mut self, net: NetId) {
        line_into(&mut self.ctsi, [&mut self.icv, &mut self.ficv], net, false);
    }

    fn bus_fault(&mut self, kind: BusFaultKind, _: &AccessCtx, _: u32, _: u8, _: bool) -> Option<BusFault> {
        bus_fault(kind)
    }

    fn peek(&self, dev: DevId, off: u32, width: Width) -> Option<u32> {
        if usize::from(dev.0) >= BLOCKS.len() {
            return None;
        }
        self.peek_row(usize::from(dev.0), off, width)
    }
}

/// The power chip's source ([`wiring::UEM_INT`]) in the CTSI's group 2 \[C:fw: the cellular software's table of sources
/// (`0x52ABACA4`) has source `0x400` at bit 15 of `0x58150100`\].
const UEM_BIT: u16 = 0x8000;

/// The power chip's source after an acknowledge of it, the chip's interrupt line at `line`: the line is a level, so the
/// source stays pending until the chip lets go of it. Two handlers share the source, and the first of them acknowledges
/// it \[C:fw: 4.0421.4's `cbus.dll` (`0x50369E28`) acknowledges it, then reads the chip's two ID registers and serves
/// the power key and the clock's alarm, whose handlers clear their own bits in the chip; the cellular software, called
/// after it on the same interrupt, tests the same bit (`0x528AD930`) and serves the rest, the charger, the headset, the
/// SIM card and the converter among them (`0x52995F24`), masking the source while it clears the chip's bits and never
/// acknowledging it; D: so the bit is there after the first acknowledge, or the second handler would never run\].
fn hold(ctsi: &mut Ctsi, line: bool) {
    if line {
        ctsi.pending[2] |= UEM_BIT;
    }
}

/// The CTSI's two outputs as levels at their sources of both interrupt controllers ([`wiring::CASCADE_IRQ`],
/// [`wiring::CASCADE_FIQ`]): after each access to the CTSI and each raise or lower of one of its sources.
fn cascade(ctsi: &Ctsi, icv: &mut SysIcv, ficv: &mut SysIcv) {
    for (source, high) in [
        (wiring::CASCADE_IRQ, ctsi.irq_active()),
        (wiring::CASCADE_FIQ, ctsi.fiq_active()),
    ] {
        let net = wiring::source(source);
        if high {
            raise_into([&mut *icv, &mut *ficv], net);
        } else {
            lower_into([&mut *icv, &mut *ficv], net);
        }
    }
}

/// A model's line raised or lowered: a controller's source at the same bit of both (each side's enables decide which
/// takes it), or a CTSI source, after which the CTSI's outputs are cascaded; nowhere for a net no model answers.
fn line_into(ctsi: &mut Ctsi, [icv, ficv]: [&mut SysIcv; 2], net: NetId, high: bool) {
    match wiring::net(net) {
        Net::Source(..) if high => raise_into([icv, ficv], net),
        Net::Source(..) => lower_into([icv, ficv], net),
        Net::Ctsi(id) => {
            if high {
                // an id in neither of its tables raises nothing: the nets that reach here are its tables' ranges
                let _ = ctsi.raise_source(id);
            } else {
                ctsi.lower_source(id);
            }
            cascade(ctsi, icv, ficv);
        }
        Net::Unmodelled => {}
    }
}

/// A model's line raised: the source it names, if it names one ([`wiring::net`]), at the same bit of both controllers:
/// each side's enables decide which takes it.
fn raise_into(controllers: [&mut SysIcv; 2], net: NetId) {
    if let Net::Source(bank, bit) = wiring::net(net) {
        for c in controllers {
            let _ = c.raise(bank, bit);
        }
    }
}

/// A model's line lowered.
fn lower_into(controllers: [&mut SysIcv; 2], net: NetId) {
    if let Net::Source(bank, bit) = wiring::net(net) {
        for c in controllers {
            c.lower(bank, bit);
        }
    }
}

/// What a drain applies to: a raised or lowered line goes into the interrupt controllers or the CTSI (`line_into`),
/// or nowhere for a net no model answers; a view change (the NOR's mode flips) is the view's.
pub struct Sink<'a> {
    /// The MCU's view.
    pub view: &'a mut ngfxe_emu_bus::View<ngfxe_emu_bus::Le>,
    /// The CTSI.
    pub ctsi: &'a mut Ctsi,
    /// The IRQ controller.
    pub icv: &'a mut SysIcv,
    /// The FIQ controller.
    pub ficv: &'a mut SysIcv,
}

impl EffectSink for Sink<'_> {
    fn raise(&mut self, net: NetId) {
        line_into(self.ctsi, [&mut *self.icv, &mut *self.ficv], net, true);
    }

    fn lower(&mut self, net: NetId) {
        line_into(self.ctsi, [&mut *self.icv, &mut *self.ficv], net, false);
    }

    fn bus_change(&mut self, change: BusChange) {
        self.view.apply(&change);
    }
}

/// The CBUS master's targets: the power chip at device 1 (and a UEMEK's device 2), what it reaches behind it, and the
/// current gauge and the Bluetooth module at their devices where the board fits one.
pub struct UemOnCbus<'a> {
    /// The power chip.
    pub uem: &'a mut Uem,
    /// What it reaches: the battery, the SIM UART and its card.
    pub peers: PowerPeers<'a>,
    /// The current gauge on the same lines.
    pub gauge: Option<&'a mut Zocus>,
    /// The Bluetooth module on the same lines.
    pub(crate) bluetooth: Option<&'a mut crate::bluetooth::Bluetooth>,
}

impl UemOnCbus<'_> {
    /// The gauge, if `device` is its.
    fn gauge_at(&mut self, device: u8) -> Option<&mut Zocus> {
        self.gauge.as_deref_mut().filter(|z| z.device() == device)
    }

    /// The Bluetooth module, if `device` is its.
    fn bluetooth_at(&mut self, device: u8) -> Option<&mut ngfxe_part_wireless::Lrb5> {
        let b = self.bluetooth.as_deref_mut().filter(|b| b.device == device)?;
        Some(&mut b.chip)
    }
}

/// A CBUS transfer in the power chip's terms.
const fn transfer(t: &CbusTransfer) -> Transfer {
    Transfer {
        origin: t.origin,
        device: t.device,
        reg: t.reg,
        bits: t.bits,
    }
}

impl CbusTarget for UemOnCbus<'_> {
    fn attached(&self, device: u8) -> bool {
        self.uem.answers(device)
            || self.gauge.as_deref().is_some_and(|z| z.device() == device)
            || self.bluetooth.as_deref().is_some_and(|b| b.device == device)
    }

    fn read<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer) -> u32 {
        // the battery's current at the moment of the read
        let ma = self
            .peers
            .pack
            .out_ma(crate::battery::switch(self.uem.charge_switch(cx.now)));
        if let Some(z) = self.gauge_at(t.device) {
            return u32::from(z.read(t.reg, ma));
        }
        if let Some(b) = self.bluetooth_at(t.device) {
            return u32::from(b.read(t.reg, cx.now));
        }
        self.uem.cbus_read(cx, sink, &mut self.peers, &transfer(t))
    }

    fn write<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer, value: u32) {
        if let Some(z) = self.gauge_at(t.device) {
            z.write(t.reg, value as u16);
            return;
        }
        if let Some(b) = self.bluetooth_at(t.device) {
            b.write(t.reg, value as u16, cx.now);
            return;
        }
        self.uem.cbus_write(cx, sink, &mut self.peers, &transfer(t), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_core::{AccessKind, AddrSpace, Time};
    use ngfxe_ip_upp::ctsi::CtsiConfig;

    /// A store of 4 or 8 to CTSIARR asks a reset, the first one kept; any other value, as the cellular software's
    /// clearing store of 0, asks none.
    #[test]
    fn a_reset_command_is_kept() {
        let mut r = ChipReset::default();
        r.arr_write(0x5000_0010, 0);
        assert!(!r.asked);
        r.arr_write(0x5031_BB80, 4);
        r.arr_write(0x528A_F288, 8);
        assert_eq!((r.asked, r.pc, r.value), (true, 0x5031_BB80, 4));
    }

    /// The CTSI's MCU timer's tick, raised through its net, reaches the IRQ controller's source 25 once it is unmasked,
    /// and falls when acknowledged; the FIQ output stays low; each controller's enables decide.
    #[test]
    fn the_ctsi_cascades_as_levels() {
        let mut c = Ctsi::build(&CtsiConfig::machine(26_000_000), 0).expect("its clock");
        let (mut icv, mut ficv) = (SysIcv::new(), SysIcv::new());
        let tick = NetId(ctsi::IRQ_MCU_TIMER as u16);
        line_into(&mut c, [&mut icv, &mut ficv], tick, true);
        assert_eq!(icv.input[0] & (1 << 25), 0, "masked at reset");
        // unmask group 2 bit 7, the timer's
        c.mask[2] &= !(1 << 7);
        cascade(&c, &mut icv, &mut ficv);
        assert_eq!((icv.input[0] >> 25) & 3, 1, "the IRQ output at 25, the FIQ output low");
        assert_eq!(ficv.input[0] & (1 << 25), 1 << 25, "both controllers see the line");
        c.pending[2] &= !(1 << 7);
        cascade(&c, &mut icv, &mut ficv);
        assert_eq!(icv.input[0] & (1 << 25), 0);
    }

    /// The power chip's source through an acknowledge of it: pending for as long as the chip holds its line, gone with
    /// the line, and gone at once where the line is low already.
    #[test]
    fn the_power_chip_s_line_outlasts_an_acknowledge() {
        let hz = crate::TIME_BASE.step_hz();
        let mut c = Ctsi::build(&wiring::ctsi(hz), 0).expect("its clock");
        let mut uif = Uif::new(&wiring::uif(hz)).expect("a bit period");
        let mut simif = Simif::new(&wiring::simif(hz)).expect("a clock");
        let (mut icv, mut ficv) = (SysIcv::new(), SysIcv::new());
        let (mut reset, mut cx) = (ChipReset::default(), Ctx::new("t"));
        c.mask[2] &= !UEM_BIT;
        let mut acknowledge = |c: &mut Ctsi, line: bool| {
            let mut peers = CtsiPeers {
                reset: &mut reset,
                uif: &mut uif,
                sim: SimSide {
                    simif: &mut simif,
                    card: None,
                },
                uem_acked: false,
            };
            let a = Access::new(
                &AccessCtx::harness(Time::ZERO),
                AddrSpace::Data,
                ctsi::iidr_off(2),
                Width::W16,
                AccessKind::Write,
            );
            c.write_with(&a, u32::from(UEM_BIT), &mut cx.fx, &mut peers);
            assert!(peers.uem_acked && c.pending[2] & UEM_BIT == 0, "acknowledged");
            hold(c, line);
        };
        line_into(&mut c, [&mut icv, &mut ficv], wiring::UEM_INT, true);
        acknowledge(&mut c, true);
        cascade(&c, &mut icv, &mut ficv);
        assert_eq!((icv.input[0] >> 25) & 1, 1, "the chip holds its line");
        line_into(&mut c, [&mut icv, &mut ficv], wiring::UEM_INT, false);
        assert_eq!((icv.input[0] >> 25) & 1, 0, "let go of");
        line_into(&mut c, [&mut icv, &mut ficv], wiring::UEM_INT, true);
        acknowledge(&mut c, false);
        cascade(&c, &mut icv, &mut ficv);
        assert_eq!((icv.input[0] >> 25) & 1, 0, "a low line leaves nothing");
    }
}
