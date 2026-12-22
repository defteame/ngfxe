// SPDX-License-Identifier: MPL-2.0

//! A machine of a two-node board, one node declared absent: a registered board's UPP node as the step node, beside a
//! node the machine runs without (the 9500's shape while its application engine is not built). The absent node changes
//! nothing in the step node, whose run is its one-node board's, section for section; the run does not depend on how it
//! is sliced or where it is saved and loaded; and what this build cannot put beside a step node is refused in words.
//!
//! The program is the synthetic trial's (`ngfxe_emu_testkit::synthetic`), so no firmware is read.

use ngfxe_assembly::{AnyNode, Assembled, AssemblyError, BasicRunner, LaidImage, Request, assemble};
use ngfxe_catalogue::{CATALOGUE, FirmwareIdentity, Resolved};
use ngfxe_desc::{Board, Endpoint, Ev, Link, LinkKind, Node, SiliconRev, SocKind};
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_core::{Node as _, NodeRun as _};
use ngfxe_emu_machine::{Machine, RunStop, SectionOwner};
use ngfxe_emu_state::d4sn;
use ngfxe_emu_testkit::synthetic::synthetic_image;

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
        soc: SocKind::Omap1,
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

/// A link from the step node to the node `far`: a UART, as a two-node board's.
fn xbus(far: &'static str) -> &'static [Link] {
    let near = one().node;
    let far: &'static Node = Box::leak(Box::new(Node { id: far, ..*near }));
    Box::leak(Box::new([Link {
        kind: LinkKind::Xbus,
        a: Endpoint::Node(near, "LPRF UART"),
        b: Endpoint::Node(far, "UART2"),
        ev: Ev::c("design:architecture: a two-node board's link"),
    }]))
}

/// The synthetic program's machine on `r`'s board, without the nodes `absent`.
fn machine(r: Resolved, absent: &[&str]) -> Result<Assembled, AssemblyError> {
    let facts = ngfxe_node_upp::board::board_facts(r.board, r.node, r.silicon, r.companion).expect("the board's facts");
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

/// A link that ends at the absent node is not built: the machine is the one of the board without it, and saves alike.
#[test]
fn a_link_to_an_absent_node_carries_nothing() {
    let (mut a, mut b) = (built(two(&[]), &["ape"]), built(two(xbus("ape")), &["ape"]));
    let mut r = BasicRunner::default();
    run(&mut a.machine, &mut r, 250_000);
    run(&mut b.machine, &mut r, 250_000);
    let (sa, sb) = (a.machine.save().expect("saves"), b.machine.save().expect("saves"));
    assert!(sa == sb, "the link changed the machine");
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
        "board rm37: its node 'ape' is of the OMAP1 line, and this build runs no such node beside a step node"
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
    // a link between two nodes the machine runs
    assert_eq!(
        refused(two(xbus("upp")), &["ape"]),
        "board rm37: no node crate of this build lists the ports the links between its nodes join"
    );
}
