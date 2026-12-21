// SPDX-License-Identifier: MPL-2.0

//! The section shapes' golden (`tests/golden/schema/shapes.tsv`, columns in `HEADER`): every section a registered
//! board's machine saves, and every section the same node saves as one of two nodes beside the toy phone node. No
//! firmware: the machines are built on the synthetic trial's program or a blank die and run no step, so the check is
//! in every tier.
//!
//! A line that differs fails, printed old and new with the rule it breaks: a shape that moves takes a new version, and
//! a version does not move with the same shape in a refactor. `NGFXE_TRIAL_RECORD=<a directory outside the tree>`
//! writes a fresh table there. A golden move names each line it moves old → new.
//!
//! With the TIKU trials enabled, a second table (shapes-tiku.tsv) checks those boards on a synthetic little-endian
//! image, with their own DSP modes; with the WD2 trials a third (shapes-wd2.tsv) checks theirs on a synthetic core. The
//! original UPP table and the two-node proof run in every build.

#![allow(clippy::print_stderr)]

use ngfxe_emu_testkit::synthetic;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ngfxe_assembly::WorldOptions;
use ngfxe_assembly::world::upp_network;
use ngfxe_catalogue::{CATALOGUE, FirmwareIdentity, resolve};
use ngfxe_desc::ConnectorKind;
use ngfxe_emu_core::build::{Accel, BootState, LaidMedia, NodeBuildOptions};
use ngfxe_emu_core::{
    AgentId, AgentInfo, DiagEvent, Jump, Node, NodeClock, PowerMode, PowerNote, PowerWake, ResetNote, RunExit,
    SectionDecl, StepNode, Time,
};
use ngfxe_emu_machine::{Audit, Cadences, Layout, Machine, MachineConfig, SectionOwner};
use ngfxe_emu_session::{Session, SessionInputs};
use ngfxe_emu_state::Visitor;
use ngfxe_emu_state::d4sn::{self, D4snVersion};
use ngfxe_emu_state::schema::{self, Schema};
use ngfxe_emu_testkit::phone::{self, ToyPhone};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::board::{BoardFacts, board_facts};
use ngfxe_node_upp::config::{DspSetup, MemoryMap, UppOptions};
use ngfxe_node_upp::lle::one_fabric::DspFabricConfig;
use ngfxe_node_upp::surface::NOR;
use ngfxe_testkit::{golden, scratch};

const GOLDEN: &str = include_str!("../golden/schema/shapes.tsv");
const RECORD: &str = "shapes.tsv";

/// The modes each registered UPP board is built in: the four DSP implementations, and two with every optional part on, so
/// every section the node can register is in the golden.
const MODES: [(&str, &[&str]); 6] = [
    ("hle", &["--dsp", "hle"]),
    ("null", &["--dsp", "null"]),
    ("lle", &["--dsp", "lle"]),
    ("shadow", &["--dsp", "shadow"]),
    (
        "hle+all",
        &[
            "--dsp",
            "hle",
            "--battery",
            "50",
            "--net",
            "gprs=1,internet=host,poc=on,relay=on,stream=on,services=on,broadcast=on,mail=on,sync=on",
        ],
    ),
    (
        "lle+all",
        &[
            "--dsp",
            "lle",
            "--battery",
            "50",
            "--net",
            "gprs=1,internet=host,poc=on,relay=on,stream=on,services=on,broadcast=on,mail=on,sync=on",
        ],
    ),
];

/// The Pop-Port's accessory line fitted with nothing on it, as the apps make every phone that knows accessories, on the
/// boards that have it ([`has_the_line`]). The golden holds what the line adds to `lle` there, and the order.
const PORT: (&str, &[&str]) = ("lle+port", &["--dsp", "lle", "--fit", "pop-port=empty"]);

/// The machines in one recorded table. Each family has its own flash layout and supported modes.
struct Cases {
    family: &'static str,
    modes: &'static [(&'static str, &'static [&'static str])],
    /// Whether the family's node fits the Pop-Port's accessory line.
    port: bool,
    image: fn() -> Vec<u8>,
    header: &'static str,
    two_nodes: bool,
}

impl Cases {
    fn boards(&self) -> Vec<&'static str> {
        CATALOGUE
            .families
            .iter()
            .filter(|f| f.name == self.family)
            .flat_map(|f| f.products)
            .flat_map(|p| p.boards)
            .map(|b| b.id)
            .collect()
    }
}

const UPP: Cases = Cases {
    family: "upp",
    modes: &MODES,
    port: true,
    image: synthetic::synthetic_image,
    header: HEADER,
    two_nodes: true,
};

