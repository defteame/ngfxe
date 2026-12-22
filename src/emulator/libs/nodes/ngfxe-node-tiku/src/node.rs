// SPDX-License-Identifier: MPL-2.0

//! [`TikuNode`]: the node as the machine drives it ([`Node`], [`StepNode`]) over [`crate::fabric`]. A step runs the
//! MCU's instructions that start inside it (the TI925T's clock a ratio of the master, its instructions' times the
//! ARM9TDMI's cycles, `crate::clock`) and recomputes the core's two lines after every device access.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_arm::{Arm, Ti925tLe};
use ngfxe_emu_bus::SpaceState;
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::{
    AgentId, AgentInfo, DiagEvent, Jump, Node, NodeClock, Place, Plain, PowerMode, PowerNote, PowerWake, Processor,
    ResetKind, ResetNote, ResultCode, RunExit, RunOn, SectionDecl, SectionTable, Sections, StepNode, Time,
};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_subsys_lead3::instance::{DspIoSection, DspMemSection};

use crate::dsp::Agents;

use crate::fabric::{Fab, TPS, ticks};
use crate::latches::{self, LatchesSection};
use crate::map::{Answer, BLOCKS};
use crate::ports::UemPeers;

/// The node's snapshot sections, by role.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
enum Sec {
    Ctx,
    Space,
    Ctsi,
    CtsiPart,
    Latch,
    Pll(u8),
    /// A PLL's DSP side, LLE mode only: the rate of its last lock, which the DSPs' clock follows.
    PllLle(u8),
    Cbus,
    Uem,
    Uemek,
    Battery,
    Zocus,
    Tuner,
    TunerBus,
    Uif,
    Pup,
    Simif,
    Accif,
    /// The Bluetooth module, where fitted (optional: older snapshots lack it).
    Bt,
    /// The accessory block's third port's rings, with the module (optional).
    LPort,
    Sti,
    DspMif(u8),
    Mmi(u8),
    Api(u8),
    Rhea(u8),
    Xfer,
    Hwe,
    DspTimer,
    DspSio,
    /// The A-DSP's serial port, with the module (optional).
    Pcm,
    Funcif,
    Tc,
    C349,
    Gprscip,
    Brain,
    Icv,
    Ficv,
    Sdma,
    /// The USB controller.
    W2fc,
    /// The PC's end of its cable.
    UsbPort,
    Timer(u8),
    Rtc(u8),
    Gpio(u8),
    Mmc,
    MmcRun,
    MmcCard,
    MmcMedium,
    Ccp,
    /// The camera's sensor, its bus and its pictures' time, where one is fitted.
    Sensor,
    SensorBus,
    Pictures,
    /// The panel's frame pulse.
    Tearing,
    Dif,
    Lcd,
    LcdBus,
    LcdTe,
    SimCard,
    MiniSim,
    UifCodec,
    UifLines,
    Stereo,
    Audio,
    Side,
    /// The Pop-Port's accessory line, where an accessory is fitted.
    AccLine,
    StWire,
    Latches,
    Nor,
    Nand,
    /// The NAND's array: the node's medium `nand`, saved whole.
    NandMedium,
    Osmo,
    Cpu,
    DspMem(u8),
    DspIo(u8),
    DspCore(u8),
    DspAgent(u8),
    RheaLatch(u8),
    SharedPast(u8),
    Mail(u8),
    DspsMail(u8),
    CtsiDsp,
    Mfi,
    MfiRx,
    MfiFsm,
    MfiTx,
    Dbus,
    Scu,
    Coder,
    CoderUnit,
    /// The noise floor the MFI hears with no cell on the air.
    MfiAir,
    /// The join between the MFI and the cell's air, with a cell on the air.
    MfiCell,
    /// The receive chain's delay line (`crate::radio`).
    MfiDelay,
    /// The RF die, where the board fits one.
    RfHelgo,
    /// The radio's wires.
    RfNet,
    /// One of the network's sections, by its key (`ngfxe_bts::Network::sections`).
    Net(u8),
    /// The burst front end, with a cell on the air.
    NetAir,
}

/// The instance names the sections use.
const DSPS: [&str; 2] = ["cdsp", "adsp"];
const TIMERS: [&str; 5] = ["timer0", "timer1", "timer2", "timer3", "timer4"];
const RTCS: [&str; 2] = ["rtc0", "rtc1"];
const GPIOS: [&str; 2] = ["0", "1"];

