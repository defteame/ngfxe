// SPDX-License-Identifier: MPL-2.0

//! [`UppNode`]: the UPP node, `ngfxe-emu-core`'s [`Node`] and [`StepNode`] over [`crate::fabric`], stepping item by
//! item (`docs/architecture/machine.md#the-step`). Built by [`UppNode::build`].
//!
//! Sections have fixed names, versions and order; optional parts appear only when fitted, each named from its model's
//! leaf ([`crate::sections`]). The machine splices its `runner` before `cpu` ([`Node::machine_sections_at`]).
//!
//! Instruments (`ngfxe-emu-instruments`) hook into the step: the poll detector, the boot guard, the panic check and the
//! bus observer's DR4T records. The assembly owns the flash check and the landmarks.
//!
//! Parts:
//!
//! - `table`: the container's own section, the rows, the registration
//! - `step`: one step of the MCU agent (items 6-16)
//! - `machine`: `impl Node` and `impl StepNode`
//! - `switches`: the run-time switches and the context's view

mod machine;
mod step;
mod switches;
mod table;

pub(crate) use step::{nor_tripwire, report_cpu_abort, step_deliver, step_ibit};

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_arm::mgba::Arm7tdmi;
use ngfxe_cpu_arm::mgba::lst1::{Lst1RegionRef, Lst1Writer};
use ngfxe_cpu_arm::{Arm7tdmiBe32, StepResult};
use ngfxe_dsp::MailboxModel;
use ngfxe_emu_bus::{Bus, SpaceState};
use ngfxe_emu_core::{
    AgentId, AgentInfo, Ctx, Diag, DiagEvent, GateReasons, Jump, Leaf, LinkItem, Node, NodeClock, Place, Plain, PortId,
    PowerMode, PowerNote, PowerWake, Processor, ResetKind, ResetNote, RunExit, SectionDecl, SectionTable, StepNode,
    Stream, Time, TimeBase,
};
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_emu_instruments::panic::{self, PanicRegs};
use ngfxe_emu_instruments::polldet;
use ngfxe_emu_instruments::probe::Probes;
use ngfxe_emu_instruments::swilog::{SwiCore, SwiEntry, SwiLog};
use ngfxe_emu_instruments::trace::{Dr4tWriter, Header};
use ngfxe_emu_state::{Skip, Visit, Visitor};
use ngfxe_ip_upp::{reset_latch, resetpath, sti};
use ngfxe_part_mem::nor::{self, NorFetch, NorSection};
use ngfxe_part_trace::osmo::{self, OsmoConfig};

use crate::board::KeyLine;
use crate::bootrom::{self, BootRomState};
use crate::devs::CpuDevs;
use crate::fabric::{Fab, Lst1Window, Moved, SpacePeek, StepCache, UppCounters, in_rom};
use crate::lle::crates::{agent, megacell};
use crate::lle::one_fabric;
use crate::ports::uem_peers;
use crate::scratch::{self, ScratchSection};
use crate::sections;

/// The model behind a block of the UPP8M's map ([`BLOCKS`]), by the block's base ([`Answer::of`]). A block only LLE
/// mode models is a scratch block in HLE mode.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Answer {
    /// The RHEA bridge (LLE mode only).
    Rhea,
    /// LEAD3MMI.
    Lead3mmi,
    /// A PLL: 0 DSPPLL, 1 MCUPLL, 2 ACCPLL.
    Pll(u8),
    /// DSPMIF.
    Dspmif,
    /// EBUSC.
    Ebusc,
    /// STI (the reset path).
    Sti,
    /// TESTIF: the self-test wiring's, or on a board without it LLE mode's (scratch in HLE mode).
    Testif,
    /// The CTSI.
    Ctsi,
    /// PUP.
    Pup,
    /// CODER (LLE mode only).
    Coder,
    /// UIF, with its CBUS master.
    Uif,
    /// ACCIF.
    Accif,
    /// RxM, at `0x06010600`, which the table names `SCU` (`ngfxe_ip_upp::scu`'s assignment \[S\]). LLE mode only.
    Rxm,
    /// SCU, at `0x06010700`, which the table names `RxM`. LLE mode only.
    Scu,
    /// SIMIF.
    Simif,
    /// MFI (LLE mode only).
    Mfi,
    /// The `0x06011000` block (LLE mode only).
    Cdma,
    /// BRAIN.
    Brain,
    /// No model in any mode: a scratch block.
    Scratch,
}

