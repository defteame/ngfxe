// SPDX-License-Identifier: MPL-2.0

//! The machine-level event-order test: the step in executable form. A synthetic node that carries the step clock
//! ([`StepNode`]) logs every call the machine makes, with its step count and time at the call, and a runner logs every
//! cadence. Each test scripts a sequence and asserts the step's order item by item, or that a fast variant (the plain
//! batch, the sleep skip, the DSP-only batch) reaches the general step's state, with negative controls. The synthetic
//! trial holds the UPP node to the same contract.
//!
//! The recording node has the HLE node's shape: an MCU agent whose program acts at scripted steps (a device access, a
//! clock stop, a software reset, a switch-off, a watchdog starvation, a model stop, a busy period, a printed line); a
//! periodic timer whose due function sits behind a quiet window; a power supervisor with an RTC alarm and a power-up
//! sequence; snapshot events. It may carry a second agent: a synthetic DSP, held until the MCU's program releases it,
//! on its own clock (20 master ticks an instruction, 4.5 a step, so its boundaries fall inside steps). The DSP's
//! program writes a shared store (`dev_touched`), raises the MCU's line, prints, idles until the timer wakes it, and
//! stops at a breakpoint or with a model's stop.
//!
//! Layout: types and harness here; the node in `event_order/node.rs`; the tests in `order`, `variants` and
//! `second_agent` (named `order::<name>` and so on).

#[path = "event_order/node.rs"]
mod node;
#[path = "event_order/order.rs"]
mod order;
#[path = "event_order/second_agent.rs"]
mod second_agent;
#[path = "event_order/variants.rs"]
mod variants;

use variants::{SCN_HZ, to_end, whole_rewind_after};

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_core::{
    AgentId, AgentInfo, ClockDomain, Diag, DiagEvent, GateReasons, Input, Jump, MasterId, Node, NodeClock, NodeId,
    Plain, PowerMode, PowerNote, PowerWake, ResetNote, RunExit, SectionDecl, StepNode, Stream, Time, TimeBase, Visitor,
};
use ngfxe_emu_machine::{
    Audit, Cadence, Cadences, Fire, Flow, InputEvent, InputFrom, Machine, MachineConfig, MachineEvent, OffThen,
    RunStop, Runner, Sampling, StepClock,
};
use ngfxe_emu_state::d4sn::{self, SnapId};

/// Master ticks per step on the test board.
const TPS: u64 = 90;
/// A small machine clock: the host links every 2 steps, the sound every 20, the frame cadence every 33.
const HZ: u64 = 2_000;
/// The test board's time base: 2,000 steps a second of 90 master ticks.
const TIME: TimeBase = TimeBase::new(TPS * HZ, HZ).expect("whole ticks a step");
/// The power-up sequence's length, in steps.
const PURX: u64 = 5;
/// Key codes the runner knows: the power key, a keypad key.
const KEY_POWER: u16 = 1;
const KEY_PAD: u16 = 2;
/// The node's snapshot events.
const EV_BUSY: u16 = 0;
const EV_OFF: u16 = 1;

// --- what is recorded ---------------------------------------------------------------------------------------------

/// A call the machine made into the node, or a cadence it fired through the runner.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Call {
    /// Items 6–16 (`run_agent`).
    RunAgent,
    /// Item 16b: the second agent's run to the step's boundary (`run_agent` of agent 1).
    RunDsp,
    /// A runner cadence: item 17, or an off-branch iteration.
    Fire(Cadence, bool),
    /// The quiet window ended (`lines_stale`).
    EndQuiet(bool),
    /// Item 18.
    DevicePhase,
    /// Item 18 under audit, forced.
    Forced,
    /// Item 5: a plain batch of `n` steps.
    Plain(u64, bool),
    /// The sleeping loop's DSP-only batch: `n` gated steps with the second agent running.
    DspBatch(u64, bool),
    /// Item 20d.
    TailObserve,
    /// Item 20b.
    PowerOff,
    /// Item 20c.
    SwReset,
    /// Item 20e.
    Stop,
    /// Items 4 and 21.
    Jump(u64, Jump),
    /// Item 4's model work.
    OffTick,
    /// A load re-derived the node.
    Loaded,
}