#[cfg(feature = "tiku")]
const TIKU: Cases = Cases {
    family: "tiku",
    modes: &[
        ("null", &["--dsp", "null"]),
        ("lle", &["--dsp", "lle"]),
        (
            "lle+all",
            &[
                "--dsp",
                "lle",
                "--net",
                "gprs=1,internet=host,poc=on,relay=on,stream=on,services=on,broadcast=on,mail=on,sync=on",
            ],
        ),
    ],
    port: true,
    image: || {
        use ngfxe_testkit::synth::tiku::{TikuSpec, image};
        image(&TikuSpec::typical(7))
    },
    header: "# TIKU section shapes at reset on synthetic MCU images. Columns and order as in shapes.tsv.\n\
             # Modes are null, lle and lle+all (GPRS, host internet, push to talk, relay, streaming, services,\n\
             # broadcast, mail and Sync), and lle+port, what the Pop-Port's accessory line adds to lle.\n\
             # Re-record with NGFXE_TRIAL_RECORD and the tiku feature on tests/tests/section_shapes.rs.\n",
    two_nodes: false,
};

#[cfg(feature = "wd2")]
const WD2: Cases = Cases {
    family: "wd2",
    modes: &[
        ("lle", &["--dsp", "lle"]),
        (
            "lle+all",
            &[
                "--dsp",
                "lle",
                "--battery",
                "50",
                "--net",
                "gprs=1,internet=host,poc=on,relay=on,stream=on,services=on,mail=on",
            ],
        ),
    ],
    port: false,
    image: || ngfxe_testkit::synth::wd2::core(7).file,
    header: "# WD2 section shapes at reset on a synthetic core. Columns and order as in shapes.tsv.\n\
             # Modes are lle and lle+all (a modelled cell, GPRS, host internet, push to talk, relay, streaming,\n\
             # services and mail).\n\
             # Re-record with NGFXE_TRIAL_RECORD and the wd2 feature on tests/tests/section_shapes.rs.\n",
    two_nodes: false,
};

/// The two-node proof's "board" and its modes.
const TWO_NODES: &str = "cmt+ape";
const TWO_NODE_MODES: [&str; 2] = ["hle", "lle"];
/// The registered board whose UPP node the two-node proof builds under `cmt`.
const TWO_NODE_BOARD: &str = "rh20-0901";

/// One section of one machine: the golden's columns except where it holds.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Line {
    /// The node's kind (`Node::kind`), `-` for the machine's own and the caller's sections.
    kind: String,
    /// The id the layout put the node's sections under, `-` where it added none.
    id: String,
    /// The section's name in the snapshot.
    section: String,
    agent: String,
    leaf: String,
    instance: String,
    sub: String,
    version: u32,
    owner: String,
    rows: usize,
    shape: String,
}

impl Line {
    fn cells(&self) -> [String; 11] {
        let dash = |s: &str| if s.is_empty() { String::from("-") } else { s.to_owned() };
        [
            self.kind.clone(),
            self.id.clone(),
            self.section.clone(),
            dash(&self.agent),
            dash(&self.leaf),
            dash(&self.instance),
            dash(&self.sub),
            self.version.to_string(),
            self.owner.clone(),
            self.rows.to_string(),
            self.shape.clone(),
        ]
    }
}

/// A section's static shape: the row count, the digest and the lines (offset, wire kind, element width, count, field
/// name), one per row its visit writes.
fn shape_of(sch: &Schema, section: &str) -> (usize, String, String) {
    let mut text = String::new();
    let mut rows = 0;
    for r in sch.section_rows(section).filter(|r| r.in_layout() && !r.is_section()) {
        let _ = writeln!(text, "{}\t{}\t{}\t{}\t{}", r.offset, r.kind, r.elem, r.count, r.name);
        rows += 1;
    }
    let digest = ngfxe_tests::sha16(&text);
    (rows, digest, text)
}

/// What the machine says of registry entry `i`: the node's kind and index, and the section as it was declared.
fn owner_of<N: StepNode>(m: &Machine<N>, i: usize, name: &str) -> (String, Option<usize>, Option<SectionDecl>) {
    match m
        .section_owner(i)
        .unwrap_or_else(|| panic!("section {i} ({name}) has an owner"))
    {
        SectionOwner::Node { node, decl } => (m.nodes()[node].kind().to_owned(), Some(node), Some(decl)),
        SectionOwner::Extra(decl) | SectionOwner::Link(decl) => (String::from("-"), None, Some(decl)),
        SectionOwner::Machine => (String::from("-"), None, None),
    }
}

