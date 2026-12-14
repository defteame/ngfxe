// SPDX-License-Identifier: MPL-2.0

//! The toy phone node (`ngfxe-emu-testkit`'s [`phone`]: its own SoC, step agent, display controller, keypad, timer
//! and power supervisor), built by [`Machine::stepped`] and run with no UPP crate linked. Its time base (65 master
//! ticks a step at 38.4 MHz), sections, node kind, key codes and display geometry are its own, so these tests fail when
//! shared code assumes the UPP node. Two-node phones (the 7710, the 9500, the N70) are two toys, read or driven at the
//! runner but not stepped: the step holds one node.

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_core::inspect::Inspect;
use ngfxe_emu_core::inspect::{Inspection, InspectorKind};
use ngfxe_emu_core::surface::{
    Applied, FrameSource, Input, LightEdge, LightKind, PhoneIo, PixelFormat, PlugHow, SurfaceParts, Vibra,
};
use ngfxe_emu_core::{Node, NodeClock, NodeId, StepNode, Steps, Time, TimeBase};
use ngfxe_emu_machine::{
    Audit, BuildError, Cadence, Cadences, Fire, Flow, InputEvent, InputFrom, Layout, Machine, MachineConfig,
    MachineEvent, RunStop, Runner, Sampling, StepClock,
};
use ngfxe_emu_state::d4sn::{self, D4snVersion, SnapId};
use ngfxe_emu_testkit::phone::{self, Controls, Surfaces, ToyPhone, control, key};

/// A frame source's picture, hashed as the screenshots hash the glass (FNV-1a-64 over its RGB888).
fn frame_hash(d: &dyn FrameSource) -> u64 {
    let (w, h) = d.size();
    let mut rgb = vec![0u8; usize::from(w) * usize::from(h) * 3];
    assert!(d.rgb888(&mut rgb), "the frame fits");
    fnv1a64_of(&rgb)
}

type M = Machine<ToyPhone>;

/// Where the scenario ends.
const END: u64 = 300_000;
/// The screenshots' period, in the toy's steps.
const SHOT_EVERY: u64 = 10_000;
/// The snapshot header's identity: the toy's numbers.
const ID: SnapId = SnapId {
    machine_config: 0x70_7E,
    firmware: 1,
    options: 2,
    die: 3,
};

/// The toy's step clock, from its board's time base.
fn clock() -> StepClock {
    StepClock::of(phone::TIME_BASE)
}

/// The identity list of the toy's version-3 snapshots.
fn identity() -> Vec<(&'static str, u64)> {
    vec![("the toy board", 1), ("the toy firmware", 2)]
}

/// A scripted edge of the toy's key `code` (its index in the toy board's key set).
fn edge(at: u64, code: u32, down: bool, wake: Option<&'static str>) -> InputEvent {
    InputEvent {
        at,
        node: NodeId(0),
        input: Input::Key { id: code as u16, down },
        wake,
        from: InputFrom::Script,
    }
}

/// A press and its release, 1,000 steps apart.
fn tap(at: u64, code: u32, wake: Option<&'static str>) -> [InputEvent; 2] {
    [edge(at, code, true, wake), edge(at + 1_000, code, false, None)]
}

/// The person's keys: 1, 2, 3; the power key (off); the power key again (on); 7.
fn script() -> Vec<InputEvent> {
    [
        tap(20_000, key::DIGIT_0 + 1, None),
        tap(50_000, key::DIGIT_0 + 2, None),
        tap(80_000, key::DIGIT_0 + 3, None),
        tap(120_000, key::POWER, None),
        tap(180_000, key::POWER, Some("a power-key press")),
        tap(250_000, key::DIGIT_0 + 7, None),
    ]
    .concat()
}

/// The machine: the toy board's time base, screenshots, D4SN version 3, the person's keys queued, and the budget's end
/// at [`END`] (so runs in slices take the off branch's jumps and the sleep skip whole).
fn machine(node: ToyPhone) -> M {
    machine_with(node, &script(), END)
}

/// [`machine`] with `keys` queued and a budget ending at `end`.
fn machine_with(node: ToyPhone, keys: &[InputEvent], end: u64) -> M {
    machine_on(phone::TIME_BASE, node, keys, end)
}

/// [`machine_with`] on the time base `time`.
fn machine_on(time: TimeBase, node: ToyPhone, keys: &[InputEvent], end: u64) -> M {
    let shot_gen = node.lcd().fb_generation;
    let mut m = Machine::stepped(
        node,
        MachineConfig {
            cadences: Cadences {
                shot_every: SHOT_EVERY,
                shots: true,
                ..Cadences::default()
            },
            snapshot: D4snVersion::V3,
            ..MachineConfig::stepped(time)
        },
    )
    .expect("the toy phone builds");
    m.set_identity(identity());
    m.set_shot_gen(shot_gen);
    m.set_run_end(Some(end));
    for k in keys {
        m.push_input(*k);
    }
    m
}

/// The session's side: applies the inputs, takes a screenshot when the display changed, and records the machine's lines
/// and the sound's steps.
#[derive(Default)]
struct Session {
    /// `(step, the screen's hash)` of each screenshot.
    shots: Vec<(u64, u64)>,
    /// The steps of the outputs-and-sound cadence (item 17c) while on.
    outputs: Vec<u64>,
    /// The machine's lines.
    events: Vec<String>,
    /// Each applied input: its step, node, input and result.
    applied: Vec<(u64, u8, Input, Applied)>,
}

impl Runner<ToyPhone> for Session {
    fn fire(&mut self, nodes: &mut [ToyPhone], f: &mut Fire<'_>) -> Flow {
        // each input on the node it names, through `PhoneIo`; a node the machine does not hold is `Unsupported`
        if f.cadence == Cadence::Keys {
            for k in f.inputs {
                let did = nodes
                    .get_mut(usize::from(k.node.0))
                    .map_or(Applied::Unsupported, |n| n.input(&k.input));
                self.applied.push((f.steps, k.node.0, k.input, did));
            }
            return Flow::Go;
        }
        let node = &mut nodes[0];
        match f.cadence {
            // the display as a frame source, through `PhoneIo`
            Cadence::Screenshot => {
                if let Some(d) = PhoneIo::display(&*node, 0) {
                    let g = d.generation();
                    if g != *f.shot_gen {
                        *f.shot_gen = g;
                        self.shots.push((f.steps, frame_hash(d)));
                    }
                }
            }
            Cadence::Outputs if !f.off => self.outputs.push(f.steps),
            _ => {}
        }
        Flow::Go
    }
    fn event(&mut self, e: &MachineEvent<'_>) {
        self.events.push(format!("{e:?}"));
    }
}