/// One call, with the node's step count and time (in its ticks) as the call began.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct Entry {
    steps: u64,
    now: u64,
    call: Call,
}

fn e(steps: u64, now: u64, call: Call) -> Entry {
    Entry { steps, now, call }
}

// --- the recording node -------------------------------------------------------------------------------------------

/// What the program does at the instruction of the step whose count is the key.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Act {
    /// A device access: the quiet window ends at this step's device phase.
    Touch,
    /// The MCU clock stops (a clock-control write: an access).
    Gate,
    /// A software reset is latched (taken at the tail).
    Reset,
    /// The supervisor is told to switch off (retired at this step's device phase), arming an RTC alarm at a tick.
    SwitchOff(Option<u64>),
    /// The watchdog starves (counted at the device phase).
    Starve,
    /// A model's stop.
    Stop,
    /// Event `busy` holds for this many steps.
    Busy(u64),
    /// A line printed from inside the access.
    Print,
    /// The second agent released (a device write; its time starts at the step's).
    Release,
    /// The second agent held again.
    Hold,
}

/// What the second agent's program does at the instruction whose index is the key.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum DspAct {
    /// A write to a store the MCU shares: the context's touched flag.
    Touch,
    /// It raises the MCU's line (through a device: touched too).
    Raise,
    /// A line printed.
    Print,
    /// `IDLE`: its gate closes until the timer's next edge wakes it.
    Idle,
    /// A breakpoint before this instruction (reported once; the next run executes it).
    Break,
    /// A model's stop before this instruction: every run stops until the node clears it.
    Stop,
}

/// The second agent: a DSP beside the MCU, on its own clock (its section `dsp`).
#[derive(Clone)]
struct Dsp {
    // --- state ---
    /// Its local time in master ticks, kept across steps.
    local: u64,
    /// Instructions retired.
    retired: u64,
    /// Why it is stopped (`GateReasons`): held until the MCU releases it, idle until the timer.
    gate: u16,
    /// A breakpoint was reported at `retired`: the next run executes that instruction.
    bp_resume: bool,
    /// A model's stop is latched.
    stopped: bool,
    // --- wiring ---
    /// Master ticks an instruction.
    period: u64,
    script: Vec<(u64, DspAct)>,
}

/// The second agent's clock: 20 master ticks an instruction (117 MHz at 2.34 GHz), 4.5 instructions a step.
const DSP_PERIOD: u64 = 20;

const MODE_ON: u8 = 0;
const MODE_OFF: u8 = 1;
const MODE_UP: u8 = 2;

#[derive(Clone)]
struct Rec {
    // --- ctx: the step count and the node's time (its ticks) ---
    steps: u64,
    now: u64,
    // --- dev: the timer, the line, the busy event ---
    timer_next: u64,
    fired: u32,
    irq: bool,
    busy_until: u64,
    // --- power: the supervisor ---
    on: bool,
    mode: u8,
    purx_at: u64,
    alarm: u64,
    off_pending: bool,
    starve_pending: bool,
    starved: u64,
    reset: bool,
    stop: bool,
    n_off: u32,
    n_on: u32,
    // --- cpu ---
    pc: u64,
    gated: bool,
    // --- the node's part of `runner` ---
    n_irq: u64,
    folds: Vec<(u64, u64)>,
    // --- caches: not state ---
    quiet_until: u64,
    touched: bool,
    lines_fresh: bool,
    // --- wiring ---
    period: u64,
    script: Vec<(u64, Act)>,
    fold_at: Vec<u64>,
    plain_ok: bool,
    sleep_ok: bool,
    /// Steps by which `next_due` lies (the negative control: a due function that hides a timed behaviour).
    lie: u64,
    refuse_loads: bool,
    // --- the second agent, when fitted, and its controls ---
    dsp: Option<Dsp>,
    /// The control of a sleeping loop without item 16b: agent 1's run does nothing while the MCU is gated.
    lie_dsp_stands_while_gated: bool,
    /// The control of a plain batch that releases agent 1 without running its item 16b.
    lie_batch_skips_16b: bool,
    /// The instructions the MCU ran since they were last counted into `pc`, for a node that keeps them aside.
    aside: Option<u64>,
    /// The node runs the DSP-only batch (`run_plain` for agent 1); off, it declines.
    dsp_batch_ok: bool,
    /// Agent 1's runs with the MCU gated (not state: what the tests read).
    dsp_runs_mcu_gated: u64,
    /// Device phases whose models ticked (not state).
    ticks: u64,
    infos: [AgentInfo; 2],
    log: Vec<Entry>,
    diags: Vec<DiagEvent>,
}

