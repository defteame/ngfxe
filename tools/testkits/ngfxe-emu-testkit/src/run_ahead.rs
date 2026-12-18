// SPDX-License-Identifier: MPL-2.0

//! **The run-ahead node**: a step node of real cores — the architecture ARM core, little-endian, as the step agent, and
//! one or two Lead3 DSP agents (the Lead3 subsystem's `Agent`) — on one fabric, held to the machine's contract for more than
//! one DSP agent (`ngfxe_emu_core::StepNode::run_plain`): the DSP-only batch over every running DSP, a DSP run past a
//! step's end only while it is the only one running, the MCU's gate the node's predicate
//! ([`StepNode::step_agent_runs`]) answered from a clock-control register. Built in two shapes ([`Shape`]): **twin**,
//! an MCU at 124.8 MHz and two DSPs at 148 MHz sharing a dual-port store; **fast**, an MCU at 104 MHz — several
//! instructions a 26 MHz step — and one DSP sharing a mailbox with it. `ngfxe-emu-machine`'s `tests/run_ahead.rs` runs
//! both on the machine's step.
//!
//! **The fabric** ([`Fabric`]) is the bus of all three cores, one type: it answers by the agent that runs (a selector,
//! `running`), so the one [`StepCrossing`] it implements is the MCU's or a DSP's as the agent is. **Its DSP side is the
//! Lead3 subsystem's** (`ngfxe-subsys-lead3`): each DSP a `Lead3Instance` with its own views — memory
//! view `ViewId(2n + 1)`, I/O view `ViewId(2n + 2)` — over the node's stores, each DSP's bus the subsystem's generic
//! bus (`ngfxe_subsys_lead3::bus`) with this fabric its host (`Lead3Host`, answering for the DSP that runs), and each
//! DSP's own blocks ([`DspBlocks`]: its RHEA page, its API words and doorbell, its DSP interface, its memory interface,
//! its trace interface) on its I/O view — a host that is not the UPP's composing two instances over its own blocks.
//! What it holds:
//!
//! | | The MCU sees | A DSP sees | Who writes it |
//! |---|---|---|---|
//! | the MCU's RAM, its program | `0x00000000`–`0x0000FFFF` | — | the MCU |
//! | each DSP's private RAM, its program | — | program bytes `0x0000`–`0xFFFF` (data words `0x0000`–`0x7FFF`), role `Iram` | that DSP |
//! | the dual-port store: 2 K words, a word a writer | halfwords at `0x00100000` | data words `0x8000`–`0x87FF`, a bank both DSPs hold (`DUAL`) | every agent |
//! | each DSP's API RAM: 256 words | halfwords at `0x00110000 + 0x1000 n` | data words `0x9000`–`0x90FF`, role `Api` | the DSP, the MCU |
//! | the clock control (`CLK`): written 1, the MCU's clock stops | `0x00200000` | — | the MCU; the timer and a ring clear it |
//! | the rings: a write wakes its target | `0x00200004` (DSP 0), `0x00200008` (DSP 1) | I/O port `RING` (the DSP's target, [`Shape`]'s wiring) | — |
//! | the sleep: a write stops the writer's clock | — | I/O port `SLEEP` | — |
//! | the step count (`STEPS`): a read answers the node's count | `0x0020000C` | — | — |
//! | each DSP's blocks ([`DspBlocks`]) | its DSP interface at `0x00300000 + 0x100 n` | its I/O view: the page at port `PAGE_PORT`, the API words at `API_PORT`, the DSP interface at `DSPMIF_PORT`, the memory interface at `MMI_PORT`, the trace interface at `STI_PORT` | the DSP; the MCU (the DSP interface) |
//!
//! A timer (`PERIOD` steps) wakes the MCU. **A DSP's events** — what ends a run's crossing — are the subsystem's:
//! its every I/O access and every write to a store another agent reaches (the dual-port store, its API RAM); its private
//! RAM and its registers are its own, and a read of the dual-port store is no event (a crossing runs only while every
//! other agent is gated). A DSP's ring and sleep, and every write the MCU makes to a device or a shared store, **touch**
//! the step: the agents are sampled again after it and its device phase runs.
//!
//! **The programs** (made in code, no firmware byte): the MCU wakes, folds the DSPs' words and the step it woke at into
//! its own word, rings DSP 0 every other wake, and stops its clock; each DSP, woken, repeats `ADD` [`Shape`]'s first
//! count of times (pure steps), writes its word, reads its partner's, rings its target, repeats `ADD` its second count
//! of times and sleeps. In the twin shape DSP 0 rings DSP 1 and DSP 1 rings the MCU: the DSPs run alone (one crosses)
//! and together (whole steps), and DSP 1's ring to the MCU falls while DSP 0 still runs — the step
//! [`Knobs::both_cross`], the control that lets both cross, gets wrong: the MCU wakes at another step, and its fold
//! keeps the difference.
//!
//! **State** is every section — each DSP's memory view as a `space` section (its RAMs, its counts), its I/O view's
//! counts, its blocks; the selector, the events, the crossing's bookkeeping and the counts ([`RunStats`]) are the
//! process's. The MCU's gate is its clock-control bit, saved, and its [`AgentInfo`] gate follows it.

use ngfxe_cpu_arm::{Ack, ArmBus, Data, FetchRegion, Ti925tLe, WaitStates};
use ngfxe_cpu_c55x::{BusFault, C55xBus, Config, Quiet};
use ngfxe_emu_bus::{Backing, Be32, DevId, Device, Region, SpaceState, Stores, View, kind, widths, words};
use ngfxe_emu_core::{
    AccessAttrs, AccessKind, AddrSpace, AgentId, AgentInfo, ClockDomain, Ctx, Effects, GateReasons, IrqInputs, Jump,
    MasterId, Node, NodeClock, Origin, Plain, PowerMode, PowerNote, PowerWake, Processor, ResetNote, ResultCode,
    RunExit, RunOn, SectionDecl, StepCrossing, StepNode, StoreId, Time, TimeBase, ViewId, Width,
};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_ip_lead3::api::{self, Api};
use ngfxe_ip_lead3::pages::{self, Page};
use ngfxe_ip_upp::dspmif::{self, DspMif, DspMifConfig, DspMifLleConfig, R1Rule};
use ngfxe_ip_upp::lead3mmi::{self, Lead3Mmi};
use ngfxe_ip_upp::sti::tiku::{self, TikuSti};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::ar_indirect;
use ngfxe_subsys_lead3::agent::{Agent, Inputs};
use ngfxe_subsys_lead3::bus::{self as lead3, Lead3Host, Lead3Side, Parts, PartsRef};
use ngfxe_subsys_lead3::fabric::RheaFacts;
use ngfxe_subsys_lead3::instance::{self, DspFabricConfig, IO, Layout, Lead3Instance, MEM, RINGS_READY, Role};

/// The node's time base: a 2.34 GHz master and a 26 MHz step, 90 master ticks a step.
pub const TIME_BASE: TimeBase = TimeBase::new(2_340_000_000, 26_000_000).expect("26 MHz divides 2.34 GHz");
/// Master ticks per step.
const TPS: u64 = TIME_BASE.ticks_per_step();
/// The timer's period, in steps: it wakes the MCU.
const PERIOD: u64 = 2_500;
/// The MCU's clock control, its byte address.
const CLK: u32 = 0x0020_0000;
/// The step count's register, its byte address: a read answers the node's step count (its low word).
const STEPS: u32 = CLK + 0xC;
/// A DSP's ring, its I/O port: a write wakes its target.
const RING: u16 = 0x0010;
/// A DSP's sleep, its I/O port: a write stops its own clock.
const SLEEP: u16 = 0x0011;

