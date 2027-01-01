// SPDX-License-Identifier: MPL-2.0

//! [`Wd2Node`]: the MCU's core on its fabric, the DSP's agent (held without LLE mode), the snapshot sections, and the
//! run's stops.
//!
//! The core is the die's TI915T with its identity and its two-level MMU (`ngfxe-cpu-arm`'s `PageMmu`), so the boot runs
//! on at virtual addresses over its own tables once it turns the MMU on. Its CBUS transfers to the power chip go
//! through the UPP's CBUS master in WD2's form; its timers' requests reach the core through WD2's interrupt
//! controllers, the core's IRQ and FIQ inputs set from their lines at each device phase.
//!
//! The boot hands over to the kernel by jumping to the entry point of the ROM's primary file, as its own code reads it
//! from the ROM's header \[C:fw: the 7610's boot, `0x1528`-`0x1548` and `0x1170`\] ([`KernelEntry::read`] reads it the
//! same way), and the kernel's start runs on: its variant (`cbus.dll` reaching the power chip and the board's current
//! gauge) and its extensions, the cellular software's among them, before its first thread switch. The run stops in
//! words where the node lacks what the firmware asks next (`crate::fabric`; known-limitations row
//! `ngfxe-node-wd2::kernel-stop`): a CBUS transfer to a device the board fits no part at, or a call into the on-chip ROM
//! ([`crate::rom`]).
//!
//! A reset of the chip the software asks through the CTSI's `CTSIARR` (a kernel fault ends this way, with its reason in
//! on-chip RAM) ends the step for both cores, and the step's tail makes it, as the UPP's: the chip and the cores at
//! reset, the RAM and the power chip as they are. When the power chip switches the phone off (the cellular software's own
//! power-off, or the boot's switch-off when the power key is let go before its power-on check ends), the phone is off as
//! a UPP phone is, its power-off the machine's; the power key, a charger or the clock's alarm starts the power chip's
//! power-up sequence, at whose end the phone boots (`crate::fabric`'s `reset` has what each keeps).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_arm::{Arm, Ti915tLe};
use ngfxe_emu_bus::{Fidelity, Rung, SpaceState};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::inspect::{Inspect, Inspection, InspectorInfo, InspectorKind, TraceCounts, TraceStart, names};
use ngfxe_emu_core::surface::{
    Applied, Camera, CameraScene, FrameSource, HostPort, Input, Light, MediaView, Microphone, Panel, PhoneIo, PortKind,
    ReportAsk, ReportSection, RtcBackup, SoundStream, SurfaceParts, Switch,
};
use ngfxe_emu_core::{
    AgentId, AgentInfo, DiagEvent, Jump, Node, NodeClock, Place, PowerMode, PowerNote, PowerWake, Processor, ResetKind,
    ResetNote, ResultCode, RunExit, RunOn, SectionDecl, SectionTable, Sections, StepNode, Stream, Time,
};
use ngfxe_emu_instruments::panic::GuestPeek;
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_subsys_lead3::beside::{Near, NearNode};
use ngfxe_subsys_lead3::instance::{DspIoSection, DspMemSection};

use crate::bluetooth::AIR_WAITS;
use crate::dsp::DspAgent;
use crate::fabric::{Fab, TPS, ticks};

mod dsp_batch;
mod lead;
mod plain;
pub(crate) mod stretch;
pub(crate) mod wait;