/// Runs to `until`, saving at each snapshot point on the way; returns the saves, `(step, D4SN file)`.
fn run_to(m: &mut M, s: &mut Session, until: u64) -> Vec<(u64, Vec<u8>)> {
    let mut saves = Vec::new();
    loop {
        match m.run(s, until) {
            RunStop::Point(_) => saves.push((m.steps(), m.snapshot(ID).expect("a snapshot at a sync point"))),
            RunStop::Reached => return saves,
            other => panic!("the run stopped at {}: {other:?}", m.steps()),
        }
    }
}

/// The colour the glass shows at cell `(x, y)` of the view.
fn glass(n: &ToyPhone, (x, y): (u8, u8)) -> u16 {
    n.lcd().glass_pixel(u16::from(y), u16::from(x))
}

/// Whether every cell of a `w` × `h` block at `(x, y)` shows `colour`.
fn block_is(n: &ToyPhone, (x, y): (u8, u8), w: u8, h: u8, colour: u16) -> bool {
    (0..h).all(|dy| (0..w).all(|dx| glass(n, (x + dx, y + dy)) == colour))
}

/// How many cells of the view show `colour`.
fn cells_of(n: &ToyPhone, colour: u16) -> usize {
    let v = phone::VIEW;
    (0..v.rows)
        .flat_map(|r| (0..v.cols).map(move |c| (r, c)))
        .filter(|&(r, c)| n.lcd().glass_pixel(r, c) == colour)
        .count()
}

/// Boot, keys, a timer, a switch-off and a power-key wake (items 4 and 6–21, item 17's keys and screenshots), the
/// display showing what the keys typed.
#[test]
fn the_toy_phone_boots_takes_keys_switches_off_and_on() {
    let mut m = machine(phone::toy_phone());
    let mut s = Session::default();
    // booted, three digits typed: each at its place, in its colour, logged in RAM; the cursor blinks after them
    assert!(run_to(&mut m, &mut s, 110_000).is_empty());
    let n = &m.nodes()[0];
    for (i, d) in [1, 2, 3].into_iter().enumerate() {
        let code = key::DIGIT_0 + d;
        assert!(
            block_is(
                n,
                phone::place(i as u32),
                phone::PLACE_W,
                phone::PLACE_H,
                phone::key_colour(code)
            ),
            "digit {d} at place {i}"
        );
        assert_eq!(&n.ram()[i * 4..i * 4 + 4], &code.to_be_bytes(), "digit {d} logged");
    }
    let cells = usize::from(phone::VIEW.rows) * usize::from(phone::VIEW.cols);
    let typed = 3 * usize::from(phone::PLACE_W) * usize::from(phone::PLACE_H);
    let cursor = cells_of(n, phone::CURSOR);
    assert!(
        cursor == 0 || cursor == 2 * usize::from(phone::PLACE_H),
        "{cursor} cursor cells"
    );
    assert_eq!(
        cells_of(n, phone::BACKGROUND),
        cells - typed - cursor,
        "the rest is the background"
    );
    assert_eq!(n.key_events(), (6, 0), "three presses, three releases");
    assert_eq!((n.cpu.n_keys, n.cpu.places), (3, 3));
    assert_eq!(n.timer_ticks(), 2, "a tick every 38,400 steps");
    assert_eq!(n.cpu.n_ticks, 2);
    // the power key: off, the glass dark; the off branch jumps to the next press that can wake it (the power key
    // again, which starts the power-up sequence) and the run returns there
    assert!(run_to(&mut m, &mut s, 121_500).is_empty());
    assert_eq!(m.steps(), 180_000, "the off branch's jump, taken whole");
    let n = &m.nodes()[0];
    assert!(!n.powered());
    assert_eq!(n.power_cycles(), (1, 1));
    assert_eq!(cells_of(n, 0), cells, "the glass dark");
    // the power key again: the power-up sequence, the boot, then 7 at the first place
    assert!(run_to(&mut m, &mut s, END).is_empty());
    let n = &m.nodes()[0];
    assert!(n.powered());
    assert_eq!(n.power_cycles(), (1, 2));
    assert!(block_is(
        n,
        phone::place(0),
        phone::PLACE_W,
        phone::PLACE_H,
        phone::key_colour(key::DIGIT_0 + 7)
    ));
    assert_eq!((n.cpu.n_keys, n.cpu.places), (1, 1), "counted from the power-on");
    // off two steps after the press (the wake and the event read, then the supervisor write retired by that step's
    // device phase) until the next press that can wake it; on at the sequence's end
    let up = 180_000 + phone::POWER_UP_STEPS;
    assert_eq!(
        s.events,
        [
            String::from(
                "PowerOff { step: 120002, off_cause: \"switched off by its program\", then: Until { step: 180000, \
                 what: \"a power-key press\" } }"
            ),
            format!("PowerOn {{ step: {up}, cause: \"the power key\" }}"),
        ]
    );
    // a screenshot whenever the display changed by a period's end, none while it stood still
    assert!(s.shots.len() >= 8, "{} shots", s.shots.len());
    assert!(s.shots.windows(2).all(|w| w[0].0 < w[1].0));
}

/// The toy's own step clock, SoC, section names and sound cadence; a load compares its SoC id in the node table.
#[test]
fn the_toy_phone_is_not_the_upps() {
    let mut m = machine_with(phone::toy_phone(), &[], 800_000);
    // its own step clock and SoC (65 master ticks a step at 38.4 MHz; the UPP boards' are 90 at 26 MHz)
    assert_eq!(m.step_clock(), Some(clock()));
    assert_eq!((clock().ticks_per_step, clock().hz), (65, 38_400_000));
    assert_eq!(m.nodes()[0].kind(), phone::SOC);
    // its sections by their local names (the core's under its agent, named for its instruction set), `machine` first
    // (version 3), `runner` after the node's; the one-node layout adds no prefix
    assert_eq!(
        names(&m),
        [
            "machine",
            "ctx",
            "space",
            "keypad",
            "lcd",
            "intc",
            "power",
            "timer",
            "mcu.toy-isa",
            "runner"
        ]
    );
    // the sound's cadence every 10 ms of its clock: 384,000 of its steps, not the UPP's 260,000
    let mut s = Session::default();
    assert!(run_to(&mut m, &mut s, 800_000).is_empty());
    assert_eq!(s.outputs, [384_000, 768_000]);
    // its node table carries its SoC id: a node of another SoC refuses the snapshot, naming the column
    let file = m.snapshot(ID).unwrap();
    let mut other = machine_with(phone::toy_phone().with_soc("another-soc"), &[], 800_000);
    let e = other.restore(&file, &ID, "toy.snap").unwrap_err().to_string();
    assert!(e.contains("a node's kind"), "{e}");
    let mut same = machine_with(phone::toy_phone(), &[], 800_000);
    same.restore(&file, &ID, "toy.snap").unwrap();
    assert_eq!(same.save().unwrap(), m.save().unwrap());
}