/// The TIKU node.
pub struct TikuNode {
    pub(crate) cpu: Box<Arm<Ti925tLe, Fab>>,
    pub(crate) fab: Box<Fab>,
    /// The two DSPs' agents, in a build with LLE mode (`crate::dsp`).
    pub(crate) dsps: Option<LlePart<Agents>>,
    pub(crate) agents: [AgentInfo; 3],
    /// Each board key on this node: its index in the board's set and its wire (`crate::keys`). Wiring, not state.
    pub(crate) keys: Vec<(u16, crate::keys::KeyLine)>,
    decls: Vec<SectionDecl>,
    secs: Vec<Sec>,
    /// The rails are up.
    pub(crate) on: bool,
    /// The MCU runs on its PLL's clock, as BRAIN last selected it (`crate::clock`). Not state: BRAIN's is.
    pub(crate) mcu_on_pll: bool,
    /// The MCU's translator, where it is on ([`crate::mcu_xlat`]). Not state.
    pub(crate) mcu_xlat: Option<Box<crate::mcu_xlat::McuXlat>>,
    /// Why the host refused a translator last asked for, so that code is interpreted. Not state.
    pub(crate) xlat_refused: Option<String>,
    /// The MCU's lead over an awake DSP ([`crate::mcu_lead`]). Not state.
    pub(crate) mcu_lead: Box<crate::mcu_lead::McuLead>,
    /// The MCU's waiting loops ([`crate::mcu_wait`]). Not state.
    pub(crate) mcu_wait: Box<crate::mcu_wait::McuWait>,
    /// The host's threads, for the translator's compiler (the builder's `Accel`).
    #[cfg(dsp_xlat)]
    pub(crate) spawn: Option<ngfxe_emu_core::build::Spawner>,
    /// The places each DSP's translator has taken.
    #[cfg(dsp_xlat)]
    pub(crate) dsp_places: [crate::dsp_xlat::Places; 2],
}

impl TikuNode {
    /// The node of these parts, before its sections.
    pub(crate) fn of(
        cpu: Box<Arm<Ti925tLe, Fab>>,
        fab: Box<Fab>,
        dsps: Option<LlePart<Agents>>,
        agents: [AgentInfo; 3],
    ) -> TikuNode {
        TikuNode {
            cpu,
            fab,
            dsps,
            agents,
            keys: Vec::new(),
            decls: Vec::new(),
            secs: Vec::new(),
            on: true,
            mcu_on_pll: false,
            mcu_xlat: None,
            xlat_refused: None,
            mcu_lead: Box::default(),
            mcu_wait: Box::default(),
            #[cfg(dsp_xlat)]
            spawn: None,
            #[cfg(dsp_xlat)]
            dsp_places: Default::default(),
        }
    }