impl Answer {
    /// The model at MCU byte `base`; [`Answer::Scratch`] for a base no model has.
    #[must_use]
    pub const fn of(base: u32) -> Answer {
        use ngfxe_ip_upp::{
            accif, brain, cdma, coder, ctsi, dspmif, ebusc, lead3mmi, mfi, pll, pup, rxm, scu, simif, sti, testif, uif,
        };
        match base {
            megacell::rhea::MCU_BASE => Answer::Rhea,
            lead3mmi::BASE => Answer::Lead3mmi,
            pll::DSPPLL_BASE => Answer::Pll(0),
            pll::MCUPLL_BASE => Answer::Pll(1),
            pll::ACCPLL_BASE => Answer::Pll(2),
            dspmif::BASE => Answer::Dspmif,
            ebusc::BASE => Answer::Ebusc,
            sti::STI_BASE => Answer::Sti,
            testif::BASE => Answer::Testif,
            ctsi::BASE => Answer::Ctsi,
            pup::BASE => Answer::Pup,
            coder::BASE => Answer::Coder,
            uif::BASE => Answer::Uif,
            accif::BASE => Answer::Accif,
            rxm::BASE => Answer::Rxm,
            scu::BASE => Answer::Scu,
            simif::BASE => Answer::Simif,
            mfi::BASE => Answer::Mfi,
            cdma::BASE => Answer::Cdma,
            brain::BASE => Answer::Brain,
            _ => Answer::Scratch,
        }
    }
}

/// One block of the UPP8M's access-control table as the node decodes it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BlockRow {
    /// Its first MCU byte.
    pub base: u32,
    /// Its extent in bytes.
    pub size: u32,
    /// Its table name, which regions, the census and reports print (LLE mode names the SCU/RxM pair by their devices,
    /// [`crate::lle::block_name`]).
    pub name: &'static str,
    /// Whether it takes words as well as halfwords (BRAIN only).
    pub words: bool,
    /// Its model.
    pub answer: Answer,
}

/// The 22 blocks of [`ngfxe_regs::upp8m::BLOCKS`] as the node decodes them, sorted by base, with widths and models.
/// Only the region table depends on the order.
pub const BLOCKS: [BlockRow; ngfxe_regs::upp8m::BLOCKS.len()] = {
    let rows = ngfxe_regs::upp8m::BLOCKS;
    let mut out = [BlockRow {
        base: 0,
        size: 0,
        name: "",
        words: false,
        answer: Answer::Scratch,
    }; ngfxe_regs::upp8m::BLOCKS.len()];
    let mut k = 0;
    while k < rows.len() {
        let (base, size, name) = rows[k];
        out[k] = BlockRow {
            base,
            size,
            name,
            words: base == ngfxe_ip_upp::brain::BASE,
            answer: Answer::of(base),
        };
        k += 1;
    }
    out
};

/// How many bytes the UPP8M's chip select 0 decodes from the die's `flash_cs0`: 16 MiB, `0x01000000..=0x01FFFFFF`.
/// Every 128 Mbit board's die fills it, the DCT-4 images read close their unencrypted range at `0x02000000`, and
/// the 64 Mbit products' MCU containers erase and their linker tables declare NOR above `0x01800000` \[D\]. A smaller die
/// answers in each copy of itself up to it (`build::view`).
pub const CS0_DECODE: u32 = 0x0100_0000;

/// The UPP boards' time base: a 2.34 GHz master and the 26 MHz system clock as the public step. A constant
/// ([`ngfxe_ip_upp::clock::TIME_BASE`]), so hot paths divide by a compile-time 90; never computed from a board's clock
/// graph (`board`'s tests hold the graphs to these rates).
pub const TIME_BASE: TimeBase = ngfxe_ip_upp::clock::TIME_BASE;

/// Master ticks per node tick.
pub(crate) const TPS: u64 = TIME_BASE.ticks_per_step();