/// The node's known-limitations rows beside the models': the run's stops in words, the MCU's fixed clock and its
/// memory's cost, the chip's reset, the UPP's CTSI and accessory interface on this die.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the run stops in words where the node lacks what the firmware asks next
    Fidelity {
        device: "kernel-stop",
        rung: Rung::L0,
        target: Rung::L2,
    },
    // the MCU's fixed clock: PLL writes and the firmware's clock switch change nothing
    Fidelity {
        device: "mcu-clock",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // SB-073 gives the NOR's maker alone. Its marking, device id and timings are unknown.
    Fidelity {
        device: "amd-nor",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // no fold for the caches' misses: an instruction from the NOR or the SDRAM takes the ARM9TDMI's cycles alone
    Fidelity {
        device: "mcu-memory",
        rung: Rung::L0,
        target: Rung::L2,
    },
    // a chip reset the software asks through CTSIARR: made at the step's end, in no time; the parts beside the chip hear
    // none of it; the chip's own watchdog is not there to ask one
    Fidelity {
        device: "chip-reset",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the UPP's CTSI as the 2G body's: its source count, the registers past its table, its outputs as levels
    Fidelity {
        device: "ctsi",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the UPP's accessory interface as the 2G body's: its lines the UPP's sources, its other ports storage
    Fidelity {
        device: "accif",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The node's snapshot sections, by role.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
enum Sec {
    Ctx,
    Space,
    Nor(u8),
    Tc,
    SysCtl,
    Icv,
    Ficv,
    Timers,
    Sdma,
    Pll,
    DspPll,
    AccPll,
    Ctsi,
    ChipReset,
    Sti,
    Cbus,
    Uem,
    Uemek,
    Battery,
    Zocus,
    ZocusPeriod,
    Bluetooth,
    BluetoothUart,
    LPort,
    LVoice,
    Usb,
    UsbPort,
    Uif,
    Codec,
    Audio,
    Accif,
    Pup,
    Simif,
    TestIf,
    StWire,
    DspMif,
    DspHold,
    Lead3Mmi,
    Api,
    Dif,
    Gpio,
    Mmc,
    MmcRun,
    MmcCard,
    MmcMedium,
    Ccp,
    /// The camera module's sensor, its bus and its pictures' time, where one is fitted.
    Sensor,
    SensorBus,
    Pictures,
    UifLines,
    Keys,
    Lcd,
    LcdBus,
    SimCard,
    MiniSim,
    Osmo,
    Cpu,
    DspPllLle,
    DspMifLle,
    CtsiDsp,
    DspMem,
    DspIo,
    DspCore,
    DspAgent,
    Mfi,
    MfiRx,
    MfiFsm,
    MfiTx,
    MfiAir,
    MfiCell,
    MfiDelay,
    Net(u8),
    NetAir,
    Dbus,
    Scu,
    Coder,
    CoderUnit,
    RfDie,
    Rhea,
    DspDma,
    DspSio,
    MdiIrq,
    MdiSm,
}

/// The NOR dies' section places, in base order.
const NOR_PLACES: [&str; 4] = ["nor.0", "nor.1", "nor.2", "nor.3"];

/// The WD2 node.
pub struct Wd2Node {
    pub(crate) cpu: Box<Arm<Ti915tLe, Fab>>,
    pub(crate) fab: Box<Fab>,
    pub(crate) agents: [AgentInfo; 2],
    /// The DSP's agent: a Lead3 in LLE mode ([`crate::dsp`]).
    pub(crate) dsp: DspAgent,
    decls: Vec<SectionDecl>,
    secs: Vec<Sec>,
    /// Each board key on this node: its index in the board's set and its wire ([`crate::keys`]). Wiring, not state.
    pub(crate) keys: Vec<(u16, crate::keys::KeyLine)>,
    /// The core's breakpoints ([`Wd2Node::break_at`]). Not state.
    pub(crate) stops: Vec<u32>,
    /// The MCU's translator, where it is on ([`crate::mcu_xlat`]). Not state.
    pub(crate) mcu_xlat: Option<Box<crate::mcu_xlat::McuXlat>>,
    /// Why the host refused a translator last asked for, so that code is interpreted. Not state.
    pub(crate) xlat_refused: Option<String>,
    /// How the host starts the translator's threads, if it lends any.
    pub(crate) spawn: Option<ngfxe_emu_core::build::Spawner>,
    /// Another machine's translator, for when the switch turns this node's on.
    pub(crate) xlat_spare: Option<Box<crate::mcu_xlat::McuXlat>>,
    /// How the translator makes its blocks where the switch turns it on.
    pub(crate) xlat_setup: crate::mcu_xlat_setup::McuXlatSetup,
    /// The meetings of an address before the DSP's translator makes its block, where not its own number.
    pub(crate) dsp_hot: Option<u32>,
    /// Each translator's part of a profile ([`Wd2Node::xlat_profile`]) while that translator is off. Not state.
    #[cfg(dsp_xlat)]
    pub(crate) xlat_parts: [Vec<u8>; crate::xlat_profile::PARTS],
    /// The places the DSP's translator has taken, and in the second node the room it has ([`crate::room`]). Not state.
    #[cfg(dsp_xlat)]
    pub(crate) dsp_places: ngfxe_xlat::exec::Places,
    pub(crate) room: crate::room::Room,
}

impl Wd2Node {
    /// The node of a built core and fabric.
    pub(crate) fn of(cpu: Box<Arm<Ti915tLe, Fab>>, fab: Box<Fab>, agents: [AgentInfo; 2], dsp: DspAgent) -> Wd2Node {
        Wd2Node {
            cpu,
            fab,
            agents,
            dsp,
            decls: Vec::new(),
            secs: Vec::new(),
            keys: Vec::new(),
            stops: Vec::new(),
            mcu_xlat: None,
            xlat_refused: None,
            spawn: None,
            xlat_spare: None,
            xlat_setup: crate::mcu_xlat_setup::McuXlatSetup::default(),
            dsp_hot: None,
            #[cfg(dsp_xlat)]
            xlat_parts: Default::default(),
            #[cfg(dsp_xlat)]
            dsp_places: ngfxe_xlat::exec::Places::default(),
            room: crate::room::Room::new(crate::room::PLACES),
        }
    }

    /// Registers the sections, in their order.
    pub(crate) fn register_sections(&mut self) -> Result<(), NodeRefusal> {
        if self.fab.d.nor.len() > NOR_PLACES.len() {
            return Err(NodeRefusal(format!(
                "{} NOR dies, and the node names {}",
                self.fab.d.nor.len(),
                NOR_PLACES.len()
            )));
        }
        let mut t = SectionTable::new(Sections::new());
        let mut add = |sec: Sec, at: Place, leaf: &ngfxe_emu_core::Leaf| t.add_at(sec, at, leaf);
        add(Sec::Ctx, Place::ONLY, &ngfxe_emu_core::ctx::SECTION);
        add(Sec::Space, Place::ONLY, &ngfxe_emu_bus::SPACE_SECTION);
        for (k, place) in NOR_PLACES.iter().enumerate().take(self.fab.d.nor.len()) {
            add(
                Sec::Nor(k as u8),
                Place::instance(place),
                &ngfxe_part_mem::nor::state::SECTION,
            );
        }
        add(Sec::Tc, Place::ONLY, &ngfxe_ip_tiku::tc::SECTION);
        add(Sec::SysCtl, Place::ONLY, &ngfxe_ip_wd2::sysctl::SECTION);
        add(Sec::Icv, Place::instance("irq"), &ngfxe_ip_wd2::sysicv::SECTION);
        add(Sec::Ficv, Place::instance("fiq"), &ngfxe_ip_wd2::sysicv::SECTION);
        add(Sec::Timers, Place::ONLY, &ngfxe_ip_wd2::systimer::SECTION);
        add(Sec::Sdma, Place::ONLY, &ngfxe_ip_wd2::sdma::SECTION);
        add(
            Sec::Pll,
            Place::instance(self.fab.d.pll.name),
            &ngfxe_ip_upp::pll::SECTION,
        );
        add(
            Sec::DspPll,
            Place::instance(self.fab.d.dsppll.name),
            &ngfxe_ip_upp::pll::SECTION,
        );
        add(
            Sec::AccPll,
            Place::instance(self.fab.d.accpll.name),
            &ngfxe_ip_upp::pll::SECTION,
        );
        add(Sec::Ctsi, Place::ONLY, &ngfxe_ip_upp::ctsi::SECTION);
        add(Sec::ChipReset, Place::ONLY, &crate::devs::CHIP_RESET_SECTION);
        add(Sec::Sti, Place::ONLY, &crate::devs::STI_SECTION);
        add(Sec::Cbus, Place::ONLY, &ngfxe_ip_upp::uif::cbus::SECTION);
        add(Sec::Uem, Place::ONLY, &ngfxe_pmic_uem::SECTION);
        if self.fab.d.uem.uemek().is_some() {
            add(Sec::Uemek, Place::ONLY, &ngfxe_pmic_uem::uemek::SECTION);
        }
        // only where a charge was chosen, so a full battery keeps its section list (crate::battery)
        if self.fab.d.pack.cell().is_some() {
            add(Sec::Battery, Place::ONLY, &ngfxe_part_power::battery::SECTION);
        }
        // only where fitted, so a board without the gauge keeps its section list
        if self.fab.d.zocus.is_some() {
            add(Sec::Zocus, Place::ONLY, &ngfxe_part_power::zocus::SECTION);
        }
        // its periods only where the board wires its interrupt (crate::gauge)
        if self.fab.d.gauge_irq.is_some() {
            add(Sec::ZocusPeriod, Place::ONLY, &ngfxe_part_power::zocus::PERIOD_SECTION);
        }
        // the Bluetooth module where the board has one on the CBUS, and its voice (crate::bluetooth)
        if self.fab.d.bluetooth.is_some() {
            add(Sec::Bluetooth, Place::ONLY, &ngfxe_part_wireless::lrb5::SECTION);
            add(Sec::LVoice, Place::ONLY, &ngfxe_ip_upp::accif::lvoice::SECTION);
        }
        // the Bluetooth chip and its port's rings where the board has one on the third port (crate::bluetooth::uart)
        if self.fab.d.bluetooth_uart.is_some() {
            add(
                Sec::BluetoothUart,
                Place::ONLY,
                &ngfxe_part_wireless::bluecore2::SECTION,
            );
            add(Sec::LPort, Place::ONLY, &ngfxe_ip_upp::accif::lport::LPORT_SECTION);
        }
        // the USB controller and its connector where the board has them (crate::usb)
        if self.fab.d.usb.is_some() {
            add(Sec::Usb, Place::ONLY, &ngfxe_part_usb::isp1182::SECTION);
            add(Sec::UsbPort, Place::ONLY, &ngfxe_part_usb::port::SECTION);
        }
        add(Sec::Uif, Place::ONLY, &ngfxe_ip_upp::uif::SECTION);
        // the codec interface in LLE mode, where UIF's latches don't answer its registers (crate::codec)
        if crate::codec::owns(ngfxe_ip_upp::uif::codec::CRCR) {
            add(Sec::Codec, Place::ONLY, &ngfxe_ip_upp::uif::codec::SECTION);
        }
        add(Sec::Audio, Place::ONLY, &ngfxe_part_audio::mixer::SECTION);
        add(Sec::Accif, Place::ONLY, &ngfxe_ip_upp::accif::SECTION);
        add(Sec::Pup, Place::ONLY, &ngfxe_ip_upp::pup::SECTION);
        add(Sec::Simif, Place::ONLY, &ngfxe_ip_upp::simif::SECTION);
        add(Sec::TestIf, Place::ONLY, &ngfxe_ip_upp::testif::wd2::SECTION);
        // only where the board has its nets, as on TIKU's boards
        if self.fab.d.stwire.is_some() {
            add(Sec::StWire, Place::ONLY, &ngfxe_ip_upp::stwire::SECTION);
        }
        add(Sec::DspMif, Place::ONLY, &ngfxe_ip_upp::dspmif::SECTION);
        add(Sec::DspHold, Place::ONLY, &ngfxe_ip_upp::dspmif::wd2::SECTION);
        add(Sec::Lead3Mmi, Place::ONLY, &ngfxe_ip_upp::lead3mmi::SECTION);
        add(Sec::Api, Place::ONLY, &crate::api::SECTION);
        add(Sec::Dif, Place::ONLY, &ngfxe_ip_wd2::dif::SECTION);
        add(Sec::Gpio, Place::ONLY, &ngfxe_ip_wd2::gpio::SECTION);
        add(Sec::Mmc, Place::ONLY, &ngfxe_ip_wd2::mmc::SECTION);
        add(Sec::MmcRun, Place::ONLY, &ngfxe_ip_wd2::mmc::run::SECTION);
        // a memory card, where the session lays one
        if self.fab.d.slot.card.is_some() {
            add(Sec::MmcCard, Place::ONLY, &ngfxe_part_mem::mmc::CARD_SECTION);
            add(Sec::MmcMedium, Place::ONLY, &ngfxe_part_mem::mmc::MEDIUM_SECTION);
        }
        add(Sec::Ccp, Place::ONLY, &ngfxe_ip_wd2::ccp::SECTION);
        // the camera module, where the board fits one and the run one (crate::camera)
        if let Some(camera) = self.fab.d.camera.as_deref() {
            add(Sec::Sensor, Place::ONLY, &camera.sensor.section());
            add(Sec::SensorBus, Place::ONLY, &ngfxe_emu_core::pins::i2c::SECTION);
            add(Sec::Pictures, Place::ONLY, &crate::camera::SECTION);
        }
        // the UIF's held lines and the keys on a GPIO column only where the board has such keys
        if self.fab.d.uif.lines().is_some() {
            add(Sec::UifLines, Place::ONLY, &ngfxe_ip_upp::uif::LINES_SECTION);
        }
        if !self.fab.d.cols.keys.is_empty() {
            add(Sec::Keys, Place::ONLY, &crate::keys::SECTION);
        }
        add(Sec::Lcd, Place::ONLY, &ngfxe_part_display::dcs16::SECTION);
        add(Sec::LcdBus, Place::ONLY, &ngfxe_part_display::parallel::SECTION);
        // a SIM card, where the run fits one
        if self.fab.d.card.is_some() {
            add(Sec::SimCard, Place::ONLY, &ngfxe_part_sim::card::SECTION);
            add(Sec::MiniSim, Place::ONLY, &ngfxe_part_sim::minisim::SECTION);
        }
        // the trace window where mapped, outside the SoC's blocks, as on the UPP's boards
        if self.fab.d.osmo.is_some() {
            add(Sec::Osmo, Place::ONLY, &ngfxe_part_trace::osmo::SECTION);
        }
        add(Sec::Cpu, Place::core(crate::AGENTS[0]), &ngfxe_cpu_arm::arch::SECTION);
        // the DSP's views; in LLE mode the DSP sides of DSPPLL, DSPMIF and the CTSI, its core and its agent
        let at = Place::core(crate::AGENTS[1]);
        if self.fab.dsp.is_some() {
            add(Sec::DspMem, at, &ngfxe_subsys_lead3::instance::MEM_SECTION);
            add(Sec::DspIo, at, &ngfxe_subsys_lead3::instance::IO_SECTION);
        }
        if self.fab.d.dsppll.lle.is_some() {
            add(
                Sec::DspPllLle,
                Place::instance(self.fab.d.dsppll.name),
                &ngfxe_ip_upp::pll::LLE_SECTION,
            );
        }
        if self.fab.d.dspmif.lle.is_some() {
            add(Sec::DspMifLle, Place::ONLY, &ngfxe_ip_upp::dspmif::LLE_SECTION);
        }
        if self.fab.d.ctsi.dsp_half().is_some() {
            add(Sec::CtsiDsp, Place::ONLY, &ngfxe_ip_upp::ctsi::dsp::SECTION);
        }
        if self.dsp.lead3().is_some() {
            add(Sec::DspCore, at, &ngfxe_cpu_c55x::LEAD3_SECTION);
            add(Sec::DspAgent, at, &ngfxe_subsys_lead3::agent::SECTION);
        }
        // the blocks only the DSP reaches
        if self.fab.d.lle.is_some() {
            add(Sec::Mfi, Place::ONLY, &ngfxe_ip_upp::mfi::SECTION);
            add(Sec::MfiRx, Place::ONLY, &ngfxe_ip_upp::mfi::RX_SECTION);
            add(Sec::MfiFsm, Place::ONLY, &ngfxe_ip_upp::mfi::fsm::SECTION);
            add(Sec::MfiTx, Place::ONLY, &ngfxe_ip_upp::mfi::tx::SECTION);
            add(Sec::MfiAir, Place::ONLY, &ngfxe_subsys_lead3::rx::SECTION);
            add(Sec::Dbus, Place::ONLY, &ngfxe_pmic_uem::dbus::SECTION);
            add(Sec::Scu, Place::ONLY, &ngfxe_ip_upp::scu::SECTION);
            add(Sec::Coder, Place::ONLY, &ngfxe_ip_upp::coder::SECTION);
            add(Sec::CoderUnit, Place::ONLY, &ngfxe_ip_upp::coder::UNIT_SECTION);
            add(Sec::Rhea, Place::ONLY, &ngfxe_ip_lead3::rhea::SECTION);
            add(Sec::DspDma, Place::ONLY, &ngfxe_ip_lead3::dma::SECTION);
            add(Sec::DspSio, Place::ONLY, &ngfxe_ip_lead3::pcm::SECTION);
            add(Sec::MdiIrq, Place::ONLY, &ngfxe_ip_upp::mdi::irq::SECTION);
            if self.fab.d.lle.as_deref().is_some_and(|l| l.sm.is_some()) {
                add(Sec::MdiSm, Place::ONLY, &ngfxe_ip_upp::mdi::sm::SECTION);
            }
            if let Some(die) = self.fab.d.lle.as_deref().and_then(|l| l.rf.as_ref()) {
                add(Sec::RfDie, Place::ONLY, &die.section());
            }
        }
        // the network's, in its order: `net`, then each option's when on; with a cell on the air the join and the burst
        // front end
        let mut net = Vec::new();
        self.fab.d.net.sections(&mut net);
        for (key, leaf) in &net {
            add(Sec::Net(*key), Place::ONLY, leaf);
        }
        if self.fab.d.lle.as_deref().is_some_and(|l| l.cell.is_some()) {
            add(Sec::MfiCell, Place::ONLY, &ngfxe_subsys_radio::CELL_SECTION);
            add(Sec::NetAir, Place::ONLY, &ngfxe_bts::state::SECTION);
        }
        // a board whose RF die names a receive delay
        if self.fab.d.lle.as_deref().is_some_and(|l| l.rx_delay.is_some()) {
            add(Sec::MfiDelay, Place::ONLY, &ngfxe_subsys_radio::DELAY_SECTION);
        }
        let (secs, decls) = t
            .finish()
            .map_err(|e| NodeRefusal(format!("the node's sections: {e}")))?;
        self.secs = secs;
        self.decls = decls;
        // those of the network's a snapshot may lack
        for (s, d) in self.secs.iter().zip(&mut self.decls) {
            if matches!(s, Sec::Net(key) if self.fab.d.net.may_lack(*key)) {
                *d = d.or_absent();
            }
        }
        Ok(())
    }

    /// The agents' records: the MCU's local time the node's; the DSP sampled (its gate follows the MCU's hold) and its
    /// record following its core.
    pub(crate) fn refresh_agents(&mut self) {
        self.gate_mcu();
        let t = Time(ticks(self.fab.cx.now));
        self.agents[0].local = t;
        self.lead_back();
        // the MCU ahead of it, the DSP's record stands ([`crate::lead`])
        if self.fab.lead.on {
            self.agents[1].local = t;
            return;
        }
        // on a processor core of its own it is sampled there ([`crate::beside`])
        self.beside_in();
        if self.fab.away {
            self.beside_sample();
        }
        if self.fab.away {
            self.agents[1].local = t;
            return;
        }
        if !self.dsp.held(&self.fab) {
            self.dsp.sample(&self.fab);
        }
        self.dsp.follow(&mut self.agents[1], t);
    }

    /// The fabric and the DSP's agent, for a trial that drives the MCU over the fabric itself and runs the DSP there
    /// too (`DspAgent::run`).
    pub fn parts_mut(&mut self) -> (&mut Fab, &mut DspAgent) {
        (&mut self.fab, &mut self.dsp)
    }

    /// The DSP's agent.
    #[must_use]
    pub fn dsp(&self) -> &DspAgent {
        &self.dsp
    }

    /// The MCU's core.
    #[must_use]
    pub fn core(&self) -> &Arm<Ti915tLe, Fab> {
        &self.cpu
    }

    /// Stops the MCU before the instruction at `addr`, each time ([`RunExit::Breakpoint`]). `false` where the core has no
    /// breakpoint free.
    pub fn break_at(&mut self, addr: u32) -> bool {
        let set = Processor::debug(&mut *self.cpu).add_breakpoint(u64::from(addr), true);
        if set && !self.stops.contains(&addr) {
            self.stops.push(addr);
            self.mcu_xlat_stopped();
        }
        set
    }

    /// The fabric.
    #[must_use]
    pub fn fab(&self) -> &Fab {
        &self.fab
    }

    /// The fabric, mutably.
    pub fn fab_mut(&mut self) -> &mut Fab {
        &mut self.fab
    }

    /// The current gauge's periods, where the board wires its interrupt (`crate::gauge`).
    #[must_use]
    pub fn gauge_periods(&self) -> Option<&ngfxe_part_power::zocus::Period> {
        self.fab.d.gauge_irq.as_ref().map(|g| &g.period)
    }

    /// The first NOR die's id triple (the die the reset vector is read from), as its model answers it.
    #[must_use]
    pub fn nor_jedec(&self) -> ngfxe_part_mem::nor::NorJedec {
        self.fab.d.nor.first().map(|a| a.nor.cfg.jedec).unwrap_or_default()
    }

    /// The two cores out of the chip's reset, the devices' done (`crate::fabric`'s `reset`): the MCU at the reset vector
    /// with its MMU off, the DSP held; what the translators know of the memory looked at again.
    fn reset_cores(&mut self) {
        self.dsp.reset(&mut self.fab);
        Processor::reset(&mut *self.cpu, ResetKind::PowerOn);
        self.cpu.set_local(Time(ticks(self.fab.cx.now)));
        self.mcu_xlat_loaded();
        self.sync();
    }

    /// The core's interrupt inputs set from the fabric's lines.
    fn sync(&mut self) {
        let lines = self.fab.lines();
        Processor::set_irq_inputs(&mut *self.cpu, lines);
    }

    /// The frame crossing the ISA boundary at `pc`, where the core stopped at the tap's breakpoint before the entry's
    /// instruction: read with peeks through the core's tables and the fabric's memories, kept, its line printed unless
    /// the run is quiet. `false` where the tap has no entry at `pc` (a breakpoint of the debugger's).
    fn isa_capture(&mut self, pc: u64) -> bool {
        let Ok(pc) = u32::try_from(pc) else {
            return false;
        };
        let Some(mut tap) = self.fab.isa.take() else {
            return false;
        };
        let hit = tap.at(pc).is_some();
        if hit {
            let regs = self.cpu.regs().r;
            let peek = CorePeek {
                cpu: &self.cpu,
                fab: &self.fab,
            };
            let line = tap.capture(pc, &regs, self.fab.cx.now, &peek);
            if let Some(l) = line
                && self.fab.isa_print
            {
                self.fab.cx.fx.print(Stream::Stdout, format_args!("{l}"));
            }
        }
        self.fab.isa = Some(tap);
        hit
    }

    /// The landmarks the node bound, by name: the ISA tap's two entries (0 unarmed), for the run's `landmarks` line.
    #[must_use]
    pub fn isa_bound(&self) -> [(&'static str, u32); 2] {
        let (down, up) = self.fab.isa.as_ref().map_or((0, 0), |t| (t.down, t.up));
        [
            (ngfxe_emu_instruments::isa::DOWN, down),
            (ngfxe_emu_instruments::isa::UP, up),
        ]
    }
}

/// The kernel's entry, as the ROM gives it and the boot reads it, for a trial that marks it: the ROM header's primary
/// file (`iPrimaryFile`, `+0xA0`), a ROM entry whose address (`+4`) is the file's image header, whose entry point
/// (`iEntryPoint`, `+0x10`) is where the boot jumps \[C:fw: the 7610's boot, `0x1478` and `0x1528`; the offsets are EKA1's `TRomHeader`,
/// `TRomEntry` and `TRomImageHeader`, R: the S60 2.1 SDK's `e32rom.h`\]. No address of the firmware's is the node's.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct KernelEntry {
    /// The primary file's image header, a virtual address.
    pub image: u32,
    /// Its entry point, a virtual address.
    pub entry: u32,
}

impl KernelEntry {
    /// The ROM header's first word: an ARM `B`, the reset vector of the header's jump area.
    const BRANCH: u32 = 0xEA;
    /// `iRomBase`.
    const ROM_BASE: u32 = 0x8C;
    /// `iRomSize`.
    const ROM_SIZE: u32 = 0x90;
    /// `iPrimaryFile`.
    const PRIMARY: u32 = 0xA0;
    /// A ROM entry's address (`iAddressLin`).
    const ENTRY_ADDRESS: u32 = 4;
    /// An image header's entry point (`iEntryPoint`).
    const ENTRY_POINT: u32 = 0x10;

    /// The entry of the ROM whose header is at physical 0 (`word`, a physical read), its virtual addresses read through
    /// `virt` (a virtual read through the boot's tables). `None` where the header is not an EKA1 ROM's (the first word
    /// an ARM branch, the base page-aligned, the primary file and the entry inside the ROM) or a read fails.
    pub fn read(word: impl Fn(u32) -> Option<u32>, virt: impl Fn(u32) -> Option<u32>) -> Option<KernelEntry> {
        let read_virt = |va: u32| virt(va).and_then(&word);
        if word(0)? >> 24 != Self::BRANCH {
            return None;
        }
        let (base, size) = (word(Self::ROM_BASE)?, word(Self::ROM_SIZE)?);
        let inside = |a: u32| base != 0 && base & 0xFFF == 0 && a.wrapping_sub(base) < size;
        let primary = word(Self::PRIMARY)?;
        if !inside(primary) {
            return None;
        }
        let image = read_virt(primary.checked_add(Self::ENTRY_ADDRESS)?)?;
        let entry = read_virt(image.checked_add(Self::ENTRY_POINT)?)?;
        (inside(image) && inside(entry)).then_some(KernelEntry { image, entry })
    }
}

impl Wd2Node {
    /// The switch `mcu-xlat` and, for a comparison, `mcu-xlat.check` (the lockstep), `mcu-xlat.here` (blocks compiled
    /// on the machine's thread), `mcu-xlat.flat` (no resume points), `mcu-xlat.program` (on as built: code in pages
    /// only its program's domain opens runs in blocks), `mcu-xlat.sources` (on as built: an empty SOURCE and the timers
    /// read inside a block), `mcu-xlat.sites` (the report's counts by address) and `mcu-xlat.hot-N` (the meetings of a
    /// key before its block is made), set before it.
    fn set_xlat_switch(&mut self, rest: &str, on: bool) -> bool {
        use crate::mcu_xlat_setup::{McuXlatMode, McuXlatSetup};
        let mode = match rest {
            "" => McuXlatMode::On,
            ".check" => McuXlatMode::Check,
            ".sites" => {
                self.xlat_setup.sites = on;
                return true;
            }
            ".program" => {
                self.xlat_setup.program = if on { McuXlatSetup::default().program } else { 0 };
                return true;
            }
            ".sources" => {
                self.xlat_setup.sources = on;
                return true;
            }
            ".here" => {
                self.xlat_setup.here = on;
                return true;
            }
            ".flat" => {
                self.xlat_setup.resumes = !on;
                return true;
            }
            _ => {
                let Some(hot) = rest.strip_prefix(".hot-").and_then(|n| n.parse().ok()) else {
                    return false;
                };
                self.xlat_setup.hot = if on { hot } else { McuXlatSetup::default().hot };
                return true;
            }
        };
        let mode = if on { mode } else { McuXlatMode::Off };
        self.mcu_xlat_mode() == mode || self.set_mcu_xlat(mode, self.xlat_setup).is_ok()
    }

    /// The switch `dsp-xlat` ([`crate::levers::DSP_XLAT`]) and what follows its name. A host the executor does not know
    /// interprets, as a build without one does, and the refusal is there to read ([`names::XLAT_REFUSED`]).
    fn set_dsp_xlat_switch(&mut self, rest: &str, on: bool) -> bool {
        if rest.is_empty() {
            if let Err(why) = self.set_dsp_xlat(on) {
                self.xlat_refused = Some(why);
            }
            return true;
        }
        let Some(hot) = rest.strip_prefix(".hot-").and_then(|n| n.parse().ok()) else {
            return false;
        };
        self.dsp_hot = on.then_some(hot);
        true
    }
}

impl Node for Wd2Node {
    fn agents(&self) -> &[AgentInfo] {
        &self.agents
    }

    fn kind(&self) -> &'static str {
        "wd2"
    }

    fn run_agent(&mut self, a: AgentId, limit: Time) -> RunExit {
        self.fab.note_code();
        // the DSP: item 16b on the fabric (crate::dsp); nothing for the rest of a step in which the chip was reset,
        // nor on a processor core of its own
        if a.0 != 0 {
            if self.fab.away || self.fab.d.chip_reset.asked {
                return RunExit::Gated;
            }
            let exit = self.dsp.run(&mut self.fab, limit);
            self.refresh_agents();
            return exit;
        }
        let mut exit = RunExit::Yield;
        while exit == RunExit::Yield && !self.fab.halted() && !self.fab.lead.dead {
            // the power chip switched the phone off: the step's tail takes the power-off (`power_off`)
            if self.fab.d.uem.power_mode() != ngfxe_pmic_uem::mode::PWR_ON {
                break;
            }
            exit = RunOn::run(&mut *self.cpu, &mut *self.fab, limit);
            if self.fab.poll.recording() {
                let reads = self.fab.view.counters().n_reads;
                self.fab.poll.instruction(self.cpu.mark(), reads, exit);
            }
            self.take_idle_stop();
            // ahead of the DSP, the steps before the instruction first ([`crate::lead`])
            if self.fab.lead.on && !matches!(exit, RunExit::Limit | RunExit::Yield | RunExit::Gated) {
                self.fab.lead_settle(true);
                if self.fab.lead.dead {
                    break;
                }
            }
            // the ISA tap's breakpoint: the frame captured, and the run goes on through the entry
            if let RunExit::Breakpoint { pc } = exit
                && self.isa_capture(pc)
            {
                exit = RunExit::Yield;
            }
        }
        // the MCU is set back: the step is not over ([`crate::lead`])
        if self.fab.lead.dead {
            return RunExit::Limit;
        }
        self.fab.cx.steps = self.fab.cx.steps.wrapping_add(1);
        self.refresh_agents();
        match exit {
            RunExit::Breakpoint { .. } | RunExit::Watchpoint { .. } | RunExit::Stop => exit,
            _ => RunExit::Limit,
        }
    }

    fn device_phase(&mut self, now: Time) {
        self.fab.cx.now = now.0 / TPS;
        self.beside_phase();
        self.sync();
        self.refresh_agents();
    }

    fn next_due(&self) -> Time {
        let f = &self.fab;
        if f.cx.fx.touched() {
            return Time(ticks(f.cx.now));
        }
        // the machine's sleep ends where it does with a tick at every input edge ([`crate::levers::CTSI_EDGES`]): one
        // that crosses a slice's end is taken whole, so a longer one would end the slice, and take its keys, later
        let due = if f.levers.ctsi_edges {
            f.quiet_until.min(f.d.ctsi.edge_after(f.cx.now))
        } else {
            f.quiet_until
        };
        if due == u64::MAX { Time::NEVER } else { Time(ticks(due)) }
    }

    fn sections(&self) -> &[SectionDecl] {
        &self.decls
    }

    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        let Some(&s) = self.secs.get(index) else {
            v.fail(ResultCode::ErrInval, format!("no section {index}"));
            return;
        };
        if !v.loading() && self.fab.away {
            v.fail(
                ResultCode::ErrState,
                "the DSP is out on a core of its own: a save settles the node first".into(),
            );
            return;
        }
        // a save holds the CTSI as a tick at every input edge leaves it ([`crate::levers::CTSI_EDGES`])
        if !v.loading() && self.fab.levers.ctsi_edges {
            self.fab.settle_ctsi();
        }
        let f = &mut *self.fab;
        match s {
            Sec::Ctx => f.cx.visit(v),
            Sec::Net(key) => f.d.net.visit_section(key, v),
            Sec::Space => SpaceState {
                view: &mut f.view,
                stores: &mut f.mem.stores,
            }
            .visit(v),
            Sec::Nor(k) => {
                if let Some(att) = f.d.nor.get_mut(usize::from(k)) {
                    ngfxe_part_mem::nor::NorSection {
                        att,
                        stores: &mut f.mem.stores,
                    }
                    .visit(v);
                }
            }
            Sec::Tc => f.d.tc.visit(v),
            Sec::SysCtl => f.d.sysctl.visit(v),
            Sec::Icv => f.d.icv.visit(v),
            Sec::Ficv => f.d.ficv.visit(v),
            Sec::Timers => f.d.timers.visit(v),
            Sec::Sdma => f.d.sdma.visit(v),
            Sec::Pll => f.d.pll.visit(v),
            Sec::DspPll => f.d.dsppll.visit(v),
            Sec::AccPll => f.d.accpll.visit(v),
            Sec::Ctsi => f.d.ctsi.visit(v),
            Sec::ChipReset => f.d.chip_reset.visit(v),
            Sec::Sti => crate::devs::StiSection(&mut f.d.sti).visit(v),
            Sec::Cbus => f.d.uif.cbus.visit(v),
            Sec::Uem => f.d.uem.visit(v),
            Sec::Uemek => {
                if let Some(ek) = f.d.uem.uemek_mut() {
                    ek.visit(v);
                }
            }
            Sec::Battery => {
                if let Some(b) = f.d.pack.cell_mut() {
                    b.visit(v);
                }
            }
            Sec::Zocus => {
                if let Some(z) = f.d.zocus.as_mut() {
                    z.visit(v);
                }
            }
            Sec::ZocusPeriod => {
                if let Some(g) = f.d.gauge_irq.as_mut() {
                    g.period.visit(v);
                }
            }
            Sec::Bluetooth => {
                if let Some(b) = f.d.bluetooth.as_deref_mut() {
                    b.chip.visit(v);
                }
            }
            Sec::LVoice => {
                if let Some(b) = f.d.bluetooth.as_deref_mut() {
                    b.voice.visit(v);
                }
            }
            Sec::BluetoothUart => {
                if let Some(b) = f.d.bluetooth_uart.as_deref_mut() {
                    b.chip.visit(v);
                }
            }
            Sec::LPort => {
                if let Some(b) = f.d.bluetooth_uart.as_deref_mut() {
                    b.port.visit(v);
                }
            }
            Sec::Usb => {
                if let Some(u) = f.d.usb.as_deref_mut() {
                    u.chip.visit(v);
                }
            }
            Sec::UsbPort => {
                if let Some(u) = f.d.usb.as_deref_mut() {
                    u.port.visit(v);
                }
            }
            Sec::Uif => f.d.uif.visit(v),
            Sec::Codec => f.d.sound.codec.visit(v),
            Sec::Audio => f.d.sound.mixer.visit(v),
            Sec::Accif => f.d.accif.visit(v),
            Sec::Pup => f.d.pup.visit(v),
            Sec::Simif => f.d.simif.visit(v),
            Sec::TestIf => f.d.testif.visit(v),
            Sec::StWire => {
                if let Some(w) = f.d.stwire.as_deref_mut() {
                    w.visit(v);
                }
            }
            Sec::DspMif => f.d.dspmif.visit(v),
            Sec::DspHold => f.d.dsp_hold.visit(v),
            Sec::Lead3Mmi => f.d.lead3mmi.visit(v),
            Sec::Api => crate::api::ApiSection {
                store: f.d.api_ram,
                stores: &mut f.mem.stores,
            }
            .visit(v),
            Sec::Dif => f.d.dif.visit(v),
            Sec::Gpio => f.d.gpio.visit(v),
            Sec::Mmc => f.d.mmc.visit(v),
            Sec::Ccp => f.d.ccp.visit(v),
            Sec::Sensor | Sec::SensorBus | Sec::Pictures => {
                if let Some(c) = f.d.camera.as_deref_mut() {
                    match s {
                        Sec::Sensor => c.sensor.visit(v),
                        Sec::SensorBus => c.bus.visit(v),
                        _ => c.turn.visit(v),
                    }
                }
            }
            Sec::MmcRun => f.d.slot.run.visit(v),
            Sec::MmcCard => {
                if let Some(c) = f.d.slot.card.as_mut() {
                    c.visit(v);
                }
            }
            Sec::MmcMedium => {
                if let Some(c) = f.d.slot.card.as_mut() {
                    c.medium().visit(v);
                }
            }
            Sec::UifLines => {
                if let Some(l) = f.d.uif.lines_mut() {
                    l.visit(v);
                }
            }
            Sec::Keys => f.d.cols.visit(v),
            Sec::Lcd => f.d.panel.lcd.visit(v),
            Sec::LcdBus => f.d.panel.bus.visit(v),
            Sec::SimCard => {
                if let Some(c) = f.d.card.as_mut() {
                    c.engine_mut().visit(v);
                }
            }
            Sec::MiniSim => {
                if let Some(c) = f.d.card.as_mut() {
                    c.backend_mut().visit(v);
                }
            }
            Sec::Osmo => {
                if let Some(o) = f.d.osmo.as_mut() {
                    o.visit(v);
                }
            }
            Sec::Cpu => Processor::visit(&mut *self.cpu, v),
            Sec::DspPllLle => {
                if let Some(l) = f.d.dsppll.lle.as_deref_mut() {
                    l.visit(v);
                }
            }
            Sec::DspMifLle => {
                if let Some(l) = f.d.dspmif.lle.as_deref_mut() {
                    l.visit(v);
                }
            }
            Sec::CtsiDsp => {
                if let Some(h) = f.d.ctsi.dsp_half_mut() {
                    h.visit(v);
                }
            }
            Sec::DspMem => {
                if let Some(d) = f.dsp.as_deref_mut() {
                    DspMemSection {
                        dsp: d,
                        stores: &mut f.mem.stores,
                    }
                    .visit(v);
                }
            }
            Sec::DspIo => {
                if let Some(d) = f.dsp.as_deref_mut() {
                    DspIoSection {
                        dsp: d,
                        stores: &mut f.mem.stores,
                    }
                    .visit(v);
                }
            }
            Sec::DspCore => self.dsp.visit_core(v),
            Sec::DspAgent => self.dsp.visit_agent(v),
            Sec::Mfi
            | Sec::MfiRx
            | Sec::MfiFsm
            | Sec::MfiTx
            | Sec::MfiAir
            | Sec::MfiCell
            | Sec::MfiDelay
            | Sec::NetAir
            | Sec::Dbus
            | Sec::Scu
            | Sec::Coder
            | Sec::CoderUnit
            | Sec::RfDie
            | Sec::Rhea
            | Sec::DspDma
            | Sec::DspSio
            | Sec::MdiIrq
            | Sec::MdiSm => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    match s {
                        Sec::Mfi => l.mfi.visit(v),
                        Sec::MfiRx => l.mfi.rx.visit(v),
                        Sec::MfiFsm => l.mfi.fsm.visit(v),
                        Sec::MfiTx => l.mfi.tx.visit(v),
                        Sec::MfiAir => l.air.visit(v),
                        Sec::MfiCell => {
                            if let Some(c) = l.cell.as_deref_mut() {
                                c.rx.visit(v);
                                c.tx.visit(v);
                            }
                        }
                        Sec::MfiDelay => {
                            if let Some(d) = l.rx_delay.as_deref_mut() {
                                d.visit(v);
                            }
                        }
                        Sec::NetAir => {
                            if let Some(c) = l.cell.as_deref_mut() {
                                c.bts.visit_with(&mut *f.d.net, v);
                            }
                        }
                        Sec::Scu => l.scu.visit(v),
                        Sec::Coder => l.coder.visit(v),
                        Sec::CoderUnit => l.coder.unit.visit(v),
                        Sec::Rhea => l.rhea.visit(v),
                        Sec::DspDma => l.dma.visit(v),
                        Sec::DspSio => l.pcm.visit(v),
                        Sec::MdiIrq => l.irq.visit(v),
                        Sec::MdiSm => {
                            if let Some(m) = l.sm.as_mut() {
                                m.visit(v);
                            }
                        }
                        Sec::RfDie => {
                            if let Some(h) = l.rf.as_mut() {
                                h.visit(v);
                            }
                        }
                        _ => l.dbus.visit(v),
                    }
                }
            }
        }
    }

    fn settle(&mut self) {
        self.beside_home();
    }

    fn keep_whole(&mut self, on: bool) {
        self.beside_stays(on);
    }

    fn gone_sections(&self) -> Vec<(u8, ngfxe_emu_core::Leaf)> {
        let mut out = Vec::new();
        self.fab.d.net.gone_sections(&mut out);
        out
    }

    fn visit_gone(&mut self, key: u8, v: &mut dyn Visitor) {
        self.fab.d.net.visit_gone(key, v);
    }

    fn loaded(&mut self) {
        self.fab.on = self.fab.d.uem.power_mode() == ngfxe_pmic_uem::mode::PWR_ON;
        self.fab.quiet_until = 0;
        self.beside_forget();
        self.dsp.loaded();
        self.mcu_xlat_loaded();
        self.cpu.drop_window();
        self.sync();
        self.refresh_agents();
    }

    fn take_diags(&mut self, out: &mut Vec<DiagEvent>) {
        let f = &mut self.fab;
        if f.cx.fx.has_diags() {
            f.cx.drain_diags(|d| out.push(d));
        }
    }
}

impl StepNode for Wd2Node {
    fn clock(&self) -> NodeClock {
        NodeClock {
            steps: self.fab.cx.steps,
            now: Time(ticks(self.fab.cx.now)),
        }
    }

    fn end_quiet(&mut self, _: bool) {
        self.fab.quiet_until = 0;
        self.fab.cut = (u64::MAX, u64::MAX);
    }

    fn run_plain(&mut self, a: AgentId, until_step: u64, events: &[u16]) -> ngfxe_emu_core::Plain {
        if a.0 != 0 {
            return self.dsp_batch(until_step, events);
        }
        if self.fab.levers.mcu_lead {
            return self.lead_batch(a, until_step, events);
        }
        self.plain_batch(a, until_step, events)
    }

    /// With the MCU's lead (`crate::lead`).
    fn plain_interleaves(&self) -> bool {
        self.fab.levers.mcu_lead
    }

    /// While the MCU's clock is stopped (`crate::idle`).
    fn may_sleep(&self) -> bool {
        self.idle_may_sleep()
    }

    fn jump(&mut self, k: u64, why: Jump) {
        let f = &mut self.fab;
        f.cx.steps = f.cx.steps.wrapping_add(k);
        f.cx.now = f.cx.now.wrapping_add(k);
        let t = Time(ticks(f.cx.now));
        if why == Jump::Sleep {
            self.idle_jump();
        } else {
            self.cpu.set_local(t);
        }
    }

    /// On from the first step, past the power-up sequence; off from the power chip's switch-off to the end of its next
    /// power-up sequence.
    fn powered(&self) -> bool {
        self.fab.on
    }

    fn power_mode(&self) -> PowerMode {
        self.fab.d.uem.power_state()
    }

    fn power_wake(&self) -> PowerWake {
        self.fab.d.uem.power_wake(self.fab.cx.now, ticks)
    }

    /// The power chip alone while the phone is off: its clock, then its power-up sequence, at whose end the phone boots.
    fn off_tick(&mut self) -> Option<&'static str> {
        let f = &mut *self.fab;
        f.d.uem.tick_rtc(&mut f.cx);
        f.drain();
        let released = {
            let d = &mut *f.d;
            let mut peers = crate::battery::power_peers!(d);
            d.uem.power_tick(&mut f.cx, &mut peers)
        };
        f.drain();
        let cause = f.d.uem.on_cause_str();
        if released {
            f.power_up();
            self.reset_cores();
        }
        self.refresh_agents();
        released.then_some(cause)
    }

    fn power_off(&mut self) -> PowerNote {
        self.fab.power_off();
        self.refresh_agents();
        let u = &self.fab.d.uem;
        PowerNote {
            off_cause: u.off_cause_str(),
            on_cause: u.on_cause_str(),
        }
    }

    fn watchdog_starvations(&self) -> u64 {
        self.fab.d.uem.n_wd_starvations
    }

    fn sw_reset(&mut self) -> Option<ResetNote> {
        let r = self.fab.d.chip_reset.take()?;
        let note = self.fab.reset_note(&r, self.cpu.is_thumb());
        self.fab.rewind_reset(&note);
        self.fab.chip_reset(r.value);
        self.reset_cores();
        self.refresh_agents();
        Some(note)
    }

    fn take_stop(&mut self) -> Option<String> {
        let f = &mut *self.fab;
        if let Some(s) = f.stop.take() {
            return Some(format!("stop      step {}: {s}", f.cx.steps));
        }
        let a = *f.cx.fx.pending_abort()?;
        let _ = f.cx.fx.take_abort();
        Some(a.stop_line(f.cx.steps))
    }
}

