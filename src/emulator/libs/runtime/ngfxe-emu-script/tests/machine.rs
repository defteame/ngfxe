// SPDX-License-Identifier: MPL-2.0

//! The drivers on the real machine (`ngfxe-emu-machine`), each called at its cadence by a runner wired as the session
//! wires it, with a toy node in place of the UPP node. A session command lands in its driver's slot and is logged as
//! `(epoch, step)`.

mod support;

use ngfxe_desc::{KeyWire, PmicInput};
use ngfxe_digest::fold::screen_hash;
use ngfxe_emu_core::surface::{Applied, Input, PhoneIo, PlugHow};
use ngfxe_emu_core::{
    AgentId, AgentInfo, Diag, GateReasons, Jump, MasterId, Node, NodeClock, PowerMode, PowerNote, PowerWake, ResetNote,
    RunExit, SectionDecl, StepNode, Stream, Time, TimeBase,
};
use ngfxe_emu_machine::{
    Cadence, Cadences, Fire, Flow, InputEvent, InputFrom, Machine, MachineConfig, RunStop, Runner,
};
use ngfxe_emu_proto::api::{Command, ReplayEntry, ReplayRecord};
use ngfxe_emu_proto::common::{KeyId, PlugAction, PlugAt};
use ngfxe_emu_proto::options::{FbusScript, FbusSend, NetHost, NetHostEvent};
use ngfxe_emu_script::fbus::{FbusDriver, FbusPc, PcCounts, PcMsg};
use ngfxe_emu_script::keys;
use ngfxe_emu_script::net::{self, NetworkHost};
use ngfxe_emu_script::scenario::{Scenario, ScenarioIo, ScnStatus};
use ngfxe_emu_script::uart::HostUart;
use ngfxe_emu_state::Visitor;

use support::{keypad, nodes};

const TPS: u64 = 90;
/// The toy's step clock, 26 MHz, and its own time base (the cadences' periods in steps follow from the rate).
const STEP_HZ: u64 = 26_000_000;
const TIME: TimeBase = TimeBase::new(TPS * STEP_HZ, STEP_HZ).expect("whole ticks a step");

/// A phone reduced to what the drivers touch: the board's keys on its wires, a 2×2 panel that repaints on each keypad
/// press, the FBUS UART's host side and the network's host script.
struct Toy {
    steps: u64,
    now: u64,
    /// Each edge it applied: the step, the board's key index, the level.
    edges: Vec<(u64, u16, bool)>,
    charger: bool,
    headset: bool,
    frame: Vec<u8>,
    fb_gen: u64,
    uart_rx: Vec<u8>,
    net_added: Vec<NetHostEvent>,
    net_pumps: Vec<u64>,
    infos: [AgentInfo; 1],
}

impl Toy {
    fn new() -> Toy {
        Toy {
            steps: 0,
            now: 0,
            edges: Vec::new(),
            charger: false,
            headset: false,
            frame: vec![0; 2 * 2 * 3],
            fb_gen: 0,
            uart_rx: Vec::new(),
            net_added: Vec::new(),
            net_pumps: Vec::new(),
            infos: [AgentInfo {
                id: AgentId(0),
                master: MasterId::MCU,
                domain: TIME.step_domain(),
                local: Time::ZERO,
            }],
        }
    }
    fn sync(&mut self) {
        self.infos[0].local = Time(self.steps * TPS);
        self.infos[0].domain.gate = GateReasons::OPEN;
    }
}

const SECTIONS: [SectionDecl; 1] = [ngfxe_emu_core::section!("ctx", 2)];

impl Node for Toy {
    fn agents(&self) -> &[AgentInfo] {
        &self.infos
    }
    fn run_agent(&mut self, _: AgentId, _: Time) -> RunExit {
        self.steps += 1;
        self.sync();
        RunExit::Limit
    }
    fn device_phase(&mut self, now: Time) {
        self.now = now.0 / TPS;
    }
    fn next_due(&self) -> Time {
        Time(u64::MAX / 2)
    }
    fn sections(&self) -> &[SectionDecl] {
        &SECTIONS
    }
    fn visit_section(&mut self, _: usize, v: &mut dyn Visitor) {
        v.u64(&mut self.steps);
        v.u64(&mut self.now);
    }
}