/// Every section of a machine as built, in registration order, and the `order` line's names.
fn lines_of<N: StepNode>(m: &Machine<N>, sch: &Schema, ids: &[&str]) -> (Vec<Line>, String) {
    let mut out = Vec::new();
    let mut order: Vec<&str> = Vec::new();
    for (i, e) in m.registry().entries().iter().enumerate() {
        let (kind, node, decl) = owner_of(m, i, &e.name);
        let (rows, shape, _) = shape_of(sch, &e.name);
        let parts = decl.map(|d| d.parts);
        let id = node.map_or("-", |n| ids.get(n).copied().unwrap_or("-"));
        out.push(Line {
            kind,
            id: if id.is_empty() {
                String::from("-")
            } else {
                id.to_owned()
            },
            section: e.name.clone(),
            agent: parts.map_or("", |p| p.agent).to_owned(),
            leaf: parts.map_or(e.name.as_str(), |p| p.leaf).to_owned(),
            instance: parts.map_or("", |p| p.instance).to_owned(),
            sub: parts.map_or("", |p| p.sub).to_owned(),
            version: e.version,
            // the machine's own sections are the machine crate's
            owner: decl.map_or("ngfxe_emu_machine", |d| d.owner).to_owned(),
            rows,
            shape,
        });
        order.push(&e.name);
    }
    (out, order.join(" "))
}

/// `ngfxe run synthetic.img --board BOARD` with `flags`, as a session (nothing is run).
fn open(board: &str, flags: &[&str], image: Vec<u8>) -> Session {
    let mut args = vec!["ngfxe run", "synthetic.img", "--board", board, "--quiet"];
    args.extend_from_slice(flags);
    let mut o = ngfxe_args::native::parse_run(args.iter().map(|s| (*s).to_owned()))
        .unwrap_or_else(|e| panic!("{board} {flags:?}: {e}"));
    o.run.interactive = true;
    let inputs = SessionInputs {
        image: Some(Ok(image)),
        ..SessionInputs::default()
    };
    Session::open(o, inputs).unwrap_or_else(|e| panic!("{board} {flags:?}: {:?}", e.lines))
}

// --- the UPP node as one of two, beside the toy node ---------------------------------------------------------------

/// A registered board's facts.
fn facts(board: &str) -> BoardFacts {
    let r = resolve(&FirmwareIdentity::default(), Some(board)).expect("a registered board");
    board_facts(r.board, r.node, r.silicon, r.companion).expect("the board's facts")
}

/// The UPP node of `bf` on a blank die, with the default options (HLE mode) or (`lle`) LLE mode's.
fn upp_node(bf: &BoardFacts, lle: bool) -> UppNode {
    let o = if lle {
        UppOptions {
            memory: MemoryMap::OneFabric(DspFabricConfig::default()),
            dsp: DspSetup::Lle,
            ..UppOptions::default()
        }
    } else {
        UppOptions::default()
    };
    let die = vec![0xFFu8; bf.flash_bytes as usize].into_boxed_slice();
    // the network its radio camps on, as the assembly builds it for the default world
    let net = upp_network(&WorldOptions::default(), &o, bf.machine_hz).expect("the network");
    UppNode::build(
        bf,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        &o,
        net,
        LaidMedia::one(NOR, die),
        BootState::at(0x0100_0100),
        &Accel::default(),
    )
    .expect("the node builds")
}

/// A node of either kind, as the assembly's `AnyNode` holds a board's nodes.
enum Either {
    Upp(Box<UppNode>),
    Toy(Box<ToyPhone>),
}

macro_rules! each {
    ($self:expr, $n:ident => $e:expr) => {
        match $self {
            Either::Upp($n) => $e,
            Either::Toy($n) => $e,
        }
    };
}

impl Node for Either {
    fn agents(&self) -> &[AgentInfo] {
        each!(self, n => n.agents())
    }
    fn run_agent(&mut self, a: AgentId, limit: Time) -> RunExit {
        each!(self, n => n.run_agent(a, limit))
    }
    fn kind(&self) -> &'static str {
        each!(self, n => n.kind())
    }
    fn device_phase(&mut self, now: Time) {
        each!(self, n => n.device_phase(now));
    }
    fn next_due(&self) -> Time {
        each!(self, n => n.next_due())
    }
    fn sections(&self) -> &[SectionDecl] {
        each!(self, n => n.sections())
    }
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        each!(self, n => n.visit_section(index, v));
    }
    fn loaded(&mut self) {
        each!(self, n => n.loaded());
    }
    fn take_diags(&mut self, out: &mut Vec<DiagEvent>) {
        each!(self, n => n.take_diags(out));
    }
    fn machine_sections_at(&self) -> usize {
        each!(self, n => n.machine_sections_at())
    }
}