/// `steps` node ticks in master ticks, `steps × TPS` saturating, by a bound test and a plain product: in wasm
/// `saturating_mul` calls `__multi3` even for the constant 90 (~2 ns a step in Chrome).
#[inline(always)]
#[must_use]
pub(crate) const fn ticks(steps: u64) -> u64 {
    if steps <= u64::MAX / TPS { steps * TPS } else { u64::MAX }
}

/// The UPP boards' trace window: 16 MiB at `0x04000000` (`1 << 26`), 256 ports of 64 KiB, the port in address bits
/// \[23:16\] \[C\]; messages are stamped in node ticks. Each node gives `ngfxe-part-trace` its geometry.
pub const OSMO: OsmoConfig = OsmoConfig::new(0x0400_0000, 0x0001_0000, 256, TPS).expect("the UPP boards' trace window");

/// The node's snapshot sections, by role; [`UppNode::sections`] gives the registration order. Those marked LLE exist
/// in LLE mode only.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Sec {
    Ctx,
    Space,
    Upp,
    Ctsi,
    /// LLE: the CTSI's DSP half.
    CtsiDsp,
    Pll(u8),
    Bootrom,
    Cbus,
    Uem,
    /// A UEMEK's second CBUS device and further A/D inputs.
    Uemek,
    Uif,
    /// The UIF port lines that keys ground, on a board with such a key.
    UifLines,
    /// The codec interface fed by the MCU, on a die whose main processor sends sound.
    UifWave,
    Pup,
    Stwire,
    Simif,
    Brain,
    Resetpath,
    Accif,
    /// The accessory block's third port, on a board that wires it to another node.
    AccifLport,
    /// What the node last told the links at that port and its lines.
    Xbus,
    Ebusc,
    Lead3mmi,
    Dspmif,
    Scratch,
    /// LLE: the RHEA bus's latch.
    Rhea,
    /// LLE: a PLL's DSP side.
    PllLle(u8),
    /// LLE: TESTIF's DSP side.
    TestifLle,
    /// LLE: STI's DSP side.
    StiLle,
    /// LLE: ACCIF's DSP side.
    AccifLle,
    /// LLE: LEAD3MMI's DSP side.
    MmiLle,
    /// LLE: DSPMIF's DSP side.
    DspmifLle,
    /// LLE: one of LLE mode's own blocks, by index into `LLE_BLOCK_SECTIONS`.
    LleBlock(u8),
    /// LLE: the DSP's serial port, on a board that has the voice bus to another node on it.
    Voice,
    /// LLE: the coder's fire-code unit. `dsp-lle` only, to keep the web module within its size budget
    /// (`docs/decisions.md#size`).
    #[cfg(feature = "dsp-lle")]
    CoderUnit,
    /// LLE: the MFI's receive side.
    MfiRx,
    /// LLE: what the MFI's receive path hears with no network.
    MfiAir,
    /// LLE: the MFI FSMs' program and their runs.
    MfiFsm,
    /// LLE: the MFI's transmit side (`dsp-lle` only, as [`Sec::CoderUnit`]).
    #[cfg(feature = "dsp-lle")]
    MfiTx,
    /// LLE, network on: the cell's air joined to the receive path.
    MfiCell,
    /// LLE, a board whose RF die names a receive delay: the receive chain's delay line.
    MfiDelay,
    /// LLE: the RF die on the SCU's bus, when fitted: its model's section (`rf.helgo`).
    RfDie,
    /// LLE: the UEM's DBUS target.
    UemDbus,
    /// LLE: the RF front end's wires.
    RfNet,
    /// LLE: the UIF's codec interface.
    UifCodec,
    /// LLE: the MDI's state machines.
    MdiSm,
    /// LLE: the MDI's interrupt logic.
    MdiIrq,
    Nor,
    DspSpace,
    DspIo,
    /// LLE: the Lead3 core (`lead3`).
    Lead3,
    /// LLE: agent 1 (`lead3.agent`).
    Lead3Agent,
    Lcd,
    Camera,
    Battery,
    SimCard,
    MiniSim,
    Cover,
    /// The Pop-Port's identified accessory and the accessory line's engine.
    AccLine,
    /// The headset's amplifier (`crate::headset`).
    HeadsetAmp,
    Magic,
    Zocus,
    /// The FM tuner chip's registers and counts.
    Tuner,
    /// The FM tuner's three-wire bus decoder.
    TunerBus,
    Mdi,
    Dsp,
    /// The network's sections (`net` and its options'), by key (`ngfxe_bts::Network::sections`).
    Net(u8),
    /// LLE, network on: the burst front end (`net.air`).
    NetAir,
    Osmo,
    Polldet,
    Panic,
    Audio,
    /// Half the difference of the phone's left and right (`crate::headset`).
    AudioSide,
    Outputs,
    Power,
    Cpu,
}