/// The microphone's name.
const MIC: &str = "mic";

/// The panel's glass, the node's one display ([`crate::panel`]); the board's lights (`crate::outputs`); its keys
/// ([`crate::keys`]) and what is plugged in, with the rest of the front panel (`crate::plugs`); its sound, the mixer's
/// only stream, and the microphone into the codec interface ([`crate::codec`]) with its built-in sample (`crate::sounds`);
/// the NOR banks end to end, its one medium ([`crate::MEDIA`]), and a card in the slot; what is on the SIM card in the
/// holder ([`crate::sim`]); the FBUS cable's host port, ACCIF's UART ([`crate::FBUS_PORT`]), and the USB cable's where
/// the board has a controller ([`crate::USB_PORT`]); the trace window's line in the report at the build.
impl PhoneIo for Wd2Node {
    fn app_speed_switches(&self) -> &'static [&'static str] {
        // a node whose DSP can have no core of its own has the others
        self.fab
            .beside
            .as_deref()
            .map_or(&crate::levers::ALL, |b| crate::levers::app(b.own.0.board.id))
    }

    fn set_speed(&mut self, name: &str, on: bool) -> bool {
        if let Some(rest) = name.strip_prefix(crate::levers::MCU_XLAT) {
            return self.set_xlat_switch(rest, on);
        }
        if let Some(rest) = name.strip_prefix(crate::levers::DSP_XLAT) {
            return self.set_dsp_xlat_switch(rest, on);
        }
        if let Some(rest) = name.strip_prefix(crate::levers::TWO_CORES) {
            return self.set_beside(rest, on);
        }
        // the second node has the switches it was made with
        self.beside_anew();
        if name == crate::levers::CTSI_EDGES {
            // the edges passed over are taken first, and the next phase weighs the CTSI's due by the new rule
            self.fab.settle_ctsi();
            self.fab.quiet_until = 0;
        }
        self.fab.levers.set(name, on)
    }

    fn set_switch(&mut self, switch: Switch) -> bool {
        match switch {
            Switch::RewindTriggers(on) => self.fab.rewind = on,
            Switch::DspReadsOn(on) => {
                let Some(d) = self.fab.dsp.as_deref_mut() else {
                    return false;
                };
                d.reads_on = on;
            }
            _ => return false,
        }
        true
    }

    fn take_xlat_caches(&mut self) -> Option<ngfxe_emu_core::XlatCaches> {
        let x = self.mcu_xlat_take()?;
        let blocks = Self::mcu_xlat_blocks(&x);
        Some(ngfxe_emu_core::XlatCaches::new(x, blocks))
    }

    /// Another machine's translator in place of this node's own, or kept until the switch turns this node's on.
    fn put_xlat_caches(&mut self, caches: ngfxe_emu_core::XlatCaches) -> Result<(), ngfxe_emu_core::XlatCaches> {
        let x = caches.open::<Box<crate::mcu_xlat::McuXlat>>()?;
        if self.mcu_xlat.is_some() {
            let _ = self.mcu_xlat_put(x);
        } else {
            self.xlat_spare = Some(x);
        }
        Ok(())
    }

    fn xlat_queued(&self) -> usize {
        self.mcu_xlat_queued()
    }

    fn xlat_settle(&mut self, budget_us: u64) -> usize {
        self.mcu_xlat_settle(budget_us)
    }

    fn answers(&self) -> SurfaceParts {
        crate::plugs::ANSWERS
    }

    fn panel(&self) -> Panel {
        self.panel_now()
    }

    /// The board's lights at their levels on the power chip's outputs (`crate::outputs`), dark while the phone is off.
    fn lights(&self, out: &mut Vec<Light>) {
        let d = &self.fab.d;
        d.lights.lit(&d.uem, self.fab.on, out);
    }

    fn displays(&self) -> usize {
        1
    }

    /// The panel's glass: its RAM whole, 176 × 208 at 16 bits ([`ngfxe_part_display::Dcs16`]'s frame source).
    fn display(&self, i: usize) -> Option<&dyn FrameSource> {
        (i == 0).then_some(&self.fab.d.panel.lcd as &dyn FrameSource)
    }

    /// The NOR ([`crate::MEDIA`]), then a card in the slot.
    fn media(&self) -> usize {
        crate::MEDIA.len() + usize::from(self.fab.d.slot.card.is_some())
    }

    fn medium(&self, i: usize) -> Option<MediaView<'_>> {
        match i {
            0 => Some(MediaView::new(crate::NOR_SLOT, &self.fab.mem)),
            1 => Some(MediaView::new(crate::MMC_SLOT, self.fab.d.slot.card.as_ref()?.image())),
            _ => None,
        }
    }

    fn memory_card_changes(&self) -> Option<u64> {
        self.fab.d.slot.card.as_ref().map(ngfxe_part_mem::mmc::MmcCard::changes)
    }

    fn memory_card(&self) -> Option<ngfxe_card::Image> {
        self.fab.d.slot.card.as_ref().map(|c| c.image().clone())
    }

    /// The power chip's clock, with its alarm and calibration registers.
    fn rtc(&self) -> Option<RtcBackup> {
        Some(self.fab.d.uem.rtc_save(self.fab.cx.now).into())
    }

    fn sim_card(&self) -> Option<Vec<u8>> {
        self.fab.d.card.as_ref().map(|c| c.backend().kept())
    }

    fn lay_sim_card(&mut self, kept: &[u8]) -> Result<bool, &'static str> {
        match self.fab.d.card.as_mut() {
            Some(c) => c.backend_mut().lay(kept).map(|()| true),
            None => Ok(false),
        }
    }

    /// One: the mixer's, at `ngfxe-part-audio`'s rate, mono.
    fn sounds(&self) -> usize {
        1
    }

    fn sound(&self, i: usize) -> Option<SoundStream> {
        (i == 0).then_some(SoundStream {
            name: "sound",
            rate: ngfxe_part_audio::AUDIO_RATE,
            channels: 1,
        })
    }

    /// Renders the mixer up to the node's time.
    fn render_sound(&mut self, stream: usize, sink: &mut dyn FnMut(&[i16])) {
        if stream == 0 {
            let f = &mut *self.fab;
            f.d.sound.mixer.render(f.cx.now, |b| sink(b));
        }
    }

    fn sound_samples(&self, stream: usize) -> u64 {
        if stream == 0 { self.fab.d.sound.mixer.pos() } else { 0 }
    }

    /// The camera module, where one is fitted (`crate::camera`).
    fn cameras(&self) -> usize {
        usize::from(self.fab.d.camera.is_some())
    }

    fn camera(&self, i: usize) -> Option<Camera> {
        let c = self.fab.d.camera.as_deref().filter(|_| i == 0)?;
        Some(c.surface())
    }

    fn set_camera_scene(&mut self, camera: usize, scene: CameraScene) -> bool {
        match self.fab.d.camera.as_deref_mut() {
            Some(c) if camera == 0 => c.sensor.show(scene),
            _ => false,
        }
    }

    fn camera_reads(&self, camera: usize) -> u64 {
        let c = self.fab.d.camera.as_deref().filter(|_| camera == 0);
        c.map_or(0, |c| c.sensor.scene_reads())
    }

    fn camera_large(&self, camera: usize) -> bool {
        let c = self.fab.d.camera.as_deref().filter(|_| camera == 0);
        c.is_some_and(|c| c.sensor.large())
    }

    fn camera_preview(&self, camera: usize, width: u32, height: u32, rgb: &mut [u8]) -> bool {
        let fits = u64::from(width) * u64::from(height) * 3 == rgb.len() as u64 && width > 0 && height > 0;
        match self.fab.d.camera.as_deref().filter(|_| camera == 0 && fits) {
            Some(c) => {
                c.sensor.preview(width, height, rgb);
                true
            }
            None => false,
        }
    }

    /// The outputs' cadence: the microphone's built-in sample (`crate::sounds`).
    fn tick_outputs(&mut self) {
        self.sounds_tick();
    }

    /// The microphone into the codec interface (`crate::codec`).
    fn microphones(&self) -> usize {
        1
    }

    fn microphone(&self, i: usize) -> Option<Microphone> {
        if i != 0 {
            return None;
        }
        let f = &*self.fab;
        let mic = &f.d.mic;
        Some(Microphone {
            name: MIC,
            rate: ngfxe_part_audio::MIC_RATE,
            channels: 1,
            live: mic.is_live(),
            listening: f.d.uem.codec_control() & ngfxe_pmic_uem::audio::MIC_ON != 0 || f.d.headset_listens(),
            ahead: mic.live_ahead(f.cx.now),
            stats: mic.live_stats(),
        })
    }

    fn set_mic_live(&mut self, mic: usize, live: bool) -> bool {
        if mic != 0 {
            return false;
        }
        let hz = crate::TIME_BASE.step_hz();
        self.fab.beside_hears(|m, _| m.set_live(live.then_some(hz)));
        true
    }

    fn mic_push(&mut self, mic: usize, samples: &[i16], target: u64) -> bool {
        if mic != 0 {
            return false;
        }
        self.fab
            .beside_hears(|m, now| m.live_push(now, samples, target).is_some())
    }

    fn mic_restart(&mut self, mic: usize) {
        if mic == 0 {
            self.fab.beside_hears(|m, _| m.live_reset());
        }
    }

    fn mic_level(&self, mic: usize) -> Option<u16> {
        (mic == 0).then(|| self.fab.d.mic.take_level())
    }

    fn sound_wants(&mut self, out: &mut Vec<[u8; 32]>) {
        self.fab.d.sounds.drain_wants(out);
    }

    fn sounds_waiting(&mut self, out: &mut Vec<[u8; 32]>) {
        self.sounds_called_for();
        self.fab.d.sounds.waiting(out);
    }

    fn sound_supply(&mut self, sha256: [u8; 32], content: &ngfxe_emu_core::surface::SoundContent) -> bool {
        let d = &mut self.fab.d;
        if !(d.sounds.awaits(&sha256) && d.sounds.give(sha256, content.clone())) {
            return false;
        }
        // heard from this step on, as a restored machine must hear it (`crate::sounds`)
        crate::sounds::given_now(d, sha256, content);
        true
    }

    /// A key or a plug of the board's set moved ([`crate::keys`]); any other input is unsupported.
    fn input(&mut self, input: &Input) -> Applied {
        match *input {
            Input::Key { id, down } => self.key_input(id, down),
            Input::Plug { id, how } => self.plug_input(id, how),
            _ => Applied::Unsupported,
        }
    }

    /// The FBUS cable's UART (ACCIF's F-UART, port 0), as the UPP and TIKU nodes declare it: the factory's steps and a
    /// PC's tools talk to the cellular software through it. Then the infrared's, on a board with a transceiver
    /// ([`crate::IR_PORT`]), the air of the Bluetooth module where the board fits one ([`crate::BT_PORT`]): the
    /// frames of `ngfxe_bluetooth::air`; and the USB connector's, where the board has a controller
    /// ([`crate::USB_PORT`]).
    fn host_ports(&self, out: &mut Vec<HostPort>) {
        out.extend((0..).map_while(|k| self.port_name(k)).map(|name| HostPort {
            name,
            kind: if name == crate::USB_PORT {
                PortKind::Usb
            } else {
                PortKind::Uart
            },
        }));
    }

    fn port_send(&mut self, port: usize, bytes: &[u8]) -> usize {
        let name = self.port_name(port);
        let f = &mut self.fab;
        match name {
            Some(crate::FBUS_PORT) => f.d.accif.host_send(bytes),
            Some(crate::IR_PORT) => f.d.accif.ir_host_send(f.cx.now, bytes),
            Some(crate::USB_PORT) => f.d.usb.as_deref_mut().map_or(0, |u| u.port.offer(bytes)),
            Some(_) => f.d.controller_mut().map_or(0, |c| c.air_in(bytes)),
            None => 0,
        }
    }

    fn port_recv(&mut self, port: usize, out: &mut [u8]) -> usize {
        let name = self.port_name(port);
        let d = &mut self.fab.d;
        match name {
            Some(crate::FBUS_PORT) => d.accif.host_recv(out),
            Some(crate::IR_PORT) => d.accif.ir_host_recv(out),
            Some(crate::USB_PORT) => d.usb.as_deref_mut().map_or(0, |u| u.port.collect(out)),
            Some(_) => d.controller_mut().map_or(0, |c| c.air_out(out)),
            None => 0,
        }
    }

    /// The air's: `AIR_WAITS` while a frame waits for the module's time, before which it takes no other.
    fn port_pending(&self, port: usize) -> u32 {
        let d = &self.fab.d;
        match self.port_name(port) {
            Some(crate::FBUS_PORT) => d.accif.host_pending(),
            Some(crate::IR_PORT) => d.accif.ir_host_pending(),
            Some(crate::BT_PORT) if d.controller().is_some_and(ngfxe_part_wireless::Controller::air_waits) => AIR_WAITS,
            _ => 0,
        }
    }

    /// The infrared's while the phone listens on it, the air's once it has switched its Bluetooth on
    /// ([`ngfxe_part_wireless::Controller::on_air`]).
    fn port_live(&self, port: usize) -> bool {
        let d = &self.fab.d;
        match self.port_name(port) {
            Some(crate::IR_PORT) => d.accif.ir_hears(),
            Some(crate::BT_PORT) => d.controller().is_some_and(ngfxe_part_wireless::Controller::on_air),
            _ => true,
        }
    }

    fn report(&mut self, ask: &ReportAsk<'_>, out: &mut Vec<ReportSection>) {
        match ask {
            ReportAsk::TraceWindow => out.push(ReportSection::of("osmo", alloc::vec![self.osmo_line()])),
            ReportAsk::Chipset => out.push(ReportSection::of("isa", alloc::vec![self.isa_line()])),
            // the battery's charge, where one was chosen: at the start, and at the end
            ReportAsk::Supply => {
                if let Some(l) = self.fab.d.pack.line() {
                    out.push(ReportSection::of("battery", alloc::vec![l]));
                }
            }
            ReportAsk::Power => {
                let f = &mut *self.fab;
                let sw = crate::battery::switch(f.d.uem.charge_switch(f.cx.now));
                if let Some(l) = f.d.pack.end_line(f.cx.now, sw) {
                    out.push(ReportSection::of("battery", alloc::vec![l]));
                }
            }
            ReportAsk::Run { .. } => {
                out.push(ReportSection::of("panel", self.panel_lines()));
                out.push(ReportSection::of("accif", self.accif_lines()));
                if let Some(u) = self.fab.d.usb.as_deref()
                    && u.port.n_transactions != 0
                {
                    let line = format!(
                        "usb       {} transaction(s); {} packet(s) taken, {} sent; {} command(s) with no model, {} \
                         frame(s) of the PC's refused",
                        u.port.n_transactions, u.chip.n_in, u.chip.n_out, u.chip.n_unmodelled, u.port.n_refused
                    );
                    out.push(ReportSection::of("usb", alloc::vec![line]));
                }
                if let Some(card) = self.fab.d.slot.card.as_ref() {
                    let line = format!(
                        "card      {} command(s), {} unanswered; {} sector(s) read, {} written; {} time-out(s)",
                        card.n_commands, card.n_unanswered, card.n_read, card.n_written, self.fab.d.slot.run.n_timeouts
                    );
                    out.push(ReportSection::of("card", alloc::vec![line]));
                }
                if let Some(c) = self.fab.d.camera.as_deref() {
                    let mut s = String::new();
                    let _ = c.report(&self.fab.d.ccp, &mut s);
                    out.push(ReportSection::of("camera", s.lines().map(String::from).collect()));
                }
                if let Some(t) = self.fab.isa.as_ref() {
                    out.push(ReportSection::of("isa", alloc::vec![t.line()]));
                }
                let mut dsp = self.dsp_lines();
                // on a processor core of its own (`crate::beside`), where it was
                dsp.extend(self.two_cores_lines());
                if !dsp.is_empty() {
                    out.push(ReportSection::of("dsp", dsp));
                }
                // what it asked of the hardware that isn't there
                let unknown = self.fab.d.catch.lines();
                if !unknown.is_empty() {
                    out.push(ReportSection::of("unknown", unknown));
                }
            }
            // the codec interface and the mixer: the sound the host heard
            ReportAsk::Outputs => {
                let d = &self.fab.d;
                let mut s = String::new();
                let _ = d.sound.report(&mut s);
                let mut lines: Vec<String> = s.lines().map(String::from).collect();
                if d.mic_default && !d.mic.samples().is_empty() {
                    let m = &ngfxe_sounds::MIC_TEST_PHRASE;
                    lines.push(format!(
                        "audio     microphone: the built-in sample, \"{}\" ({}), {:.2} s from the phone's first listening, \
                         again {} s after its end",
                        m.title,
                        m.author,
                        d.mic.samples().len() as f64 / f64::from(ngfxe_part_audio::MIC_RATE),
                        crate::sounds::MIC_PAUSE / ngfxe_part_audio::MIC_RATE as usize
                    ));
                }
                out.push(ReportSection::of("audio", lines));
            }
            ReportAsk::Microphone { file } => {
                let line = match file {
                    Some(path) => format!(
                        "mic       {path}: {:.2} s, heard from its start each time the phone listens",
                        self.fab.d.mic.samples().len() as f64 / f64::from(ngfxe_part_audio::MIC_RATE)
                    ),
                    None => format!(
                        "mic       live: the host's microphone, heard as it speaks ({} Hz in guest time, taken in while \
                         the phone listens)",
                        ngfxe_part_audio::MIC_RATE
                    ),
                };
                out.push(ReportSection::of("mic", alloc::vec![line]));
            }
            _ => {}
        }
    }
}