/// The step side, which the machine needs though it runs none.
impl StepNode for Either {
    fn clock(&self) -> NodeClock {
        each!(self, n => n.clock())
    }
    fn end_quiet(&mut self, lines_stale: bool) {
        each!(self, n => n.end_quiet(lines_stale));
    }
    fn may_sleep(&self) -> bool {
        each!(self, n => n.may_sleep())
    }
    fn jump(&mut self, k: u64, why: Jump) {
        each!(self, n => n.jump(k, why));
    }
    fn powered(&self) -> bool {
        each!(self, n => n.powered())
    }
    fn power_mode(&self) -> PowerMode {
        each!(self, n => n.power_mode())
    }
    fn power_wake(&self) -> PowerWake {
        each!(self, n => n.power_wake())
    }
    fn off_tick(&mut self) -> Option<&'static str> {
        each!(self, n => n.off_tick())
    }
    fn power_off(&mut self) -> PowerNote {
        each!(self, n => n.power_off())
    }
    fn sw_reset(&mut self) -> Option<ResetNote> {
        each!(self, n => n.sw_reset())
    }
    fn take_stop(&mut self) -> Option<String> {
        each!(self, n => n.take_stop())
    }
}

/// A machine of nodes that nothing runs, in `layout`: no step clock, no runner.
fn unstepped(layout: Layout) -> MachineConfig {
    MachineConfig {
        layout,
        step: None,
        cadences: Cadences::default(),
        extras: Vec::new(),
        audit: Audit::Off,
        snapshot: D4snVersion::V2,
    }
}

/// The ids of the two-node machine's nodes: the modem node and the application node, as the 9500's board names them.
const IDS: [&str; 2] = ["cmt", "ape"];

/// The two-node machine in the tree layout: [`TWO_NODE_BOARD`]'s UPP node as one of two under `cmt`, the toy phone
/// node under `ape`.
fn two_nodes(lle: bool) -> Machine<Either> {
    let bf = BoardFacts {
        sole_node: false,
        ..facts(TWO_NODE_BOARD)
    };
    let nodes = vec![
        Either::Upp(Box::new(upp_node(&bf, lle))),
        Either::Toy(Box::new(phone::toy_phone())),
    ];
    let layout = Layout::Tree {
        node_prefixes: IDS.iter().map(|s| String::from(*s)).collect(),
    };
    Machine::new(
        nodes,
        MachineConfig {
            snapshot: D4snVersion::V3,
            ..unstepped(layout)
        },
    )
    .expect("a UPP node and a toy node under two ids")
}

/// The UPP node of [`TWO_NODE_BOARD`] alone, in the flat one-node layout.
fn one_node(lle: bool) -> Machine<Either> {
    let nodes = vec![Either::Upp(Box::new(upp_node(&facts(TWO_NODE_BOARD), lle)))];
    Machine::new(nodes, unstepped(Layout::Flat)).expect("the node alone")
}

/// A machine's registry buffer and the schema of it (each section's rows).
fn record<N: StepNode>(m: &mut Machine<N>) -> (Vec<u8>, Schema) {
    let reg = m.registry().clone();
    schema::record(&reg, m, d4sn::HEADER_BYTES as u64).expect("the machine saves")
}

/// Each section's payload, by name, in order.
fn payloads(buf: &[u8]) -> Vec<(String, Vec<u8>)> {
    ngfxe_emu_state::registry::Framing::new(buf)
        .map(|f| {
            let f = f.expect("a well-framed registry");
            (f.name_lossy(), buf[f.range].to_vec())
        })
        .collect()
}

/// The section names, in order, of a two-node phone's modem node in HLE mode (the 9500's shape: its CMT is this node
/// crate under `cmt`). The node's id replaces the one-node names' `upp.` group; the processor's section is under its
/// agent, named for its instruction set, the HLE's under the DSP's agent.
const CMT_HLE: &[&str] = &[
    "cmt.ctx",
    "cmt.space",
    "cmt.upp",
    "cmt.ctsi",
    "cmt.pll.DSPPLL",
    "cmt.pll.MCUPLL",
    "cmt.pll.ACCPLL",
    "cmt.bootrom",
    "cmt.cbus",
    "cmt.uem",
    "cmt.uif",
    "cmt.pup",
    "cmt.stwire",
    "cmt.simif",
    "cmt.brain",
    "cmt.resetpath",
    "cmt.accif",
    "cmt.ebusc",
    "cmt.lead3mmi",
    "cmt.dspmif",
    "cmt.scratch",
    "cmt.nor",
    "cmt.lcd",
    "cmt.camera",
    "cmt.sim.card",
    "cmt.sim.minisim",
    "cmt.tea5767",
    "cmt.three_wire",
    "cmt.mdi",
    "cmt.dsp.hle",
    "cmt.net",
    "cmt.osmo",
    "cmt.polldet",
    "cmt.panic",
    "cmt.audio",
    "cmt.outputs",
    "cmt.power",
    "cmt.mcu.arm",
];