    /// Registers the sections, in their order.
    pub(crate) fn register_sections(&mut self) -> Result<(), NodeRefusal> {
        let mut t = SectionTable::new(Sections::new());
        let mut add = |sec: Sec, at: Place, leaf: &ngfxe_emu_core::Leaf| t.add_at(sec, at, leaf);
        add(Sec::Ctx, Place::ONLY, &ngfxe_emu_core::ctx::SECTION);
        add(Sec::Space, Place::ONLY, &ngfxe_emu_bus::SPACE_SECTION);
        add(Sec::Ctsi, Place::ONLY, &ngfxe_ip_upp::ctsi::SECTION);
        add(Sec::CtsiPart, Place::ONLY, &ngfxe_ip_upp::ctsi::tiku::SECTION);
        add(Sec::Latch, Place::ONLY, &ngfxe_ip_upp::reset_latch::SECTION);
        for (k, p) in self.fab.d.pll.iter().enumerate() {
            add(Sec::Pll(k as u8), Place::instance(p.name), &ngfxe_ip_upp::pll::SECTION);
        }
        // LLE mode: each PLL's DSP side, so a restored machine clocks its DSPs at the rate of the last lock
        for (k, p) in self.fab.d.pll.iter().enumerate() {
            if p.lle.is_some() {
                add(
                    Sec::PllLle(k as u8),
                    Place::instance(p.name),
                    &ngfxe_ip_upp::pll::LLE_SECTION,
                );
            }
        }
        add(Sec::Cbus, Place::ONLY, &ngfxe_ip_upp::uif::cbus::SECTION);
        add(Sec::Uem, Place::ONLY, &ngfxe_pmic_uem::SECTION);
        add(Sec::Uemek, Place::ONLY, &ngfxe_pmic_uem::uemek::SECTION);
        // only where a charge was chosen, so a full battery keeps its section list (crate::battery)
        if self.fab.d.pack.cell().is_some() {
            add(Sec::Battery, Place::ONLY, &ngfxe_part_power::battery::SECTION);
        }
        // only where fitted, so a board without these parts keeps its section list
        if self.fab.d.zocus.is_some() {
            add(Sec::Zocus, Place::ONLY, &ngfxe_part_power::zocus::SECTION);
        }
        if self.fab.d.tuner.is_some() {
            add(Sec::Tuner, Place::ONLY, &ngfxe_part_wireless::tea5767::SECTION);
            add(Sec::TunerBus, Place::ONLY, &ngfxe_emu_core::pins::three_wire::SECTION);
        }
        add(Sec::Uif, Place::ONLY, &ngfxe_ip_upp::uif::SECTION);
        // the keypad ports' held lines, where the board has a key on one
        if self.fab.d.uif.lines().is_some() {
            add(Sec::UifLines, Place::ONLY, &ngfxe_ip_upp::uif::LINES_SECTION);
        }
        add(Sec::UifCodec, Place::ONLY, &ngfxe_ip_upp::uif::codec::SECTION);
        add(Sec::Stereo, Place::ONLY, &crate::codec::SECTION);
        add(Sec::Audio, Place::ONLY, &ngfxe_part_audio::mixer::SECTION);
        add(Sec::Side, Place::ONLY, &crate::codec::SIDE_SECTION);
        add(Sec::Pup, Place::ONLY, &ngfxe_ip_upp::pup::SECTION);
        add(Sec::Simif, Place::ONLY, &ngfxe_ip_upp::simif::SECTION);
        add(Sec::Accif, Place::ONLY, &ngfxe_ip_upp::accif::SECTION);
        if self.fab.d.bt.is_some() {
            add(Sec::Bt, Place::ONLY, &ngfxe_part_wireless::bluecore2::SECTION);
            add(Sec::LPort, Place::ONLY, &crate::bluetooth::SECTION);
            add(Sec::Pcm, Place::instance(DSPS[1]), &ngfxe_ip_lead3::pcm::SECTION);
        }
        if self.fab.d.accline.is_some() {
            add(Sec::AccLine, Place::ONLY, &crate::accline::SECTION);
        }
        add(Sec::Sti, Place::ONLY, &ngfxe_ip_upp::sti::tiku::SECTION);
        for k in 0..2u8 {
            let at = Place::instance(DSPS[usize::from(k)]);
            add(Sec::DspMif(k), at, &ngfxe_ip_upp::dspmif::SECTION);
            add(Sec::Mmi(k), at, &ngfxe_ip_upp::lead3mmi::SECTION);
            add(Sec::Api(k), at, &ngfxe_ip_lead3::api::SECTION);
            add(Sec::Rhea(k), at, &ngfxe_ip_lead3::rhea::SECTION);
        }
        add(Sec::Xfer, Place::core(crate::AGENTS[2]), &ngfxe_ip_tiku::xfer::SECTION);
        add(Sec::Hwe, Place::core(crate::AGENTS[2]), &ngfxe_ip_tiku::hwe::SECTION);
        add(
            Sec::DspTimer,
            Place::instance(DSPS[0]),
            &ngfxe_ip_lead3::dsptimer::SECTION,
        );
        add(Sec::DspSio, Place::instance(DSPS[0]), &ngfxe_ip_lead3::dspsio::SECTION);
        add(Sec::Funcif, Place::ONLY, &ngfxe_ip_tiku::funcif::SECTION);
        // the loop tests' wiring, where the board has its nets
        if self.fab.d.stwire.is_some() {
            add(Sec::StWire, Place::ONLY, &ngfxe_ip_upp::stwire::SECTION);
        }
        add(Sec::Tc, Place::ONLY, &ngfxe_ip_tiku::tc::SECTION);
        add(Sec::C349, Place::ONLY, &ngfxe_ip_tiku::unnamed_c349::SECTION);
        // MFI (the UPP's model) and the power chip's DBUS target
        add(Sec::Mfi, Place::ONLY, &ngfxe_ip_upp::mfi::SECTION);
        add(Sec::MfiRx, Place::ONLY, &ngfxe_ip_upp::mfi::RX_SECTION);
        add(Sec::MfiFsm, Place::ONLY, &ngfxe_ip_upp::mfi::fsm::SECTION);
        add(Sec::MfiTx, Place::ONLY, &ngfxe_ip_upp::mfi::tx::SECTION);
        add(Sec::Dbus, Place::ONLY, &ngfxe_pmic_uem::dbus::SECTION);
        // SCU, the UPP's model
        add(Sec::Scu, Place::ONLY, &ngfxe_ip_upp::scu::SECTION);
        // CODER, the UPP's model, and its unit
        add(Sec::Coder, Place::ONLY, &ngfxe_ip_upp::coder::SECTION);
        add(Sec::CoderUnit, Place::ONLY, &ngfxe_ip_upp::coder::UNIT_SECTION);
        // the radio (`crate::radio`): the noise floor, the cell's join, the RF die, the wires
        add(Sec::MfiAir, Place::ONLY, &ngfxe_subsys_lead3::rx::SECTION);
        if self.fab.d.radio.cell.is_some() {
            add(Sec::MfiCell, Place::ONLY, &crate::radio::CELL_SECTION);
        }
        if self.fab.d.radio.delay.is_some() {
            add(Sec::MfiDelay, Place::ONLY, &ngfxe_subsys_radio::DELAY_SECTION);
        }
        if self.fab.d.radio.helgo.is_some() {
            add(Sec::RfHelgo, Place::ONLY, &ngfxe_part_rf::helgo::SECTION);
        }
        add(Sec::RfNet, Place::ONLY, &crate::radio::NET_SECTION);
        // the network's, in its order: `net`, then each option's when on; with a cell on the air the burst front end
        let mut net = Vec::new();
        self.fab.d.net.sections(&mut net);
        for (key, leaf) in &net {
            add(Sec::Net(*key), Place::ONLY, leaf);
        }
        if self.fab.d.radio.cell.is_some() {
            add(Sec::NetAir, Place::ONLY, &ngfxe_bts::state::SECTION);
        }
        self.register_later_sections(&mut add);
        let (secs, decls) = t
            .finish()
            .map_err(|e| NodeRefusal(format!("the node's sections: {e}")))?;
        self.secs = secs;
        self.decls = decls;
        // a snapshot of a phone made without the accessory line loads with nothing on it (`crate::accline`)
        // a snapshot taken before the Bluetooth module, the A-DSP's serial port, its transfer block or its hardware
        // extensions were modelled loads with them at their reset (`crate::bluetooth`, `crate::voice`, `crate::xfer`,
        // `crate::dsp_bus`)
        for sec in [Sec::Bt, Sec::LPort, Sec::Pcm, Sec::Xfer, Sec::Hwe, Sec::AccLine] {
            if let Some(i) = self.secs.iter().position(|s| *s == sec) {
                self.decls[i] = self.decls[i].or_absent();
            }
        }
        // and those of the network's a snapshot may lack
        for (s, d) in self.secs.iter().zip(&mut self.decls) {
            if matches!(s, Sec::Net(key) if self.fab.d.net.may_lack(*key)) {
                *d = d.or_absent();
            }
        }
        Ok(())
    }