/// Guest memory as the core sees it, for the ISA tap: a virtual address through the core's tables as they stand (its TLB
/// untouched), then the fabric's memories, read without a bus access.
struct CorePeek<'a> {
    cpu: &'a Arm<Ti915tLe, Fab>,
    fab: &'a Fab,
}

impl GuestPeek for CorePeek<'_> {
    fn peek8(&self, va: u32) -> Option<u8> {
        let pa = self.cpu.mmu().peek_pa(va, |at| self.fab.word(at))?;
        self.fab.peek(pa, 1).and_then(|b| b.first().copied())
    }
}

impl Wd2Node {
    /// The name of the host port `port`: the FBUS cable's, then the infrared's, the Bluetooth module's air and the USB
    /// connector's, each where the board fits it.
    fn port_name(&self, port: usize) -> Option<&'static str> {
        let d = &self.fab.d;
        let fitted = [
            Some(crate::FBUS_PORT),
            d.ir.is_some().then_some(crate::IR_PORT),
            d.controller().is_some().then_some(crate::BT_PORT),
            d.usb.is_some().then_some(crate::USB_PORT),
        ];
        fitted.into_iter().flatten().nth(port)
    }

    /// `dsp`: the DSP's lines where it runs its own code: its agent's (gate, pc, counts, release), its views', the MDI
    /// tap's counts, the interrupt logic's, its DMA's and the radio's (`crate::radio`).
    #[must_use]
    pub fn dsp_lines(&self) -> Vec<String> {
        let mut s = String::new();
        if let Some(a) = self.dsp.lead3() {
            let _ = a.report(&mut s);
            if let Some(d) = self.fab.dsp.as_deref() {
                let _ = d.report(&mut s);
            }
            if let Some(t) = self.fab.tap.as_deref() {
                s.push_str(&format!(
                    "mdi.tap   the DSP took {} m2d record(s) and posted {} d2m; {} wipe(s), {} desync(s)\n",
                    t.tap.records[0], t.tap.records[1], t.tap.wipes, t.tap.desyncs
                ));
            }
            if let Some(l) = self.fab.d.lle.as_deref() {
                let _ = l.irq.report(&mut s);
                if let Some(m) = l.sm.as_ref() {
                    let _ = m.report(&mut s);
                }
                let _ = l.dma.report(&mut s);
                let _ = l.radio_report(&mut s);
            }
        }
        s.lines().map(String::from).collect()
    }

    /// The network the node's radio camps on, lent to the host side (`ngfxe-assembly`'s `World`) with the node's
    /// effects and step count, so the network's pump prints its lines in place among the node's.
    pub fn network_lent(&mut self) -> (&mut dyn ngfxe_bts::Network, &mut ngfxe_emu_core::Effects, u64) {
        let f = &mut *self.fab;
        (&mut *f.d.net, &mut f.cx.fx, f.cx.steps)
    }

    /// The network the node's radio camps on. Whether the radio hears a cell is [`ngfxe_bts::Network::on_air`]'s:
    /// `--net off` still builds the network, and the radio hears none of it.
    #[must_use]
    pub fn network(&self) -> &dyn ngfxe_bts::Network {
        &*self.fab.d.net
    }

    /// `panel`: the panel's commands and pixels, and the DMA's display transfers by channel.
    #[must_use]
    pub fn panel_lines(&self) -> Vec<String> {
        let p = &self.fab.d.panel;
        let l = &p.lcd;
        let mut lines = alloc::vec![
            format!(
                "panel     {} ({} x {}): {} command(s), {} unknown, {} declared; {} pixel(s) drawn, {} dropped; {}",
                l.panel().name,
                l.panel().cols,
                l.panel().rows,
                l.n_cmds,
                l.n_unknown_cmds,
                l.n_declared_cmds,
                l.n_pixels,
                l.n_pixels_dropped,
                if l.lit() { "lit" } else { "dark" }
            ),
            format!(
                "panel     the port's FIFO: {} word(s) written, {} read; {} chunk(s) cut",
                p.bus.n_words, p.bus.n_reads, p.bus.n_cut
            ),
        ];
        for (ch, n) in self.fab.sdma_moved.iter().enumerate().filter(|(_, n)| **n != 0) {
            lines.push(format!(
                "sdma      channel {ch}: {n} transfer(s) moved to the display port, each completion raised"
            ));
        }
        lines
    }

    /// `accif`: the accessory interface's counts, its FBUS UART's and, once used, its IrDA path's.
    #[must_use]
    pub fn accif_lines(&self) -> Vec<String> {
        let mut s = String::new();
        let _ = self.fab.d.accif.report(&mut s);
        s.lines().map(String::from).collect()
    }

    /// `isa`: the ISA tap's two entries, or why it is not armed.
    #[must_use]
    pub fn isa_line(&self) -> String {
        match self.fab.isa.as_ref() {
            Some(t) => format!(
                "isa       armed at the entries the image's tables name: down 0x{:08X}, up 0x{:08X}",
                t.down, t.up
            ),
            None => String::from("isa       not armed: no ISA boundary resolved from the image"),
        }
    }

    /// `osmo`: the trace window, or its absence.
    #[must_use]
    pub fn osmo_line(&self) -> String {
        match self.fab.d.osmo.as_ref().map(ngfxe_part_trace::Osmo::config) {
            Some(w) => format!(
                "osmo      0x{:08X} + 0x{:X}, {} ports  (--no-osmo to leave it unmapped)",
                w.base(),
                w.window_size(),
                w.port_count()
            ),
            None => String::from("osmo      OFF (--no-osmo) -- its stores are counted as unknown accesses"),
        }
    }
}

