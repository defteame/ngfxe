// SPDX-License-Identifier: MPL-2.0

//! A joined machine of two toy nodes (`Machine::joined`): a step node and a node beside it, a link each way. What
//! crosses arrives at its exact time; the run does not depend on how it is sliced or where it is saved and loaded; the
//! other node is at the step node's time at every cadence and stop; a node's halt and a link's refusal stop the run;
//! and two nodes with nothing to do hand off seldom.
//!
//! The step node (`Cmt`) sends a character at the tops of scripted steps and answers each character it is given a few
//! steps later, its data plus 1; between those it may sleep, its agent gated, so the machine skips its steps. The node
//! beside it (`Ape`) answers each character after a fixed delay, its data plus 0x100, and sends on its own timer, gated
//! in between. Each answers only data below [`LAST`], so every exchange ends. Both log what they are given with their
//! time, and the logs are state, so equal saves mean equal runs.

use ngfxe_emu_core::visit::{Bound, visit_list};
use ngfxe_emu_core::{
    AgentId, AgentInfo, GateReasons, Jump, LinkFault, LinkItem, Links, MasterId, Node, NodeClock, NodeId, NodeRun,
    PortId, PowerMode, PowerNote, PowerWake, ResetNote, RunExit, SectionDecl, StepNode, Time, TimeBase, Visitor,
};
use ngfxe_emu_machine::{
    Cadences, Fire, Flow, Layout, Machine, MachineConfig, MachineEvent, RunStop, Runner, SectionOwner,
};
use ngfxe_emu_state::d4sn::D4snVersion;

/// Master ticks a step: the UPP boards' 26 MHz step on their 2.34 GHz master.
const TPS: u64 = 90;
/// A small step clock, so cadences come often: the sound's 10 ms every 260 steps.
const HZ: u64 = 26_000;
const TIME: TimeBase = TimeBase::new(TPS * HZ, HZ).expect("whole ticks a step");
/// Each way's latency, in master ticks (11.1 steps), and a character's own time on the line.
const LATENCY: u64 = 1_000;
const CHAR: u32 = 1_000;
/// The port both toys send and receive on.
const PORT: PortId = PortId(0);
/// Neither toy answers a character's data at or above this.
const LAST: u16 = 0x400;

static SECTIONS: [SectionDecl; 1] = [ngfxe_emu_core::section!("toy", 1)];

/// What a toy was given: its time then, the port, the item.
type Log = Vec<(Time, PortId, LinkItem)>;
/// The link's section, and a second link's that a snapshot may lack.
static LINK_SECTIONS: [SectionDecl; 2] = [
    ngfxe_emu_core::section!("link.pair", 1),
    ngfxe_emu_core::section!("link.later", 1).or_absent(),
];

// --- the link -----------------------------------------------------------------------------------------------------

/// One link each way between node 0 and node 1, each item arriving at the port it left, a character after its own
/// time on the line (at least the latency), anything else after the latency.
#[derive(Clone, Debug)]
struct Pair {
    /// Per receiving node: (due, sent, port, item), by due time.
    flight: [Vec<(u64, u64, PortId, LinkItem)>; 2],
    /// Whether a second link was joined since: it carries nothing and has a section.
    later: bool,
}

impl Links for Pair {
    fn count(&self) -> usize {
        1 + usize::from(self.later)
    }

    fn lookahead(&self, from: NodeId, to: NodeId) -> Time {
        if from != to && from.0 < 2 && to.0 < 2 {
            Time(LATENCY)
        } else {
            Time::NEVER
        }
    }

    fn send(&mut self, from: NodeId, port: PortId, at: Time, item: LinkItem) -> Result<(), LinkFault> {
        let line = match item {
            LinkItem::Char { ticks, .. } if u64::from(ticks) < LATENCY => {
                return Err(LinkFault {
                    why: format!(
                        "pair: a character of {ticks} master ticks, sent at master tick {}; the link is declared for \
                         characters of at least {LATENCY}",
                        at.0
                    ),
                });
            }
            LinkItem::Char { ticks, .. } => u64::from(ticks),
            _ => LATENCY,
        };
        let q = &mut self.flight[usize::from(1 - from.0)];
        let due = at.0 + line;
        let i = q.partition_point(|e| e.0 <= due);
        q.insert(i, (due, at.0, port, item));
        Ok(())
    }

    fn next_due(&self, to: NodeId) -> Time {
        self.flight[usize::from(to.0)]
            .first()
            .map_or(Time::NEVER, |e| Time(e.0))
    }

    fn take_due(&mut self, to: NodeId, now: Time, out: &mut Vec<(PortId, LinkItem)>) {
        let q = &mut self.flight[usize::from(to.0)];
        let n = q.partition_point(|e| e.0 <= now.0);
        out.extend(q.drain(..n).map(|e| (e.2, e.3)));
    }

    fn sections(&self) -> &[SectionDecl] {
        &LINK_SECTIONS[..self.count()]
    }

    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        if index == 1 {
            v.u8(&mut 0);
            return;
        }
        for q in &mut self.flight {
            visit_list(
                v,
                q,
                64,
                "flight",
                Bound::Count("items in flight"),
                || (0, 0, PORT, LinkItem::Level(false)),
                |e, v| {
                    v.u64(&mut e.0);
                    v.u64(&mut e.1);
                    v.u8(&mut e.2.0);
                    visit_item(&mut e.3, v);
                },
            );
        }
    }
}