/// A machine's sections, by name.
fn names<N: StepNode>(m: &Machine<N>) -> Vec<String> {
    m.registry().entries().iter().map(|e| e.name.clone()).collect()
}

/// A node composes only its sections' local names; the machine's layout alone puts them under the node's id. A node
/// alone in a machine is saved under its id, its core's section under node and agent; two nodes of one kind never share
/// a name; two under one id are refused when the machine is built.
#[test]
fn a_nodes_sections_are_under_its_id_by_the_layout_alone() {
    let under = |ids: &[&str]| Layout::Tree {
        node_prefixes: ids.iter().map(|s| String::from(*s)).collect(),
    };
    // a machine of nodes that nothing runs: no step clock
    let nodes = |layout: Layout| MachineConfig {
        layout,
        step: None,
        ..MachineConfig::stepped(phone::TIME_BASE)
    };
    // one node, stepped, under its id: every node section is `toy.<local name>`
    let stepped = |end: u64| -> M {
        let mut m = Machine::stepped(
            phone::toy_phone(),
            MachineConfig {
                layout: under(&["toy"]),
                snapshot: D4snVersion::V3,
                ..MachineConfig::stepped(phone::TIME_BASE)
            },
        )
        .expect("the toy phone builds under its id");
        m.set_identity(identity());
        m.set_run_end(Some(end));
        m
    };
    let mut m = stepped(END);
    assert_eq!(
        names(&m),
        [
            "machine",
            "toy.ctx",
            "toy.space",
            "toy.keypad",
            "toy.lcd",
            "toy.intc",
            "toy.power",
            "toy.timer",
            "toy.mcu.toy-isa",
            "runner"
        ]
    );
    // the machine says whose each section is and the parts of its name, as fields rather than dots
    use ngfxe_emu_machine::SectionOwner;
    assert_eq!(m.section_owner(0), Some(SectionOwner::Machine));
    let Some(SectionOwner::Node { node: 0, decl }) = m.section_owner(8) else {
        panic!("the core's section is the node's")
    };
    assert_eq!(decl.name, "mcu.toy-isa");
    assert_eq!(
        (decl.parts.agent, decl.parts.leaf, decl.parts.instance, decl.parts.sub),
        (phone::AGENT, phone::CORE_SECTION.name, "", "")
    );
    assert_eq!(decl.owner, phone::CORE_SECTION.owner);
    assert_eq!(m.section_owner(9), Some(SectionOwner::Machine));
    assert_eq!(m.section_owner(10), None);
    // it runs, and its snapshot restores into a machine built the same way
    let mut s = Session::default();
    assert!(run_to(&mut m, &mut s, 100_000).is_empty());
    let file = m.snapshot(ID).unwrap();
    let mut twin = stepped(END);
    twin.restore(&file, &ID, "toy.snap").unwrap();
    assert_eq!(twin.save().unwrap(), m.save().unwrap());
    // ... but not into the flat layout's machine (other names)
    let mut flat = machine_with(phone::toy_phone(), &[], END);
    assert!(flat.restore(&file, &ID, "toy.snap").is_err());

    // two nodes of one kind (the 9500's shape): each section under its node's id, no name shared
    let two: M = Machine::new(
        vec![phone::toy_phone(), phone::toy_phone()],
        nodes(under(&["cmt", "ape"])),
    )
    .expect("two toys under two ids");
    let n = names(&two);
    assert_eq!(n.len(), 1 + 2 * 8);
    assert!(n[1..9].iter().all(|x| x.starts_with("cmt.")) && n[9..].iter().all(|x| x.starts_with("ape.")));
    assert!(n.contains(&String::from("cmt.mcu.toy-isa")) && n.contains(&String::from("ape.mcu.toy-isa")));
    assert_eq!(ngfxe_emu_machine::qualified("cmt", "mcu.toy-isa"), "cmt.mcu.toy-isa");
    assert_eq!(ngfxe_emu_machine::qualified("", "ctx"), "ctx");
    // two nodes under one id: refused when the machine is built, naming the section
    let e = M::new(
        vec![phone::toy_phone(), phone::toy_phone()],
        nodes(under(&["cmt", "cmt"])),
    )
    .expect_err("one id, two nodes");
    assert_eq!(
        e,
        BuildError::Registry(String::from("section 'cmt.ctx' is registered twice"))
    );
}

/// The machine counts in the board's time base: the toy's 2.496 GHz and 38.4 MHz give its step clock, the node's time,
/// the snapshot header's tick and the cadences. `Machine::stepped` needs a step clock and `Machine::new` refuses one.
/// Control: on another board's base (90 ticks a step at 26 MHz) the same node is counted in that base.
#[test]
fn the_machine_takes_the_boards_time_base() {
    const AT: u64 = 500_000;
    // the toy's base: no chip's, and not one the UPP boards' master could carry (38.4 MHz is 60.9375 of its ticks)
    let time = phone::TIME_BASE;
    assert_eq!(
        (time.master_hz(), time.step_hz(), time.ticks_per_step()),
        (2_496_000_000, 38_400_000, 65)
    );
    assert_eq!(TimeBase::new(2_340_000_000, time.step_hz()), None);
    let mut m = machine_with(phone::toy_phone(), &[], AT);
    assert_eq!(m.step_clock(), Some(StepClock::of(time)));
    let mut s = Session::default();
    assert!(run_to(&mut m, &mut s, AT).is_empty());
    assert_eq!(
        m.clock(),
        NodeClock {
            steps: AT,
            now: time.time(Steps(AT))
        }
    );
    assert_eq!(m.clock().now, Time(AT * 65));
    let info = d4sn::read_header(&m.snapshot(ID).unwrap(), "toy.snap").unwrap();
    assert_eq!(
        (info.tick, info.steps),
        (AT, AT),
        "the header's tick is the node's time in its steps"
    );
    assert_eq!(s.outputs, [384_000], "10 ms of a 38.4 MHz step clock");
    // required: no step clock is defaulted, and each machine refuses the other's configuration
    let no_clock = MachineConfig {
        step: None,
        ..MachineConfig::stepped(time)
    };
    assert_eq!(
        M::stepped(phone::toy_phone(), no_clock).err(),
        Some(BuildError::NoStepClock)
    );
    assert_eq!(
        M::new(vec![phone::toy_phone()], MachineConfig::stepped(time)).err(),
        Some(BuildError::StepClock)
    );
    // the control: another board's base under the same node. The node counts 65 ticks a step, the machine the 90 it
    // was given: the header's tick is not the step, and the sound falls every 260,000 steps
    let other = TimeBase::new(2_340_000_000, 26_000_000).expect("another board's base");
    let mut c = machine_on(other, phone::toy_phone(), &[], AT);
    assert_eq!(c.step_clock().map(|k| (k.ticks_per_step, k.hz)), Some((90, 26_000_000)));
    let mut cs = Session::default();
    assert!(run_to(&mut c, &mut cs, AT).is_empty());
    assert_eq!(c.clock().now, Time(AT * 65), "the node's own time");
    let info = d4sn::read_header(&c.snapshot(ID).unwrap(), "toy.snap").unwrap();
    assert_eq!(
        (info.tick, info.steps),
        (AT * 65 / 90, AT),
        "counted in the base it was given"
    );
    assert_eq!(cs.outputs, [260_000], "10 ms of a 26 MHz step clock");
}