const SECTIONS: [SectionDecl; 4] = [
    ngfxe_emu_core::section!("ctx", 2),
    ngfxe_emu_core::section!("dev", 1),
    ngfxe_emu_core::section!("power", 2),
    ngfxe_emu_core::section!("cpu", 4),
];

/// The sections with the second agent fitted: its own after the MCU's.
const SECTIONS_DSP: [SectionDecl; 5] = [
    SECTIONS[0],
    SECTIONS[1],
    SECTIONS[2],
    SECTIONS[3],
    ngfxe_emu_core::section!("dsp", 1),
];

/// [`rec`] with a DSP held until the MCU releases it, running `dsp_script` at [`DSP_PERIOD`].
fn rec2(period: u64, script: &[(u64, Act)], dsp_script: &[(u64, DspAct)]) -> Rec {
    let mut r = rec(period, script);
    r.dsp = Some(Dsp {
        local: 0,
        retired: 0,
        gate: GateReasons::HOLD.0,
        bp_resume: false,
        stopped: false,
        period: DSP_PERIOD,
        script: dsp_script.to_vec(),
    });
    r.sync();
    r
}

fn rec(period: u64, script: &[(u64, Act)]) -> Rec {
    let domain = TIME.step_domain();
    let dsp_domain = ClockDomain::new(DSP_PERIOD, 1).unwrap();
    let mut r = Rec {
        steps: 0,
        now: 0,
        timer_next: period,
        fired: 0,
        irq: false,
        busy_until: 0,
        on: true,
        mode: MODE_ON,
        purx_at: 0,
        alarm: u64::MAX,
        off_pending: false,
        starve_pending: false,
        starved: 0,
        reset: false,
        stop: false,
        n_off: 0,
        n_on: 0,
        pc: 0,
        gated: false,
        n_irq: 0,
        folds: Vec::new(),
        quiet_until: 0,
        touched: false,
        lines_fresh: false,
        period,
        script: script.to_vec(),
        fold_at: Vec::new(),
        plain_ok: false,
        sleep_ok: false,
        lie: 0,
        refuse_loads: false,
        dsp: None,
        lie_dsp_stands_while_gated: false,
        lie_batch_skips_16b: false,
        aside: None,
        dsp_batch_ok: false,
        dsp_runs_mcu_gated: 0,
        ticks: 0,
        infos: [
            AgentInfo {
                id: AgentId(0),
                master: MasterId::MCU,
                domain,
                local: Time::ZERO,
            },
            AgentInfo {
                id: AgentId(1),
                master: MasterId(2),
                domain: dsp_domain,
                local: Time::ZERO,
            },
        ],
        log: Vec::new(),
        diags: Vec::new(),
    };
    r.sync();
    r
}

// --- the recording runner ----------------------------------------------------------------------------------------

/// The session's side: logs every cadence (in the node's log and in `seen`), presses the keys, and can end the run at a
/// cadence.
#[derive(Default)]
struct RecRunner {
    scenario: bool,
    end_at: Option<(Cadence, u64)>,
    seen: Vec<String>,
    fires: Vec<(Cadence, u64, u64, bool)>,
    rewinds: Vec<(String, u64)>,
    events: Vec<String>,
}

/// A scripted press of key `id` at step `at` on node 0.
fn press(at: u64, id: u16, wake: Option<&'static str>) -> InputEvent {
    InputEvent {
        at,
        node: NodeId(0),
        input: Input::Key { id, down: true },
        wake,
        from: InputFrom::Script,
    }
}

