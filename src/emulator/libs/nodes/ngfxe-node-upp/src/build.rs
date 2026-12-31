// SPDX-License-Identifier: MPL-2.0

//! [`UppNode::build`]: the stores, the models, then the MCU's view in registration order (six RAM windows, the NOR's
//! two windows with its probe write through the bus, the 22 blocks of the access-control table, the boot ROM, OSMO: 32
//! regions), then the CPU at its boot entry, and last the DR4T trace if asked ([`UppNode::open_trace`]). Every side
//! effect keeps this order. No dead `flash-alias` region is added (the full table refuses one). The assembly then runs
//! the flash check on the built node ([`Fab::space`]).
//!
//! [`boot_state`] is where the node starts: the die's boot contract read off the laid media.
//!
//! The steps hand their models on boxed ([`ChipA`], [`ChipB`], [`Parts`], then [`Devs`] and [`Fab`]): by value (the
//! SIM card alone is 4.7 KiB) they would pass the 16 KiB frame limit in one frame (`clippy::large_stack_frames`).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bts::Network;
use ngfxe_cpu_arm::Arm7tdmiBe32;
use ngfxe_cpu_arm::mgba::Arm7tdmi;
use ngfxe_cpu_c55x::{Regs, StatusLayout};
use ngfxe_dsp::{NullDsp, ReplayDsp};
use ngfxe_dsp_hle_mdi::HleDsp;
use ngfxe_emu_bus::{Backing, Be32, Bus, DevId, Region, Stores, View, kind, widths, words};
use ngfxe_emu_core::build::{Accel, BootState, LaidMedia, NodeBuildOptions, NodeRefusal, TraceIds};
use ngfxe_emu_core::lle;
use ngfxe_emu_core::{
    AddrSpace, AgentId, AgentInfo, ClockDomain, Ctx, FaultPolicy, GateReasons, ResetKind, StoreId, Time, ViewId,
};
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_emu_instruments::panic::Panic;
use ngfxe_emu_instruments::probe::{Probe, Probes};
use ngfxe_emu_instruments::swilog::SwiLog;
use ngfxe_emu_instruments::trace::Header;
use ngfxe_ip_upp::accif::Accif;
use ngfxe_ip_upp::brain::Brain;
use ngfxe_ip_upp::ctsi::Ctsi;
use ngfxe_ip_upp::dspmif::{DspMif, DspMifConfig, DspMifLleConfig, R1Rule};
use ngfxe_ip_upp::ebusc::Ebusc;
use ngfxe_ip_upp::lead3mmi::Lead3Mmi;
use ngfxe_ip_upp::mdi::{self, MdiWin};
use ngfxe_ip_upp::pll::{Pll, PllConfig, PllLleConfig};
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_upp::resetpath::ResetPath;
use ngfxe_ip_upp::simif::Simif;
use ngfxe_ip_upp::stwire::StWire;
use ngfxe_ip_upp::testif::TestIfLle;
use ngfxe_ip_upp::uif::Uif;
use ngfxe_ip_upp::uif::cbus::Cbus;
use ngfxe_ip_upp::uif::wave::UifWave;
use ngfxe_part_audio::{Audio, Mic};
use ngfxe_part_camera::{CamConfig, CamHwa, Scene, cam_part};
use ngfxe_part_display::{Lcd, panel::panel_by_name};
use ngfxe_part_input::Cover;
use ngfxe_part_mem::nor::{NorAttach, NorAttachConfig, NorConfig, NorTiming};
use ngfxe_part_power::{Battery, BatteryConfig, BatteryWire, Zocus, ZocusConfig};
use ngfxe_part_trace::Osmo;
use ngfxe_pmic_uem::{BoardLevels, Uem};

use crate::board::{BoardFacts, KeyLine};
use crate::bootrom::{self, BootRom};
use crate::config::{CameraChoice, DspSetup, MemoryMap, PanelChoice, UppOptions};
use crate::devs::{CpuDevs, Devs, id};
use crate::fabric::{Fab, StepCache, StoreIds, Switches, UppCounters};
use crate::lle::one_fabric::banks::{BankWindows, Window};
use crate::lle::one_fabric::{DspFabricConfig, Lead3Instance, PDRAM_PIECES, Plan, plan_of};
use crate::masters;
use crate::node::{Answer, BLOCKS, OSMO, TIME_BASE, TPS, UppNode};
use crate::outputs::{LightWiring, Outputs};
use crate::ports::{Card, TunerPins, Wires};
use crate::power::Power;
use crate::runner::RunnerPart;
use crate::scratch::{self, Scratch};
use crate::slot::DspSlot;
use crate::wiring;

mod boot;
mod models;
mod view;

pub use boot::boot_state;
pub(crate) use view::is_scratch;

use models::{fabric, mdi_layout};
use view::{board_levels, dsp_views, map_view};