fn visit_item(it: &mut LinkItem, v: &mut dyn Visitor) {
    let (mut kind, mut a, mut b, mut c) = match *it {
        LinkItem::Char { data, ticks, flags } => (0u8, u32::from(data), ticks, flags),
        LinkItem::CharTime(t) => (1, t, 0, 0),
        LinkItem::Level(l) => (2, u32::from(l), 0, 0),
        LinkItem::Word(w) => (3, w, 0, 0),
    };
    v.u8(&mut kind);
    v.u32(&mut a);
    v.u32(&mut b);
    v.u8(&mut c);
    if v.loading() {
        *it = match kind {
            0 => LinkItem::Char {
                data: a as u16,
                ticks: b,
                flags: c,
            },
            1 => LinkItem::CharTime(a),
            2 => LinkItem::Level(a != 0),
            _ => LinkItem::Word(a),
        };
    }
}

fn visit_log(log: &mut Log, v: &mut dyn Visitor) {
    visit_list(
        v,
        log,
        4096,
        "log",
        Bound::Count("items given"),
        || (Time::ZERO, PORT, LinkItem::Level(false)),
        |e, v| {
            v.u64(&mut e.0.0);
            v.u8(&mut e.1.0);
            visit_item(&mut e.2, v);
        },
    );
}

fn visit_sends(sends: &mut Vec<(PortId, LinkItem)>, v: &mut dyn Visitor) {
    visit_list(
        v,
        sends,
        64,
        "sends",
        Bound::Count("items to send"),
        || (PORT, LinkItem::Level(false)),
        |e, v| {
            v.u8(&mut e.0.0);
            visit_item(&mut e.1, v);
        },
    );
}

fn visit_due(due: &mut Vec<(u64, u16)>, v: &mut dyn Visitor) {
    visit_list(
        v,
        due,
        4096,
        "answers",
        Bound::Count("answers due"),
        || (0, 0),
        |e, v| {
            v.u64(&mut e.0);
            v.u16(&mut e.1);
        },
    );
}

// --- the step node ------------------------------------------------------------------------------------------------

/// The step node: one agent, one action a step at most, a character sent at a top leaving at the next.
#[derive(Clone, Debug)]
struct Cmt {
    steps: u64,
    /// Its time, in steps.
    now: u64,
    gated: bool,
    /// Whether its agent sleeps between actions.
    sleeps: bool,
    /// Something reached it since the device phase (the quiet window); not state.
    touched: bool,
    /// The steps at whose tops it sends, and the next of them (state).
    plan: Vec<u64>,
    next: usize,
    /// Steps after an arrival it answers, and the answers due: (the step at whose top it sends, the data).
    answer: u64,
    answers: Vec<(u64, u16)>,
    /// Its characters' time on the line.
    char_ticks: u32,
    /// Whether it raises a level at once on each character it is given, as a receiver's flow-control line moves; not
    /// state.
    ack: bool,
    /// The step at whose top its program switches it off, and the step its alarm switches it on at (`u64::MAX`: it has
    /// none); not state.
    off: Option<(u64, u64)>,
    /// Whether it has power.
    on: bool,
    /// Its program asked to be switched off, or it is.
    off_asked: bool,
    /// The characters that reached it while it was off, lost.
    lost: u64,
    got: Log,
    sends: Vec<(PortId, LinkItem)>,
    info: [AgentInfo; 1],
}

impl Cmt {
    fn new(plan: &[u64], answer: u64, sleeps: bool) -> Cmt {
        let mut c = Cmt {
            steps: 0,
            now: 0,
            gated: false,
            sleeps,
            touched: false,
            plan: plan.to_vec(),
            next: 0,
            answer,
            answers: Vec::new(),
            char_ticks: CHAR,
            ack: false,
            off: None,
            on: true,
            off_asked: false,
            lost: 0,
            got: Vec::new(),
            sends: Vec::new(),
            info: [AgentInfo {
                id: AgentId(0),
                master: MasterId::MCU,
                domain: TIME.step_domain(),
                local: Time::ZERO,
            }],
        };
        c.gated = sleeps && c.next_action() != 0;
        c.sync();
        c
    }

    /// The step at whose top it next acts.
    fn next_action(&self) -> u64 {
        let planned = self.plan.get(self.next).copied().unwrap_or(u64::MAX);
        let off = self.off.filter(|o| self.steps <= o.0).map_or(u64::MAX, |o| o.0);
        self.answers.iter().map(|a| a.0).fold(planned.min(off), u64::min)
    }

    fn sync(&mut self) {
        self.info[0].local = Time(self.steps * TPS);
        self.info[0].domain.gate = if self.gated {
            GateReasons::CLOCK_CONTROL
        } else {
            GateReasons::OPEN
        };
    }

    /// Items 6-16 at the top of step `self.steps`.
    fn step(&mut self) {
        let top = self.steps;
        if !self.gated {
            self.off_asked = self.off.is_some_and(|o| o.0 == top);
            while self.plan.get(self.next).is_some_and(|&p| p <= top) {
                self.sends
                    .push((PORT, LinkItem::char(0x40 + self.next as u16, self.char_ticks)));
                self.next += 1;
            }
            let mut k = 0;
            while k < self.answers.len() {
                if self.answers[k].0 <= top {
                    let (_, d) = self.answers.remove(k);
                    self.sends.push((PORT, LinkItem::char(d, self.char_ticks)));
                } else {
                    k += 1;
                }
            }
        }
        self.steps += 1;
        if self.sleeps {
            self.gated = self.next_action() > self.steps;
        }
        self.sync();
    }
}