impl StepNode for Toy {
    fn clock(&self) -> NodeClock {
        NodeClock {
            steps: self.steps,
            now: Time(self.now * TPS),
        }
    }
    fn end_quiet(&mut self, _: bool) {}
    fn may_sleep(&self) -> bool {
        false
    }
    fn jump(&mut self, k: u64, _: Jump) {
        self.steps += k;
        self.now += k;
        self.sync();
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
        PowerNote {
            off_cause: "never",
            on_cause: "never",
        }
    }
    fn sw_reset(&mut self) -> Option<ResetNote> {
        None
    }
    fn take_stop(&mut self) -> Option<String> {
        None
    }
    fn device_phase_forced(&mut self, now: Time) {
        self.now = now.0 / TPS;
    }
}

// --- the ports, as the session implements them on its node --------------------------------------------------------

impl Toy {
    /// One edge on the wire of key `id` on this node, and its line in the UPP node's words, so the lines interleave
    /// with the drivers' as in a run.
    fn edge(&mut self, id: u16, down: bool) -> Applied {
        let Some(&(_, wire)) = keypad().keys.get(usize::from(id)).and_then(|k| k.wires.first()) else {
            return Applied::Unsupported;
        };
        self.edges.push((self.steps, id, down));
        let s = self.steps;
        let line = match wire {
            KeyWire::Pmic(PmicInput::Charger) => {
                self.charger = down;
                format!("CHARGER   step {s} {}", if down { "in" } else { "out" })
            }
            KeyWire::Pmic(PmicInput::Headset) => {
                self.headset = down;
                format!("HEADSET   step {s} {}", if down { "in" } else { "out" })
            }
            KeyWire::Matrix { col, row } => {
                if down {
                    self.frame[usize::from(col) % 12] ^= 0xFF;
                    self.fb_gen += 1;
                }
                format!("KEY       step {s} ({col},{row}) {}", if down { "down" } else { "up" })
            }
            _ => format!("KEY       step {s} key {id} {}", if down { "down" } else { "up" }),
        };
        Applied::Done { line: Some(line) }
    }
}

/// The node's inputs: a key's edge as given; a plug's edge as given, or resolved against the node's level.
impl PhoneIo for Toy {
    fn input(&mut self, input: &Input) -> Applied {
        match *input {
            Input::Key { id, down } => self.edge(id, down),
            Input::Plug { id, how } => {
                let now = match keypad().keys.get(usize::from(id)).and_then(|k| k.wires.first()) {
                    Some((_, KeyWire::Pmic(PmicInput::Charger))) => self.charger,
                    Some((_, KeyWire::Pmic(PmicInput::Headset))) => self.headset,
                    // the holder with no card fitted: nothing moves
                    _ => return Applied::Nothing,
                };
                let to = match how {
                    PlugHow::Edge(level) => return self.edge(id, level),
                    PlugHow::Toggle => !now,
                    PlugHow::In => true,
                    PlugHow::Out => false,
                };
                if to == now {
                    return Applied::Nothing;
                }
                self.edge(id, to)
            }
            _ => Applied::Unsupported,
        }
    }
}

impl HostUart for Toy {
    fn host_recv(&mut self, _: &mut [u8]) -> usize {
        0
    }
    fn host_send(&mut self, bytes: &[u8]) -> usize {
        self.uart_rx.extend_from_slice(bytes);
        bytes.len()
    }
    fn host_pending(&self) -> u32 {
        0
    }
}

impl NetworkHost for Toy {
    fn add(&mut self, e: &NetHostEvent) -> bool {
        self.net_added.push(e.clone());
        true
    }
}

/// The scenario's view of the machine's nodes at one poll: the first is the phone.
struct Io<'a> {
    nodes: &'a mut [Toy],
}

impl ScenarioIo for Io<'_> {
    fn render(&mut self, rgb: &mut [u8]) {
        rgb.copy_from_slice(&self.nodes[0].frame);
    }
    fn key(&mut self, name: &str, down: bool, out: &mut Vec<Diag>) -> bool {
        keys::window_key(self.nodes, keypad(), &nodes(), name, down, out)
    }
    fn key_known(&self, name: &str) -> bool {
        keypad().key(name).is_some()
    }
    fn powered(&self) -> Option<bool> {
        Some(true)
    }
}

/// A PC end that takes every message.
#[derive(Default)]
struct Pc {
    sent: Vec<(u8, Vec<u8>)>,
}