/// The container's own section (`upp` v2): the build facts and the reset counters.
struct UppSection<'a> {
    have_uem: bool,
    stwire_on: bool,
    nscratch: u32,
    c: &'a mut UppCounters,
}

/// The UPP node. Its run-time switches (`set_*`) are not state: a run reaches the same state at every step's top
/// either way.
pub struct UppNode {
    pub(crate) cpu: Arm7tdmi<Arm7tdmiBe32, Fab>,
    /// The fabric, boxed: the models take some 16 KiB.
    pub(crate) fab: Box<Fab>,
    /// Agent 1 in LLE mode, the Lead3 ([`crate::lle`]); `None` otherwise.
    pub(crate) lle: Option<ngfxe_emu_core::lle::LlePart<crate::lle::LleAgent>>,
    pub(crate) agents: [AgentInfo; 2],
    /// How many of `agents` are registered: the MCU alone, or with the DSP agent (permanently gated with
    /// `UppOptions::null_dsp_agent`, or the Lead3 in LLE mode).
    pub(crate) n_agents: usize,
    /// Whether this is its board's only node (`BoardFacts::sole_node`): if so its sections keep the one-node names
    /// (`crate::sections`), else the machine's layout qualifies their local names.
    pub(crate) sole_node: bool,
    /// The DSP's agent id from the die (`BoardFacts::dsp_agent`); the DSP agent's sections are named under it.
    pub(crate) dsp_agent: &'static str,
    /// The board's keys wired to this node, by index in the board's key set (`BoardFacts::keys`). Not state.
    pub(crate) keys: Vec<(u16, KeyLine)>,
    /// The board facts it was built from. Not state.
    pub(crate) facts: Box<crate::board::BoardFacts>,
    /// The die's boot contract, read off the laid media (`crate::boot_state`). Not state: the `power` section holds
    /// the entry.
    pub(crate) boot: ngfxe_emu_core::build::BootState,
    pub(crate) decls: Vec<SectionDecl>,
    pub(crate) secs: Vec<Sec>,
    /// Set by [`UppNode::set_dsp_batch`].
    pub(crate) dsp_batch: bool,
    /// Set by [`UppNode::set_interleave`].
    pub(crate) interleave: bool,
    /// Set by [`UppNode::set_run_ahead`].
    pub(crate) run_ahead: bool,
    /// Set by [`UppNode::set_spin_skip`].
    pub(crate) spin_skip: bool,
    /// Set by [`UppNode::set_mcu_wait`].
    pub(crate) mcu_wait_on: bool,
    /// The waiting-loop recognizer and its counts (`crate::mcu_wait`). Not state.
    pub(crate) mcu_wait: Box<crate::mcu_wait::McuWait>,
    /// Set by [`UppNode::set_mcu_lead`].
    pub(crate) mcu_lead_on: bool,
    /// The MCU lead's marks and counts (`crate::mcu_lead`). Not state.
    pub(crate) mcu_lead: Box<crate::mcu_lead::McuLead>,
    /// The MCU's translator (`crate::mcu_xlat`), when on. Not state.
    pub(crate) mcu_xlat: Option<Box<crate::mcu_xlat::McuXlat>>,
    /// Why the host refused a translator last asked for, so that code is interpreted. Not state.
    pub(crate) xlat_refused: Option<String>,
    /// The host's thread starter for the translators' compilers (the builder's `Accel`), kept to switch the MCU's
    /// translator on later.
    #[cfg(mcu_xlat)]
    pub(crate) spawn: Option<ngfxe_emu_core::build::Spawner>,
}