/// The MCU's RAM: 64 KiB from 0.
const MCU_RAM: u32 = 0x1_0000;
/// The shared store's window in the MCU's map.
const MCU_SHARED: u32 = 0x0010_0000;
/// The shared store: 2 K words.
const SHARED_WORDS: u32 = 0x800;
/// The shared store's first data word in a DSP's map.
const DSP_SHARED: u32 = 0x8000;
/// A DSP's private RAM: program bytes `0`–`0xFFFF`.
const DSP_RAM: u32 = 0x1_0000;
/// Where a DSP's program starts.
const DSP_CODE: u32 = 0x1000;
/// The MCU's word in the shared store (the DSPs' are words 0 and 1).
const MCU_WORD: u32 = 0x10;
/// The dual-port store's bank number in each DSP's sharing map: a bank both DSPs hold, whatever their DSP interface
/// says (it holds the UPP's banks 2–8, which this node has none of).
const DUAL: u8 = 9;
/// Each DSP's API RAM's first data word.
const DSP_API: u32 = 0x9000;
/// Each DSP's API RAM: 256 words.
const API_BYTES: u32 = 0x200;
/// DSP `n`'s API RAM in the MCU's map: `MCU_API + 0x1000 n`.
const MCU_API: u32 = 0x0011_0000;
/// DSP `n`'s DSP interface in the MCU's map: `MCU_DSPMIF + 0x100 n`.
const MCU_DSPMIF: u32 = 0x0030_0000;
/// Each DSP's RHEA page, its I/O port (a private page of the megacell's).
const PAGE_PORT: u16 = 0x0800;
/// Each DSP's API words (the doorbell `API_IR`, the status `API_SR`), their I/O port.
const API_PORT: u16 = 0x0900;
/// Each DSP's DSP interface, its I/O port.
const DSPMIF_PORT: u16 = 0x0A00;
/// Each DSP's memory interface, its I/O port.
const MMI_PORT: u16 = 0x0B00;
/// Each DSP's trace interface, its I/O port.
const STI_PORT: u16 = 0x0C00;
/// The devices of a DSP's I/O view, by id: the ring and the sleep, then its blocks.
const DEV_CTL: DevId = DevId(0);
const DEV_PAGE: DevId = DevId(1);
const DEV_API: DevId = DevId(2);
const DEV_DSPMIF: DevId = DevId(3);
const DEV_MMI: DevId = DevId(4);
const DEV_STI: DevId = DevId(5);

/// Who a DSP's ring wakes.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Target {
    /// The MCU (its clock control cleared).
    Mcu,
    /// DSP `n`.
    Dsp(u8),
}

/// One DSP's wiring and program.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct DspPlan {
    /// The `ADD`s before its words and its ring.
    first: u16,
    /// The `ADD`s after its ring, before it sleeps.
    second: u16,
    /// The word of the shared store it reads.
    reads: u32,
    /// Who its ring wakes.
    rings: Target,
}

/// The node's shape: the MCU's clock and the DSPs' plans.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Shape {
    /// An MCU at 124.8 MHz (75/4 master ticks an instruction) and two DSPs at 148 MHz (585/37 a cycle) sharing the
    /// dual-port store: DSP 0 rings DSP 1, DSP 1 rings the MCU.
    Twin,
    /// An MCU at 104 MHz (45/2 master ticks a cycle, four cycles a step: several instructions, [`mcu_wake`]) and one
    /// DSP at 148 MHz sharing a mailbox with it: the DSP rings the MCU.
    Fast,
}

impl Shape {
    /// The MCU's clock: master ticks a cycle, `(num, den)`.
    #[must_use]
    const fn mcu_clock(self) -> (u64, u64) {
        match self {
            Shape::Twin => (75, 4),
            Shape::Fast => (45, 2),
        }
    }

    /// The DSPs' plans, by index.
    #[must_use]
    fn dsps(self) -> Vec<DspPlan> {
        match self {
            Shape::Twin => vec![
                DspPlan {
                    first: 400,
                    second: 900,
                    reads: 1,
                    rings: Target::Dsp(1),
                },
                DspPlan {
                    first: 300,
                    second: 1500,
                    reads: 0,
                    rings: Target::Mcu,
                },
            ],
            Shape::Fast => vec![DspPlan {
                first: 500,
                second: 250,
                reads: MCU_WORD,
                rings: Target::Mcu,
            }],
        }
    }
}

/// The DSPs' clock: master ticks a cycle, 148 MHz of 2.34 GHz.
const DSP_CLOCK: (u64, u64) = (585, 37);

/// The node's switches (not state).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Knobs {
    /// The DSP-only batch taken when the machine asks for it.
    pub batch: bool,
    /// In the batch, a DSP run past its step's end while it is the only one running.
    pub run_ahead: bool,
    /// **The control**: in the batch, every running DSP run past its step's end in turn, the contract broken — the
    /// tests' proof that the rule is needed.
    pub both_cross: bool,
}

impl Knobs {
    /// As built: the batch and run-ahead on, the control off.
    pub const ON: Knobs = Knobs {
        batch: true,
        run_ahead: true,
        both_cross: false,
    };
}

/// What the node did — the process's counts, not state.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub struct RunStats {
    /// Steps each DSP crossed running ahead.
    pub crossed: [u64; 2],
    /// Batch steps in which two DSPs ran, each to the step's end.
    pub whole_with_two: u64,
    /// DSP-only batches the node took.
    pub batches: u64,
    /// Steps in which the MCU ran (its clock on).
    pub mcu_steps: u64,
    /// The MCU's instructions.
    pub mcu_instructions: u64,
    /// The MCU's exceptions taken — undefined instructions, data and prefetch aborts: none, in a program that runs as
    /// written.
    pub mcu_exceptions: u64,
}

/// The devices' state.
#[derive(ngfxe_emu_state::Visit, Default, Debug, Clone)]
pub struct Devices {
    /// The MCU's clock stopped (the clock control's bit).
    #[state]
    pub clk_stopped: bool,
    /// Each DSP's clock stopped by its own sleep.
    #[state]
    pub asleep: [bool; 2],
    /// The timer's next step.
    #[state]
    pub timer_next: u64,
    /// Rings written, by target: the MCU, DSP 0, DSP 1.
    #[state]
    pub rings: [u32; 3],
    /// The timer's wakes.
    #[state]
    pub timer_wakes: u32,
}

/// One DSP's blocks, the node's own: on its I/O view, each a model of its IP crate, the host answering
/// the subsystem's questions from them ([`Lead3Side`]).
#[derive(Debug)]
pub struct DspBlocks {
    /// Its RHEA page: a private page of the megacell's, latched.
    pub page: Page,
    /// Its API words: the doorbell and the status word.
    pub api: Api,
    /// Its DSP interface: the banks it holds, its nets.
    pub dspmif: DspMif,
    /// Its memory interface.
    pub mmi: Lead3Mmi,
    /// Its trace interface.
    pub sti: TikuSti,
}

impl DspBlocks {
    /// DSP `master`'s blocks at their reset.
    fn new(master: MasterId) -> DspBlocks {
        DspBlocks {
            page: Page::new(PAGE_PORT, master),
            api: Api::new(master, None),
            dspmif: DspMif::with_lle(
                &DspMifConfig { asic_id: 0 },
                &DspMifLleConfig {
                    dsp: master,
                    r1_rule: R1Rule::Plain,
                },
            ),
            mmi: Lead3Mmi::with_lle(master),
            sti: TikuSti::new(),
        }
    }

    /// An access `a` to the block `dev` (`value` `None` for a read): what it read, or the value written.
    fn access(&mut self, dev: DevId, a: &ngfxe_emu_core::Access, value: Option<u32>, fx: &mut Effects) -> Option<u32> {
        fn on<D: Device>(d: &mut D, a: &ngfxe_emu_core::Access, value: Option<u32>, fx: &mut Effects) -> u32 {
            match value {
                Some(v) => {
                    d.write(a, v, fx);
                    v
                }
                None => d.read(a, fx),
            }
        }
        Some(match dev {
            DEV_PAGE => on(&mut self.page, a, value, fx),
            DEV_API => on(&mut self.api, a, value, fx),
            DEV_DSPMIF => on(&mut self.dspmif, a, value, fx),
            DEV_MMI => on(&mut self.mmi, a, value, fx),
            DEV_STI => on(&mut self.sti, a, value, fx),
            _ => return None,
        })
    }