// --- the node beside it -------------------------------------------------------------------------------------------

/// The node beside the step node: gated but at the times it acts, one send a return.
#[derive(Clone, Debug)]
struct Ape {
    now: u64,
    /// Its timer: a character every `period` master ticks (0: none), the next at `tick`.
    period: u64,
    tick: u64,
    ticks_sent: u16,
    /// Master ticks after an arrival it answers, and the answers due: (time, data).
    delay: u64,
    answers: Vec<(u64, u16)>,
    got: Log,
    sends: Vec<(PortId, LinkItem)>,
    /// A breakpoint: it stops once when its time reaches this; not state.
    stop_at: u64,
    /// The stop there is a stop in these words instead; not state.
    stop_why: Option<String>,
    /// Whether it raises a level at once on each character it is given, as a receiver's flow-control line moves; not
    /// state.
    ack: bool,
    info: [AgentInfo; 1],
}

impl Ape {
    fn new(period: u64, delay: u64) -> Ape {
        let mut a = Ape {
            now: 0,
            period,
            tick: if period == 0 { u64::MAX } else { period },
            ticks_sent: 0,
            delay,
            answers: Vec::new(),
            got: Vec::new(),
            sends: Vec::new(),
            stop_at: u64::MAX,
            stop_why: None,
            ack: false,
            info: [AgentInfo {
                id: AgentId(0),
                master: MasterId(1),
                domain: TIME.step_domain(),
                local: Time::ZERO,
            }],
        };
        a.sync();
        a
    }

    fn next_event(&self) -> u64 {
        self.answers.iter().map(|a| a.0).fold(self.tick, u64::min)
    }

    fn sync(&mut self) {
        self.info[0].local = Time(self.now);
        self.info[0].domain.gate = if self.next_event() <= self.now {
            GateReasons::OPEN
        } else {
            GateReasons::CLOCK_CONTROL
        };
    }

    /// One action due now, as a send.
    fn act(&mut self) -> Option<LinkItem> {
        if let Some(k) = self.answers.iter().position(|a| a.0 <= self.now) {
            let (_, d) = self.answers.remove(k);
            return Some(LinkItem::char(d, CHAR));
        }
        if self.tick <= self.now {
            self.tick += self.period;
            self.ticks_sent += 1;
            return Some(LinkItem::char(0x200 + self.ticks_sent, CHAR));
        }
        None
    }

    fn run_to(&mut self, h: u64) -> RunExit {
        loop {
            if self.now >= self.stop_at {
                self.stop_at = u64::MAX;
                if self.stop_why.is_some() {
                    return RunExit::Stop;
                }
                return RunExit::Breakpoint { pc: self.now };
            }
            if let Some(item) = self.act() {
                self.sends.push((PORT, item));
                self.sync();
                return RunExit::Yield;
            }
            let e = self.next_event().min(self.stop_at);
            if e < h {
                self.now = e;
            } else {
                self.now = h;
                self.sync();
                return RunExit::Limit;
            }
        }
    }
}

// --- the machine's node type --------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Toy {
    Cmt(Cmt),
    Ape(Ape),
}

impl Toy {
    fn cmt(&self) -> &Cmt {
        match self {
            Toy::Cmt(c) => c,
            Toy::Ape(_) => unreachable!("node 0 is the step node"),
        }
    }

    fn cmt_mut(&mut self) -> &mut Cmt {
        match self {
            Toy::Cmt(c) => c,
            Toy::Ape(_) => unreachable!("node 0 is the step node"),
        }
    }

    fn ape(&self) -> &Ape {
        match self {
            Toy::Ape(a) => a,
            Toy::Cmt(_) => unreachable!("node 1 runs beside the step node"),
        }
    }

    fn ape_mut(&mut self) -> &mut Ape {
        match self {
            Toy::Ape(a) => a,
            Toy::Cmt(_) => unreachable!("node 1 runs beside the step node"),
        }
    }
}

impl Node for Toy {
    fn agents(&self) -> &[AgentInfo] {
        match self {
            Toy::Cmt(c) => &c.info,
            Toy::Ape(a) => &a.info,
        }
    }

    fn run_agent(&mut self, _a: AgentId, limit: Time) -> RunExit {
        match self {
            Toy::Cmt(c) => {
                c.step();
                RunExit::Limit
            }
            Toy::Ape(a) => a.run_to(limit.0),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Toy::Cmt(_) => "toy-cmt",
            Toy::Ape(_) => "toy-ape",
        }
    }

    fn device_phase(&mut self, now: Time) {
        if let Toy::Cmt(c) = self {
            c.now = now.0 / TPS;
            c.touched = false;
            if c.sleeps && c.gated && c.next_action() <= c.now {
                c.gated = false;
            }
            c.sync();
        }
    }

    fn next_due(&self) -> Time {
        match self {
            Toy::Cmt(c) if c.touched => Time(c.now * TPS),
            Toy::Cmt(c) if c.gated => match c.next_action() {
                u64::MAX => Time::NEVER,
                a => Time(a * TPS),
            },
            Toy::Cmt(_) => Time::NEVER,
            Toy::Ape(a) => match a.next_event() {
                u64::MAX => Time::NEVER,
                e => Time(e),
            },
        }
    }