/// The snapshot's events, indexed by id.
const EVENTS: [&str; 6] = ["step", "nor-erase", "nor-program", "dma", "off", "call"];

/// The sections of LLE mode's own blocks, indexed by [`Sec::LleBlock`]: each block's leaf, with an instance for the
/// megacell's pages (0x1800 is the DMA).
const LLE_BLOCK_SECTIONS: [(Leaf, &str); 10] = [
    (ngfxe_ip_upp::coder::SECTION, ""),
    (ngfxe_ip_upp::rxm::SECTION, ""),
    (ngfxe_ip_upp::scu::SECTION, ""),
    (ngfxe_ip_upp::mfi::SECTION, ""),
    (ngfxe_ip_upp::cdma::SECTION, ""),
    (megacell::rhea::SECTION, ""),
    (megacell::pages::SECTION, crate::lle::PAGE_INSTANCES[0]),
    (megacell::dma::SECTION, ""),
    (megacell::pages::SECTION, crate::lle::PAGE_INSTANCES[1]),
    (megacell::pages::SECTION, crate::lle::PAGE_INSTANCES[2]),
];

/// TESTIF's DSP side: the self-test wiring's TESTIF, or else LLE mode's.
fn testif_lle(f: &Fab) -> Option<&ngfxe_ip_upp::testif::TestIfLle> {
    match f.d.stwire.as_ref() {
        Some(w) => w.testif.lle.as_deref(),
        None => {
            f.d.lle
                .as_deref()
                .and_then(|l| l.testif.as_ref())
                .and_then(|t| t.lle.as_deref())
        }
    }
}

/// [`testif_lle`], mutably.
fn testif_lle_mut(f: &mut Fab) -> Option<&mut ngfxe_ip_upp::testif::TestIfLle> {
    match f.d.stwire.as_mut() {
        Some(w) => w.testif.lle.as_deref_mut(),
        None => {
            f.d.lle
                .as_deref_mut()
                .and_then(|l| l.testif.as_mut())
                .and_then(|t| t.lle.as_deref_mut())
        }
    }
}

impl UppNode {
    /// `Node::take_diags` when there is something to take: the models' lines in order, then everything pending.
    #[inline(never)]
    fn take_diags_out(&mut self, out: &mut Vec<DiagEvent>) {
        self.fab.flush_lines();
        if self.fab.cx.fx.has_diags() {
            self.fab.cx.drain_diags(|d| out.push(d));
        }
    }

    /// Updates the agents: the MCU's gate follows CC1 bit 4 (`step_agent_runs`'s default, read by items 5, 20 and 21);
    /// a registered second agent stays held until the DSP slot's LLE runs it.
    ///
    /// The gate is written only when it changes: its 16-bit store, read back 32 bits wide after every step and device
    /// phase, cannot be store-forwarded (3.8 % of an idle run's samples).
    ///
    /// A gated agent 1 stands at the node's time. A running one keeps its processor's time, which item 16b leaves at
    /// the first boundary at or after the step's; resetting it here would lose the DSP's sub-step offset every step.
    pub(crate) fn refresh_agents(&mut self) {
        let a = &mut self.agents[0];
        let hold = !self.fab.d.ctsi.mcu_clock_on();
        if a.domain.gate.holds(GateReasons::CLOCK_CONTROL) != hold {
            if hold {
                a.domain.gate.hold(GateReasons::CLOCK_CONTROL);
            } else {
                a.domain.gate.release(GateReasons::CLOCK_CONTROL);
            }
        }
        let t = Time(ticks(self.fab.cx.now));
        a.local = t;
        let dsp = &mut self.agents[1];
        if !dsp.domain.gate.is_open() {
            dsp.local = t;
        }
        // one fabric: code another master or a device wrote where the ARM executes (one null-pointer test otherwise)
        if self.fab.dsp.is_some() {
            self.fab.hand_arm_code(&mut self.cpu);
        }
        // LLE mode: agent 1's inputs (one null-pointer test otherwise)
        if self.lle.is_some() {
            self.sample_lle(t);
        }
    }