#[test]
fn two_runs_are_byte_identical() {
    let run = || {
        let mut m = machine(phone::toy_phone());
        let mut s = Session::default();
        assert!(run_to(&mut m, &mut s, END).is_empty());
        (m.save().unwrap(), s.shots, s.events, *m.stats())
    };
    let (a, b) = (run(), run());
    assert!(a == b, "two runs differ");
    assert!(a.3.sleep_skips > 0 && a.3.off_jumped > 0, "{:?}", a.3);
}

/// A restore at every sync point (mid-boot, mid-paint, while a key is held, switched off, in the power-up sequence,
/// after the reboot) into a fresh machine reaches the uninterrupted end, with the same screenshots from there. A point
/// while off is taken where the off branch lands (item 4 jumps to the next wake or key).
#[test]
fn the_toy_phone_restores_at_every_sync_point() {
    let points = [5_000, 20_001, 20_500, 121_500, 150_000, 190_000, 205_000, 260_000];
    let mut whole = machine(phone::toy_phone());
    for at in points {
        whole.add_point(at, None).unwrap();
    }
    let mut ws = Session::default();
    let saves = run_to(&mut whole, &mut ws, END);
    let up = 180_000 + phone::POWER_UP_STEPS;
    assert_eq!(
        saves.iter().map(|s| s.0).collect::<Vec<_>>(),
        [5_000, 20_001, 20_500, 180_000, 181_000, up, 205_000, 260_000],
        "a save at every point"
    );
    let end = whole.save().unwrap();
    for (at, file) in &saves {
        let mut m = machine(phone::toy_phone());
        let mut s = Session::default();
        m.restore(file, &ID, "toy.snap").unwrap();
        assert_eq!(m.steps(), *at);
        assert!(run_to(&mut m, &mut s, END).is_empty());
        assert!(m.save().unwrap() == end, "restored at {at}: the end differs");
        let after: Vec<(u64, u64)> = ws.shots.iter().copied().filter(|(t, _)| t > at).collect();
        assert_eq!(s.shots, after, "restored at {at}: the screenshots from there");
    }
}

/// The fast variants (the quiet window, the sleep skip, the off branch's jumps) equal the general step alone in state
/// and screenshots.
#[test]
fn the_fast_variants_equal_the_general_step() {
    let mut fast = machine(phone::toy_phone());
    let mut fs = Session::default();
    assert!(run_to(&mut fast, &mut fs, END).is_empty());
    let mut general = machine(phone::toy_phone());
    general.set_general_only(true);
    let mut gs = Session::default();
    assert!(run_to(&mut general, &mut gs, END).is_empty());
    assert!(fast.save().unwrap() == general.save().unwrap(), "the same end");
    assert_eq!((&fs.shots, &fs.events), (&gs.shots, &gs.events));
    assert!(fast.stats().sleep_skips > 0 && general.stats().sleep_skips == 0);
}

/// The audit holds the toy's due function: the full audit from a key's handling through a timer tick with the cursor's
/// paint (a due function 500 steps late is caught at the skip over the tick, measured), and the sampled audit over the
/// whole scenario, switch-off and reboot included.
#[test]
fn the_audit_holds_the_toy_phones_due() {
    let audited = |audit: Audit, from: u64, until: u64| {
        let mut m = machine(phone::toy_phone());
        let mut s = Session::default();
        assert!(run_to(&mut m, &mut s, from).is_empty());
        m.audit_mode(audit);
        assert!(run_to(&mut m, &mut s, until).is_empty(), "{audit:?}");
        let mut plain = machine(phone::toy_phone());
        assert!(run_to(&mut plain, &mut Session::default(), until).is_empty());
        assert!(
            m.save().unwrap() == plain.save().unwrap(),
            "{audit:?}: the audit changes nothing"
        );
        m.stats().audited
    };
    assert!(audited(Audit::Full, 20_001, 40_000) > 0);
    let sampled = Sampling {
        every: 8,
        extra: 2,
        batch_every: 0,
        seed: 0x70_7E,
        exclude: &[],
    };
    assert!(audited(Audit::Sampled(sampled), 0, END) > 0);
}