    /// Their state, in order.
    fn visit(&mut self, v: &mut dyn Visitor) {
        Visit::visit(&mut self.page, v);
        Visit::visit(&mut self.api, v);
        Visit::visit(&mut self.dspmif, v);
        if let Some(l) = self.dspmif.lle.as_deref_mut() {
            Visit::visit(l, v);
        }
        Visit::visit(&mut self.mmi, v);
        if let Some(l) = self.mmi.lle.as_deref_mut() {
            Visit::visit(l, v);
        }
        Visit::visit(&mut self.sti, v);
    }
}

/// The subsystem's questions, answered by one DSP's blocks: no rings' gate (the latch reads ready), no flash window,
/// the dual-port store its own and the rest as its DSP interface's bits say, no line waiting.
impl Lead3Side for DspBlocks {
    fn system_select(&self) -> u16 {
        RINGS_READY
    }

    fn flash_reads_array(&self, _: u32, _: u64) -> bool {
        true
    }

    fn flash_transparent(&self) -> bool {
        true
    }

    fn dsp_owns(&self, bank: u8) -> bool {
        bank == DUAL || self.dspmif.dsp_owns(u32::from(bank))
    }

    fn lines_quiet(&self) -> bool {
        true
    }
}

/// The fabric: the stores, the devices, the node's context (its count and time), each DSP's instance and blocks, and
/// which agent runs.
pub struct Fabric {
    /// The node's context: its step count, its time in steps, its effects.
    pub cx: Ctx,
    /// The agent that runs: 0 the MCU, `1 + n` DSP `n` (the selector; not state).
    running: u8,
    mcu_ram: Vec<u8>,
    /// The stores: each DSP's RAM, the dual-port store, each DSP's API RAM.
    pub stores: Stores,
    shared: StoreId,
    api_ram: Vec<StoreId>,
    /// Each DSP's instance: its views over the stores.
    pub dsps: Vec<Lead3Instance>,
    /// Each DSP's blocks.
    pub blocks: Vec<DspBlocks>,
    /// The devices.
    pub dev: Devices,
    /// The MCU stopped its clock in the instruction just run (not state).
    mcu_stopped_now: bool,
    rings_to: [Target; 2],
    crossed: [u64; 2],
}

impl Fabric {
    fn dsp(&self) -> usize {
        usize::from(self.running.saturating_sub(1))
    }

    fn ring(&mut self, t: Target) {
        match t {
            Target::Mcu => {
                self.dev.clk_stopped = false;
                self.dev.rings[0] += 1;
            }
            Target::Dsp(n) => {
                self.dev.asleep[usize::from(n)] = false;
                self.dev.rings[1 + usize::from(n)] += 1;
            }
        }
        self.cx.fx.touch();
    }

    /// The halfword store `id` holds at word `w`, big-endian (the DSPs' view of it).
    fn half(&self, id: StoreId, w: u32) -> Option<u16> {
        let a = 2 * w as usize;
        self.stores
            .bytes(id)
            .get(a..a + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
    }

    fn set_half(&mut self, id: StoreId, w: u32, v: u16) -> bool {
        let a = 2 * w as usize;
        match self.stores.bytes_mut(id).get_mut(a..a + 2) {
            Some(b) => {
                b.copy_from_slice(&v.to_be_bytes());
                true
            }
            None => false,
        }
    }

    /// The store and the word of MCU byte `pa` in a halfword window: the dual-port store's, a DSP's API RAM.
    fn window(&self, pa: u32) -> Option<(StoreId, u32)> {
        if let Some(w) = pa.checked_sub(MCU_SHARED).map(|o| o / 2)
            && w < SHARED_WORDS
        {
            return Some((self.shared, w));
        }
        let o = pa.checked_sub(MCU_API)?;
        let (n, off) = ((o / 0x1000) as usize, o % 0x1000);
        (off < API_BYTES).then(|| self.api_ram.get(n).map(|&id| (id, off / 2)))?
    }

    /// An access of the MCU's to DSP `n`'s DSP interface at MCU byte `pa`: `value` `None` for a read.
    fn mcu_dspmif(&mut self, pa: u32, value: Option<u32>) -> Option<u32> {
        let o = pa.checked_sub(MCU_DSPMIF)?;
        let (n, off) = ((o / 0x100) as usize, o % 0x100);
        if off >= dspmif::SPAN {
            return None;
        }
        let a = ngfxe_emu_core::Access::new(
            &ngfxe_emu_core::AccessCtx::harness(Time(self.cx.now * TPS)),
            AddrSpace::Data,
            off,
            Width::W16,
            if value.is_some() {
                AccessKind::Write
            } else {
                AccessKind::Read
            },
        );
        let b = self.blocks.get_mut(n)?;
        let fx = &mut self.cx.fx;
        Some(match value {
            Some(v) => {
                b.dspmif.write(
                    &ngfxe_emu_core::Access {
                        master: MasterId::MCU,
                        ..a
                    },
                    v,
                    fx,
                );
                fx.touch();
                0
            }
            None => b.dspmif.read(
                &ngfxe_emu_core::Access {
                    master: MasterId::MCU,
                    ..a
                },
                fx,
            ),
        })
    }

    fn mcu_get(&mut self, pa: u32, n: u32) -> Option<u32> {
        if pa.checked_add(n)? <= MCU_RAM {
            let a = pa as usize;
            return Some((0..n as usize).fold(0, |v, k| v | (u32::from(self.mcu_ram[a + k]) << (8 * k))));
        }
        if let Some((id, w)) = self.window(pa) {
            // a halfword a word; a word read is two, the lower first
            let lo = u32::from(self.half(id, w)?);
            let hi = if n == 4 {
                self.half(id, w + 1).map_or(0, u32::from)
            } else {
                0
            };
            return Some(if n == 4 { lo | hi << 16 } else { lo });
        }
        if let Some(v) = self.mcu_dspmif(pa, None) {
            return Some(v);
        }
        match pa {
            CLK => Some(u32::from(self.dev.clk_stopped)),
            // the step count, a free-running counter (its low word)
            STEPS => Some(self.cx.steps as u32),
            _ => None,
        }
    }

    fn mcu_put(&mut self, pa: u32, n: u32, v: u32) -> bool {
        if pa.checked_add(n).is_some_and(|e| e <= MCU_RAM) {
            for k in 0..n {
                self.mcu_ram[(pa + k) as usize] = (v >> (8 * k)) as u8;
            }
            return true;
        }
        if let Some((id, w)) = self.window(pa) {
            let ok = self.set_half(id, w, v as u16);
            self.cx.fx.touch();
            return ok;
        }
        if self.mcu_dspmif(pa, Some(v)).is_some() {
            return true;
        }
        match pa {
            CLK => {
                if v & 1 != 0 {
                    self.dev.clk_stopped = true;
                    self.mcu_stopped_now = true;
                }
                self.cx.fx.touch();
                true
            }
            0x0020_0004 => {
                self.ring(Target::Dsp(0));
                true
            }
            0x0020_0008 => {
                self.ring(Target::Dsp(1));
                true
            }
            _ => false,
        }
    }

    /// One word of the running DSP's I/O at `port` (`value` `None` for a read), through its I/O view: every access an
    /// event; the ring and the sleep this node's, the rest its blocks'. `None` when the view decodes no region there —
    /// the DSP's fault, counted in its I/O view.
    fn port(&mut self, port: u16, value: Option<u16>, pc: u32) -> Option<u16> {
        let i = self.dsp();
        let now = Time(self.cx.now * TPS);
        let d = &mut self.dsps[i];
        d.events += 1;
        let b = words::byte_of(u32::from(port));
        let Some(ri) = d.io_region(b) else {
            d.views[IO].note_fault(pc, b, value.is_some());
            return None;
        };
        let (dev, off) = {
            let r = d.views[IO].region(ri)?;
            (r.dev?, b.wrapping_sub(r.base))
        };
        let c = d.views[IO].counters_mut();
        if value.is_some() {
            c.n_writes += 1;
        } else {
            c.n_reads += 1;
        }
        if dev == DEV_CTL {
            if let Some(v) = value {
                let _ = v;
                match port {
                    RING => self.ring(self.rings_to[i]),
                    SLEEP => {
                        self.dev.asleep[i] = true;
                        self.cx.fx.touch();
                    }
                    _ => {}
                }
            }
            return Some(0);
        }
        let ctx = ngfxe_emu_core::AccessCtx {
            master: MasterId(1 + i as u8),
            origin: Origin { pc, lr: 0, mode: 0 },
            attrs: AccessAttrs::NONE,
            time: now,
        };
        let kind = if value.is_some() {
            AccessKind::Write
        } else {
            AccessKind::Read
        };
        let a = ngfxe_emu_core::Access::new(&ctx, AddrSpace::Io, off, Width::W16, kind);
        let v = self.blocks[i].access(dev, &a, value.map(u32::from), &mut self.cx.fx)?;
        Some(v as u16)
    }
}

/// The node's parts for the subsystem's bus: the instance and the blocks of the DSP that runs, its master, the stores
/// and the context; none while the MCU runs.
impl Lead3Host for Fabric {
    type Side = DspBlocks;