    /// [`UppNode::refresh_agents`] after a device phase that moved `by`, or after steps passed over
    /// ([`Moved::Edges`]). Where nothing it reads moved since it last ran, only the agents' times go on and agent 1's
    /// gate is followed ([`UppNode::follow_lle`]): sampled again, the same inputs change nothing. The whole of it after
    /// any other phase, when the ARM is owed code and when agent 1's wait ends.
    ///
    /// What [`UppNode::sample_lle`] reads, who moves it, and what has it sampled again then:
    ///
    /// | Input | Moved by | Sampled again |
    /// |---|---|---|
    /// | DSPPLL's lock and rate | its registers' writes; its tick, at its due | the step touched; a whole phase |
    /// | DSPMIF's hold and resets, the system select, the rings' gate | the MCU's writes | the step touched |
    /// | the CTSI's request words and clock control | writes; raises; the CTSI's tick | the step touched; a whole phase (`Edges` and `Unit` compare them) |
    /// | the MFI's requests | the DSP's accesses; the receive and transmit paths | the step touched; a whole phase |
    /// | the power | the UEM, a key | a whole phase |
    /// | in a wait: its end | the time | asked here |
    /// | in a wait: the code owed to the DSP | the MCU's stores in the banks it holds, by a translated run without a word (`Fab::owe_dsp_code`) | asked here |
    /// | in a wait: the polled port's answer | the codec interface's start and stop; a trace or a line pending | asked here |
    /// | the code owed to the ARM | the DSP's stores | asked here |
    pub(crate) fn refresh_after(&mut self, by: Moved) {
        let now = self.fab.cx.now;
        let same = by != Moved::Any
            && self.fab.dsp.as_deref().is_some_and(|d| !d.arm_code.owed())
            && match self.lle.as_deref().map(|a| a.park) {
                None => false,
                Some(None) => true,
                Some(Some(end)) => {
                    now < end && self.fab.dsp.as_deref().is_some_and(|d| !d.code_owed()) && self.poll_stands()
                }
            };
        if !same {
            self.refresh_agents();
            return;
        }
        self.agents[0].local = Time(ticks(now));
        self.follow_lle();
        #[cfg(debug_assertions)]
        {
            let at = |n: &Self| (n.agents, n.lle.as_deref().map(|a| (a.agent.lines(), *a.agent.stats())));
            let followed = at(self);
            self.refresh_agents();
            let sampled = at(self);
            assert!(
                followed == sampled,
                "agent 1's inputs moved without a word ({by:?}): followed {followed:?}, sampled {sampled:?}"
            );
        }
    }

    // --- accessors ----------------------------------------------------------------------------------------------

    /// The die's boot contract read off the laid media ([`crate::boot_state`]): the entry and the word it was decoded
    /// from.
    #[must_use]
    pub fn boot(&self) -> ngfxe_emu_core::build::BootState {
        self.boot
    }

    /// The board's facts the node was built from ([`crate::board::board_facts`]).
    #[must_use]
    pub fn facts(&self) -> &crate::board::BoardFacts {
        &self.facts
    }

    /// The id the die answers (`DSP_UPPIdR`): the board's ([`UppNode::facts`]), unless [`UppNode::answer_die_id`] gave
    /// another.
    #[must_use]
    pub fn die_id(&self) -> u16 {
        self.fab.d.dspmif.asic_id
    }

    /// The die answers `id` for the rest of the session: a snapshot saved before the UPP8M v3 pair's correction
    /// (`ngfxe_catalogue::corrections`) restores with the id it was saved with. The id is a build fact, so a snapshot
    /// carries it and a load compares it.
    pub fn answer_die_id(&mut self, id: u16) {
        self.fab.d.dspmif.asic_id = id;
    }

    /// Lends `f` the MCU's address space as the instruments see it (`Fab::space`). What the accesses queue is applied
    /// afterwards, and their lines and records taken.
    pub fn mcu_space<R>(&mut self, f: impl FnOnce(&mut Bus<'_, CpuDevs<'_>, Observer<Probes>>) -> R) -> R {
        self.fab.space(f)
    }

    /// The panic check's landmarks: the assert and reset addresses, 0 where unresolved.
    #[must_use]
    pub fn panic_at(&self) -> (u32, u32) {
        (self.fab.panic.assert_va, self.fab.panic.reset_va)
    }