/// The MCU's place among the inspectors.
const MCU_AT: &str = "wd2.mcu";

/// The MCU's translator's inspector.
const MCU_XLAT: InspectorInfo = InspectorInfo {
    at: MCU_AT,
    name: names::MCU_XLAT_REPORT,
    kind: InspectorKind::Report,
    about: "MCU translator: runs, instructions, blocks made, lockstep checks",
};

/// Why the host refused a translator.
const XLAT_REFUSED: InspectorInfo = InspectorInfo {
    at: MCU_AT,
    name: names::XLAT_REFUSED,
    kind: InspectorKind::Report,
    about: "why this system refused a translator: that code is interpreted",
};

/// The DSP's place among the inspectors.
const DSP_AT: &str = "wd2.dsp";

/// The DSP's translator's inspector.
const DSP_XLAT: InspectorInfo = InspectorInfo {
    at: DSP_AT,
    name: names::XLAT_REPORT,
    kind: InspectorKind::Report,
    about: "the DSP's translator: runs, instructions, blocks made",
};

/// The translators' profile, one file: a phone keeps one.
const XLAT_PROFILE: InspectorInfo = InspectorInfo {
    at: DSP_AT,
    name: names::XLAT_PROFILE,
    kind: InspectorKind::Profile,
    about: "the translators: what they translated, for a later session's warm start",
};