    fn parts(&mut self) -> Option<Parts<'_, DspBlocks>> {
        if self.running == 0 {
            return None;
        }
        let i = self.dsp();
        Some(Parts {
            dsp: self.dsps.get_mut(i)?,
            master: MasterId(1 + i as u8),
            stores: &mut self.stores,
            cx: &mut self.cx,
            side: self.blocks.get(i)?,
        })
    }

    fn parts_ref(&self) -> Option<PartsRef<'_, DspBlocks>> {
        if self.running == 0 {
            return None;
        }
        let i = self.dsp();
        Some(PartsRef {
            dsp: self.dsps.get(i)?,
            stores: &self.stores,
            cx: &self.cx,
            side: self.blocks.get(i)?,
        })
    }

    fn stores(&self) -> &Stores {
        &self.stores
    }

    fn flash_fetch_busy(&mut self, _: u32) {}

    fn quiet_accesses(&self) -> u64 {
        0
    }
}

impl ArmBus for Fabric {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        (pa < MCU_RAM).then_some(FetchRegion {
            base: 0,
            mask: MCU_RAM - 1,
            id: 0,
            waits: WaitStates::ZERO,
        })
    }

    fn fetch32(&mut self, _: u32, off: u32) -> [u8; 4] {
        let a = (off & (MCU_RAM - 4)) as usize;
        [
            self.mcu_ram[a],
            self.mcu_ram[a + 1],
            self.mcu_ram[a + 2],
            self.mcu_ram[a + 3],
        ]
    }

    fn fetch16(&mut self, _: u32, off: u32) -> [u8; 2] {
        let a = (off & (MCU_RAM - 2)) as usize;
        [self.mcu_ram[a], self.mcu_ram[a + 1]]
    }

    fn read32(&mut self, pa: u32, _: &Origin) -> Data {
        self.mcu_get(pa & !3, 4).map_or(Data::aborted(0), Data::ok)
    }

    fn read16(&mut self, pa: u32, _: &Origin) -> Data {
        self.mcu_get(pa & !1, 2).map_or(Data::aborted(0), Data::ok)
    }

    fn read8(&mut self, pa: u32, _: &Origin) -> Data {
        self.mcu_get(pa, 1).map_or(Data::aborted(0), Data::ok)
    }

    fn write32(&mut self, pa: u32, v: u32, _: &Origin) -> Ack {
        if self.mcu_put(pa & !3, 4, v) {
            Ack::OK
        } else {
            Ack::ABORT
        }
    }

    fn write16(&mut self, pa: u32, v: u16, _: &Origin) -> Ack {
        if self.mcu_put(pa & !1, 2, u32::from(v)) {
            Ack::OK
        } else {
            Ack::ABORT
        }
    }

    fn write8(&mut self, pa: u32, v: u8, _: &Origin) -> Ack {
        if self.mcu_put(pa, 1, u32::from(v)) {
            Ack::OK
        } else {
            Ack::ABORT
        }
    }
}

/// The DSP's bus: the subsystem's (`ngfxe_subsys_lead3::bus`) for the DSP that runs; the I/O path this node's.
impl C55xBus for Fabric {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        lead3::fetch(self, addr, buf)
    }

    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        lead3::read(self, word, at)
    }

    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        lead3::write(self, word, value, at)
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        let v = self.port(port, None, at.pc).ok_or(BusFault::Unmapped)?;
        lead3::io_read_done(self, port, v);
        Ok(v)
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.port(port, Some(value), at.pc).ok_or(BusFault::Unmapped)?;
        lead3::io_write_done(self, port, value);
        Ok(())
    }

    fn quiet(&mut self) -> Option<Quiet> {
        lead3::quiet(self)
    }

    fn skip_quiet(&mut self, reads: u64) {
        lead3::skip_quiet(self, reads);
    }

    fn pass_nops(&mut self) -> bool {
        lead3::pass_nops(self)
    }

    fn fetch_wait(&mut self, addr: u32, len: u32) -> u64 {
        lead3::fetch_wait(self, addr, len)
    }

    fn cacheable(&mut self, addr: u32) -> bool {
        lead3::cacheable(self, addr)
    }

    fn fill_wait(&mut self, addr: u32, bytes: u32) -> u64 {
        lead3::fill_wait(self, addr, bytes)
    }

    fn fetched(&mut self, addr: u32, len: u32) {
        lead3::fetched(self, addr, len);
    }

    fn take_wait(&mut self) -> u64 {
        lead3::take_wait(self)
    }

    fn may_stall(&mut self) -> bool {
        lead3::may_stall(self)
    }
}

/// The run's questions, answered by the agent that runs: the MCU's run yields after the instruction that
/// stopped its clock and crosses nothing; a DSP's is the run-ahead's — the subsystem's purity (cut after its step's
/// first event), a pure step's end crossed with the node's count and time.
impl StepCrossing for Fabric {
    fn yield_after_step(&mut self) -> bool {
        if self.running == 0 {
            return self.mcu_stopped_now;
        }
        lead3::yield_after_step(self)
    }

    fn cross_step(&mut self, local: u64) -> Option<u64> {
        let to = local / TPS;
        if to == self.cx.now {
            return Some((to + 1) * TPS);
        }
        if self.running == 0 || !lead3::step_pure(self) {
            return None;
        }
        let k = to.checked_sub(self.cx.now)?;
        self.cx.now = to;
        self.cx.steps += k;
        let i = self.dsp();
        self.crossed[i] += k;
        Some((to + 1) * TPS)
    }

    fn may_cross(&mut self) -> bool {
        self.running != 0 && lead3::step_pure(self)
    }
}

/// The node.
pub struct RunAheadNode {
    /// The fabric.
    pub fab: Box<Fabric>,
    mcu: Box<ngfxe_cpu_arm::Arm<Ti925tLe, Fabric>>,
    dsps: Vec<Agent<Fabric>>,
    infos: Vec<AgentInfo>,
    decls: Vec<SectionDecl>,
    /// The switches.
    pub knobs: Knobs,
    stats: RunStats,
}

/// Sections of the node and the MCU before the DSPs'.
const NODE_SECTIONS: usize = 4;
/// Sections a DSP has.
const DSP_SECTIONS: usize = 5;