    /// [`TikuNode::register_sections`]' second half, in their order: the WD2 blocks, the media and the parts on them,
    /// the cores and the DSPs' own. Apart, so neither function's frame passes clippy's stack limit.
    fn register_later_sections(&self, add: &mut dyn FnMut(Sec, Place, &ngfxe_emu_core::Leaf)) {
        add(Sec::Gprscip, Place::ONLY, &ngfxe_ip_tiku::gprscip::SECTION);
        add(Sec::Brain, Place::ONLY, &ngfxe_ip_wd2::brain::SECTION);
        add(Sec::Icv, Place::instance("icv"), &ngfxe_ip_wd2::icv::SECTION);
        add(Sec::Ficv, Place::instance("ficv"), &ngfxe_ip_wd2::icv::SECTION);
        add(Sec::Sdma, Place::ONLY, &ngfxe_ip_wd2::sdma::SECTION);
        add(Sec::W2fc, Place::ONLY, &ngfxe_ip_omap::w2fc::SECTION);
        if self.fab.d.usb.fitted() {
            add(Sec::UsbPort, Place::ONLY, &ngfxe_part_usb::port::SECTION);
        }
        for (k, n) in TIMERS.iter().enumerate() {
            add(Sec::Timer(k as u8), Place::instance(n), &ngfxe_ip_wd2::timer::SECTION);
        }
        for (k, n) in RTCS.iter().enumerate() {
            add(Sec::Rtc(k as u8), Place::instance(n), &ngfxe_ip_wd2::rtc::SECTION);
        }
        for (k, n) in GPIOS.iter().enumerate() {
            add(Sec::Gpio(k as u8), Place::instance(n), &ngfxe_ip_wd2::gpio::SECTION);
        }
        add(Sec::Mmc, Place::ONLY, &ngfxe_ip_wd2::mmc::SECTION);
        // a memory card, where the session lays one
        if self.fab.d.slot.is_some() {
            add(Sec::MmcRun, Place::ONLY, &ngfxe_ip_wd2::mmc::run::SECTION);
            add(Sec::MmcCard, Place::ONLY, &ngfxe_part_mem::mmc::CARD_SECTION);
            add(Sec::MmcMedium, Place::ONLY, &ngfxe_part_mem::mmc::MEDIUM_SECTION);
        }
        add(Sec::Ccp, Place::ONLY, &ngfxe_ip_wd2::ccp::SECTION);
        if self.fab.d.camera.is_some() {
            add(Sec::Sensor, Place::ONLY, &ngfxe_part_camera::tcm8100::SECTION);
            add(Sec::SensorBus, Place::ONLY, &ngfxe_emu_core::pins::i2c::SECTION);
            add(Sec::Pictures, Place::ONLY, &crate::camera::SECTION);
        }
        add(Sec::Dif, Place::ONLY, &ngfxe_ip_wd2::dif::SECTION);
        // the display panel, where the board fits one
        if self.fab.d.panel.is_some() {
            add(Sec::Lcd, Place::ONLY, &ngfxe_part_display::state::SECTION);
            add(Sec::LcdBus, Place::ONLY, &ngfxe_part_display::parallel::SECTION);
            add(Sec::Tearing, Place::ONLY, &crate::tearing::SECTION);
            add(Sec::LcdTe, Place::ONLY, &ngfxe_part_display::state::TE_SECTION);
        }
        // a SIM card, where the run fits one
        if self.fab.d.card.is_some() {
            add(Sec::SimCard, Place::ONLY, &ngfxe_part_sim::card::SECTION);
            add(Sec::MiniSim, Place::ONLY, &ngfxe_part_sim::minisim::SECTION);
        }
        add(Sec::Latches, Place::ONLY, &latches::SECTION);
        add(Sec::Nor, Place::ONLY, &ngfxe_part_mem::nor::state::SECTION);
        add(Sec::Nand, Place::ONLY, &ngfxe_part_mem::nand::SECTION);
        add(
            Sec::NandMedium,
            Place::instance(crate::NAND_SLOT),
            &ngfxe_emu_bus::MEDIUM_SECTION,
        );
        add(Sec::Osmo, Place::ONLY, &ngfxe_part_trace::osmo::SECTION);
        add(Sec::Cpu, Place::core(crate::AGENTS[0]), &ngfxe_cpu_arm::arch::SECTION);
        // per DSP
        for k in 0..2u8 {
            let at = Place::core(crate::AGENTS[1 + usize::from(k)]);
            add(Sec::DspMem(k), at, &ngfxe_subsys_lead3::instance::MEM_SECTION);
            add(Sec::DspIo(k), at, &ngfxe_subsys_lead3::instance::IO_SECTION);
            add(Sec::RheaLatch(k), at, &crate::rhea_latch::SECTION);
            add(Sec::SharedPast(k), at, &crate::dsp_bus::PAST_REACH_SECTION);
            add(Sec::Mail(k), at, &crate::mail::SECTION);
            add(Sec::DspsMail(k), at, &crate::mail::DSPS_SECTION);
            // LLE mode only
            if self.dsps.is_some() {
                if k == 0 {
                    // the CTSI's DSP half (its timing engine)
                    add(Sec::CtsiDsp, Place::ONLY, &ngfxe_ip_upp::ctsi::dsp::SECTION);
                }
                add(Sec::DspCore(k), at, &ngfxe_cpu_c55x::LEAD3_SECTION);
                add(Sec::DspAgent(k), at, &ngfxe_subsys_lead3::agent::SECTION);
            }
        }
    }

