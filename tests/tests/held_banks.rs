// SPDX-License-Identifier: MPL-2.0

//! The MCU's own bank of the DSP's RAM on the 1600's die (`ngfxe-node-upp`'s `fabric::held`), in LLE mode: its
//! firmware keeps its heap in bank 7, so a menu's drawing reads and writes it every few instructions. The trial opens
//! the menu from the idle screen and moves through three of its pages.
//!
//! - As ngfxe is built, translated code stays in its blocks: fewer than one exit in a hundred steps over the walk
//!   \[C:run: 0.2 in a hundred, and 7.7 with each access through the bank's window\].
//! - With the speed switch `held-banks` off the walk ends on the same snapshot.
//!
//! An absent die is a loud skip (`NGFXE_CACHE/dies`, default `%LOCALAPPDATA%\ngfxe\dies`).

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::payload::SnapshotCause;
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::{fail, read_image};

/// The 1600's build.
const BUILD: &str = "rh64-v0702";
/// The first press: the phone stands at its idle screen.
const IDLE: u64 = 392_000_000;
/// The steps between two presses: a guest second.
const GAP: u64 = 26_000_000;
/// Moves through the menu after it is opened.
const MOVES: u64 = 3;

/// `ngfxe run DIE --dsp lle --quiet` as a session, with the walk's keys and the speed switches `off` turned off.
fn open(image: &[u8], off: &[&str]) -> Result<Session, Failed> {
    let keys = (0..=MOVES)
        .map(|i| format!("{}:{}:3M", IDLE + i * GAP, if i == 0 { "lsk" } else { "down" }))
        .collect::<Vec<_>>()
        .join(",");
    let args = ["ngfxe run", "final.nor", "--dsp", "lle", "--quiet", "--keys", &keys];
    let o = ngfxe_args::native::parse_run(args.iter().map(|s| (*s).to_owned()))
        .map_err(|e| fail(format!("ngfxe run refuses its flags: {e}")))?;
    let inputs = SessionInputs {
        image: Some(Ok(image.to_vec())),
        speed: off.iter().map(|s| ((*s).to_owned(), false)).collect(),
        ..SessionInputs::default()
    };
    Session::open(o, inputs).map_err(|e| fail(format!("the session does not open: {:?}", e.lines)))
}

/// Runs `s` to step `until`.
fn run_to(s: &mut Session, until: u64) {
    while s.steps() < until {
        let _ = s.run(GuestDuration::Steps((until - s.steps()).min(1_000_000)));
    }
}

/// The translated steps and the side exits so far, by the MCU translator's report.
fn translated(s: &Session) -> Result<(u64, u64), Failed> {
    let nodes = s.assembled().machine.nodes();
    let report = nodes
        .first()
        .and_then(ngfxe_assembly::AnyNode::upp)
        .and_then(ngfxe_node_upp::UppNode::mcu_xlat_report)
        .ok_or_else(|| fail("no MCU translator"))?;
    let before = |what: &str| {
        let head = &report[..report.find(what)?];
        head.rsplit(' ').next()?.parse::<u64>().ok()
    };
    before(" step(s), ")
        .zip(before(" side exit(s)"))
        .ok_or_else(|| fail(format!("the report names neither: {report}")))
}

/// The session's snapshot now, its SHA-256.
fn snapshot(s: &mut Session) -> Result<String, Failed> {
    s.command(Command::SaveSnapshot);
    let mut events = Vec::new();
    s.drain_events(&mut events);
    events
        .into_iter()
        .find_map(|e| match e {
            Event::Snapshot(t) if t.cause == SnapshotCause::Command => {
                Some(ngfxe_digest::sha256_hex(&t.bytes).to_string())
            }
            _ => None,
        })
        .ok_or_else(|| fail("no snapshot"))
}

fn walk(c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(BUILD)?;
    let end = IDLE + (MOVES + 1) * GAP;
    let mut built = open(&image, &[])?;
    run_to(&mut built, IDLE);
    let (steps0, exits0) = translated(&built)?;
    run_to(&mut built, end);
    let (steps, exits) = translated(&built)?;
    let (steps, exits) = (steps - steps0, exits - exits0);
    c.ok(&format!("the walk ran translated ({steps} steps)"), steps > GAP)?;
    c.ok(
        &format!("fewer than one exit in a hundred of them ({exits})"),
        exits * 100 < steps,
    )?;
    let mut window = open(&image, &["held-banks"])?;
    run_to(&mut window, end);
    c.eq("the same end", snapshot(&mut built)?, snapshot(&mut window)?)
}

fn main() {
    let name = format!("held_banks {BUILD}: the menu's pages in translated code, the end the window's");
    trial::run(vec![trial::on_die(&name, BUILD, false, walk)]);
}