/// The MDI's transcript (`--mdi-transcript`), where the DSP runs its own code.
impl Inspect for Wd2Node {
    fn inspectors(&self, out: &mut Vec<InspectorInfo>) {
        if self.mcu_xlat.is_some() {
            out.push(MCU_XLAT);
        }
        if self.dsp.lead3().is_some_and(|a| a.xlat.is_some()) {
            out.extend([DSP_XLAT, XLAT_PROFILE]);
        }
        if self.xlat_refused.is_some() {
            out.push(XLAT_REFUSED);
        }
    }

    fn inspect(&self, at: &str, name: &str) -> Option<Inspection> {
        match (at, name) {
            (MCU_AT, names::MCU_XLAT_REPORT) => self.mcu_xlat_report().map(Inspection::Text),
            (MCU_AT, names::XLAT_REFUSED) => self.xlat_refused.clone().map(Inspection::Text),
            (DSP_AT, names::XLAT_REPORT) => self
                .dsp_xlat_report()
                .map(|mut text| {
                    // its core of its own: what it did
                    for l in self.two_cores_lines() {
                        text.push('\n');
                        text.push_str(&l);
                    }
                    text
                })
                .map(Inspection::Text),
            (DSP_AT, names::XLAT_PROFILE) => self.xlat_profile().map(Inspection::Bytes),
            _ => None,
        }
    }

    fn start_trace(&mut self, name: &str, how: TraceStart) -> bool {
        match (name, how) {
            (names::DSP_TRANSCRIPT, TraceStart::Header { firmware }) => {
                let f = &mut *self.fab;
                let Some(t) = f.tap.as_deref_mut() else {
                    return false;
                };
                t.file = Some(ngfxe_mdi::mdit::Writer::new(&ngfxe_mdi::mdit::Header {
                    mode: ngfxe_mdi::mdit::Mode::Lle,
                    firmware,
                }));
                if let Some(d) = f.dsp.as_deref_mut() {
                    d.reg_log = Some(Vec::new());
                }
                true
            }
            _ => false,
        }
    }

    fn drain_trace(&mut self, name: &str, out: &mut Vec<u8>) -> Option<TraceCounts> {
        if name != names::DSP_TRANSCRIPT {
            return None;
        }
        let w = self.fab.tap.as_deref_mut()?.file.as_mut()?;
        out.extend_from_slice(&w.take_bytes());
        Some(TraceCounts {
            records: w.items(),
            ..TraceCounts::default()
        })
    }
}