    /// The CPU.
    #[must_use]
    pub fn cpu(&self) -> &Arm7tdmi<Arm7tdmiBe32, Fab> {
        &self.cpu
    }

    /// Opens the DR4T trace (`--trace`) with the machine's two identities. Call after the NOR's probe write, before the
    /// flash check and the first step. The sink is not state: a restored run's trace starts at the restore.
    pub fn open_trace(&mut self, header: &Header) {
        self.fab.open_trace(header);
    }

    /// Hands `f` the DR4T bytes written since the last call (header first) to append to the file; nothing when
    /// untraced.
    pub fn drain_trace(&mut self, f: impl FnOnce(&[u8])) {
        self.fab.take_trace();
        if let Some(w) = self.fab.dr4t.as_mut() {
            f(&w.take_bytes());
        }
    }

    /// DR4T records written.
    #[must_use]
    pub fn trace_records(&self) -> u64 {
        self.fab.dr4t.as_ref().map_or(0, Dr4tWriter::records)
    }

    /// Arms an LST1 window (`--lstrace-from`, `--lstrace-steps`; 0 steps runs to the end), opened at the top of the
    /// first step at or after `from`. The sleep skip is off while armed.
    pub fn trace_lst1(&mut self, from: u64, steps: u64) {
        self.fab.lst1 = Some(Lst1Window::new(from, steps));
    }

    /// Hands `f` the LST1 bytes written since the last call (header first) and returns the counts so far: `S` steps,
    /// data records, events. Nothing when unarmed.
    pub fn drain_lst1(&mut self, f: impl FnOnce(&[u8])) -> [u64; 3] {
        match self.fab.lst1.as_mut() {
            Some(l) => {
                let (bytes, counts) = l.take();
                f(&bytes);
                counts
            }
            None => [0; 3],
        }
    }

    // --- the runner's entries ----------------------------------------------------------------------------------------

    /// One edge on a key's wire: matrix and port lines through the UIF, a GenIO pin through the PUP (raising any GenIO
    /// interrupt routed to it), the rest as UEM inputs (SIM out also moves the UEM's card detect). Called outside any
    /// callback, so its raises act at once.
    pub(crate) fn press(&mut self, line: KeyLine, down: bool) {
        let f = &mut self.fab;
        match line {
            KeyLine::Power => f.d.uem.power_key(&mut f.cx, down),
            KeyLine::Charger => {
                let d = &mut f.d;
                let mut peers = uem_peers!(d, None);
                d.uem.set_charger(&mut f.cx, &mut peers, down);
            }
            KeyLine::Headset => f.d.uem.set_headset(&mut f.cx, down),
            // the accessory's own button where one with a button is on the line, else the basic headset's
            KeyLine::Hook => match f.d.accline.as_deref_mut().and_then(|a| a.button(down)) {
                Some(true) => f.d.uem.accessory_line_event(&mut f.cx),
                Some(false) => {}
                None => f.d.uem.set_hook(&mut f.cx, down),
            },
            KeyLine::SimOut => {
                f.d.simif.card_out(down);
                let present = f.d.card.is_some() && !down;
                f.d.uem.set_sim_card(&mut f.cx, present);
            }
            KeyLine::Matrix { col, row } => f.d.uif.key(&mut f.cx.fx, u32::from(col), u32::from(row), down),
            KeyLine::Pin { pin } => f.d.pup.drive(u32::from(pin), !down, &mut f.cx.fx),
            KeyLine::Line { port, bit } => f.d.uif.ground(&mut f.cx.fx, u32::from(port), u32::from(bit), down),
        }
        f.drain();
    }

    /// Ticks the outputs binding (item 17 and each off iteration), then the built-in sounds (`crate::sounds`): the FM
    /// station, the call's far end, the microphone default.
    pub fn outputs_tick(&mut self) {
        let f = &mut self.fab;
        let (now, steps) = (f.cx.now, f.cx.steps);
        f.d.outputs
            .tick(&f.d.uem, now, steps, Some(&mut *f.d.audio), &mut f.cx.fx);
        self.sounds_tick();
    }

