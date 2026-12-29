// SPDX-License-Identifier: MPL-2.0

//! A machine of a two-node board, one node declared absent: a registered board's UPP node as the step node, beside a
//! node the machine runs without (the 9500's shape while its application engine is not built). The absent node changes
//! nothing in the step node, whose run is its one-node board's, section for section; the run does not depend on how it
//! is sliced or where it is saved and loaded; and what this build cannot put beside a step node is refused in words.
//!
//! The program is the synthetic trial's (`ngfxe_emu_testkit::synthetic`), so no firmware is read.

use ngfxe_assembly::{AnyNode, Assembled, AssemblyError, BasicRunner, LaidImage, Request, assemble};
use ngfxe_catalogue::{CATALOGUE, FirmwareIdentity, Resolved};
use ngfxe_desc::{Board, Endpoint, Ev, Fact, Link, LinkKind, Node, SiliconRev, SocKind};
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_core::{LinkItem, Node as _, NodeRun as _};
use ngfxe_emu_machine::{Machine, RunStop, SectionOwner};
use ngfxe_emu_state::d4sn;
use ngfxe_emu_testkit::synthetic::synthetic_image;
use ngfxe_node_upp::line;
use ngfxe_node_upp::xbus::port;

/// The board the synthetic trial runs on.
const BOARD: &str = "rm37";
/// The trial's length.
const STEPS: u64 = 1_500_000;

/// The registered board, resolved.
fn one() -> Resolved {
    CATALOGUE
        .resolve(&FirmwareIdentity::default(), Some(BOARD))
        .unwrap_or_else(|r| panic!("{}", r.why))
}

/// The same board with an application node `ape` beside its own, of a line no node crate builds, joined by `links`.
fn two(links: &'static [Link]) -> Resolved {
    let r = one();
    let silicon: &'static SiliconRev = Box::leak(Box::new(SiliconRev {
        soc: SocKind::Mad,
        ..*r.silicon
    }));
    let ape: &'static Node = Box::leak(Box::new(Node {
        id: "ape",
        silicon,
        companions: &[],
        parts: &[],
        links: &[],
        lights: &[],
    }));
    let board: &'static Board = Box::leak(Box::new(Board {
        nodes: Box::leak(Box::new([r.node, ape])),
        links,
        ui_node: ape,
        ..*r.board
    }));
    Resolved { board, ..r }
}