const SECTIONS: [SectionDecl; NODE_SECTIONS + 2 * DSP_SECTIONS] = [
    ngfxe_emu_core::section!("node", 1),
    ngfxe_emu_core::section!("shared", 1),
    ngfxe_emu_core::section!("mcu.ram", 1),
    ngfxe_emu_core::section!("mcu.core", 1),
    ngfxe_emu_core::section!("dsp0.space", 1),
    ngfxe_emu_core::section!("dsp0.core", 1),
    ngfxe_emu_core::section!("dsp0.agent", 1),
    ngfxe_emu_core::section!("dsp0.blocks", 1),
    ngfxe_emu_core::section!("dsp0.io", 1),
    ngfxe_emu_core::section!("dsp1.space", 1),
    ngfxe_emu_core::section!("dsp1.core", 1),
    ngfxe_emu_core::section!("dsp1.agent", 1),
    ngfxe_emu_core::section!("dsp1.blocks", 1),
    ngfxe_emu_core::section!("dsp1.io", 1),
];

/// The MCU's program, ARM words: r0 the shared window, r3 1, r4 the devices, r6 the wake's parity, r7 the
/// fold.
const MCU_PROGRAM: [u32; 11] = [
    0xE1D0_10B0, // 0x00 LDRH r1, [r0]         DSP 0's word
    0xE1D0_20B2, // 0x04 LDRH r2, [r0, #2]     DSP 1's word
    0xE081_5002, // 0x08 ADD r5, r1, r2
    0xE085_5007, // 0x0C ADD r5, r5, r7        the fold so far
    0xE594_800C, // 0x10 LDR r8, [r4, #12]     the step count: when it woke
    0xE085_7008, // 0x14 ADD r7, r5, r8
    0xE1C0_72B0, // 0x18 STRH r7, [r0, #0x20]  its own word
    0xE236_6001, // 0x1C EORS r6, r6, #1
    0x1584_3004, // 0x20 STRNE r3, [r4, #4]    DSP 0's ring, every other wake
    0xE584_3000, // 0x24 STR r3, [r4]          its clock stopped; on its wake, on
    0xEAFF_FFF4, // 0x28 B 0x00
];

/// The MCU's instructions over one wake of shape `s` (the branch back to the top, then the program to its clock's stop)
/// and the most steps they take from a step's top, by the ARM9TDMI's cycles the architecture core charges
/// (`ngfxe_isa_arm::arm9`: each instruction's row, a load's interlock with the two instructions after it, a failed
/// condition's row for the ring's store on the wakes that skip it); its memory adds no fold.
#[must_use]
pub fn mcu_wake(s: Shape) -> (u64, u64) {
    use ngfxe_isa_arm::{ArmClass, arm_index, arm9};
    let class = |op: u32| ArmClass::of_index(arm_index(op));
    let uses = |i: usize| MCU_PROGRAM.get(i).map(|&o| arm9::arm_uses(o, class(o)));
    // the cycles of the instruction at index `i`, its condition passed or not
    let cycles = |i: usize, passed: bool| -> u64 {
        let op = MCU_PROGRAM[i];
        if !passed {
            return u64::from(arm9::FAILED);
        }
        let c = class(op);
        let load = arm9::arm_load(op, c).zip(uses(i + 1));
        u64::from(arm9::arm_cycles(op, c) + load.map_or(0, |(l, next)| arm9::interlock(l, next, uses(i + 2))))
    };
    let last = MCU_PROGRAM.len() - 1;
    let wake = |ring: bool| -> u64 {
        cycles(last, true)
            + (0..last)
                .map(|i| cycles(i, ring || MCU_PROGRAM[i] >> 28 == 0xE))
                .sum::<u64>()
    };
    let most = wake(true).max(wake(false));
    let (num, den) = s.mcu_clock();
    (MCU_PROGRAM.len() as u64, (most * num).div_ceil(den * TPS))
}

/// A C55x instruction assembled by `ngfxe-isa-c55x`'s encoder.
fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
    let e = encode_bits(bits, fields, false, ext, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
    out.extend_from_slice(e.bytes());
}

/// A DSP's program, at [`DSP_CODE`]: AR0 its word, AR3 the word it reads, AC1 1.
fn dsp_program(p: DspPlan) -> Vec<u8> {
    const RPT_K16: &str = "0000110E kkkkkkkk kkkkkkkk";
    const ADD_AC: &str = "0010010E SSSSDDDD";
    const MOV_TO_SMEM: &str = "1100SSSS MMMMMMMM"; // not-a-model-name: an opcode bit pattern
    const MOV_FROM_SMEM: &str = "1010DDDD MMMMMMMM";
    const MOV_K8_PORT: &str = "11100110 MMMMMMMM KKKKKKKK";
    const B_L7: &str = "0100101E 0LLLLLLL";
    /// `*AR0` and `*AR3`, no modification.
    const STAR_AR0: u32 = ar_indirect(0, 0);
    const STAR_AR3: u32 = ar_indirect(3, 0);
    /// An absolute I/O port operand (the extension word its address).
    const PORT: u32 = 0x51;
    let mut c = Vec::new();
    ins(&mut c, RPT_K16, &[(b'k', u32::from(p.first) - 1)], None);
    ins(&mut c, ADD_AC, &[(b'S', 1), (b'D', 0)], None);
    ins(&mut c, MOV_TO_SMEM, &[(b'S', 0), (b'M', STAR_AR0)], None);
    ins(&mut c, MOV_FROM_SMEM, &[(b'D', 2), (b'M', STAR_AR3)], None);
    ins(&mut c, ADD_AC, &[(b'S', 2), (b'D', 0)], None);
    ins(&mut c, MOV_K8_PORT, &[(b'M', PORT), (b'K', 1)], Some(u32::from(RING)));
    ins(&mut c, RPT_K16, &[(b'k', u32::from(p.second) - 1)], None);
    ins(&mut c, ADD_AC, &[(b'S', 1), (b'D', 0)], None);
    ins(&mut c, MOV_K8_PORT, &[(b'M', PORT), (b'K', 1)], Some(u32::from(SLEEP)));
    // B back to the top: its offset from the end of the B
    let back = (c.len() + 2) as u32;
    ins(&mut c, B_L7, &[(b'L', 0x80 - back)], None);
    c
}

/// DSP `i`'s instance over the stores: its memory view — its RAM (`Iram`), the dual-port store (a bank both DSPs hold,
/// [`DUAL`]), its API RAM (`Api`) — and its I/O view — the ring and the sleep, then its blocks — with the view ids
/// `2i + 1` and `2i + 2`.
fn instance_of(i: usize, stores: &Stores, ram: StoreId, shared: StoreId, api: StoreId) -> Lead3Instance {
    let geometry = ngfxe_emu_bus::DecodeGeometry::new(64, 0x0100_0000).unwrap_or_else(|| unreachable!("a geometry"));
    let id = |k: u8| ViewId(1 + 2 * i as u8 + k);
    let mut mem = View::<Be32>::with_geometry(id(0), AddrSpace::Data, geometry);
    let mut roles = Vec::new();
    let mut mcu_at = Vec::new();
    let mut add = |name: &'static str, base: u32, size: u32, store: StoreId, role: Role, mcu: Option<u32>| {
        let r = Region {
            widths: widths::ALL,
            writable: true,
            notify: role.shared(),
            backing: Some(Backing { store, offset: 0 }),
            ..Region::new(name, base, size, kind::RAM)
        };
        mem.add(r, stores).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        roles.push(role);
        mcu_at.push(mcu);
    };
    add("iram", 0, DSP_RAM, ram, Role::Iram, None);
    add(
        "dual-port",
        words::byte_of(DSP_SHARED),
        2 * SHARED_WORDS,
        shared,
        Role::Bank(DUAL),
        Some(MCU_SHARED),
    );
    add(
        "api",
        words::byte_of(DSP_API),
        API_BYTES,
        api,
        Role::Api,
        Some(MCU_API + 0x1000 * i as u32),
    );
    let mut io = View::<Be32>::with_geometry(id(1), AddrSpace::Io, geometry);
    for (name, port, size, dev) in [
        ("ctl", RING, 4, DEV_CTL),
        ("page", PAGE_PORT, 2 * pages::PAGE_WORDS as u32, DEV_PAGE),
        ("api", API_PORT, api::SIZE, DEV_API),
        ("dspmif", DSPMIF_PORT, dspmif::SPAN, DEV_DSPMIF),
        ("mmi", MMI_PORT, lead3mmi::SPAN + 2, DEV_MMI),
        ("sti", STI_PORT, 2 * tiku::SLOTS as u32, DEV_STI),
    ] {
        let r = Region {
            widths: widths::ALL,
            dev: Some(dev),
            ..Region::new(name, words::byte_of(u32::from(port)), size, kind::MMIO)
        };
        io.add(r, stores).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
    let n = roles.len();
    Lead3Instance::new(Layout {
        mem,
        io,
        roles,
        arm_at: vec![None; n],
        mcu_at,
        iram: ram,
        banks: shared,
        rhea: RheaFacts {
            mcu_base: 0,
            scale: 2,
            ports: 0x1_0000,
        },
        flash: (0, 0, 0),
        cfg: DspFabricConfig::default(),
    })
    .unwrap_or_else(|e| panic!("{e:?}"))
}