/// The machine reads the toy's surface and inspectors: the display as the screenshots took it, the scalar parts it
/// declares and no other, its two lights, no stream or medium, and its memory, registers and counters.
#[test]
fn the_toy_phone_answers_its_surface_and_its_inspectors() {
    let mut m = machine(phone::toy_phone());
    let mut s = Session::default();
    assert!(run_to(&mut m, &mut s, 110_000).is_empty());
    // its displays: two, the glass as the screenshots hash it, 96 × 65 in RGB565 (the boot's COLMOD), then the cover's
    assert_eq!(m.displays(), 2);
    let (node, d) = m.display(0).expect("a display");
    assert_eq!((node, d.size(), d.format()), (0, (96, 65), PixelFormat::Rgb565));
    assert_eq!(d.generation(), m.nodes()[0].lcd().fb_generation);
    assert_eq!(frame_hash(d), m.nodes()[0].lcd().screen_hash());
    assert_eq!(
        s.shots.last().map(|x| x.1),
        Some(frame_hash(d)),
        "the last screenshot is the glass"
    );
    // the cover's strip: a bar of the keypad's queued key events, drawn when read
    let (node, cover) = m.display(1).expect("the cover's display");
    assert_eq!(
        (node, cover.size(), cover.format()),
        (0, phone::COVER, PixelFormat::Rgb444)
    );
    let queued = m.nodes()[0].key_events().0;
    assert_eq!(cover.generation(), u64::from(queued));
    let mut px = vec![0u8; 16 * 8 * 3];
    assert!(cover.rgb888(&mut px) && !cover.rgb888(&mut [0u8; 3]));
    let lit = px.chunks_exact(3).take(16).filter(|p| p[0] == 0xFF).count();
    assert_eq!(lit, (queued as usize).min(16));
    assert!(m.display(2).is_none());
    // it answers what it declares: its outputs' power, vibra and supply
    let toy = &m.nodes()[0];
    assert_eq!(
        toy.answers(),
        SurfaceParts::POWERED
            .with(SurfaceParts::VIBRA)
            .with(SurfaceParts::SUPPLY)
    );
    assert_eq!(toy.answers(), SurfaceParts::of(toy), "it answers what it declares");
    // its panel: powered and still, rails up, its cell; nothing it does not model
    let p = m.panel();
    let sup = p.supply.expect("its supply");
    assert!(p.powered == Some(true) && sup.rails);
    assert_eq!(p.vibra, Some(Vibra::default()), "it buzzes only while it powers up");
    assert_eq!(sup.battery_mv, phone::CELL_MV);
    assert!(p.tone.is_none() && p.headset.is_none() && p.sim.is_none());
    assert_eq!(
        (m.sounds(), m.microphones(), m.cameras()),
        (0, 0, 0),
        "no stream of any kind"
    );
    assert!(m.media().is_empty());
    // its lights, each with its node: the display's, lit, and the charge light, red and dark
    let lit: Vec<_> = m
        .lights()
        .iter()
        .map(|(n, l)| (*n, l.id, l.kind, l.level, l.rgb))
        .collect();
    assert_eq!(
        lit,
        [
            (0, phone::DISPLAY_LIGHT, LightKind::Display, 100, None),
            (0, phone::CHARGE_LIGHT, LightKind::Signal, 0, Some(phone::CHARGE_RGB))
        ]
    );
    // its inspectors: listed in its order, each read
    let kinds: Vec<(usize, &str, InspectorKind)> = m.inspectors().iter().map(|(n, i)| (*n, i.at, i.kind)).collect();
    assert_eq!(
        kinds,
        [
            (0, "ram", InspectorKind::Memory),
            (0, "cpu", InspectorKind::Registers),
            (0, "toy", InspectorKind::Counters)
        ]
    );
    let Some(Inspection::Memory { base, bytes }) = m.inspect(0, "ram", "memory") else {
        panic!("its memory")
    };
    assert_eq!(
        (base, &bytes[..4]),
        (0, &(key::DIGIT_0 + 1).to_be_bytes()[..]),
        "the key log"
    );
    let Some(Inspection::Registers(regs)) = m.inspect(0, "cpu", "registers") else {
        panic!("its registers")
    };
    assert_eq!(regs.iter().find(|r| r.name == "places").map(|r| r.value), Some(3));
    let Some(Inspection::Counters(counts)) = m.inspect(0, "toy", "counters") else {
        panic!("its counters")
    };
    assert_eq!(counts.iter().find(|c| c.0 == "key events").map(|c| c.1), Some(6));
    assert!(m.inspect(0, "cpu", "memory").is_none() && m.inspect(1, "ram", "memory").is_none());
    // switched off: outputs unpowered, rails down, the display's light dark. The run lands where the off branch does,
    // at the power key's press (step 180,000), which starts the power-up sequence: the toy buzzes until it ends
    assert!(run_to(&mut m, &mut s, 121_500).is_empty());
    let p = m.panel();
    assert!(p.powered == Some(false) && !p.supply.unwrap().rails);
    assert_eq!(m.lights().iter().map(|(_, l)| l.level).collect::<Vec<u8>>(), [0, 0]);
    assert_eq!(m.steps(), 180_000);
    assert_eq!(
        p.vibra,
        Some(Vibra {
            on: true,
            level: phone::BUZZ_LEVEL
        })
    );
    // on again: powered, lit and still
    assert!(run_to(&mut m, &mut s, 210_000).is_empty());
    let p = m.panel();
    assert_eq!((p.powered, p.vibra), (Some(true), Some(Vibra::default())));
    assert_eq!(m.lights().iter().map(|(_, l)| l.level).collect::<Vec<u8>>(), [100, 0]);
}