    fn sections(&self) -> &[SectionDecl] {
        &SECTIONS
    }

    fn visit_section(&mut self, _index: usize, v: &mut dyn Visitor) {
        match self {
            Toy::Cmt(c) => {
                v.u64(&mut c.steps);
                v.u64(&mut c.now);
                v.bool(&mut c.gated);
                let mut next = c.next as u64;
                v.u64(&mut next);
                c.next = next as usize;
                v.bool(&mut c.on);
                v.bool(&mut c.off_asked);
                v.u64(&mut c.lost);
                visit_due(&mut c.answers, v);
                visit_log(&mut c.got, v);
                visit_sends(&mut c.sends, v);
            }
            Toy::Ape(a) => {
                v.u64(&mut a.now);
                v.u64(&mut a.tick);
                v.u16(&mut a.ticks_sent);
                visit_due(&mut a.answers, v);
                visit_log(&mut a.got, v);
                visit_sends(&mut a.sends, v);
            }
        }
    }

    fn loaded(&mut self) {
        match self {
            Toy::Cmt(c) => {
                c.touched = false;
                c.sync();
            }
            Toy::Ape(a) => a.sync(),
        }
    }

    fn take_sends(&mut self, out: &mut Vec<(PortId, LinkItem)>) {
        match self {
            Toy::Cmt(c) => out.append(&mut c.sends),
            Toy::Ape(a) => out.append(&mut a.sends),
        }
    }

    fn deliver(&mut self, port: PortId, item: LinkItem) {
        match self {
            Toy::Cmt(c) if !c.on => c.lost += 1,
            Toy::Cmt(c) => {
                c.got.push((Time(c.now * TPS), port, item));
                if let LinkItem::Char { data, .. } = item {
                    if c.ack {
                        c.sends.push((PORT, LinkItem::Level(true)));
                    }
                    if data < LAST {
                        c.answers.push((c.steps + c.answer, data + 1));
                    }
                }
                c.touched = true;
            }
            Toy::Ape(a) => {
                a.got.push((Time(a.now), port, item));
                if let LinkItem::Char { data, .. } = item {
                    if a.ack {
                        a.sends.push((PORT, LinkItem::Level(true)));
                    }
                    if data < LAST {
                        a.answers.push((a.now + a.delay, data + 0x100));
                    }
                }
                a.sync();
            }
        }
    }
}

impl StepNode for Toy {
    fn clock(&self) -> NodeClock {
        let c = self.cmt();
        NodeClock {
            steps: c.steps,
            now: Time(c.now * TPS),
        }
    }

    fn end_quiet(&mut self, _lines_stale: bool) {
        self.cmt_mut().touched = true;
    }

    fn may_sleep(&self) -> bool {
        let c = self.cmt();
        c.sleeps && c.gated && !c.touched
    }

    fn jump(&mut self, k: u64, _why: Jump) {
        let c = self.cmt_mut();
        c.steps += k;
        c.now += k;
        c.sync();
    }

    fn powered(&self) -> bool {
        self.cmt().on
    }

    fn power_mode(&self) -> PowerMode {
        if self.cmt().off_asked {
            PowerMode::Off
        } else {
            PowerMode::On
        }
    }

    fn power_wake(&self) -> PowerWake {
        match self.cmt().off {
            Some((_, on)) if on != u64::MAX => PowerWake::Alarm(Time(on * TPS)),
            _ => PowerWake::Never,
        }
    }

    fn off_tick(&mut self) -> Option<&'static str> {
        let c = self.cmt_mut();
        if c.off.is_none_or(|o| c.now < o.1) {
            return None;
        }
        c.on = true;
        c.off_asked = false;
        c.gated = false;
        c.sync();
        Some("the alarm")
    }

    fn power_off(&mut self) -> PowerNote {
        self.cmt_mut().on = false;
        PowerNote::default()
    }

    fn sw_reset(&mut self) -> Option<ResetNote> {
        None
    }

    fn take_stop(&mut self) -> Option<String> {
        None
    }
}

impl NodeRun for Toy {
    fn now(&self) -> Time {
        Time(self.ape().now)
    }

    fn run_to(&mut self, h: Time) -> RunExit {
        self.ape_mut().run_to(h.0)
    }

    fn take_halt(&mut self) -> Option<String> {
        self.ape_mut().stop_why.take()
    }
}

// --- the runner and the machine -----------------------------------------------------------------------------------

/// Counts the cadences and notes any at which the node beside the step node stands elsewhere, and the model stops.
#[derive(Default)]
struct Watch {
    fires: u64,
    apart: Vec<(u64, Time, Time)>,
    stops: Vec<String>,
    /// The steps the step node was switched off and on at.
    power: Vec<(u64, bool)>,
}

impl Runner<Toy> for Watch {
    fn fire(&mut self, nodes: &mut [Toy], f: &mut Fire<'_>) -> Flow {
        self.fires += 1;
        let ape = Time(nodes[1].ape().now);
        if ape != f.now {
            self.apart.push((f.steps, f.now, ape));
        }
        Flow::Go
    }

    fn event(&mut self, e: &MachineEvent<'_>) {
        match e {
            MachineEvent::ModelStop { report, .. } => self.stops.push(report.to_string()),
            MachineEvent::PowerOff { step, .. } => self.power.push((*step, false)),
            MachineEvent::PowerOn { step, .. } => self.power.push((*step, true)),
            _ => {}
        }
    }
}