/// The PLLs' settle time \[S\].
const PLL_SETTLE_TICKS: u32 = 64;
/// The mixer's `dsp` source, its second (after the outputs' buzzer, before the DSP's MIDI synthesiser): the HLE's
/// voices in HLE mode, the codec interface's earpiece words in LLE mode (`crate::lle::LleDevs::codec_tick`), and in
/// both the main processor's on a die that sends them (`ngfxe_ip_upp::uif::wave`).
pub(crate) const DSP_SOURCE: ngfxe_part_audio::SourceId = ngfxe_part_audio::SourceId(1);
/// The mixer's `dsp-midi` source, its third: the HLE's MIDI synthesiser.
pub(crate) const MIDI_SOURCE: ngfxe_part_audio::SourceId = ngfxe_part_audio::SourceId(2);

/// A board fact LLE mode needs, or a `--dsp lle: …` refusal naming what is missing.
fn lle_fact<T, M: core::fmt::Display>(fact: Result<T, M>) -> Result<T, NodeRefusal> {
    fact.map_err(|m| err(format!("--dsp lle: {m}")))
}

fn err(what: impl Into<String>) -> NodeRefusal {
    NodeRefusal(what.into())
}

fn sched_err<E: core::fmt::Debug>(e: E) -> NodeRefusal {
    err(format!("scheduler: {e:?}"))
}

impl UppNode {
    /// Builds the node from the board's facts, the machine's options for every node (the power key held, the bus
    /// trace), the node's options, the network its radio camps on, the laid media (the NOR die in
    /// [`crate::surface::NOR`]), where it starts ([`boot_state`] or [`BootState::at`]) and the host's executors.
    ///
    /// # Errors
    ///
    /// No die laid on the NOR, a part no model knows, a region the view refuses, or a model's refusal.
    pub fn build(
        bf: &BoardFacts,
        machine: &NodeBuildOptions,
        o: &UppOptions,
        net: Box<dyn Network>,
        mut media: LaidMedia,
        boot: BootState,
        accel: &Accel,
    ) -> Result<UppNode, NodeRefusal> {
        let die = media
            .take(crate::surface::NOR)
            .ok_or_else(|| err("no die is laid on the NOR (the media slot `nor`)"))?;
        UppNode::made(bf, machine, o, net, Some(die), boot, accel)
    }