impl FbusPc for Pc {
    fn send(&mut self, ty: u8, msg: &[u8], _: u32) -> bool {
        self.sent.push((ty, msg.to_vec()));
        true
    }
    fn receive(&mut self, _: &[u8], _: &mut dyn FnMut(&PcMsg<'_>)) {}
    fn to_phone(&mut self, out: &mut [u8]) -> usize {
        match self.sent.len() {
            0 => 0,
            _ => {
                out[0] = 0x55;
                1
            }
        }
    }
    fn counts(&self) -> PcCounts {
        PcCounts::default()
    }
}

/// The session: every driver at its cadence, the lines in order, and the command records owed to the log until their
/// slot has run.
struct Session {
    scenario: Scenario,
    fbus: FbusDriver,
    pc: Pc,
    lines: Vec<String>,
    fires: Vec<(Cadence, u64)>,
    /// Key commands queued and not yet applied: each one's event (`InputFrom::Session`) and the command.
    owed: Vec<(InputEvent, Command)>,
    /// Network commands handed to the network, logged when the pump at their step has run.
    pending: Vec<ReplayRecord>,
    log: Vec<ReplayRecord>,
}

impl Session {
    fn say(&mut self, out: Vec<Diag>) {
        for d in out {
            if let Diag::Line {
                stream: Stream::Stdout,
                text,
            } = d
            {
                self.lines.push(text);
            }
        }
    }
}

impl Runner<Toy> for Session {
    fn fire(&mut self, nodes: &mut [Toy], f: &mut Fire<'_>) -> Flow {
        let mut out = Vec::new();
        let flow = match f.cadence {
            Cadence::Keys => {
                // each input on the node it names: the machine's nodes are the key driver's port
                keys::run_key_events(nodes, f.inputs, false, &mut out);
                for k in f.inputs.iter().filter(|k| k.from == InputFrom::Session) {
                    if let Some(i) = self.owed.iter().position(|o| o.0 == *k) {
                        let (_, c) = self.owed.remove(i);
                        self.log.push(ReplayRecord {
                            epoch: 0,
                            step: f.steps,
                            entry: ReplayEntry::Command(c),
                        });
                    }
                }
                Flow::Go
            }
            Cadence::Scenario => {
                let fb_gen = nodes[0].fb_gen;
                let mut io = Io { nodes };
                match self.scenario.poll(&mut io, f.steps, fb_gen, &mut out) {
                    ScnStatus::Running => Flow::Go,
                    _ => Flow::End,
                }
            }
            Cadence::FbusScript => {
                let node = &mut nodes[0];
                self.fbus.pump(&mut self.pc, node, f.steps, &mut out);
                if self.fbus.done(f.steps) { Flow::End } else { Flow::Go }
            }
            Cadence::Network => {
                nodes[0].net_pumps.push(f.steps);
                while self.pending.first().is_some_and(|r| r.step <= f.steps) {
                    let r = self.pending.remove(0);
                    self.log.push(r);
                }
                Flow::Go
            }
            _ => Flow::Go,
        };
        self.fires.push((f.cadence, f.steps));
        self.say(out);
        flow
    }
    fn scenario_running(&self) -> bool {
        self.scenario.running()
    }
}

fn id(name: &str) -> KeyId {
    keys::id_of(keypad(), name).unwrap()
}

#[test]
fn every_driver_in_its_slot() {
    let scenario = Scenario::parse(
        b"wait 200K\nkey 5 hold=100K gap=0\nscreen after settle=0 new\nend\n",
        2,
        2,
        &Io {
            nodes: &mut [Toy::new()],
        },
        "",
    )
    .unwrap();
    let fbus = FbusDriver::new(
        &FbusScript {
            sends: vec![FbusSend {
                at: 300,
                msg_type: 0x1B,
                payload: vec![0x00, 0x01],
            }],
            ..FbusScript::default()
        },
        false,
    );
    let mut s = Session {
        scenario,
        fbus,
        pc: Pc::default(),
        lines: Vec::new(),
        fires: Vec::new(),
        owed: Vec::new(),
        pending: Vec::new(),
        log: Vec::new(),
    };
    let mut m: Machine<Toy> = Machine::stepped(
        Toy::new(),
        MachineConfig {
            cadences: Cadences {
                scenario: true,
                fbus_script: true,
                ..Cadences::default()
            },
            ..MachineConfig::stepped(TIME)
        },
    )
    .unwrap();
    // `--keys 100:lsk:50,300:charger` as the session parses it: the edges by key index
    for (at, name, down) in [(100, "lsk", true), (150, "lsk", false), (300, "charger", true)] {
        for e in keys::inputs_of(keypad(), &nodes(), id(name), at, down) {
            m.push_input(e);
        }
    }

    // a stop point: the session's commands land in their drivers' slots from the next step on
    assert_eq!(m.run(&mut s, 5000), RunStop::Reached);
    assert_eq!(m.steps(), 5000);
    let up = id("up");
    // a session's command: the key driver's event, marked the session's (logged when it lands)
    let session = |mut events: Vec<InputEvent>| {
        assert_eq!(events.len(), 1, "one wire, one node");
        events[0].from = InputFrom::Session;
        events[0]
    };
    let e = session(keys::inputs_of(keypad(), &nodes(), up, 5001, true));
    m.push_input(e);
    s.owed.push((e, Command::Key { key: up, down: true }));
    let plug = session(keys::plug_inputs(
        keypad(),
        &nodes(),
        ngfxe_desc::KeyFunction::Charger,
        PlugAction::Toggle,
        5001,
    ));
    m.push_input(plug);
    s.owed.push((
        plug,
        Command::Plug {
            what: PlugAt::new("charger-jack", "charger"),
            action: PlugAction::Toggle,
        },
    ));
    let hi = NetHost::Sms {
        from: String::from("+358"),
        text: String::from("hi"),
    };
    let at = net::command(m.node_mut(0), &hi, 5000).unwrap();
    assert_eq!(at, 8192);
    s.pending.push(ReplayRecord {
        epoch: 0,
        step: at,
        entry: ReplayEntry::Command(Command::SmsIn {
            from: String::from("+358"),
            text: String::from("hi"),
        }),
    });

    // the scenario ends the run mid-step, at its poll (item 17d): 17f and 17g of that step do not run
    assert_eq!(m.run(&mut s, 5_000_000), RunStop::Ended);
    assert_eq!(m.steps(), 786_432);

    let node = m.node_mut(0);
    let code = |n: &str| id(n).0;
    assert_eq!(
        node.edges,
        [
            (100, code("lsk"), true),
            (150, code("lsk"), false),
            (300, code("charger"), true),
            (5001, code("up"), true),
            (5001, code("charger"), false),
            (524_288, code("5"), true),
            (786_432, code("5"), false),
        ],
        "each edge at item 17a of its step (the node's count already the step's); the toggle against the plug's state"
    );
    assert_eq!(
        node.net_added,
        [NetHostEvent {
            at: 8192,
            what: hi.clone()
        }]
    );
    assert!(
        node.net_pumps
            .iter()
            .enumerate()
            .all(|(i, &p)| p == 4096 * (i as u64 + 1))
    );
    assert_eq!(*node.net_pumps.last().unwrap(), 786_432 - 4096);
    let hash = screen_hash(&node.frame, 2, 0, 0, 2, 2).unwrap();
    assert_eq!(
        s.lines,
        [
            String::from("KEY       step 100 (1,1) down"),
            String::from("KEY       step 150 (1,1) up"),
            String::from("CHARGER   step 300 in"),
            String::from("FBUS >> @512 type 0x1B to 0x00  2 bytes: 00 01"),
            String::from("KEY       step 5001 (2,1) down"),
            String::from("CHARGER   step 5001 out"),
            String::from("SCN key    5 step=524288 down"),
            String::from("SCN key    5 step=786432 up"),
            format!("SCN ok     after step=786432 hash={hash:016X} region=0,0,2,2 waited=0"),
            String::from("SCN result PASS step=786432 checkpoints=1"),
        ]
    );
    // the cadences' steps
    let at = |c: Cadence| s.fires.iter().filter(|f| f.0 == c).map(|f| f.1).collect::<Vec<_>>();
    assert_eq!(at(Cadence::Scenario), [262_144, 524_288, 786_432]);
    assert_eq!(at(Cadence::Keys), [100, 150, 300, 5001]);
    let fb = at(Cadence::FbusScript);
    assert_eq!(fb[..3], [256, 512, 768]);
    assert_eq!(*fb.last().unwrap(), 786_432 - 256);
    assert!(fb.iter().all(|x| x % 256 == 0));
    assert_eq!(s.pc.sent, [(0x1B, vec![0x00, 0x01])]);
    // the log, in the order the drivers applied the commands: the key and the plug at their step, the SMS at the
    // pump's point
    let steps: Vec<(u64, &Command)> = s
        .log
        .iter()
        .map(|r| match &r.entry {
            ReplayEntry::Command(c) => (r.step, c),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        steps,
        [
            (5001, &Command::Key { key: up, down: true }),
            (
                5001,
                &Command::Plug {
                    what: PlugAt::new("charger-jack", "charger"),
                    action: PlugAction::Toggle
                }
            ),
            (
                8192,
                &Command::SmsIn {
                    from: String::from("+358"),
                    text: String::from("hi")
                }
            ),
        ]
    );
    assert!(s.owed.is_empty());
}