fn joined(cmt: Cmt, ape: Ape) -> Machine<Toy> {
    joined_with(cmt, ape, Cadences::default())
}

fn joined_with(cmt: Cmt, ape: Ape, cadences: Cadences) -> Machine<Toy> {
    joined_by(cmt, ape, cadences, false)
}

/// ... with a second link, if `later`.
fn joined_by(cmt: Cmt, ape: Ape, cadences: Cadences, later: bool) -> Machine<Toy> {
    let mut cfg = MachineConfig::stepped(TIME);
    cfg.cadences = cadences;
    cfg.layout = Layout::Tree {
        node_prefixes: vec!["cmt".into(), "ape".into()],
    };
    cfg.snapshot = D4snVersion::V3;
    let links = Box::new(Pair {
        flight: [Vec::new(), Vec::new()],
        later,
    });
    Machine::joined(vec![Toy::Cmt(cmt), Toy::Ape(ape)], links, cfg).expect("a joined machine builds")
}

/// A busy pair: the step node sends at scattered steps and sleeps between, the node beside it answers and keeps its
/// own timer, so items cross both ways, often while others are in flight.
fn busy() -> Machine<Toy> {
    busy_by(false)
}

/// ... with a second link, if `later`.
fn busy_by(later: bool) -> Machine<Toy> {
    let plan: Vec<u64> = (0..40).map(|k| 37 + k * k * 11 + k * 101).collect();
    let (cmt, ape) = (Cmt::new(&plan, 7, true), Ape::new(77_777, 3_001));
    joined_by(cmt, ape, Cadences::default(), later)
}

/// What each toy was given, with its time.
fn logs(m: &Machine<Toy>) -> (Log, Log) {
    (m.nodes()[0].cmt().got.clone(), m.nodes()[1].ape().got.clone())
}

/// A small deterministic generator for slice lengths.
fn lcg(seed: &mut u64) -> u64 {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    *seed >> 33
}

const END: u64 = 30_000;

// --- the tests ----------------------------------------------------------------------------------------------------

/// A character the step node sends at a step's top leaves at the next top; it arrives a line time later, at the node
/// beside it exactly then, and at the step node at the first top at or after.
#[test]
fn a_character_crosses_at_its_exact_time() {
    let mut m = joined(Cmt::new(&[10], 5, false), Ape::new(0, 3_000));
    let mut w = Watch::default();
    assert_eq!(m.run(&mut w, 200), RunStop::Reached);
    let (cmt, ape) = logs(&m);
    let c = |data: u16| LinkItem::char(data, CHAR);
    // sent at the top of step 10, it leaves at step 11's top (990) and arrives a character's time later (1,990); the
    // answer leaves 3,000 ticks after (4,990) and arrives at 5,990, which the step node takes at step 67's top (6,030);
    // its answer, sent at step 72's top, leaves at 73's (6,570) and arrives at 7,570; and so on
    assert_eq!(
        ape,
        [
            (Time(1_990), PORT, c(0x40)),
            (Time(7_570), PORT, c(0x141)),
            (Time(13_150), PORT, c(0x242))
        ]
    );
    assert_eq!(
        cmt,
        [
            (Time(6_030), PORT, c(0x140)),
            (Time(11_610), PORT, c(0x241)),
            (Time(17_190), PORT, c(0x342))
        ]
    );
    assert!(w.apart.is_empty(), "{:?}", w.apart);
    // the fourth, sent at step 196's top, is in flight at step 200 (it arrives at 18,730)
    assert_eq!(m.stats().link_sends, 7);
    assert_eq!(m.stats().link_deliveries, 6);
}

/// What a delivery makes the node beside the step node send at once leaves at the delivery's time: the level it
/// raises on each character it is given reaches the step node at the first top at or after that time plus the latency,
/// though the node runs on to its answer, thousands of ticks later, before it returns.
#[test]
fn a_send_at_a_delivery_leaves_at_its_time() {
    let mut ape = Ape::new(0, 3_000);
    ape.ack = true;
    let mut m = joined(Cmt::new(&[10, 300], 5, false), ape);
    let mut w = Watch::default();
    assert_eq!(m.run(&mut w, 600), RunStop::Reached);
    let (cmt, ape) = logs(&m);
    let chars: Vec<Time> = ape
        .iter()
        .filter(|e| matches!(e.2, LinkItem::Char { .. }))
        .map(|e| e.0)
        .collect();
    let levels: Vec<Time> = cmt
        .iter()
        .filter(|e| e.2 == LinkItem::Level(true))
        .map(|e| e.0)
        .collect();
    assert!(chars.len() >= 3, "{ape:?}");
    let want: Vec<Time> = chars
        .iter()
        .map(|t| Time((t.0 + LATENCY).div_ceil(TPS) * TPS))
        .collect();
    assert_eq!(levels, want, "the step node got: {cmt:?}");
}