    /// [`UppNode::build`] with the NOR's bytes `die`. `None`: the node of a DSP beside the machine's ([`crate::second`]),
    /// whose MCU never runs. Its die is erased, and its memories take what the DSP reaches and no more: neither the MCU's
    /// arena nor its translator is made.
    pub(crate) fn made(
        bf: &BoardFacts,
        machine: &NodeBuildOptions,
        o: &UppOptions,
        net: Box<dyn Network>,
        die: Option<Box<[u8]>>,
        boot: BootState,
        accel: &Accel,
    ) -> Result<UppNode, NodeRefusal> {
        let (entry, mcu_runs) = (boot.entry, die.is_some());
        if o.dsp.runs_own_code() && o.memory == MemoryMap::Hle {
            return Err(err(
                "--dsp lle runs the Lead3 on the one fabric (MemoryMap::OneFabric): MemoryMap::Hle has no DSP views",
            ));
        }
        let layout = mdi_layout(bf, o)?;
        // the one fabric's layout, before any store exists, its API RAM view sized to the program's layout (LLE mode
        // only: `ngfxe_emu_core::lle`)
        let plan = match o.memory {
            MemoryMap::Hle => None,
            MemoryMap::OneFabric(cfg) => Some((
                lle::build(|| plan_of(bf).map(|p| p.with_api_bytes(layout.api_bytes)))?,
                cfg,
            )),
        };
        let mut fab = fabric(bf, o, die, entry, plan.as_ref().map(|p| &*p.0), net)?;
        map_view(&mut fab, bf, plan.as_ref().map(|p| &*p.0))?;
        if let Some((p, cfg)) = &plan {
            dsp_views(&mut fab, p, *cfg, bf.dsp_fast_return)?;
        }
        board_levels(&mut fab, bf, o, machine.power_key_held);
        // --- OSMO: a runner device, after the SoC's blocks -----------------------------------------------------------
        if let Some(w) = fab.d.osmo.as_ref().map(Osmo::config) {
            let r = Region {
                widths: widths::W8 | widths::W16 | widths::W32,
                dev: Some(id::OSMO),
                ..Region::new("osmo", w.base(), w.window_size(), kind::MMIO)
            };
            fab.view
                .add(r, &fab.stores)
                .map_err(|e| err(format!("OSMO region refused ({e:?})")))?;
        }
        fab.cx.fx.set_fault_policy(FaultPolicy::Zero);

        // --- the CPU at the entry (the trace, opened last, records nothing before the assembly's flash check)
        let mut cpu = Arm7tdmi::<Arm7tdmiBe32, Fab>::new();
        cpu.set_step_ticks(TPS);
        let start = fab.rom.start().unwrap_or(entry);
        cpu.set_reset_entry(start);
        cpu.reset(&mut fab, start);
        cpu.set_steps(fab.cx.steps);

        let domain = TIME_BASE
            .domain(bf.machine_hz)
            .or_else(|| ClockDomain::new(TPS, 1))
            .ok_or_else(|| err("the machine's clock is no domain of the master clock"))?;
        let mcu = AgentInfo {
            id: AgentId(0),
            master: masters::MCU,
            domain,
            local: Time(0),
        };
        // the DSP agent's slot: HLE mode's permanently gated second agent, LLE mode's Lead3
        let mut dsp = AgentInfo {
            id: AgentId(1),
            master: masters::DSP,
            ..mcu
        };
        dsp.domain.gate.hold(GateReasons::HOLD);
        let mut node = UppNode {
            cpu,
            fab,
            lle: None,
            agents: [mcu, dsp],
            n_agents: if o.null_dsp_agent { 2 } else { 1 },
            sole_node: bf.sole_node,
            dsp_agent: bf.dsp_agent,
            keys: bf.keys.clone(),
            facts: Box::new(bf.clone()),
            boot,
            decls: Vec::new(),
            secs: Vec::new(),
            dsp_batch: true,
            interleave: true,
            run_ahead: true,
            spin_skip: true,
            mcu_wait_on: true,
            mcu_wait: Box::default(),
            mcu_lead_on: true,
            mcu_lead: Box::default(),
            mcu_xlat: None,
            xlat_refused: None,
            #[cfg(mcu_xlat)]
            spawn: accel.spawn.clone(),
        };
        node.register_sections()?;
        // LLE mode: the RHEA dual view with the megacell's pages, agent 1 and its sections (crate::lle)
        if o.dsp.runs_own_code() {
            node.attach_lle(o)?;
            // the DSP's code translated where the translator takes the bundles (native blocks on the desktop, run-time
            // wasm in the browser), interpreted elsewhere: the same machine either way. Off, the interpreter alone
            if o.dsp_xlat {
                #[cfg(any(
                    all(feature = "xlat-native", not(target_arch = "wasm32")),
                    all(feature = "xlat-wasm", target_arch = "wasm32", target_os = "unknown")
                ))]
                node.default_dsp_xlat(accel.spawn.as_ref());
                // an earlier session's translator profile: its blocks made at first meeting
                if let Some(p) = &o.dsp_xlat_profile {
                    let _ = node.warm_dsp_xlat(p);
                }
            }
            // the MCU's code translated, on by default (natively and in the web core's LLE module); `mcu-xlat` turns
            // it off (`?mcuxlat=off`). A build without a translator refuses it and nothing moves (`mcu_xlat_none.rs`)
            if mcu_runs {
                let _ = node.set_mcu_xlat(crate::mcu_xlat::McuXlatMode::On);
            }
        }
        // ... and on a core of its own, where the host has one and the switch is on (crate::beside)
        if matches!(o.dsp, DspSetup::Lle) {
            node.fab.beside = Some(crate::beside::boxed(&node, o, accel));
        }
        node.refresh_agents();
        // the bus trace, last: before anything it records, the assembly's image check included
        if let Some(ids) = machine.trace {
            node.open_trace(&trace_header(&o.dsp, ids));
        }
        Ok(node)
    }
}

/// The DR4T header: version 2, with the master column, where the DSP is a bus master (LLE mode's Lead3, shadowed or
/// not); version 1 where the DSP sits behind the mailbox alone.
fn trace_header(dsp: &DspSetup, ids: TraceIds) -> Header {
    if dsp.runs_own_code() {
        Header::v2(ids.firmware, ids.machine_config)
    } else {
        Header::new(ids.firmware, ids.machine_config)
    }
}

/// The DSP master of LLE mode's blocks.
const LLE_DSP: ngfxe_emu_core::MasterId = masters::DSP;

/// The SoC's clocks and the companion (the UEM, its watchdog event registered after the CBUS master's).
struct ChipA {
    ctsi: Ctsi,
    pll: [Pll; 3],
    uem: Uem,
}

/// The SoC's other blocks, the unmodelled ones as scratch. BRAIN touches nothing shared when made, so it is made with
/// the fabric that holds it.
struct ChipB {
    uif: Uif,
    pup: Pup,
    stwire: Option<StWire>,
    simif: Simif,
    resetpath: ResetPath,
    accif: Accif,
    ebusc: Ebusc,
    mmi: Lead3Mmi,
    dspmif: DspMif,
    scratch: Vec<Scratch>,
}

/// The board's parts, the DSP and the mixer.
struct Parts {
    lcd: Option<Lcd>,
    cam: Option<CamHwa>,
    wires: Wires,
    cover: Option<Box<Cover>>,
    accline: Option<Box<crate::accline::AccLineFit>>,
    magic: Option<Box<ngfxe_part_sensor::Magic>>,
    gauge: Option<Box<Zocus>>,
    tuner: Option<TunerPins>,
    card: Option<Box<Card>>,
    battery: Option<Battery>,
    bwire: BatteryWire,
    mdi: MdiWin,
    dsp: DspSlot,
    mic: Mic,
    mic_default: bool,
    audio: Box<Audio>,
    outputs: Outputs,
}