    /// Updates the agents' info: the MCU's gate (`crate::idle`) and local time to the node's, each DSP sampled again
    /// where an input can have moved (`crate::levers`).
    pub(crate) fn refresh_agents(&mut self) {
        self.gate_mcu();
        let t = Time(ticks(self.fab.cx.now));
        self.agents[0].local = t;
        if self.dsps.is_some() {
            self.refresh_dsps();
        } else {
            for a in &mut self.agents[1..] {
                a.local = t;
            }
        }
    }

    /// Recomputes the core's lines.
    #[inline]
    pub(crate) fn sync(&mut self) {
        let lines = self.fab.lines();
        Processor::set_irq_inputs(&mut *self.cpu, lines);
    }

    /// The die's reset: the blocks, the NOR, the core at the entry on its reset clock.
    fn soc_reset(&mut self) {
        self.beside_home();
        self.fab.soc_reset();
        self.reset_dsps();
        Processor::reset(&mut *self.cpu, ResetKind::PowerOn);
        self.cpu.set_local(Time(ticks(self.fab.cx.now)));
        self.clock_from_brain();
        self.sync();
    }

    /// The MCU's core.
    #[must_use]
    pub fn core(&self) -> &Arm<Ti925tLe, Fab> {
        &self.cpu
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
}

impl Node for TikuNode {
    fn agents(&self) -> &[AgentInfo] {
        &self.agents
    }

    fn kind(&self) -> &'static str {
        "tiku"
    }

    fn run_agent(&mut self, a: AgentId, limit: Time) -> RunExit {
        if a.0 != 0 {
            return self.run_dsp(usize::from(a.0 - 1) & 1, limit);
        }
        // the fold point (the boot guard), before the step's first instruction
        let n = self.fab.cx.steps;
        self.fab.run.fold(&self.cpu, n);
        let mut exit = RunExit::Yield;
        loop {
            if self.fab.lines_stale {
                self.sync();
                self.take_idle_stop();
                self.take_clock_switch();
            }
            if exit != RunExit::Yield || self.fab.stop.is_some() {
                break;
            }
            // the observers before each instruction, when armed: the core yields after every one
            if self.fab.run.per_insn {
                let f = &mut *self.fab;
                let mut run = core::mem::take(&mut f.run);
                run.look(&self.cpu, f);
                f.run = run;
            }
            exit = RunOn::run(&mut *self.cpu, &mut *self.fab, limit);
        }
        self.fab.note_code();
        self.fab.cx.steps = self.fab.cx.steps.wrapping_add(1);
        self.fab.take_trace();
        self.refresh_agents();
        match exit {
            RunExit::Breakpoint { .. } | RunExit::Watchpoint { .. } | RunExit::Stop => exit,
            _ => RunExit::Limit,
        }
    }

    fn device_phase(&mut self, now: Time) {
        self.fab.cx.now = now.0 / TPS;
        self.beside_phase(false);
        self.refresh_agents();
    }

    fn next_due(&self) -> Time {
        let f = &self.fab;
        if f.cx.fx.touched() {
            return Time(ticks(f.cx.now));
        }
        if f.quiet_until == u64::MAX {
            Time::NEVER
        } else {
            Time(ticks(f.quiet_until))
        }
    }