/// The toy node's sections beside it.
const APE: &[&str] = &[
    "ape.ctx",
    "ape.space",
    "ape.keypad",
    "ape.lcd",
    "ape.intc",
    "ape.power",
    "ape.timer",
    "ape.mcu.toy-isa",
];

/// A registered board's UPP node as one of two under `cmt` (the 9500's modem node), beside the toy phone node under
/// `ape`: each node's sections are under its id alone, none meeting another; section for section the UPP node saves
/// the shape and bytes of its one-node board; the machine restores.
#[test]
fn the_upp_node_is_saved_under_cmt_beside_the_toy_node() {
    for lle in [false, true] {
        let mut two = two_nodes(lle);
        let names: Vec<String> = two.registry().entries().iter().map(|e| e.name.clone()).collect();
        let n_upp = two.nodes()[0].sections().len();
        // the machine's own first; then each node's sections under its id and no other; none twice
        assert_eq!(names[0], "machine");
        assert_eq!(names.len(), 1 + n_upp + APE.len());
        assert!(names[1..=n_upp].iter().all(|n| n.starts_with("cmt.")), "{names:?}");
        assert_eq!(names[1 + n_upp..], *APE);
        assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len());
        // none of the one-node names: no group, no flat name
        assert!(!names.iter().any(|n| n.contains(".upp.") || n.starts_with("upp.")));
        if lle {
            // LLE mode's: the C55x core and its agent section under the DSP's agent, a copy's sub after its instance
            for n in [
                "cmt.dsp.c55x",
                "cmt.dsp.c55x.agent",
                "cmt.pll.DSPPLL.lle",
                "cmt.dspmif.lle",
                "cmt.lead3.page.0800",
                "cmt.ctsi.dsp",
                "cmt.rf.net",
            ] {
                assert!(names.iter().any(|x| x == n), "{n} in {names:?}");
            }
            assert!(!names.iter().any(|x| x == "cmt.dsp.hle"));
        } else {
            assert_eq!(names[1..=n_upp], *CMT_HLE);
        }

        // section for section: the one-node board's shape and bytes
        let mut one = one_node(lle);
        let of_record: Vec<String> = one.registry().entries().iter().map(|e| e.name.clone()).collect();
        assert_eq!(of_record.len(), n_upp);
        assert!(of_record.iter().any(|n| n == "upp.ctsi") && of_record.iter().any(|n| n == "cpu"));
        let ((two_buf, two_sch), (one_buf, one_sch)) = (record(&mut two), record(&mut one));
        let (two_pay, one_pay) = (payloads(&two_buf), payloads(&one_buf));
        for (i, rec) in of_record.iter().enumerate() {
            let under = &names[1 + i];
            assert_eq!(
                shape_of(&two_sch, under).2,
                shape_of(&one_sch, rec).2,
                "{under} / {rec}: the shape"
            );
            assert_eq!(two_pay[1 + i].0, *under);
            assert_eq!(
                (&one_pay[i].0, &one_pay[i].1),
                (rec, &two_pay[1 + i].1),
                "{under} / {rec}"
            );
            let (SectionOwner::Node { decl: a, .. }, SectionOwner::Node { decl: b, .. }) =
                (two.section_owner(1 + i).unwrap(), one.section_owner(i).unwrap())
            else {
                panic!("a node's section")
            };
            assert_eq!(
                (a.parts, a.version, a.owner),
                (b.parts, b.version, b.owner),
                "{under} / {rec}"
            );
        }

        // the machine restores into a twin, which saves the same
        let mut twin = two_nodes(lle);
        twin.load(&two_buf).expect("the two-node machine restores");
        assert_eq!(twin.save().expect("it saves"), two_buf);
        // ... and a one-node board's snapshot is another machine's: refused, nothing touched
        assert!(twin.load(&one_buf).is_err());
    }
}

// --- the golden --------------------------------------------------------------------------------------------------

/// Where a line holds: the board and the mode.
type Where = (String, String);

/// Whether the board has a Pop-Port whose accessory supply the phone switches: what `--fit pop-port` asks for.
fn has_the_line(board: &str) -> bool {
    let b = CATALOGUE.boards().find(|b| b.id == board).expect("a registered board");
    (b.connectors.iter())
        .filter(|c| c.kind == ConnectorKind::PopPort)
        .any(|c| c.points.iter().any(|p| p.line == "VOUT"))
}