/// The links from the step node to the node `far`: a UART with its flow and wake lines, as a two-node board's.
fn xbus(far: &'static str) -> &'static [Link] {
    let near = one().node;
    let far: &'static Node = Box::leak(Box::new(Node { id: far, ..*near }));
    let link = |kind, a, b| Link {
        kind,
        a,
        b,
        ev: Ev::c("design:architecture: a two-node board's link"),
    };
    let baud = Fact::s(1_000_000, "a test's rate");
    let (n, f) = (|pin| Endpoint::Node(near, pin), |pin| Endpoint::Node(far, pin));
    Box::leak(Box::new([
        link(LinkKind::Xbus { baud, start_ms: None }, n("LPRF UART"), f("UART2")),
        link(LinkKind::Rts, n("GENIO21"), f("UART2.CTS")),
        link(LinkKind::Rts, f("UART2.RTS"), n("GENIO18")),
        link(LinkKind::Wake, n("GENIO41"), f("MPUIO3")),
        link(LinkKind::Wake, f("GPIO8"), n("GENIO43")),
    ]))
}

/// The synthetic program's machine on `r`'s board, without the nodes `absent`.
fn machine(r: Resolved, absent: &[&str]) -> Result<Assembled, AssemblyError> {
    let o = one();
    let facts = ngfxe_node_upp::board::board_facts(o.board, o.node, o.silicon, o.companion).expect("the board's facts");
    let image = synthetic_image();
    let mut die = vec![0xFFu8; facts.flash_bytes as usize];
    die[..image.len()].copy_from_slice(&image);
    let laid = LaidImage {
        firmware: 0,
        code: (facts.flash_base, image.len() as u32),
    };
    let mut req = Request::new(
        r,
        LaidMedia::one(ngfxe_node_upp::surface::NOR, die.into_boxed_slice()),
        laid,
    );
    req.absent = absent;
    assemble(req)
}

fn built(r: Resolved, absent: &[&str]) -> Assembled {
    machine(r, absent).unwrap_or_else(|e| panic!("{e}"))
}

/// Runs to `until`, which nothing stops short of.
fn run(m: &mut Machine<AnyNode>, r: &mut BasicRunner, until: u64) {
    assert_eq!(m.run(r, until), RunStop::Reached);
    assert_eq!(m.steps(), until);
}

/// Each section of the step node and `runner`, by its name on its node, with its payload.
fn sections(m: &mut Machine<AnyNode>) -> Vec<(String, Vec<u8>)> {
    let buf = m.save().expect("the machine saves");
    let payloads: Vec<Vec<u8>> = ngfxe_emu_state::Framing::new(&buf)
        .map(|s| buf[s.expect("a well-framed registry").range].to_vec())
        .collect();
    let mut out = Vec::new();
    for (i, payload) in payloads.into_iter().enumerate() {
        match m.section_owner(i).expect("an owner") {
            SectionOwner::Node { node: 0, decl } => out.push((format!("{}/{}", decl.owner, decl.parts.leaf), payload)),
            SectionOwner::Machine if m.registry().entries()[i].name == "runner" => out.push(("runner".into(), payload)),
            _ => {}
        }
    }
    out.sort();
    out
}

/// The step node runs as on its one-node board: every section of it and the runner's, byte for byte, and every line.
#[test]
fn a_node_declared_absent_changes_nothing_in_the_step_node() {
    let (mut a, mut b) = (built(one(), &[]), built(two(&[]), &["ape"]));
    assert_eq!((a.machine.nodes().len(), b.machine.nodes().len()), (1, 2));
    assert_eq!(a.behaviour(), b.behaviour(), "the absent node's line has no number");
    assert_eq!(
        (b.surface.nodes(), b.machine.nodes()[1].kind()),
        (&["upp", "ape"][..], "absent")
    );
    let (mut ra, mut rb) = (BasicRunner::default(), BasicRunner::default());
    for until in [1, 795, 250_000, STEPS] {
        run(&mut a.machine, &mut ra, until);
        run(&mut b.machine, &mut rb, until);
        let (sa, sb) = (sections(&mut a.machine), sections(&mut b.machine));
        assert_eq!(sa.len(), sb.len());
        for (x, y) in sa.iter().zip(&sb) {
            assert_eq!(x.0, y.0);
            assert!(x.1 == y.1, "at step {until}: {} differs", x.0);
        }
    }
    assert_eq!((ra.lines, ra.samples), (rb.lines, rb.samples));
    // the program ran, waking from its sleep thousands of times
    let (sa, sb) = (*a.machine.stats(), *b.machine.stats());
    assert!(
        sa.sleep_skips > 2_000 && sa.sleep_skips == sb.sleep_skips,
        "{sa:?} {sb:?}"
    );
    // the absent node stands at the step node's time and bounds nothing: the machine hands off after each cadence (the
    // outputs' every 4,096 steps, the sound's every 10 ms) and at each call, never in between
    let m = &b.machine;
    assert_eq!(m.nodes()[1].now(), m.nodes()[0].now());
    let cadences = STEPS / 4_096 + STEPS / 260_000;
    assert!((cadences..=cadences + 4).contains(&sb.handoffs), "{cadences}: {sb:?}");
}

/// A link that ends at the absent node is not built: the step node, whose end of it stands idle, runs as on the board
/// without it, section for section, but for that end. Its own sections are there; the accessory block holds the wired
/// port's status as at reset, in its two status registers, and the PUP has the far end's request high, in the pin's
/// level and in its bit of the pins the board drives.
#[test]
fn a_link_to_an_absent_node_carries_nothing() {
    let (mut a, mut b) = (built(two(&[]), &["ape"]), built(two(xbus("ape")), &["ape"]));
    let mut r = BasicRunner::default();
    run(&mut a.machine, &mut r, 250_000);
    run(&mut b.machine, &mut r, 250_000);
    let of_upp = |m: &mut Machine<AnyNode>| -> Vec<(String, Vec<u8>)> {
        let buf = m.save().expect("the machine saves");
        let payloads =
            ngfxe_emu_state::Framing::new(&buf).map(|s| buf[s.expect("a well-framed registry").range].to_vec());
        let names = m.registry().entries().iter().map(|e| e.name.as_str().to_owned());
        names.zip(payloads).filter(|(n, _)| n.starts_with("upp.")).collect()
    };
    let (sa, mut sb) = (of_upp(&mut a.machine), of_upp(&mut b.machine));
    for end in ["upp.accif.lport", "upp.uif.lines", "upp.xbus"] {
        let at = sb
            .iter()
            .position(|(n, _)| n == end)
            .unwrap_or_else(|| panic!("no {end}"));
        sb.remove(at);
    }
    let names = |s: &[(String, Vec<u8>)]| -> Vec<String> { s.iter().map(|(n, _)| n.clone()).collect() };
    assert!(sa.len() > 20);
    assert_eq!(names(&sa), names(&sb));
    // each section that differs, with the bytes that do
    let differ: Vec<(&str, usize)> = sa
        .iter()
        .zip(&sb)
        .filter(|(x, y)| x != y)
        .map(|((n, x), (_, y))| {
            assert_eq!(x.len(), y.len(), "{n}");
            (n.as_str(), x.iter().zip(y).filter(|(p, q)| p != q).count())
        })
        .collect();
    assert_eq!(
        differ,
        [("upp.pup", 2), ("upp.accif", 4)],
        "the link changed the step node"
    );
}

/// The assembled node is the machine's way to its link ports: what the node sends comes out, first its lines' idle
/// levels, the time a character must take and what its FM receiver's two outputs carry, and what is delivered goes in.
#[test]
fn the_step_node_s_link_ports_answer_through_the_assembled_node() {
    let mut a = built(two(xbus("ape")), &["ape"]);
    let mut sent = Vec::new();
    a.machine.node_mut(0).take_sends(&mut sent);
    let ports: Vec<_> = sent.iter().map(|(p, _)| *p).collect();
    assert_eq!(
        ports,
        [port::RTS, port::WAKE_OUT, port::DATA, line::LEFT, line::RIGHT],
        "{sent:?}"
    );
    assert_eq!(
        (sent[0].1, sent[1].1),
        (LinkItem::Level(true), LinkItem::Level(true)),
        "idle, the wake line by its pull-up"
    );
    assert_eq!(
        (sent[3].1, sent[4].1),
        (LinkItem::Word(0), LinkItem::Word(0)),
        "a receiver that is off is silent"
    );
    let before = sections(&mut a.machine);
    a.machine.node_mut(0).deliver(port::CTS, LinkItem::Level(false));
    assert!(before != sections(&mut a.machine), "the clear to send reaches its pin");
}

/// The machine's save names each node's sections under its id, and it runs on from it as if uninterrupted.
#[test]
fn it_saves_under_its_nodes_ids_and_runs_on() {
    let mut whole = built(two(&[]), &["ape"]);
    let mut lines = BasicRunner::default();
    run(&mut whole.machine, &mut lines, STEPS);
    let end = whole.machine.save().expect("the machine saves");
    assert_eq!(whole.machine.d4sn_version(), d4sn::VERSION_4);
    let rows: Vec<&str> = whole.machine.media_rows().map(|r| r.slot.as_str()).collect();
    assert_eq!(rows, ["upp.nor"]);
    let names: Vec<&str> = whole
        .machine
        .registry()
        .entries()
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(names[0], "machine");
    assert!(names.contains(&"upp.ctsi") && names.contains(&"upp.mcu.arm") && names.contains(&"ape.absent"));

    // in slices, saved at one and loaded into another machine there
    let mut parts = built(two(&[]), &["ape"]);
    let mut r = BasicRunner::default();
    let mut at = 0;
    while at < STEPS {
        at = (at + 100_003).min(STEPS);
        run(&mut parts.machine, &mut r, at);
        if (700_000..800_000).contains(&at) {
            let kept = parts.machine.save().expect("the machine saves");
            parts = built(two(&[]), &["ape"]);
            parts.machine.load(&kept).expect("its twin loads it");
        }
    }
    assert!(
        parts.machine.save().expect("the machine saves") == end,
        "the sliced run ends elsewhere"
    );
    // a one-node board's machine is another machine
    assert!(built(one(), &[]).machine.load(&end).is_err());
}

/// What this build cannot run is refused in words, before a node is built.
#[test]
fn a_board_it_cannot_run_is_refused_in_words() {
    let refused = |r: Resolved, absent: &[&str]| match machine(r, absent) {
        Ok(_) => panic!("built"),
        Err(e) => e.to_string(),
    };
    assert_eq!(
        refused(two(&[]), &[]),
        "board rm37: its node 'ape' is of the MAD line, and this build runs no such node beside a step node"
    );
    assert_eq!(
        refused(two(&[]), &["upp"]),
        "board rm37: no machine runs without its step node 'upp'"
    );
    assert_eq!(
        refused(two(&[]), &["cmt"]),
        "board rm37: it has no node 'cmt' to run without"
    );
    assert_eq!(
        refused(one(), &["ape"]),
        "board rm37: it has no node 'ape' to run without"
    );
    // a UART that joins the node the machine runs to itself: each of its lines comes twice
    assert_eq!(
        refused(two(xbus("upp")), &["ape"]),
        "the inter-processor UART: two links carry the request to send at node 'upp'"
    );
}