/// What a delivery makes the step node send at once leaves at its next top, wherever the run stops: a run stopped, and
/// saved and loaded, at the very top of the delivery sends it at the same time as one that is not.
#[test]
fn a_step_nodes_send_at_a_delivery_leaves_at_the_next_top_wherever_the_run_stops() {
    let pair = || {
        let mut cmt = Cmt::new(&[10, 300], 5, false);
        cmt.ack = true;
        joined(cmt, Ape::new(0, 3_000))
    };
    let mut whole = pair();
    assert_eq!(whole.run(&mut Watch::default(), 600), RunStop::Reached);
    let (cmt, ape) = logs(&whole);
    let at = |log: &Log, level: bool| -> Vec<Time> {
        log.iter()
            .filter(|e| matches!(e.2, LinkItem::Level(_)) == level)
            .map(|e| e.0)
            .collect()
    };
    let chars = at(&cmt, false);
    assert!(chars.len() >= 3, "{cmt:?}");
    let want: Vec<Time> = chars.iter().map(|t| Time(t.0 + TPS + LATENCY)).collect();
    assert_eq!(at(&ape, true), want, "the node beside it got: {ape:?}");

    let mut stepped = pair();
    let mut loaded = pair();
    for s in 1..=600 {
        assert_eq!(stepped.run(&mut Watch::default(), s), RunStop::Reached);
        assert_eq!(loaded.run(&mut Watch::default(), s), RunStop::Reached);
        let b = loaded.save().expect("a save at a top");
        loaded = pair();
        loaded.load(&b).expect("its own save loads");
        // the toy's own choice, not state
        loaded.node_mut(0).cmt_mut().ack = true;
    }
    assert_eq!(logs(&stepped), (cmt.clone(), ape.clone()), "a step at a time");
    assert_eq!(logs(&loaded), (cmt, ape), "saved and loaded at every top");
}

/// The same run in one call, a step at a time, in random slices with the run's end set (as the session runs), and as
/// general steps only: the same state, logs and all.
#[test]
fn the_run_does_not_depend_on_its_slicing() {
    let mut whole = busy();
    assert_eq!(whole.run(&mut Watch::default(), END), RunStop::Reached);
    let want = whole.save().expect("a save at a top");
    let (cmt, ape) = logs(&whole);
    assert!(cmt.len() > 30 && ape.len() > 30, "{} {}", cmt.len(), ape.len());
    assert!(whole.stats().sleep_skips > 0, "the step node slept");

    let mut stepped = busy();
    for s in 1..=2_000 {
        assert_eq!(stepped.run(&mut Watch::default(), s), RunStop::Reached);
    }
    let mut seed = 0x9500_7710;
    let mut sliced = busy();
    sliced.set_run_end(Some(END));
    let mut at = 0;
    while at < END {
        at = (at + 1 + lcg(&mut seed) % 900).min(END);
        let stop = sliced.run(&mut Watch::default(), at);
        assert_eq!(stop, RunStop::Reached);
        at = sliced.steps();
    }
    assert_eq!(stepped.run(&mut Watch::default(), END), RunStop::Reached);
    let mut general = busy();
    general.set_general_only(true);
    assert_eq!(general.run(&mut Watch::default(), END), RunStop::Reached);

    for (what, m) in [
        ("a step at a time", &mut stepped),
        ("sliced", &mut sliced),
        ("general only", &mut general),
    ] {
        assert_eq!(m.steps(), END, "{what}");
        assert_eq!(logs(m), (cmt.clone(), ape.clone()), "{what}");
        assert_eq!(m.save().expect("a save at a top"), want, "{what}");
    }
}

/// A save at any top, loaded into a new machine or back into the same one, runs on as the run that was never saved,
/// with items in flight both ways.
#[test]
fn a_save_and_load_anywhere_runs_on_the_same() {
    let mut whole = busy();
    assert_eq!(whole.run(&mut Watch::default(), END), RunStop::Reached);
    let want = whole.save().expect("a save at a top");

    // the first character leaves at step 38's top and arrives at 4,420 (step 49.1): every step between, it is in flight
    let mut m = busy();
    let points = (38..=50).chain((997..END).step_by(997));
    for at in points {
        assert_eq!(m.run(&mut Watch::default(), at), RunStop::Reached);
        if at == 40 {
            assert!(
                m.nodes()[1].ape().got.is_empty() && m.nodes()[0].cmt().next == 1,
                "in flight"
            );
        }
        let b = m.save().expect("a save at a top");
        // into a new machine every other time, back into itself otherwise
        if at % 2 == 0 {
            let mut fresh = busy();
            fresh.load(&b).expect("its own save loads");
            m = fresh;
        } else {
            m.load(&b).expect("its own save loads");
        }
    }
    assert_eq!(m.run(&mut Watch::default(), END), RunStop::Reached);
    assert_eq!(m.save().expect("a save at a top"), want);
}