/// Every machine of the golden, as built: its section lines and registration orders, each with the machines it holds
/// on.
#[allow(clippy::type_complexity, reason = "two maps of what holds where")]
fn machines(cases: &Cases) -> (BTreeMap<Line, BTreeSet<Where>>, BTreeMap<String, BTreeSet<Where>>) {
    let mut lines: BTreeMap<Line, BTreeSet<Where>> = BTreeMap::new();
    let mut orders: BTreeMap<String, BTreeSet<Where>> = BTreeMap::new();
    let mut add = |at: Where, got: (Vec<Line>, String)| {
        orders.entry(got.1).or_default().insert(at.clone());
        for l in got.0 {
            lines.entry(l).or_default().insert(at.clone());
        }
    };
    let boards = cases.boards();
    assert!(!boards.is_empty(), "no boards for {}", cases.family);
    let built = |b: &str, (mode, flags): (&str, &[&str])| {
        let mut s = open(b, flags, (cases.image)());
        let (file, sch) = s.schema().unwrap_or_else(|e| panic!("{b} {mode}: {e}"));
        let snap = d4sn::File::parse(&file, "the schema's file").expect("a snapshot");
        assert_eq!(schema::check(&snap, &sch, 8), Vec::<String>::new(), "{b} {mode}");
        lines_of(&s.assembled().machine, &sch, &[])
    };
    for b in boards {
        let mut lle = Vec::new();
        for &(mode, flags) in cases.modes {
            let got = built(b, (mode, flags));
            if mode == "lle" {
                lle.clone_from(&got.0);
            }
            add((b.to_owned(), mode.to_owned()), got);
        }
        if cases.port && has_the_line(b) {
            let (mut lines, order) = built(b, PORT);
            lines.retain(|l| !lle.contains(l));
            add((b.to_owned(), PORT.0.to_owned()), (lines, order));
        }
    }
    if cases.two_nodes {
        for (k, mode) in TWO_NODE_MODES.iter().enumerate() {
            let mut m = two_nodes(k == 1);
            let (_, sch) = record(&mut m);
            add((TWO_NODES.to_owned(), (*mode).to_owned()), lines_of(&m, &sch, &IDS));
        }
    }
    (lines, orders)
}

/// The boards and modes of a `where`, as the golden spells them: `*` for all of the table's.
fn spell(set: &BTreeSet<String>, all: &[String]) -> String {
    if set.len() == all.len() && all.iter().all(|a| set.contains(a)) {
        String::from("*")
    } else {
        set.iter().cloned().collect::<Vec<_>>().join(",")
    }
}

/// Where a line holds, as the golden spells it: `(boards, modes)` pairs, the boards that hold it in the same modes
/// together, the two-node proof apart.
fn spelled(cases: &Cases, at: &BTreeSet<Where>) -> Vec<(String, String)> {
    let boards: Vec<String> = cases.boards().into_iter().map(str::to_owned).collect();
    let modes: Vec<String> = cases.modes.iter().map(|m| m.0.to_owned()).collect();
    let two_modes: Vec<String> = TWO_NODE_MODES.iter().map(|m| (*m).to_owned()).collect();
    let mut by_board: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (b, m) in at {
        by_board.entry(b).or_default().insert(m.clone());
    }
    let mut out = Vec::new();
    if let Some(ms) = by_board.remove(TWO_NODES) {
        out.push((TWO_NODES.to_owned(), spell(&ms, &two_modes)));
    }
    let mut by_modes: BTreeMap<BTreeSet<String>, BTreeSet<String>> = BTreeMap::new();
    for (b, ms) in by_board {
        by_modes.entry(ms).or_default().insert(b.to_owned());
    }
    for (ms, bs) in by_modes {
        out.push((spell(&bs, &boards), spell(&ms, &modes)));
    }
    out
}