    /// The mixer rendered to `now`, each block handed to `sink`. With the stand-in, its two sources are first set to the
    /// volume the phone's writes select now (`crate::sounds::volume_q16`): its tones last while the phone moves the
    /// volume, so they follow it in the mix, 10 ms at a time. In LLE mode the codec's clips carry the volume
    /// (`crate::lle`).
    pub fn audio_render(&mut self, sink: impl FnMut(&[i16])) {
        let now = self.fab.cx.now;
        let d = &mut self.fab.d;
        if d.dsp.hle().is_some() {
            let gain = crate::sounds::volume_q16(d);
            d.audio.set_gain(crate::build::DSP_SOURCE, gain);
            d.audio.set_gain(crate::build::MIDI_SOURCE, gain);
        }
        match d.stereo.as_deref_mut() {
            Some(s) => ngfxe_part_audio::render_pairs(&mut d.audio, &mut s.side.mixer, now, sink),
            None => d.audio.render(now, sink),
        }
    }

    // --- power -----------------------------------------------------------------------------------------------------

    /// What both UPP resets do (`docs/architecture/machine.md#the-step`).
    fn power_upp_reset(&mut self, arr_cause: u16) {
        let f = &mut self.fab;
        f.upp_reset(arr_cause);
        f.d.nor.reset(&mut f.cx.fx);
        f.drain();
        f.dsp_reset();
        f.obs.poll.reset();
        let start = f.rom.start().unwrap_or(f.power.entry);
        self.cpu.reset(f, start);
    }

    /// PURX released (the order: `docs/architecture/machine.md#the-step`).
    fn power_on(&mut self) {
        let f = &mut self.fab;
        f.zero_rams();
        {
            let ram = f.stores.bytes_mut(f.ids.mdi);
            f.d.mdi.reset_cursors(ram);
        }
        if let Some(l) = f.d.lcd.as_mut() {
            l.reset(ResetKind::PowerOn);
        }
        self.power_upp_reset(0);
        let f = &mut self.fab;
        f.power.off_ticks = f.power.off_ticks.wrapping_add(f.cx.now.wrapping_sub(f.power.off_since));
        f.power.on = true;
        f.power.n_power_ups += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, BLOCKS, TPS, ticks};

    /// Each block's model matches its table name, except the swapped `SCU`/`RxM` pair at `0x06010600`/`0x06010700`;
    /// BIF and GPRSCIP have none.
    #[test]
    fn each_block_is_answered_by_the_model_its_name_names() {
        let named = |name: &str| match name {
            "RHEA" => Answer::Rhea,
            "LEAD3MMI" => Answer::Lead3mmi,
            "DSPPLL" => Answer::Pll(0),
            "MCUPLL" => Answer::Pll(1),
            "ACCPLL" => Answer::Pll(2),
            "DSPMIF" => Answer::Dspmif,
            "EBUSC" => Answer::Ebusc,
            "STI" => Answer::Sti,
            "TESTIF" => Answer::Testif,
            "CTSI" => Answer::Ctsi,
            "PUP" => Answer::Pup,
            "CODER" => Answer::Coder,
            "UIF" => Answer::Uif,
            "ACCIF" => Answer::Accif,
            "SCU" => Answer::Rxm,
            "RxM" => Answer::Scu,
            "SIMIF" => Answer::Simif,
            "MFI" => Answer::Mfi,
            "CDMA" => Answer::Cdma,
            "BRAIN" => Answer::Brain,
            _ => Answer::Scratch,
        };
        for b in &BLOCKS {
            assert_eq!(b.answer, named(b.name), "{} at {:#010X}", b.name, b.base);
        }
        let none: alloc::vec::Vec<&str> = BLOCKS
            .iter()
            .filter(|b| b.answer == Answer::Scratch)
            .map(|b| b.name)
            .collect();
        assert_eq!(none, ["BIF", "GPRSCIP"]);
    }

    /// `ticks` equals `saturating_mul` at every edge.
    #[test]
    fn ticks_is_the_saturating_product() {
        let last = u64::MAX / TPS;
        for n in [
            0,
            1,
            2,
            26_000_000,
            last - 1,
            last,
            last + 1,
            last + 2,
            u64::MAX - 1,
            u64::MAX,
        ] {
            assert_eq!(ticks(n), n.saturating_mul(TPS), "{n}");
        }
    }
}