/// The light-edge drain keeps the changes a reader of the lights misses between two looks (a charge-light flash, the
/// display's light off and on): each with its step, each node's oldest first, drained once. The record is bounded
/// (the newest kept), is not state, and a load clears it.
#[test]
fn a_flash_between_two_looks_is_in_the_drain() {
    let charger = |at, how| InputEvent {
        at,
        node: NodeId(0),
        input: Input::Plug {
            id: key::CHARGER as u16,
            how,
        },
        wake: None,
        from: InputFrom::Script,
    };
    let mut keys = script();
    keys.extend([charger(40_000, PlugHow::In), charger(41_000, PlugHow::Out)]);
    let levels = |m: &M| -> Vec<(&'static str, u8)> { m.lights().iter().map(|(_, l)| (l.id, l.level)).collect() };
    let edge = |step, light, level| (0, LightEdge { step, light, level });
    let mut m = machine_with(phone::toy_phone(), &keys, END);
    m.add_point(60_000, None).unwrap();
    let mut s = Session::default();
    // the first look: lit, the charger out; nothing has changed yet
    assert!(run_to(&mut m, &mut s, 30_000).is_empty());
    let first = levels(&m);
    assert_eq!(first, [(phone::DISPLAY_LIGHT, 100), (phone::CHARGE_LIGHT, 0)]);
    let mut edges = Vec::new();
    m.light_edges(&mut edges);
    assert!(edges.is_empty());
    // the second look shows the same lights; only the drain has the charge light's flash, with its steps
    let saves = run_to(&mut m, &mut s, 110_000);
    assert_eq!(levels(&m), first);
    m.light_edges(&mut edges);
    assert_eq!(
        edges,
        [
            edge(40_000, phone::CHARGE_LIGHT, 100),
            edge(41_000, phone::CHARGE_LIGHT, 0)
        ]
    );
    // drained once
    edges.clear();
    m.light_edges(&mut edges);
    assert!(edges.is_empty());
    // switched off at the power key and on again by it: lit at this look as at the last, dark in between
    assert!(run_to(&mut m, &mut s, 210_000).is_empty());
    assert_eq!(levels(&m), first);
    m.light_edges(&mut edges);
    let up = 180_000 + phone::POWER_UP_STEPS;
    assert_eq!(
        edges.iter().map(|(n, e)| (*n, e.light, e.level)).collect::<Vec<_>>(),
        [(0, phone::DISPLAY_LIGHT, 0), (0, phone::DISPLAY_LIGHT, 100)]
    );
    let (off, on) = (edges[0].1.step, edges[1].1.step);
    assert!((120_000..121_500).contains(&off), "switched off at {off}");
    assert_eq!(on, up, "on again at the power-up sequence's end");
    // the record is bounded: of 20 moves of the charger with no drain between, the newest are kept
    let toggle = Input::Plug {
        id: key::CHARGER as u16,
        how: PlugHow::Toggle,
    };
    for _ in 0..20 {
        assert!(matches!(m.node_mut(0).input(&toggle), Applied::Done { .. }));
    }
    edges.clear();
    m.light_edges(&mut edges);
    assert_eq!(edges.len(), phone::LIGHT_EDGES);
    // the 5th move is the oldest kept (the charger in), the 20th the newest (out again)
    assert_eq!((edges[0].1.level, edges[phone::LIGHT_EDGES - 1].1.level), (100, 0));
    assert!(edges.iter().all(|(n, e)| *n == 0 && e.light == phone::CHARGE_LIGHT));
    // no state: the run saves the same bytes as one nothing was drained from
    assert!(run_to(&mut m, &mut s, END).is_empty());
    let mut undrained = machine_with(phone::toy_phone(), &keys, END);
    let mut us = Session::default();
    assert!(run_to(&mut undrained, &mut us, END).is_empty());
    assert!(m.save().unwrap() == undrained.save().unwrap(), "the drain is no state");
    // a load clears the record: edges recorded before a restore belong to another run
    assert_eq!(saves.iter().map(|s| s.0).collect::<Vec<_>>(), [60_000]);
    undrained.restore(&saves[0].1, &ID, "toy.snap").unwrap();
    edges.clear();
    undrained.light_edges(&mut edges);
    assert!(edges.is_empty(), "{edges:?}");
}

/// Every input kind goes through the machine's queue to item 17a and the toy's `PhoneIo::input`, landing at its step in
/// queue order; the toy's controls show what was done; an input the toy lacks is `Unsupported`.
#[test]
fn every_kind_of_input_reaches_the_toy_at_its_step() {
    let on = |at, input| InputEvent {
        at,
        node: NodeId(0),
        input,
        wake: None,
        from: InputFrom::Script,
    };
    let plug = |how| Input::Plug {
        id: key::CHARGER as u16,
        how,
    };
    let touch = |x, y, down| Input::Pointer {
        surface: control::GLASS,
        contact: 0,
        x,
        y,
        down,
    };
    let lid = |position| Input::Switch {
        id: control::LID,
        position,
    };
    let script = [
        on(1_000, lid(1)),
        on(2_000, plug(PlugHow::In)),
        on(2_000, plug(PlugHow::In)), // in already: nothing moves
        on(
            3_000,
            Input::Step {
                id: control::WHEEL,
                detents: 3,
            },
        ),
        on(
            3_000,
            Input::Step {
                id: control::WHEEL,
                detents: -5,
            },
        ),
        on(4_000, touch(10, 20, true)),
        on(
            5_000,
            Input::Medium {
                slot: control::CARD,
                present: true,
            },
        ),
        on(
            6_000,
            Input::Key {
                id: (key::DIGIT_0 + 4) as u16,
                down: true,
            },
        ),
        on(
            6_500,
            Input::Key {
                id: (key::DIGIT_0 + 4) as u16,
                down: false,
            },
        ),
        // what the toy lacks: another switch, a cell off its glass, a second contact, a sensor, an unknown key
        on(7_000, Input::Switch { id: 9, position: 1 }),
        on(7_000, touch(96, 0, true)),
        on(
            7_000,
            Input::Pointer {
                surface: control::GLASS,
                contact: 1,
                x: 1,
                y: 1,
                down: true,
            },
        ),
        on(7_000, Input::Sensor { id: 0, value: 1 }),
        on(7_000, Input::Key { id: 0x7F, down: true }),
        on(8_000, plug(PlugHow::Toggle)),
    ];
    let mut m = machine_with(phone::toy_phone(), &script, 20_000);
    let mut s = Session::default();
    assert!(run_to(&mut m, &mut s, 4_500).is_empty());
    assert_eq!(
        m.nodes()[0].controls(),
        Controls {
            charger: true,
            lid: 1,
            wheel: -2,
            pointer: Some((10, 20)),
            card: false,
        },
        "at 4,500: the lid, the charger, the wheel and the glass; the card not yet"
    );
    assert!(run_to(&mut m, &mut s, 20_000).is_empty());
    assert_eq!(
        m.nodes()[0].controls(),
        Controls {
            charger: false,
            lid: 1,
            wheel: -2,
            pointer: Some((10, 20)),
            card: true,
        }
    );
    // each at its step, in the order queued, with what the toy did
    let done = Applied::Done { line: None };
    let said = |text: &str| Applied::Done {
        line: Some(text.to_owned()),
    };
    let want: Vec<(u64, Applied)> = vec![
        (1_000, done.clone()),
        (2_000, said("toy       charger in")),
        (2_000, Applied::Nothing),
        (3_000, done.clone()),
        (3_000, done.clone()),
        (4_000, done.clone()),
        (5_000, done.clone()),
        (6_000, done.clone()),
        (6_500, done.clone()),
        (7_000, Applied::Unsupported),
        (7_000, Applied::Unsupported),
        (7_000, Applied::Unsupported),
        (7_000, Applied::Unsupported),
        (7_000, Applied::Unsupported),
        (8_000, said("toy       charger out")),
    ];
    let got: Vec<(u64, Applied)> = s.applied.iter().map(|(at, _, _, did)| (*at, did.clone())).collect();
    assert_eq!(got, want);
    let inputs: Vec<Input> = s.applied.iter().map(|a| a.2).collect();
    assert_eq!(inputs, script.map(|e| e.input));
    assert!(s.applied.iter().all(|a| a.1 == 0));
    // the key went through the keypad: the program painted its block
    assert!(cells_of(&m.nodes()[0], phone::key_colour(key::DIGIT_0 + 4)) > 0);
}

/// The 9500's inputs on two toys shaped as its nodes (the modem with the supply, the application engine with the face)
/// each reach the node they name and no other: the power key and the charger the modem (the 9500's power key is on the
/// CMT's power chip), the face's inputs the application node. A lid both nodes read is two events; an input sent to a
/// node without it is `Unsupported`. Driven at the runner: the step holds one node.
#[test]
fn the_9500s_inputs_go_to_the_node_each_is_wired_to() {
    let cmt = phone::toy_phone().with_surfaces(Surfaces::MODEM);
    let ape = phone::toy_phone().with_surfaces(Surfaces::APPLICATION);
    let mut nodes = [cmt, ape];
    let (modem, application) = (NodeId(0), NodeId(1));
    let on = |node, input| InputEvent {
        at: 7,
        node,
        input,
        wake: None,
        from: InputFrom::Script,
    };
    let power = Input::Key {
        id: key::POWER as u16,
        down: true,
    };
    let digit = Input::Key {
        id: (key::DIGIT_0 + 5) as u16,
        down: true,
    };
    let charger = Input::Plug {
        id: key::CHARGER as u16,
        how: PlugHow::Toggle,
    };
    let lid = Input::Switch {
        id: control::LID,
        position: 1,
    };
    let touch = Input::Pointer {
        surface: control::GLASS,
        contact: 0,
        x: 3,
        y: 4,
        down: true,
    };
    let due = [
        on(modem, power),
        on(application, digit),
        on(modem, charger),
        // a switch both nodes are handed: one event a node; the modem has no lid
        on(modem, lid),
        on(application, lid),
        on(application, touch),
        // each sent to the other node: not that node's
        on(application, power),
        on(modem, digit),
        on(application, charger),
        // a node the machine does not hold
        on(NodeId(2), digit),
    ];
    let mut s = Session::default();
    let mut shot_gen = 0;
    let mut f = Fire {
        cadence: Cadence::Keys,
        steps: 7,
        now: Time::ZERO,
        tick: 0,
        off: false,
        inputs: &due,
        shot_gen: &mut shot_gen,
    };
    assert_eq!(s.fire(&mut nodes, &mut f), Flow::Go);
    let done = Applied::Done { line: None };
    let did: Vec<(u8, Applied)> = s.applied.iter().map(|(_, n, _, d)| (*n, d.clone())).collect();
    assert_eq!(
        did,
        [
            (0, done.clone()),
            (1, done.clone()),
            (
                0,
                Applied::Done {
                    line: Some(String::from("toy       charger in"))
                }
            ),
            (0, Applied::Unsupported),
            (1, done.clone()),
            (1, done.clone()),
            (1, Applied::Unsupported),
            (0, Applied::Unsupported),
            (1, Applied::Unsupported),
            (2, Applied::Unsupported),
        ]
    );
    let [cmt, ape] = &nodes;
    assert_eq!(
        cmt.controls(),
        Controls {
            charger: true,
            ..Controls::default()
        },
        "the modem: the charger, nothing of the face"
    );
    assert_eq!(
        ape.controls(),
        Controls {
            lid: 1,
            pointer: Some((3, 4)),
            ..Controls::default()
        },
        "the application node: the lid and the glass, no charger"
    );
    // each keypad took its own key and not the other's
    let key_events = |n: &ToyPhone| match n.inspect("toy", "counters") {
        Some(Inspection::Counters(c)) => c.iter().find(|c| c.0 == "key events").map(|c| c.1),
        _ => None,
    };
    assert_eq!((key_events(cmt), key_events(ape)), (Some(1), Some(1)));
}

/// A two-node phone's surface as the product catalog has it (`dct4/7710-rm12`, `dct4/9500-ra2`, `bb5/n70-rm84`): the
/// headless modem node (`cmt`) with the power chip answers the outputs' power, the vibra, the display's light and the
/// supply; the application node (`ape`) has the display and the face's inputs. Each panel part comes from the node
/// that has it, in either order; lights, displays and inspectors concatenate in node order; two nodes that answer one
/// part are a refused board (`BoardSurface::of` in the assembly). Read, not stepped.
#[test]
fn a_two_node_phones_parts_come_from_the_nodes_that_answer_them() {
    type Pair = M;
    let pair = |a: Surfaces, b: Surfaces, ids: [&str; 2]| -> Pair {
        let cfg = MachineConfig {
            layout: Layout::Tree {
                node_prefixes: ids.map(String::from).to_vec(),
            },
            step: None,
            ..MachineConfig::stepped(phone::TIME_BASE)
        };
        let toys = vec![phone::toy_phone().with_surfaces(a), phone::toy_phone().with_surfaces(b)];
        Machine::new(toys, cfg).expect("two toys")
    };
    let answers = |m: &Pair| -> Vec<SurfaceParts> { m.nodes().iter().map(PhoneIo::answers).collect() };
    let lights = |m: &Pair| -> Vec<(usize, &'static str, LightKind)> {
        m.lights().iter().map(|(n, l)| (*n, l.id, l.kind)).collect()
    };
    let outputs = SurfaceParts::POWERED.with(SurfaceParts::VIBRA);

    // the modem node first (the 7710: its vibra, its lights' supply and its headset's lines are the CMT's power chip's)
    let m = pair(Surfaces::MODEM, Surfaces::APPLICATION, ["cmt", "ape"]);
    assert_eq!(answers(&m), [outputs.with(SurfaceParts::SUPPLY), SurfaceParts::NONE]);
    assert_eq!(SurfaceParts::twice(&answers(&m)), None, "each part once");
    let p = m.panel();
    assert_eq!(
        (p.powered, p.vibra),
        (Some(true), Some(Vibra::default())),
        "the outputs: the modem node's"
    );
    assert_eq!(
        p.supply.map(|s| s.battery_mv),
        Some(phone::CELL_MV),
        "the supply: the modem node's"
    );
    assert!(
        p.tone.is_none() && p.headset.is_none() && p.sim.is_none(),
        "what no node answers is not there"
    );
    assert_eq!(
        lights(&m),
        [
            (0, phone::DISPLAY_LIGHT, LightKind::Display),
            (0, phone::CHARGE_LIGHT, LightKind::Signal)
        ]
    );
    // the lists: the displays the application node's (the modem is headless); each node's inspectors, in node order
    assert_eq!(m.displays(), 2);
    assert_eq!(m.display(0).map(|(n, d)| (n, d.size())), Some((1, (96, 65))));
    let nodes: Vec<usize> = m.inspectors().iter().map(|(n, _)| *n).collect();
    assert_eq!(nodes, [0, 0, 0, 1, 1, 1]);

    // the same two the other way round: the same panel, and the lists follow the nodes
    let r = pair(Surfaces::APPLICATION, Surfaces::MODEM, ["ape", "cmt"]);
    assert_eq!(r.panel(), p);
    assert_eq!(lights(&r).iter().map(|l| l.0).collect::<Vec<_>>(), [1, 1]);
    assert_eq!(r.display(0).map(|(n, _)| n), Some(0));

    // lights on both nodes (the N70: the display and keypad lights on the modem's power chip, the camera flash on the
    // application node): here the outputs with the face and the charge light with the modem; the list holds both
    // nodes' lights in node order, and the panel is the same
    let (face, supply) = (
        Surfaces {
            face: true,
            outputs: true,
            supply: false,
        },
        Surfaces {
            face: false,
            outputs: false,
            supply: true,
        },
    );
    let n = pair(supply, face, ["cmt", "ape"]);
    assert_eq!(answers(&n), [SurfaceParts::SUPPLY, outputs]);
    assert_eq!(
        lights(&n),
        [
            (0, phone::CHARGE_LIGHT, LightKind::Signal),
            (1, phone::DISPLAY_LIGHT, LightKind::Display)
        ]
    );
    assert_eq!(n.panel(), p);

    // two nodes that both answer a part: a board refused, the part named with the two
    let both = pair(Surfaces::MODEM, supply, ["cmt", "ape"]);
    assert_eq!(
        SurfaceParts::twice(&answers(&both)),
        Some((SurfaceParts::SUPPLY, "the supply", 0, 1))
    );
    let both = pair(Surfaces::APPLICATION, Surfaces::ALL, ["ape", "cmt"]);
    assert_eq!(
        SurfaceParts::twice(&answers(&both)),
        None,
        "an application node answers no scalar part"
    );
    let both = pair(face, Surfaces::ALL, ["ape", "cmt"]);
    assert_eq!(
        SurfaceParts::twice(&answers(&both)),
        Some((SurfaceParts::POWERED, "the outputs' power", 0, 1))
    );
}

/// D4SN version 4: a machine with more than one medium writes the media's rows after the identity list (`machine`
/// section version 3); its snapshots load back into a machine of the same media, byte for byte; a snapshot of other
/// media is refused by the medium's name; versions 3 and 4 refuse each other's files. A one-medium machine writes
/// version 3, its `machine` section version 2.
#[test]
fn a_machine_with_two_media_writes_version_4_with_its_rows() {
    use ngfxe_emu_machine::{MediumRow, MediumSource};
    let rows = |nand: u64| {
        vec![
            MediumRow {
                slot: String::from("toy.nor"),
                source: MediumSource::Laid,
                len: 16,
                digest: 0x1111,
            },
            MediumRow {
                slot: String::from("toy.nand"),
                source: MediumSource::Laid,
                len: 32,
                digest: nand,
            },
        ]
    };
    let four = |nand: u64| -> M {
        let mut m = Machine::stepped(
            phone::toy_phone(),
            MachineConfig {
                snapshot: D4snVersion::V4,
                ..MachineConfig::stepped(phone::TIME_BASE)
            },
        )
        .expect("the toy phone builds");
        m.set_media_rows(rows(nand));
        m.set_identity(identity());
        m.set_run_end(Some(END));
        m
    };
    let mut m = four(0x2222);
    assert_eq!(m.d4sn_version(), d4sn::VERSION_4);
    assert_eq!(names(&m)[0], "machine");
    assert_eq!(
        m.registry().entries()[0].version,
        ngfxe_emu_machine::machine::MACHINE_SECTION_V4
    );
    assert_eq!(
        m.media_rows().cloned().collect::<Vec<_>>(),
        rows(0x2222),
        "the rows kept beside the list"
    );
    let mut s = Session::default();
    assert!(run_to(&mut m, &mut s, 50_000).is_empty());
    let file = m.snapshot(ID).unwrap();
    assert_eq!(d4sn::version_of(&file), Some(4));
    let mut twin = four(0x2222);
    twin.restore(&file, &ID, "toy.snap").unwrap();
    assert_eq!(twin.save().unwrap(), m.save().unwrap());
    // another NAND: refused by its name, before the node is touched
    let mut other = four(0x3333);
    let e = other.restore(&file, &ID, "toy.snap").expect_err("another NAND");
    let why = format!("{e:?}");
    assert!(
        why.contains("toy.nand's bytes as the run started (their FNV-1a-64) is 8738 (0x2222) in the snapshot and 13107 (0x3333) in this machine"),
        "{why}"
    );
    // a version-3 machine and a version-4 file, either way round: refused by the version
    let mut three = machine_with(phone::toy_phone(), &[], END);
    assert_eq!(three.d4sn_version(), d4sn::VERSION_3);
    assert_eq!(
        three.registry().entries()[0].version,
        ngfxe_emu_machine::machine::MACHINE_SECTION_V3
    );
    let e = three.restore(&file, &ID, "toy.snap").expect_err("a version-4 file");
    assert!(format!("{e:?}").contains("toy.snap is a version 4 snapshot; this machine's are version 3"));
    let v3 = three.snapshot(ID).unwrap();
    assert_eq!(d4sn::version_of(&v3), Some(3));
    let e = four(0x2222)
        .restore(&v3, &ID, "toy.snap")
        .expect_err("a version-3 file");
    assert!(format!("{e:?}").contains("toy.snap is a version 3 snapshot; this machine's are version 4"));
    assert_eq!(three.media_rows().count(), 0, "a one-medium machine carries no row");
}

/// A load into a running machine drops the session's keys still to come, those it had already applied after the
/// loaded step among them: a page loads held states one after another into one phone, and a key pressed after one
/// held state's step must not come again after the next load. The script's keys after that step come again, as a
/// `--snapshot-in` run takes them.
#[test]
fn a_load_drops_the_sessions_keys_after_its_step_and_keeps_the_scripts() {
    let nine = key::DIGIT_0 + 9;
    let one = key::DIGIT_0 + 1;
    let by_session = |at: u64, down: bool| InputEvent {
        from: InputFrom::Session,
        ..edge(at, nine, down, None)
    };
    let presses = |s: &Session, code: u32| {
        s.applied
            .iter()
            .filter(|(_, _, i, _)| matches!(i, Input::Key { id, down: true } if u32::from(*id) == code))
            .count()
    };
    let mut m = machine(phone::toy_phone());
    m.add_point(10_000, None).unwrap();
    let mut s = Session::default();
    let saves = run_to(&mut m, &mut s, 25_000);
    assert_eq!(saves.len(), 1, "the held state at 10,000");
    // the session's press at 30,000, applied
    m.push_input(by_session(30_000, true));
    m.push_input(by_session(31_000, false));
    assert!(run_to(&mut m, &mut s, 40_000).is_empty());
    assert_eq!((presses(&s, nine), presses(&s, one)), (1, 1));
    // the held state loaded, and the session's own pending keys dropped as the session drops them after a load
    m.restore(&saves[0].1, &ID, "toy.snap").unwrap();
    m.retain_inputs(|e| e.from != InputFrom::Session);
    assert!(run_to(&mut m, &mut s, 60_000).is_empty());
    assert_eq!(
        presses(&s, nine),
        1,
        "the session's press at 30,000 does not come again after the load"
    );
    assert_eq!(presses(&s, one), 2, "the script's press at 20,000 comes again");
}