/// The golden's text for what was built.
fn render(cases: &Cases) -> String {
    let (lines, orders) = machines(cases);
    let mut body: Vec<String> = Vec::new();
    for (line, at) in &lines {
        for (b, m) in spelled(cases, at) {
            let mut cells = line.cells().to_vec();
            cells.push(b);
            cells.push(m);
            body.push(cells.join("\t"));
        }
    }
    // by node, then name: a section's lines together
    body.sort();
    let mut order: Vec<String> = Vec::new();
    for (names, at) in &orders {
        for (b, m) in spelled(cases, at) {
            order.push(format!("order\t{b}\t{m}\t{}\t{names}", names.split(' ').count()));
        }
    }
    order.sort();
    let mut out = String::from(cases.header);
    for l in body.iter().chain(&order) {
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// The golden's header.
const HEADER: &str = "\
# The section shapes' golden (tests/tests/section_shapes.rs): every section a
# registered board's machine saves as built -- on the synthetic trial's program, no step run -- in each DSP mode (hle,
# null, lle, shadow; hle+all and lle+all with every optional part on: a modelled cell, a GPRS cell, the operator's
# settings, the internet through the host, the push-to-talk service, the relay, the streaming server, the subscriber's
# services, cell broadcast, the mail and Sync services), what the Pop-Port's accessory line adds to lle on the boards
# that have it (lle+port), and every section of the two-node proof `cmt+ape` (a registered board's UPP node built as one
# of two nodes under `cmt`, the toy phone node under `ape`, in the machine's tree layout).
#
# A section's line: kind (the node's kind; `-` the machine's own), id (the id the layout put the node's sections under;
# `-` in the one-node layout of record, which adds none), section (its name in the snapshot), then WHAT THE NODE
# COMPOSED THE NAME FROM, AS FIELDS -- agent, leaf, instance, sub (`-` for none) --, never read out of the name: its
# dots do not say which segment is which. Then version, owner (the module that declares the leaf: whose version it is
# to move), rows (the rows its visit writes at build), shape (the first 16 hex digits of the SHA-256 of those rows'
# offset, wire kind, element width, count and field name), boards and modes (where the line holds; `*` every one).
# An `order` line: the registration (load) order of the machines it holds on -- boards, modes, the number of sections,
# their names in order.
#
# The grammar: <node id>.[<agent>.]<leaf>[.<instance>][.<sub>]; the node composes all but the node's id, which the
# machine's layout alone adds. THE NAMES OF RECORD (id `-`, kind upp) are the one-node boards' format, kept as a table
# of the UPP node's own: the SoC's blocks and the companion under `upp.`, 34 leaves flat, three of them under another
# name than their leaf (arm as cpu, c55x as lead3, hle as dsp). Eighteen of them carry a sub in the third segment
# (upp.mfi.tx), three an instance (upp.pll.DSPPLL): the columns say which.
#
# A line that moves without this file moving fails the check, with the old and the new line. A shape that moves takes
# a new version; a version does not move with the same shape in a refactor. Re-record with
# NGFXE_TRIAL_RECORD=<a directory outside the tree>; a golden move names each line it moves old -> new.
#
# kind\tid\tsection\tagent\tleaf\tinstance\tsub\tversion\towner\trows\tshape\tboards\tmodes
";

/// Each golden line by its key: the section's node kind, id and name with where it holds, or an `order` line's boards
/// and modes.
fn keyed(text: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for l in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let c: Vec<&str> = l.split('\t').collect();
        let key = if c[0] == "order" {
            format!("order {} {}", c[1], c[2])
        } else {
            // kind, id, section, and where: a section's line per set of machines
            format!("{} {} {} @ {} {}", c[0], c[1], c[2], c[11], c[12])
        };
        m.insert(key, l.to_owned());
    }
    m
}

/// What the rule says of a line that moved.
fn verdict(old: &str, new: &str) -> &'static str {
    let (o, n): (Vec<&str>, Vec<&str>) = (old.split('\t').collect(), new.split('\t').collect());
    if o[0] == "order" {
        return "the registration order moved: the load order is part of the format";
    }
    let (version, shape) = (o[7] != n[7], o[9] != n[9] || o[10] != n[10]);
    match (version, shape) {
        (false, true) => "THE SHAPE MOVED AT THE SAME VERSION: a shape that moves takes a new version",
        (true, false) => "the version moved with the same shape: not in a refactor",
        (true, true) => "the shape and the version moved together: a golden move names this line old -> new",
        (false, false) => "what the name is composed from, or its owner, moved",
    }
}

/// Every registered board belongs to exactly one table, even when the catalogue gains a family.
#[test]
fn the_tables_cover_every_registered_board() {
    let cases = [
        &UPP,
        #[cfg(feature = "tiku")]
        &TIKU,
        #[cfg(feature = "wd2")]
        &WD2,
    ];
    let mut tested = cases.into_iter().flat_map(Cases::boards).collect::<Vec<_>>();
    let mut boards = CATALOGUE.boards().map(|b| b.id).collect::<Vec<_>>();
    tested.sort_unstable();
    boards.sort_unstable();
    assert_eq!(tested, boards);
}

/// Every section of every machine of the golden is its recorded line.
#[test]
fn the_section_shapes_are_the_recorded_ones() {
    check_table(&UPP, RECORD, GOLDEN);
}