/// The step node switched off while the node beside it runs on: what reaches it meanwhile reaches it off, none of it
/// kept for its power-on, however an interactive session, which waits for its wake a frame at a time, slices the time
/// it is off; and the run goes on the same after.
#[test]
fn what_reaches_the_step_node_while_it_is_off_reaches_it_off() {
    const OFF: u64 = 5_000;
    const ON: u64 = 12_000;
    let pair = || {
        let plan: Vec<u64> = (0..40).map(|k| 37 + k * 701).collect();
        let mut cmt = Cmt::new(&plan, 7, true);
        cmt.off = Some((OFF, ON));
        let session = Cadences {
            window: true,
            ..Cadences::default()
        };
        joined_with(cmt, Ape::new(7_777, 3_001), session)
    };
    let mut whole = pair();
    let mut w = Watch::default();
    assert_eq!(whole.run(&mut w, END), RunStop::Reached);
    assert_eq!(w.power, [(OFF + 1, false), (ON, true)]);
    assert!(w.apart.is_empty(), "{:?}", w.apart);
    let (cmt, ape) = logs(&whole);
    // what is due up to the power-on, that top's too, came to a node without power
    let (off, on) = (Time((OFF + 1) * TPS), Time(ON * TPS));
    assert!(
        cmt.iter().all(|e| e.0 <= off || e.0 > on),
        "given at its power-on: {:?}",
        cmt.iter().filter(|e| e.0 > off && e.0 <= on).collect::<Vec<_>>()
    );
    assert!(cmt.iter().any(|e| e.0 < off) && cmt.iter().any(|e| e.0 > on));
    // the node beside it kept its timer: a character every 7,777 ticks over the 7,000 steps
    let lost = whole.nodes()[0].cmt().lost;
    assert!((80..=83).contains(&lost), "{lost}");
    let want = whole.save().expect("a save at a top");

    let mut stepped = pair();
    let mut sliced = pair();
    let mut loaded = pair();
    for s in 1..=END {
        assert_eq!(stepped.run(&mut Watch::default(), s), RunStop::Reached);
    }
    let mut seed = 0x9500_7710;
    let mut at = 0;
    while at < END {
        at = (at + 1 + lcg(&mut seed) % 900).min(END);
        assert_eq!(sliced.run(&mut Watch::default(), at), RunStop::Reached);
        assert_eq!(loaded.run(&mut Watch::default(), at), RunStop::Reached);
        let b = loaded.save().expect("a save at a top");
        loaded = pair();
        loaded.load(&b).expect("its own save loads");
    }
    for (what, m) in [
        ("a step at a time", &mut stepped),
        ("sliced", &mut sliced),
        ("saved and loaded", &mut loaded),
    ] {
        assert_eq!(m.nodes()[0].cmt().lost, lost, "{what}");
        assert_eq!(logs(m), (cmt.clone(), ape.clone()), "{what}");
        assert_eq!(m.save().expect("a save at a top"), want, "{what}");
    }
}

/// The step node switched off for good: the machine is off only once the node beside it has nothing left to do either.
/// One with a timer of its own runs on to the run's target; one owed an answer gives it and the run ends within a
/// frame; with neither the run ends there.
#[test]
fn a_machine_is_off_when_every_node_is() {
    const OFF: u64 = 5_000;
    const LONG: u64 = 5_000_000;
    let run = |plan: &[u64], period: u64, delay: u64| {
        let mut cmt = Cmt::new(plan, 7, true);
        cmt.off = Some((OFF, u64::MAX));
        let mut m = joined(cmt, Ape::new(period, delay));
        let mut w = Watch::default();
        let stop = m.run(&mut w, LONG);
        assert_eq!(w.power, [(OFF + 1, false)]);
        (stop, m)
    };
    // nothing is left to do anywhere
    let (stop, m) = run(&[37], 0, 3_000);
    assert_eq!((stop, m.clock().steps), (RunStop::PoweredOff, OFF + 1));
    // a timer
    let (stop, m) = run(&[37], 7_777, 3_000);
    assert_eq!((stop, m.clock().steps), (RunStop::Reached, LONG));
    assert_eq!(m.nodes()[1].ape().now, LONG * TPS);
    assert!(m.nodes()[0].cmt().lost > 50_000, "{}", m.nodes()[0].cmt().lost);
    // a character on its way when the step node goes off, and the answer to it
    let (stop, m) = run(&[OFF - 2], 0, 3_000);
    assert_eq!(stop, RunStop::PoweredOff);
    assert!(
        (OFF + 2..=OFF + 1 + 2 * HZ / 60).contains(&m.clock().steps),
        "{}",
        m.clock().steps
    );
    assert_eq!((logs(&m).1.len(), m.nodes()[0].cmt().lost), (1, 1));
}

/// Every cadence and every stop finds the node beside the step node at the step node's time.
#[test]
fn every_cadence_and_stop_sees_both_nodes_at_one_time() {
    let mut m = busy();
    let mut w = Watch::default();
    for at in (500..END).step_by(1_234) {
        assert_eq!(m.run(&mut w, at), RunStop::Reached);
        assert_eq!(Time(m.nodes()[1].ape().now), m.clock().now, "at step {at}");
    }
    assert!(w.fires > 100, "{}", w.fires);
    assert!(w.apart.is_empty(), "{:?}", w.apart);
}

/// A breakpoint in the node beside the step node stops the run with that node where it stopped; running on resumes it,
/// and the run ends as one that never stopped.
#[test]
fn a_node_halts_where_it_stopped_and_runs_on() {
    let mut whole = busy();
    assert_eq!(whole.run(&mut Watch::default(), END), RunStop::Reached);
    let want = whole.save().expect("a save at a top");

    let mut m = busy();
    m.node_mut(1).ape_mut().stop_at = 1_234_567;
    let stop = m.run(&mut Watch::default(), END);
    assert_eq!(
        stop,
        RunStop::NodeHalted {
            node: NodeId(1),
            exit: RunExit::Breakpoint { pc: 1_234_567 }
        }
    );
    // it stands where it stopped; the step node at a top, ahead or behind, past nothing the other may still send it
    assert_eq!(m.nodes()[1].ape().now, 1_234_567);
    assert_eq!(m.run(&mut Watch::default(), END), RunStop::Reached);
    assert_eq!(m.save().expect("a save at a top"), want);
}