/// The node at its start in shape `s`: the MCU running its program from 0, every DSP asleep at its program's top, the
/// timer's first wake one period on.
#[must_use]
pub fn node(s: Shape) -> RunAheadNode {
    let plans = s.dsps();
    let n = plans.len();
    let mut mcu_ram = vec![0u8; MCU_RAM as usize];
    for (k, w) in MCU_PROGRAM.iter().enumerate() {
        mcu_ram[4 * k..4 * k + 4].copy_from_slice(&w.to_le_bytes());
    }
    let mut stores = Stores::new();
    let shared = stores.add_zeroed("dual-port", 2 * SHARED_WORDS as usize);
    let mut rams = Vec::new();
    let mut api_ram = Vec::new();
    let mut dsps = Vec::new();
    let mut blocks = Vec::new();
    for i in 0..n {
        let ram = stores.add_zeroed(["dsp0.ram", "dsp1.ram"][i], DSP_RAM as usize);
        let api = stores.add_zeroed(["dsp0.api", "dsp1.api"][i], API_BYTES as usize);
        let master = MasterId(1 + i as u8);
        dsps.push(instance_of(i, &stores, ram, shared, api));
        blocks.push(DspBlocks::new(master));
        rams.push(ram);
        api_ram.push(api);
    }
    let mut fab = Box::new(Fabric {
        cx: Ctx::new("run-ahead"),
        running: 0,
        mcu_ram,
        stores,
        shared,
        api_ram,
        dsps,
        blocks,
        dev: Devices {
            asleep: [true; 2],
            timer_next: PERIOD,
            ..Devices::default()
        },
        mcu_stopped_now: false,
        rings_to: [plans[0].rings, plans.get(1).map_or(Target::Mcu, |p| p.rings)],
        crossed: [0; 2],
    });
    let (num, den) = s.mcu_clock();
    let mcu_clock = ClockDomain::new(num, den).unwrap_or_else(|| unreachable!("a ratio"));
    let mut mcu = Box::new(ngfxe_cpu_arm::Arm::<Ti925tLe, Fabric>::new());
    mcu.reset(0);
    mcu.set_clock(mcu_clock);
    mcu.set_gpr(0, MCU_SHARED);
    mcu.set_gpr(3, 1);
    mcu.set_gpr(4, CLK);
    let dsp_clock = ClockDomain::new(DSP_CLOCK.0, DSP_CLOCK.1).unwrap_or_else(|| unreachable!("a ratio"));
    let mut dsps = Vec::new();
    let mut infos = vec![AgentInfo {
        id: AgentId(0),
        master: MasterId(0),
        domain: mcu_clock,
        local: Time(0),
    }];
    for (i, p) in plans.iter().enumerate() {
        let code = dsp_program(*p);
        fab.stores.bytes_mut(rams[i])[DSP_CODE as usize..DSP_CODE as usize + code.len()].copy_from_slice(&code);
        let mut a: Agent<Fabric> = Agent::new(Config::lead3());
        a.set_rate(DSP_CLOCK.0, DSP_CLOCK.1);
        a.core_mut().force_pc(DSP_CODE);
        let r = a.core_mut().regs_mut();
        r.ar[0] = (DSP_SHARED + i as u32) as u16;
        r.ar[3] = (DSP_SHARED + p.reads) as u16;
        r.ac[1] = 1;
        dsps.push(a);
        infos.push(AgentInfo {
            id: AgentId(1 + i as u8),
            master: MasterId(1 + i as u8),
            domain: dsp_clock,
            local: Time(0),
        });
    }
    let mut node = RunAheadNode {
        fab,
        mcu,
        dsps,
        infos,
        decls: SECTIONS[..NODE_SECTIONS + DSP_SECTIONS * n].to_vec(),
        knobs: Knobs::ON,
        stats: RunStats::default(),
    };
    node.sample();
    node
}

impl RunAheadNode {
    /// The node with the switches `k`.
    #[must_use]
    pub fn with_knobs(mut self, k: Knobs) -> RunAheadNode {
        self.knobs = k;
        self
    }

    /// The counts so far, the steps each DSP crossed among them.
    #[must_use]
    pub fn stats(&self) -> RunStats {
        let c = self.mcu.counts();
        RunStats {
            crossed: self.fab.crossed,
            mcu_instructions: c.steps,
            mcu_exceptions: c.undef + c.dabt + c.pabt,
            ..self.stats
        }
    }

    /// The MCU's fold of the DSPs' words (r7), and each DSP's accumulator (AC0): what the programs computed.
    #[must_use]
    pub fn results(&self) -> (u32, Vec<u64>) {
        (
            self.mcu.gpr(7),
            self.dsps.iter().map(|d| d.core().regs().ac[0]).collect(),
        )
    }

    /// How many DSP agents run (their gates open).
    fn dsps_running(&self) -> usize {
        self.dsps.iter().filter(|d| d.gate().is_open()).count()
    }

    /// The agents' inputs from the devices (the node's sampling): the MCU's gate is its clock control's bit, and its
    /// local time on a wake the step it next runs in; each DSP's clock stopped by its sleep. The agents' bookkeeping
    /// follows.
    fn sample(&mut self) {
        let f = &mut *self.fab;
        let gated = f.dev.clk_stopped;
        if self.infos[0].gate().holds(GateReasons::CLOCK_CONTROL) && !gated {
            // woken: it runs from the next step's start (at a step's top the count and the time are equal)
            self.mcu.set_local(Time(f.cx.steps * TPS));
        }
        let now = Time(f.cx.now * TPS);
        for (i, d) in self.dsps.iter_mut().enumerate() {
            let inputs = Inputs {
                hold: false,
                resets: 0,
                clock_stopped: f.dev.asleep[i],
                powered: true,
                lines: IrqInputs::NONE,
                bus_held: false,
            };
            d.sample(&inputs, now);
        }
        self.bookkeeping();
    }

    /// The machine's view of the agents, from their state alone (after a load too).
    fn bookkeeping(&mut self) {
        let f = &*self.fab;
        let m = &mut self.infos[0];
        m.domain.gate = if f.dev.clk_stopped {
            GateReasons::CLOCK_CONTROL
        } else {
            GateReasons::OPEN
        };
        m.local = Time(f.cx.now * TPS);
        for (i, d) in self.dsps.iter().enumerate() {
            let a = &mut self.infos[1 + i];
            a.domain.gate = d.gate();
            a.local = d.local();
        }
    }