#[cfg(feature = "tiku")]
#[test]
fn the_tiku_section_shapes_are_the_recorded_ones() {
    check_table(
        &TIKU,
        "shapes-tiku.tsv",
        include_str!("../golden/schema/shapes-tiku.tsv"),
    );
}

#[cfg(feature = "wd2")]
#[test]
fn the_wd2_section_shapes_are_the_recorded_ones() {
    check_table(&WD2, "shapes-wd2.tsv", include_str!("../golden/schema/shapes-wd2.tsv"));
}

fn check_table(cases: &Cases, record: &str, golden: &str) {
    let now = render(cases);
    if let Some(dir) = std::env::var_os(golden::RECORD_VAR).filter(|v| !v.is_empty()) {
        let dir = std::path::PathBuf::from(dir);
        assert!(
            !scratch::inside_git_tree(&dir),
            "{} is inside a git tree",
            dir.display()
        );
        std::fs::create_dir_all(&dir).expect("the record's directory");
        std::fs::write(dir.join(record), &now).expect("the record");
        eprintln!(
            "section_shapes: recorded {} ({} lines)",
            dir.join(record).display(),
            now.lines().count()
        );
        return;
    }
    let (want, got) = (keyed(golden), keyed(&now));
    let records = golden
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .count();
    assert_eq!(want.len(), records, "{record} has duplicate keys");
    let mut moved = Vec::new();
    // a line under the same key that is not the golden's; a section whose machines changed pairs up by its name
    let name = |key: &str| key.split(" @ ").next().unwrap_or(key).to_owned();
    let mut gone: BTreeMap<String, Vec<&String>> = BTreeMap::new();
    let mut new: BTreeMap<String, Vec<&String>> = BTreeMap::new();
    for (k, old) in &want {
        match got.get(k) {
            Some(l) if l == old => {}
            Some(l) => moved.push(format!("{}\n  - {old}\n  + {l}", verdict(old, l))),
            None => gone.entry(name(k)).or_default().push(old),
        }
    }
    for (k, l) in &got {
        if !want.contains_key(k) {
            new.entry(name(k)).or_default().push(l);
        }
    }
    for (n, olds) in &gone {
        match new.remove(n) {
            Some(news) => {
                let (o, l) = (olds[0], news[0]);
                let mut s = format!("{} (where it holds moved too)", verdict(o, l));
                for o in olds {
                    let _ = write!(s, "\n  - {o}");
                }
                for l in news {
                    let _ = write!(s, "\n  + {l}");
                }
                moved.push(s);
            }
            None => {
                for o in olds {
                    moved.push(format!("a section is gone, or renamed\n  - {o}"));
                }
            }
        }
    }
    for news in new.values() {
        for l in news {
            moved.push(format!("a section is new, or renamed\n  + {l}"));
        }
    }
    assert!(
        moved.is_empty(),
        "the section shapes' golden (tests/golden/schema/{record}) does not hold -- {} line(s):\n{}\n\nA deliberate \
         move re-records it ({}=<a directory outside the tree>) and names each line old -> new.",
        moved.len(),
        moved.join("\n"),
        golden::RECORD_VAR
    );
    // the file as recorded, to the byte (the header and the order of the lines too)
    assert_eq!(
        golden, now,
        "the golden's text is not what the check writes: re-record it"
    );
}

/// The check's control: a planted move is named with the rule's words.
#[test]
fn a_moved_line_is_named_with_the_rule() {
    let line = |version: &str, rows: &str, shape: &str, owner: &str| {
        format!("upp\t-\tupp.ctsi\t-\tctsi\t-\t-\t{version}\t{owner}\t{rows}\t{shape}\t*\t*")
    };
    let old = line("1", "38", "d1bb7909b21f2533", "ngfxe_ip_upp::ctsi");
    for (new, said) in [
        (
            line("1", "39", "0000000000000000", "ngfxe_ip_upp::ctsi"),
            "THE SHAPE MOVED AT THE SAME VERSION",
        ),
        (
            line("2", "38", "d1bb7909b21f2533", "ngfxe_ip_upp::ctsi"),
            "the version moved with the same shape",
        ),
        (
            line("2", "39", "0000000000000000", "ngfxe_ip_upp::ctsi"),
            "moved together",
        ),
        (
            line("1", "38", "d1bb7909b21f2533", "another::owner"),
            "its owner, moved",
        ),
    ] {
        let v = verdict(&old, &new);
        assert!(v.contains(said), "{v}");
    }
    assert!(verdict("order\trm37\thle\t37\ta", "order\trm37\thle\t37\tb").contains("order"));
}