/// A node that stops and says why ends the run as a model's stop, the report its words.
#[test]
fn a_node_that_says_why_it_stopped_ends_the_run_in_its_words() {
    let mut m = busy();
    m.node_mut(1).ape_mut().stop_at = 1_234_567;
    m.node_mut(1).ape_mut().stop_why = Some(String::from("no reset is modelled"));
    let mut w = Watch::default();
    assert_eq!(m.run(&mut w, END), RunStop::ModelStop);
    assert_eq!(w.stops, ["no reset is modelled"]);
    assert_eq!(m.nodes()[1].ape().now, 1_234_567);
}

/// A character faster than the link is declared for stops the run as a model's stop, the report naming the link.
#[test]
fn a_character_faster_than_its_link_stops_the_run() {
    let mut cmt = Cmt::new(&[10], 5, false);
    cmt.char_ticks = 600;
    let mut m = joined(cmt, Ape::new(0, 3_000));
    let mut w = Watch::default();
    assert_eq!(m.run(&mut w, 200), RunStop::ModelStop);
    assert_eq!(
        w.stops,
        [
            "pair: a character of 600 master ticks, sent at master tick 990; the link is declared for characters of at \
          least 1000"
        ]
    );
    assert_eq!(m.run(&mut w, 300), RunStop::ModelStop, "the run stays ended");
}

/// Two nodes with nothing to do: the step node sleeps through, and the only hand-offs are the cadences'.
#[test]
fn two_idle_nodes_hand_off_seldom() {
    let mut m = joined(Cmt::new(&[], 5, true), Ape::new(0, 3_000));
    let mut w = Watch::default();
    assert_eq!(m.run(&mut w, 1_000_000), RunStop::Reached);
    let s = m.stats();
    assert!(s.sleep_skips > 0 && s.general_steps < 20_000, "{s:?}");
    assert!(
        s.handoffs <= w.fires + 2,
        "{} hand-offs for {} cadences",
        s.handoffs,
        w.fires
    );
    assert!(s.beside_runs <= w.fires + 2, "{s:?}");
    assert_eq!(m.nodes()[1].ape().now, m.clock().now.0);
}

/// The record of what the nodes gave their links: every item, with its node and the time it left, a latency before the
/// other node was given it; the run is the same with it, and it goes with the next call or once it is switched off.
#[test]
fn the_record_holds_every_send_at_its_time() {
    let mut whole = busy();
    assert_eq!(whole.run(&mut Watch::default(), END), RunStop::Reached);
    let mut m = busy();
    assert!(m.take_link_record().is_empty(), "none is kept unasked");
    m.record_links(true);
    assert_eq!(m.run(&mut Watch::default(), END / 2), RunStop::Reached);
    let mut sends = m.take_link_record();
    assert_eq!(m.run(&mut Watch::default(), END), RunStop::Reached);
    sends.extend(m.take_link_record());
    assert_eq!(
        m.save().expect("a save at a top"),
        whole.save().expect("a save at a top")
    );
    let (cmt, ape) = logs(&m);
    // the node beside the step node is given each item at its due time, the step node at the first top at or after
    let from = |n: u8| sends.iter().filter(move |s| s.node == NodeId(n));
    let due: Vec<_> = from(0).map(|s| (Time(s.at.0 + LATENCY), s.port, s.item)).collect();
    assert_eq!(due[..ape.len()], ape[..]);
    let due: Vec<_> = from(1)
        .map(|s| (Time((s.at.0 + LATENCY).next_multiple_of(TPS)), s.port, s.item))
        .collect();
    assert_eq!(due[..cmt.len()], cmt[..]);
    // the few past those were in flight at the end
    assert!(sends.len() - ape.len() - cmt.len() <= 4, "{} sends", sends.len());

    m.record_links(false);
    assert_eq!(m.run(&mut Watch::default(), 2 * END), RunStop::Reached);
    assert!(m.take_link_record().is_empty());
}

/// The links' section is the machine's last but the runner's, and the `machine` section counts the link.
#[test]
fn the_links_are_saved_with_the_machine() {
    let m = busy();
    let names: Vec<String> = m.registry().entries().iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, ["machine", "cmt.toy", "ape.toy", "link.pair", "runner"]);
    assert!(matches!(m.section_owner(3), Some(SectionOwner::Link(d)) if d.name.as_str() == "link.pair"));
}

/// A link joined since a snapshot was taken, whose section may be missing: the machine with it loads the snapshot and
/// runs on as the one without it, and what it saves then loads in a machine as itself.
#[test]
fn a_snapshot_from_before_a_link_was_joined_loads() {
    let mut before = busy();
    assert_eq!(before.run(&mut Watch::default(), 997), RunStop::Reached);
    let kept = before.save().expect("a save at a top");
    let mut m = busy_by(true);
    m.load(&kept).expect("a snapshot without the second link");
    for m in [&mut before, &mut m] {
        assert_eq!(m.run(&mut Watch::default(), END), RunStop::Reached);
    }
    assert_eq!(logs(&m), logs(&before));

    let kept = m.save().expect("a save at a top");
    let mut twin = busy_by(true);
    twin.load(&kept).expect("its own save loads");
    assert_eq!(twin.save().expect("a save at a top"), kept);
}