    /// DSP `i` to `limit`, its step's end `edge` — run ahead when the limit is later (the cut kept: after a step's
    /// first event the run goes on to that step's end, no further). Its exit; the agents sampled again when it touched.
    fn run_dsp(&mut self, i: usize, edge: Time, limit: Time) -> RunExit {
        let f = &mut *self.fab;
        f.running = 1 + i as u8;
        let ahead = limit > edge;
        if ahead {
            let d = &mut f.dsps[i];
            d.ahead = Some(instance::Ahead {
                events: d.events,
                cut: false,
                spin: false,
            });
        }
        let mut horizon = limit;
        let exit = loop {
            let edge = if ahead { Time((f.cx.now + 1) * TPS) } else { edge };
            let d = &mut f.dsps[i];
            if let Some(a) = d.ahead.as_mut()
                && a.events != d.events
            {
                a.cut = true;
                horizon = edge;
            }
            let e = self.dsps[i].run_ahead(f, horizon, edge);
            match e {
                RunExit::Yield if self.dsps[i].local() < horizon => {}
                RunExit::Yield => break RunExit::Limit,
                e => break e,
            }
        };
        f.dsps[i].ahead = None;
        f.running = 0;
        if f.cx.fx.touched() {
            self.sample();
        } else {
            self.bookkeeping();
        }
        exit
    }

    /// Run-ahead's horizon for a run whose step ends at `b`: the steps after it below `until_step` and before the
    /// timer's next wake (no device phase may fall at a crossed step's end).
    fn horizon(&self, b: Time, until_step: u64) -> Time {
        let f = &*self.fab;
        let bound = until_step.saturating_sub(f.cx.steps);
        let due = f.dev.timer_next.saturating_sub(f.cx.now + 1);
        Time(b.0 + TPS * bound.min(due))
    }

    /// The device phase as the node's time reaches step `now`: the timer, then the agents sampled.
    fn phase(&mut self, now: u64) {
        let f = &mut *self.fab;
        f.cx.now = now;
        if f.dev.timer_next <= now {
            f.dev.timer_next += PERIOD;
            f.dev.timer_wakes += 1;
            f.dev.clk_stopped = false;
        }
        let _ = f.cx.fx.take_touched();
        self.sample();
    }

    /// The DSP-only batch (`ngfxe_emu_core::StepNode::run_plain`, another agent): whole steps with the MCU gated,
    /// every running DSP in each, one crossing a step's end only while it alone runs.
    fn dsp_batch(&mut self, until_step: u64) -> Plain {
        let mut n = 0u64;
        let mut halt = None;
        while self.fab.cx.steps < until_step {
            // item 6: the MCU gated; some DSP running
            if !self.fab.dev.clk_stopped || self.dsps_running() == 0 {
                break;
            }
            // items 6-16 for a gated MCU: the count
            let s0 = self.fab.cx.steps;
            self.fab.cx.steps += 1;
            // item 16b: every running DSP by index, each gate read as the run before left it -- and whether it runs
            // alone read then too: a DSP an earlier one's ring woke in this step runs beside it, and neither crosses
            let mut ran = 0;
            for i in 0..self.dsps.len() {
                if !self.dsps[i].gate().is_open() {
                    continue;
                }
                ran += 1;
                let b = Time((self.fab.cx.now + 1) * TPS);
                let alone = self.dsps_running() == 1;
                let ahead = self.knobs.run_ahead && (alone || self.knobs.both_cross);
                let h = if ahead { self.horizon(b, until_step) } else { b };
                assert!(
                    h == b || self.knobs.both_cross || self.dsps_running() == 1,
                    "a DSP crossing while another runs: the rule broken without the control"
                );
                let exit = self.run_dsp(i, b, h);
                if !matches!(exit, RunExit::Limit | RunExit::Yield | RunExit::Gated) && halt.is_none() {
                    halt = Some((AgentId(1 + i as u8), exit));
                }
            }
            if ran > 1 {
                self.stats.whole_with_two += 1;
            }
            // item 18: now + 1, the device phase when due or touched
            let next = self.fab.cx.now + 1;
            if self.fab.cx.fx.touched() || next >= self.fab.dev.timer_next {
                self.phase(next);
            } else {
                self.fab.cx.now = next;
                self.bookkeeping();
            }
            n += self.fab.cx.steps - s0;
            if halt.is_some() || self.dsps_running() == 0 || !self.fab.dev.clk_stopped {
                break;
            }
        }
        if n != 0 {
            self.stats.batches += 1;
        }
        Plain {
            steps: n,
            tail: false,
            halt,
        }
    }
}

impl Node for RunAheadNode {
    fn agents(&self) -> &[AgentInfo] {
        &self.infos
    }

    fn kind(&self) -> &'static str {
        "run-ahead"
    }

    /// The MCU: its instructions that end by the step's end while its clock runs, then the count; another agent: the
    /// DSP to the step's end (item 16b), sampled again when it touched.
    fn run_agent(&mut self, a: AgentId, limit: Time) -> RunExit {
        if a.0 != 0 {
            let i = usize::from(a.0 - 1);
            return self.run_dsp(i, limit, limit);
        }
        let mut exit = RunExit::Limit;
        if !self.fab.dev.clk_stopped {
            self.stats.mcu_steps += 1;
            self.fab.running = 0;
            exit = RunOn::run(&mut *self.mcu, &mut *self.fab, limit);
            self.fab.mcu_stopped_now = false;
        }
        self.fab.cx.steps += 1;
        if self.fab.cx.fx.touched() {
            self.sample();
        } else {
            self.bookkeeping();
        }
        match exit {
            RunExit::Breakpoint { .. } | RunExit::Watchpoint { .. } | RunExit::Stop => exit,
            _ => RunExit::Limit,
        }
    }

    fn device_phase(&mut self, now: Time) {
        self.phase(now.0 / TPS);
    }

    fn next_due(&self) -> Time {
        let f = &*self.fab;
        if f.cx.fx.touched() {
            Time(f.cx.now * TPS)
        } else {
            Time(f.dev.timer_next * TPS)
        }
    }

    fn sections(&self) -> &[SectionDecl] {
        &self.decls
    }

    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        if index >= self.decls.len() {
            v.fail(ResultCode::ErrInval, "no such section".into());
            return;
        }
        let f = &mut *self.fab;
        match index {
            0 => {
                v.field("steps");
                v.u64(&mut f.cx.steps);
                v.field("now");
                v.u64(&mut f.cx.now);
                f.dev.visit(v);
            }
            1 => v.bytes(f.stores.bytes_mut(f.shared)),
            2 => v.bytes(&mut f.mcu_ram),
            3 => Processor::visit(&mut *self.mcu, v),
            i => {
                let d = (i - NODE_SECTIONS) / DSP_SECTIONS;
                match (i - NODE_SECTIONS) % DSP_SECTIONS {
                    0 => SpaceState {
                        view: &mut f.dsps[d].views[MEM],
                        stores: &mut f.stores,
                    }
                    .visit(v),
                    1 => Processor::visit(self.dsps[d].core_mut(), v),
                    2 => Visit::visit(&mut self.dsps[d], v),
                    3 => f.blocks[d].visit(v),
                    _ => SpaceState {
                        view: &mut f.dsps[d].views[IO],
                        stores: &mut f.stores,
                    }
                    .visit(v),
                }
            }
        }
    }

    fn loaded(&mut self) {
        let _ = self.fab.cx.fx.take_touched();
        for d in &mut self.dsps {
            d.loaded();
        }
        self.bookkeeping();
    }
}

impl StepNode for RunAheadNode {
    fn clock(&self) -> NodeClock {
        NodeClock {
            steps: self.fab.cx.steps,
            now: Time(self.fab.cx.now * TPS),
        }
    }

    fn run_plain(&mut self, a: AgentId, until_step: u64, _: &[u16]) -> Plain {
        if a.0 == 0 || !self.knobs.batch {
            return Plain::default();
        }
        self.dsp_batch(until_step)
    }

    /// The MCU's clock control's bit, a saved register: the predicate the machine's items 5 and 21 ask.
    fn step_agent_runs(&self) -> bool {
        !self.fab.dev.clk_stopped
    }

    fn end_quiet(&mut self, _: bool) {}

    fn may_sleep(&self) -> bool {
        self.fab.dev.clk_stopped && !self.fab.cx.fx.touched()
    }

    fn jump(&mut self, k: u64, _: Jump) {
        self.fab.cx.steps += k;
        self.fab.cx.now += k;
        self.bookkeeping();
    }