impl Runner<Rec> for RecRunner {
    fn fire(&mut self, nodes: &mut [Rec], f: &mut Fire<'_>) -> Flow {
        let node = &mut nodes[0];
        node.log.push(e(f.steps, f.tick, Call::Fire(f.cadence, f.off)));
        self.fires.push((f.cadence, f.steps, f.tick, f.off));
        self.seen.push(format!("fire {:?} {}", f.cadence, f.steps));
        if f.cadence == Cadence::Keys {
            for k in f.inputs {
                node.press(k);
            }
        }
        if f.cadence == Cadence::Screenshot {
            *f.shot_gen += 1;
        }
        if self.end_at == Some((f.cadence, f.steps)) {
            return Flow::End;
        }
        Flow::Go
    }
    fn scenario_running(&self) -> bool {
        self.scenario
    }
    fn rewind_failure(&mut self, what: &str, step: u64) {
        self.rewinds.push((what.into(), step));
    }
    fn diag(&mut self, _: NodeId, d: &DiagEvent) {
        self.seen.push(format!("diag {d}"));
    }
    fn event(&mut self, ev: &MachineEvent<'_>) {
        self.events.push(format!("{ev:?}"));
        self.seen.push(format!("event {ev:?}"));
    }
}

// --- the harness --------------------------------------------------------------------------------------------------

type M = Machine<Rec>;

fn clock() -> StepClock {
    StepClock::of(TIME)
}

fn machine(node: Rec, cadences: Cadences) -> M {
    machine_at(node, cadences, HZ)
}

fn machine_at(node: Rec, cadences: Cadences, hz: u64) -> M {
    Machine::stepped(
        node,
        MachineConfig {
            cadences,
            step: Some(StepClock {
                ticks_per_step: TPS,
                hz,
            }),
            ..MachineConfig::stepped(TIME)
        },
    )
    .unwrap()
}

/// Runs to `until` through every stop: saves at a point, re-arms a rewind 10 steps on.
fn run_through(m: &mut M, r: &mut RecRunner, until: u64) -> Vec<(RunStop, u64)> {
    let mut stops = Vec::new();
    loop {
        let s = m.run(r, until);
        stops.push((s.clone(), m.steps()));
        match s {
            RunStop::Point(_) => {
                let _ = m.save().unwrap();
            }
            RunStop::Rewind => {
                let next = m.steps() + 10;
                m.set_rewind_due(Some(next));
            }
            _ => return stops,
        }
    }
}

/// The log's entries of the general steps `from..=to`: from the step agent's run at step `from`'s top up to its run at
/// the first top past `to`. The cut is at the runs because only a step's top has one; a step's other entries carry the
/// new count.
fn window(log: &[Entry], from: u64, to: u64) -> Vec<Entry> {
    let top = |x: &Entry, n: u64| x.call == Call::RunAgent && x.steps == n;
    let Some(start) = log.iter().position(|x| top(x, from)) else {
        return Vec::new();
    };
    let end = log[start..]
        .iter()
        .position(|x| x.call == Call::RunAgent && x.steps > to)
        .map_or(log.len(), |i| start + i);
    log[start..end].to_vec()
}

/// Compares a window of the log with what the step's order says, naming the first difference.
fn check(log: &[Entry], from: u64, to: u64, want: &[Entry]) -> Result<(), String> {
    let got = window(log, from, to);
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        if g != w {
            return Err(format!(
                "entry {i}: got {g:?}, the step's order says {w:?}\n got: {got:#?}"
            ));
        }
    }
    if got.len() != want.len() {
        return Err(format!(
            "{} entries, the step's order says {}\n got: {got:#?}",
            got.len(),
            want.len()
        ));
    }
    Ok(())
}

/// One general step with nothing else happening: items 6–16, 18, 20d.
fn quiet_step(n: u64) -> [Entry; 3] {
    [
        e(n, n, Call::RunAgent),
        e(n + 1, n, Call::DevicePhase),
        e(n + 1, n + 1, Call::TailObserve),
    ]
}