    fn sections(&self) -> &[SectionDecl] {
        &self.decls
    }

    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        let Some(&s) = self.secs.get(index) else {
            v.fail(ResultCode::ErrInval, format!("no section {index}"));
            return;
        };
        // its memory and core here are of the step it went out at; a load overwrites them, and `loaded` gives the rest up
        if !v.loading() && self.beside_out() {
            v.fail(
                ResultCode::ErrState,
                "the A-DSP is out on a core of its own: a save settles the node first".into(),
            );
            return;
        }
        // a load begins; whether it holds the accessory line's section is known at its end (`crate::accline`)
        if v.loading()
            && index == 0
            && let Some(a) = self.fab.d.accline.as_deref_mut()
        {
            a.loading(false);
        }
        // a save holds the CTSI as a tick at every input edge leaves it (`crate::levers::CTSI_EDGES`)
        if !v.loading() {
            self.settle_ctsi();
        }
        let f = &mut *self.fab;
        match s {
            Sec::Ctx => f.cx.visit(v),
            Sec::Space => SpaceState {
                view: &mut f.view,
                stores: &mut f.stores,
            }
            .visit(v),
            Sec::Ctsi => f.d.ctsi.ctsi.visit(v),
            Sec::CtsiPart => f.d.ctsi.part.visit(v),
            Sec::Latch => f.d.latch.visit(v),
            Sec::Pll(k) => f.d.pll[usize::from(k)].visit(v),
            Sec::PllLle(k) => {
                if let Some(l) = f.d.pll[usize::from(k)].lle.as_deref_mut() {
                    l.visit(v);
                }
            }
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
            Sec::Tuner => {
                if let Some(t) = f.d.tuner.as_mut() {
                    t.tuner.chip.visit(v);
                }
            }
            Sec::TunerBus => {
                if let Some(t) = f.d.tuner.as_mut() {
                    t.tuner.bus.visit(v);
                }
            }
            Sec::Uif => f.d.uif.visit(v),
            Sec::UifLines => {
                if let Some(l) = f.d.uif.lines_mut() {
                    l.visit(v);
                }
            }
            Sec::Pup => f.d.pup.visit(v),
            Sec::Simif => f.d.simif.visit(v),
            Sec::Accif => f.d.accif.visit(v),
            Sec::Bt | Sec::LPort => {
                if let Some(bt) = f.d.bt.as_deref_mut() {
                    match s {
                        Sec::Bt => bt.chip.visit(v),
                        _ => bt.ring.visit(v),
                    }
                }
            }
            Sec::AccLine => {
                if let Some(a) = f.d.accline.as_deref_mut() {
                    a.visit(v);
                    if v.loading() {
                        a.loading(true);
                    }
                }
            }
            Sec::Sti => f.d.sti.visit(v),
            Sec::DspMif(k) => f.d.dspmif[usize::from(k)].visit(v),
            Sec::Mmi(k) => f.d.mmi[usize::from(k)].visit(v),
            Sec::Api(k) => f.d.api[usize::from(k)].visit(v),
            Sec::Rhea(k) => f.d.rhea[usize::from(k)].visit(v),
            Sec::Xfer => f.d.xfer.visit(v),
            Sec::Hwe => f.d.hwe.visit(v),
            Sec::DspTimer => f.d.dsptimer.visit(v),
            Sec::DspSio => f.d.dspsio.visit(v),
            Sec::Pcm => f.d.pcm.visit(v),
            Sec::Funcif => f.d.funcif.visit(v),
            Sec::Tc => f.d.tc.visit(v),
            Sec::C349 => f.d.c349.visit(v),
            Sec::Mfi => f.d.mfi.visit(v),
            Sec::MfiRx => f.d.mfi.rx.visit(v),
            Sec::MfiFsm => f.d.mfi.fsm.visit(v),
            Sec::MfiTx => f.d.mfi.tx.visit(v),
            Sec::Dbus => f.d.dbus.visit(v),
            Sec::Scu => f.d.scu.visit(v),
            Sec::Coder => f.d.coder.visit(v),
            Sec::CoderUnit => f.d.coder.unit.visit(v),
            Sec::MfiAir => f.d.radio.air.visit(v),
            Sec::MfiCell => {
                if let Some(c) = f.d.radio.cell.as_deref_mut() {
                    c.rx.visit(v);
                    c.tx.visit(v);
                }
            }
            Sec::MfiDelay => {
                if let Some(d) = f.d.radio.delay.as_deref_mut() {
                    d.visit(v);
                }
            }
            Sec::RfHelgo => {
                if let Some(h) = f.d.radio.helgo.as_mut() {
                    h.visit(v);
                }
            }
            Sec::RfNet => f.d.radio.net.visit(v),
            Sec::Net(key) => f.d.net.visit_section(key, v),
            Sec::NetAir => {
                let d = &mut *f.d;
                if let Some(c) = d.radio.cell.as_deref_mut() {
                    c.bts.visit_with(&mut *d.net, v);
                }
            }
            Sec::Gprscip => f.d.gprscip.visit(v),
            Sec::Brain => f.d.brain.visit(v),
            Sec::Icv => f.d.icv.visit(v),
            Sec::Ficv => f.d.ficv.visit(v),
            Sec::Sdma => f.d.sdma.visit(v),
            Sec::W2fc => f.d.usb.chip.visit(v),
            Sec::UsbPort => f.d.usb.port.visit(v),
            Sec::Timer(k) => f.d.counters[usize::from(k)].visit(v),
            Sec::Rtc(k) => f.d.counters[5 + usize::from(k)].visit(v),
            Sec::Gpio(k) => f.d.gpio[usize::from(k)].visit(v),
            Sec::Mmc => f.d.mmc.visit(v),
            Sec::MmcRun => {
                if let Some(s) = f.d.slot.as_deref_mut() {
                    s.run.visit(v);
                }
            }
            Sec::MmcCard => {
                if let Some(s) = f.d.slot.as_deref_mut() {
                    s.card.visit(v);
                }
            }
            Sec::MmcMedium => {
                if let Some(s) = f.d.slot.as_deref_mut() {
                    s.card.medium().visit(v);
                }
            }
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
            Sec::Dif => f.d.dif.visit(v),
            Sec::Lcd => {
                if let Some(p) = f.d.panel.as_deref_mut() {
                    p.lcd.visit(v);
                }
            }
            Sec::LcdBus => {
                if let Some(p) = f.d.panel.as_deref_mut() {
                    p.bus.visit(v);
                }
            }
            Sec::Tearing => f.d.tearing.visit(v),
            Sec::UifCodec => f.d.codec.visit(v),
            Sec::Stereo => f.d.stereo.visit(v),
            Sec::Audio => f.d.audio.visit(v),
            Sec::Side => f.d.side.visit(v),
            Sec::StWire => {
                if let Some(w) = f.d.stwire.as_deref_mut() {
                    w.visit(v);
                }
            }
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
            Sec::LcdTe => {
                if let Some(p) = f.d.panel.as_deref_mut() {
                    ngfxe_part_display::LcdTe(&mut p.lcd).visit(v);
                }
            }
            Sec::Latches => LatchesSection(&mut f.d.latches).visit(v),
            Sec::Nor => ngfxe_part_mem::nor::NorSection {
                att: &mut f.d.nor,
                stores: &mut f.stores,
            }
            .visit(v),
            Sec::Nand => f.d.nand.visit(v),
            Sec::NandMedium => ngfxe_emu_bus::MediumState {
                store: f.d.nand.array_store(),
                stores: &mut f.stores,
            }
            .visit(v),
            Sec::Osmo => {
                if let Some(o) = f.d.osmo.as_mut() {
                    o.visit(v);
                }
            }
            Sec::Cpu => Processor::visit(&mut *self.cpu, v),
            Sec::DspMem(k) => DspMemSection {
                dsp: &mut f.dsps[usize::from(k)],
                stores: &mut f.stores,
            }
            .visit(v),
            Sec::DspIo(k) => DspIoSection {
                dsp: &mut f.dsps[usize::from(k)],
                stores: &mut f.stores,
            }
            .visit(v),
            Sec::RheaLatch(k) => f.rhea_latch[usize::from(k) & 1].visit(v),
            Sec::SharedPast(k) => f.shared_past[usize::from(k) & 1].visit(v),
            Sec::Mail(k) => f.d.mail[usize::from(k) & 1].visit(v),
            Sec::DspsMail(k) => f.d.dsps_mail[usize::from(k) & 1].visit(v),
            Sec::CtsiDsp => {
                if let Some(h) = f.d.ctsi.ctsi.dsp_half_mut() {
                    h.visit(v);
                }
            }
            Sec::DspCore(k) => {
                if let Some(a) = self.dsps.as_deref_mut() {
                    Processor::visit(a[usize::from(k) & 1].agent.core_mut(), v);
                }
            }
            Sec::DspAgent(k) => {
                if let Some(a) = self.dsps.as_deref_mut() {
                    Visit::visit(&mut a[usize::from(k) & 1].agent, v);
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
        self.beside_forget();
        // on or off as the save's power chip says: the node's own mark is not saved
        self.on = self.fab.d.uem.power_state() == PowerMode::On;
        // no waiting loop held: its record belongs to the run before the load
        self.mcu_wait.reset();
        self.fab.code.changed();
        // the cores' decoded code goes with the load
        self.fab.peer_code = Default::default();
        self.fab.quiet_until = 0;
        self.fab.dues.all_stale();
        self.fab.grid_point = false;
        self.fab.levers.dsp_stale = true;
        self.fab.sync_flash();
        self.fab.accline_loaded();
        let d = &mut *self.fab.d;
        d.vibra.restand(&d.uem);
        if let Some(ag) = self.dsps.as_deref_mut() {
            for a in ag.iter_mut() {
                a.agent.loaded();
                a.clock_memo = None;
            }
        }
        self.cpu.drop_window();
        self.clock_from_brain();
        self.sync();
        self.refresh_agents();
    }

    fn take_diags(&mut self, out: &mut Vec<DiagEvent>) {
        let f = &mut self.fab;
        f.flush_lines();
        if f.cx.fx.has_diags() {
            f.cx.drain_diags(|d| out.push(d));
        }
    }
}

impl StepNode for TikuNode {
    fn clock(&self) -> NodeClock {
        NodeClock {
            steps: self.fab.cx.steps,
            now: Time(ticks(self.fab.cx.now)),
        }
    }

    fn end_quiet(&mut self, lines_stale: bool) {
        let f = &mut *self.fab;
        f.quiet_until = 0;
        // the runner's inputs reach the blocks here (`crate::dues`)
        f.dues.all_stale();
        // a grid point's phase may be light (`crate::levers::GRID_WINDOW`); the off branch's and a reset's not
        f.grid_point = !lines_stale && f.levers.grid_window;
        if lines_stale {
            f.lines_stale = true;
            f.levers.dsp_stale = true;
        }
    }

    /// The MCU's plain batch while both DSPs are gated (`crate::plain`), a DSP's while the MCU waits
    /// (`crate::dsp_batch`). With a DSP awake beside the MCU ([`StepNode::plain_interleaves`]), the DSP's batch with the
    /// MCU virtual in its held waiting loop (`crate::mcu_wait`), else, with the MCU's lead on, the plain batch beside the
    /// DSP (`crate::mcu_lead`), else none: the general step.
    fn run_plain(&mut self, a: AgentId, until_step: u64, events: &[u16]) -> Plain {
        if a != AgentId(0) {
            return self.dsp_batch(until_step, events);
        }
        if self.agents[1..].iter().any(|g| g.gate().is_open()) {
            if self.wait_enter() {
                return self.dsp_batch_with(crate::dsp_batch::Rest::Virtual, until_step, events);
            }
            if !self.fab.levers.mcu_lead {
                return Plain::default();
            }
        }
        self.plain_batch(until_step, events)
    }

    /// With the MCU's lead on ([`crate::levers::MCU_LEAD`]) the plain batch takes the steps in which a DSP runs beside
    /// the MCU too (`crate::plain`); and while the MCU holds a waiting loop it may stand virtual in beside an awake DSP
    /// (`crate::mcu_wait`).
    fn plain_interleaves(&self) -> bool {
        self.fab.levers.mcu_lead || (self.mcu_wait_on() && self.mcu_wait.holds())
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

    fn powered(&self) -> bool {
        self.on
    }

    fn power_mode(&self) -> PowerMode {
        self.fab.d.uem.power_state()
    }

    fn power_wake(&self) -> PowerWake {
        self.fab.d.uem.power_wake(self.fab.cx.now, ticks)
    }

    fn off_tick(&mut self) -> Option<&'static str> {
        let f = &mut *self.fab;
        // the power chip ticks outside a phase (`crate::dues`)
        f.dues.all_stale();
        f.d.uem.tick_rtc(&mut f.cx);
        f.drain();
        let released = {
            let d = &mut *f.d;
            let mut peers = UemPeers {
                simif: &mut d.simif,
                card: d.card.as_deref_mut(),
                pack: &mut d.pack,
                vibra: &mut d.vibra,
                accline: d.accline.as_deref_mut(),
                probe: None,
            };
            d.uem.power_tick(&mut f.cx, &mut peers)
        };
        f.drain();
        let cause = f.d.uem.on_cause_str();
        let out = if released {
            self.fab.zero_rams();
            self.soc_reset();
            self.on = true;
            Some(cause)
        } else {
            None
        };
        self.refresh_agents();
        out
    }

    fn power_off(&mut self) -> PowerNote {
        self.beside_home();
        // its last edges: no tick comes while the phone is off
        self.settle_ctsi();
        self.on = false;
        self.fab.levers.dsp_stale = true;
        let now = self.fab.cx.now;
        self.fab.d.usb.power_off(now);
        let f = &mut *self.fab;
        f.d.vibra.cut(f.cx.steps, &mut f.cx.fx);
        PowerNote {
            off_cause: f.d.uem.off_cause_str(),
            on_cause: f.d.uem.on_cause_str(),
        }
    }

    fn watchdog_starvations(&self) -> u64 {
        self.fab.d.uem.n_wd_starvations
    }

    fn sw_reset(&mut self) -> Option<ResetNote> {
        if !self.fab.d.latch.pending {
            return None;
        }
        let ev = self.fab.d.latch.take()?;
        self.soc_reset();
        // where the next start reads why it runs: the CTSI's own reset clears it
        self.fab.d.ctsi.ctsi.set_reset_cause(ev.code);
        self.refresh_agents();
        Some(ResetNote {
            what: ngfxe_ip_upp::reset_latch::code_str(ev.code),
            pc: u64::from(ev.pc),
            reason: None,
        })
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

    fn device_phase_forced(&mut self, now: Time) {
        let q = self.fab.window();
        self.fab.cx.now = now.0 / TPS;
        self.beside_phase(true);
        self.fab.quiet_until = q;
        self.beside_recut();
        self.refresh_agents();
    }
}

/// How many latch blocks the map names, held to [`crate::map::LATCHES`].
const _: () = {
    let mut n = 0;
    let mut k = 0;
    while k < BLOCKS.len() {
        if matches!(BLOCKS[k].answer, Answer::Latches(_)) {
            n += 1;
        }
        k += 1;
    }
    assert!(n == crate::map::LATCHES);
};