    fn powered(&self) -> bool {
        true
    }

    fn power_mode(&self) -> PowerMode {
        PowerMode::On
    }

    fn power_wake(&self) -> PowerWake {
        PowerWake::Never
    }

    fn off_tick(&mut self) -> Option<&'static str> {
        None
    }

    fn power_off(&mut self) -> PowerNote {
        PowerNote::default()
    }

    fn sw_reset(&mut self) -> Option<ResetNote> {
        None
    }

    fn take_stop(&mut self) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    //! **Two instances over their own blocks**: each DSP's bus, the Lead3 subsystem's, reaches its own instance's views
    //! and its own blocks through this node's host, never the other's.

    use super::*;

    const AT: Origin = Origin {
        pc: 0x1000,
        lr: 0,
        mode: 0,
    };

    fn twin() -> RunAheadNode {
        node(Shape::Twin)
    }

    /// The bus of DSP `n` (the selector as the node sets it for a run).
    fn as_dsp(f: &mut Fabric, n: usize) -> &mut Fabric {
        f.running = 1 + n as u8;
        f
    }

    #[test]
    fn each_instance_has_its_own_views_and_master() {
        let mut nd = twin();
        let f = &mut *nd.fab;
        for n in 0..2u8 {
            let d = &f.dsps[usize::from(n)];
            assert_eq!(d.mem().id(), ViewId(1 + 2 * n), "DSP {n}'s memory view");
            assert_eq!(d.io_view().id(), ViewId(2 + 2 * n), "DSP {n}'s I/O view");
            let p = as_dsp(f, usize::from(n)).parts().unwrap();
            assert_eq!(p.master, MasterId(1 + n), "DSP {n}'s master");
        }
        // the sections: each DSP's own
        let names: Vec<String> = nd.sections().iter().map(|s| String::from(&*s.name)).collect();
        for n in [
            "dsp0.space",
            "dsp0.blocks",
            "dsp0.io",
            "dsp1.space",
            "dsp1.blocks",
            "dsp1.io",
        ] {
            assert!(names.iter().any(|m| m == n), "{n} in {names:?}");
        }
    }

    #[test]
    fn each_dsp_reaches_its_own_blocks() {
        let mut nd = twin();
        let f = &mut *nd.fab;
        // the doorbell and the status word: DSP 0's API words
        as_dsp(f, 0).io_write(API_PORT, 0x1234, AT).unwrap();
        as_dsp(f, 0).io_read(API_PORT + 1, AT).unwrap();
        assert_eq!(f.blocks[0].api.n_rings, [0, 1], "DSP 0 rang its own doorbell");
        assert_eq!(f.blocks[0].api.n_sr_rd, [0, 1]);
        assert_eq!(f.blocks[1].api.n_rings, [0, 0], "not DSP 1's");
        // the RHEA page: DSP 1's latch
        as_dsp(f, 1).io_write(PAGE_PORT + 2, 0x00AB, AT).unwrap();
        assert_eq!(f.blocks[1].page.latch(PAGE_PORT + 2), Some(0x00AB));
        assert_ne!(f.blocks[0].page.latch(PAGE_PORT + 2), Some(0x00AB));
        // the trace interface and the memory interface: each DSP's own
        as_dsp(f, 1).io_read(STI_PORT, AT).unwrap();
        assert_eq!((f.blocks[0].sti.n_sti_reads, f.blocks[1].sti.n_sti_reads), (0, 1));
        as_dsp(f, 0).io_write(MMI_PORT + 1, 0x0001, AT).unwrap();
        let mmi = |k: usize| f.blocks[k].mmi.lle.as_deref().map(|l| l.n_wr.iter().sum::<u64>());
        assert_eq!((mmi(0), mmi(1)), (Some(1), Some(0)), "DSP 0's memory interface");
        // each access an event of its own instance, counted in its own I/O view
        assert_eq!((f.dsps[0].events, f.dsps[1].events), (3, 2));
        assert_eq!(f.dsps[0].io_view().counters().n_writes, 2);
        assert_eq!(f.dsps[1].io_view().counters().n_reads, 1);
        // a port nothing decodes: DSP 1's fault, in DSP 1's view
        assert_eq!(as_dsp(f, 1).io_read(0x7000, AT), Err(BusFault::Unmapped));
        assert_eq!(f.dsps[1].io_view().counters().n_unmapped, 1);
        assert_eq!(f.dsps[0].io_view().counters().n_unmapped, 0);
    }

    #[test]
    fn each_dsp_s_api_ram_is_its_own_and_the_mcu_s() {
        let mut nd = twin();
        let f = &mut *nd.fab;
        as_dsp(f, 1).write(DSP_API + 3, 0xBEEF, AT).unwrap();
        f.running = 0;
        assert_eq!(
            f.mcu_get(MCU_API + 0x1000 + 6, 2),
            Some(0xBEEF),
            "the MCU's window onto DSP 1's API RAM"
        );
        assert_eq!(f.mcu_get(MCU_API + 6, 2), Some(0), "DSP 0's API RAM untouched");
        // the MCU's write reaches the DSP's word
        assert!(f.mcu_put(MCU_API + 8, 2, 0x5A5A));
        assert_eq!(as_dsp(f, 0).read(DSP_API + 4, AT), Ok(0x5A5A));
        assert_eq!(as_dsp(f, 1).read(DSP_API + 4, AT), Ok(0), "not DSP 1's");
        // a write to a store another master reaches: an event of DSP 1's alone
        assert_eq!((f.dsps[0].events, f.dsps[1].events), (0, 1));
    }

    #[test]
    fn the_banks_a_dsp_holds_are_its_own_dsp_interface_s() {
        let mut nd = twin();
        let f = &mut *nd.fab;
        // the dual-port store: both DSPs' at once
        for n in 0..2 {
            assert!(as_dsp(f, n).parts_ref().unwrap().side.dsp_owns(DUAL));
        }
        // the MCU gives bank 2 to DSP 1 through DSP 1's DSP interface
        f.running = 0;
        assert!(f.mcu_put(MCU_DSPMIF + 0x100 + dspmif::CTRL2, 2, 1 << 2));
        assert!(as_dsp(f, 1).parts_ref().unwrap().side.dsp_owns(2), "DSP 1 holds bank 2");
        assert!(!as_dsp(f, 0).parts_ref().unwrap().side.dsp_owns(2), "DSP 0 does not");
    }

    #[test]
    fn two_instances_run_on_one_fabric() {
        // the twin shape a while on its own (the node's batch and its general step, without the machine's loop): each
        // DSP's instance counted its own accesses, the dual-port store holding both DSPs' words
        let mut nd = twin();
        for _ in 0..40_000 {
            if nd.step_agent_runs() {
                nd.run_agent(AgentId(0), Time((nd.fab.cx.now + 1) * TPS));
            }
            for a in 1..3u8 {
                if nd.infos[usize::from(a)].domain.gate.is_open() {
                    nd.run_agent(AgentId(a), Time((nd.fab.cx.now + 1) * TPS));
                }
            }
            let next = nd.fab.cx.now + 1;
            nd.device_phase(Time(next * TPS));
        }
        let f = &*nd.fab;
        for n in 0..2 {
            let d = &f.dsps[n];
            assert!(d.mem().counters().n_writes > 0, "DSP {n} wrote through its own view");
            assert!(
                d.io_view().counters().n_writes > 0,
                "DSP {n} rang and slept through its own I/O view"
            );
            assert!(d.events > 0, "DSP {n}'s events");
        }
        let words = (f.half(f.shared, 0).unwrap(), f.half(f.shared, 1).unwrap());
        assert!(
            words.0 != 0 && words.1 != 0,
            "both DSPs' words in the dual-port store: {words:?}"
        );
        assert!(
            f.dev.rings.iter().all(|&r| r > 0),
            "every agent woken: {:?}",
            f.dev.rings
        );
    }
}
