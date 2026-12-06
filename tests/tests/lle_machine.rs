// SPDX-License-Identifier: MPL-2.0

//! The Lead3 inside the machine on the tested builds' dies (default tier; a loud skip without the dies). The machine is
//! `Rig::lle`'s: the one fabric, the RHEA dual view, LLE mode's blocks, the Lead3 as agent 1 through item 16b, and the
//! rings' gate holding the whole DSP while SSSR bit 0 is clear (reading (a) \[S\]).
//!
//! - the boot and the device sync: the MCU's start (`DSP_DMIfCtrlR1 ← 0x0AA9`) and its `hw_mdi_reset`'s last write
//!   (`CTSISSSR ← 1`, "the rings are ready") release the DSP once; it fetches its reset vector through the boot
//!   window's alias of `0xFFFF00`, and its registration (`0x7C` on `0xD0`) reaches a ready MCU, which answers it and
//!   sends `F2/0A`, the device sync; the DSP reaches `main`'s first `IDLE`, every access decoded by its views (no port
//!   left to the RHEA bus's latch, none unmapped);
//! - the frontier (pinned as measured): the MCU's first L1 message has the DSP open its RX windows and the MFI's
//!   receive path hand v2 its blocks (`ngfxe_ip_upp::mfi::MfiRx`); the DSP runs v2's discard path and the routine both
//!   families share (the soft-dual packets, which the delta register adopts: `L3-SD-FAMILY`), every block a request,
//!   no word dropped, and runs the budget with no stop and no reset: family A answers its search once (`3Ch/8Ah`) and
//!   two band scans (`3Ch/8Bh`), family B two band scans. The MIDI synthesiser renders the start-up tune (the delta
//!   register's `L3-MOV-HI-TA` and `L3-MPYMU`) from ~2.7–3.0 s on; with the instruction cache in LLE mode's timing the
//!   tune plays on time and the scans are answered within the budget \[C; cost-model-dependent\]. Family A's search
//!   answer needs the Lead3's stacks as the patent has them, pushes leaving SSP (the delta register's `L3-STACK`);
//! - then `control`, `first_fetch`, `determinism`, the fast `variants` and the full `audit`.
//!
//! The trial prints counts, steps, addresses and the reset's reason; the die is read at run time, never kept.

use ngfxe_assembly::{Assembled, BasicRunner};
use ngfxe_emu_machine::{Audit, RunStop};
use ngfxe_mdi::mdit::{self, Header, Mode};
use ngfxe_mdi::msg::{l1, res};
use ngfxe_mdi::transcript::{Dir, Transcript};
use ngfxe_node_upp::config::MemoryMap;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::{DspFabricConfig, DspTiming, RingsGate};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::{Frontier, LleMachine};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Rig, runner, upp};

/// A build with its steps pinned under LLE mode's timing (`ngfxe_tests::builds::upp::LleMachine`).
type Build = ngfxe_tests::With<LleMachine>;

/// The tested LLE builds whose steps were measured.
fn builds() -> Vec<Build> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .having(|f| f.machine.as_ref())
}

/// The boot's budget: past the MCU's DevSync timeout (1,000 OS ticks, 4.877 s on 04.08) and the control's reset on
/// every build, and past both band scans' answers (family A's second before 200 M steps).
const BUDGET: u64 = 200_000_000;
/// The control's budget: just past its reset.
const CONTROL_BUDGET: u64 = 145_000_000;
/// Steps between the checkpoints.
const CHUNK: u64 = 10_000_000;
/// The first-fetch experiment's budget: past the rings ready, which releases the DSP under reading (a).
const FETCH_BUDGET: u64 = 15_000_000;
/// The determinism checkpoints before and after the build's own ([`LleMachine::mid_boot`]): the DSP held; past the
/// device sync, in the receive path's first windows.
const POINTS: [u64; 2] = [300_000, 20_000_000];
/// The full audit's stretch: past the release and the DSP's boot to its stall (~314 K).
const AUDIT_TO: u64 = 400_000;
/// `F2/0A`: the MCU's message at device sync.
const SYNC: (u8, u8) = (res::DSP_CTRL, 0x0A);

/// `Rig::lle` on the die, with or without the boot window's alias; the landmarks print a reset's reason and halt the
/// run there.
fn machine(image: &[u8], alias: bool) -> Result<Box<Assembled>, Failed> {
    Ok(Rig {
        // the alias is the one fabric's default; no command line builds the map without it
        memory: Some(MemoryMap::OneFabric(DspFabricConfig {
            boot_alias: alias,
            ..DspFabricConfig::default()
        })),
        ..Rig::lle()
    }
    .machine(image)?)
}

/// What a run of the DSP came to.
struct Seen {
    releases: u64,
    first_idle: Option<u64>,
    stalls: u64,
    instret: u64,
    pc: u32,
    stop: Option<String>,
    posted: u64,
    released_at: Option<u64>,
    rings_at: Option<u64>,
    latched: usize,
    unmapped: (u64, u64),
    reset: Option<String>,
    steps: u64,
}

fn seen(a: &mut Assembled, r: &BasicRunner) -> Seen {
    let n = upp(a);
    let l = n.lle().unwrap();
    let f = n.fab();
    let d = f.dsp_fabric().unwrap();
    Seen {
        releases: l.agent.stats().releases,
        first_idle: l.first_idle,
        stalls: l.agent.stats().stalls,
        instret: l.agent.core().instret(),
        pc: l.agent.core().regs().pc,
        stop: l.last_stop.clone(),
        posted: n.mdi_tap_counts().unwrap().0[1],
        released_at: l.released_at,
        rings_at: l.rings_ready_at,
        latched: n.rhea().unwrap().latch.cells.len(),
        unmapped: (d.mem().counters().n_unmapped, d.io_view().counters().n_unmapped),
        reset: r
            .lines
            .iter()
            .map(|l| l.text.as_str())
            .find(|t| t.starts_with("RESET"))
            .map(str::to_owned),
        steps: f.ctx().steps,
    }
}

/// Runs `a` in chunks to `budget` or the machine's stop, the MDI transcript drained on the way: the stop and the
/// transcript's bytes.
fn run_to(a: &mut Assembled, r: &mut BasicRunner, budget: u64) -> (RunStop, Vec<u8>) {
    let mut bytes = Vec::new();
    let mut at = 0;
    let stop = loop {
        at += CHUNK;
        let s = a.machine.run(r, at.min(budget));
        let _ = upp(a).drain_mdi_transcript(|b| bytes.extend_from_slice(b));
        if !matches!(s, RunStop::Reached) || at >= budget {
            break s;
        }
    };
    (stop, bytes)
}

fn opt(v: Option<u64>) -> String {
    v.map_or_else(|| "-".to_owned(), |x| x.to_string())
}

/// The boot and the device sync under reading (a), then the `frontier` pinned at `pin`.
fn boot(build: &str, image: &[u8], pin: Frontier, c: &mut Checks) -> Result<(), Failed> {
    let mut a = machine(image, true)?;
    c.eq(
        "LLE mode's gate is reading (a)",
        upp(&mut a).rings_gate(),
        Some(RingsGate::Run),
    )?;
    upp(&mut a).record_mdi_transcript(&Header {
        mode: Mode::Lle,
        firmware: 0,
    });
    let mut r = runner();
    let (stop, bytes) = run_to(&mut a, &mut r, BUDGET);
    let s = seen(&mut a, &r);
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let at_of = |dir: Dir, res: u8, msg: Option<u8>| {
        t.records()
            .find(|x| {
                let e = x.as_entry();
                x.dir == dir && e.resource() == res && msg.is_none_or(|m| e.msg_id() == m)
            })
            .map(|x| x.at)
    };
    let (registered, answered, synced) = (
        at_of(Dir::D2m, 0xD0, None),
        at_of(Dir::M2d, 0xD0, None),
        at_of(Dir::M2d, SYNC.0, Some(SYNC.1)),
    );
    // the MCU's first L1 message, the power-on search (F0/56, family A) or band scan (F0/55, family B): printed, not
    // checked
    let l1 = at_of(Dir::M2d, res::GSM_DSP_CS, Some(l1::SEARCH_LIST))
        .or_else(|| at_of(Dir::M2d, res::GSM_DSP_CS, Some(l1::SCAN_CHANNELS)));
    say(&format!(
        "{build}: the rings ready at step {}, the DSP released at step {} ({} time(s)), {} stall(s); its \
         registration @{}, answered @{}, F2/0A @{}; the MCU's first L1 message @{}; main's first IDLE at step {} ({} \
         instruction(s) to the end, pc 0x{:06X}); {} d2m record(s) posted; the run ended at step {} ({stop:?}){}",
        opt(s.rings_at),
        opt(s.released_at),
        s.releases,
        s.stalls,
        opt(registered),
        opt(answered),
        opt(synced),
        opt(l1),
        opt(s.first_idle),
        s.instret,
        s.pc,
        s.posted,
        s.steps,
        s.reset.as_deref().map_or_else(String::new, |t| format!(": {t}"))
    ));
    c.eq("the start and the rings ready release the DSP once", s.releases, 1)?;
    c.ok(
        "released when the rings are ready",
        s.released_at.zip(s.rings_at).is_some_and(|(r, b)| r >= b),
    )?;
    c.eq("no stall under reading (a)", s.stalls, 0)?;
    c.ok(
        "its registration after the rings are ready",
        registered.zip(s.rings_at).is_some_and(|(p, b)| p > b),
    )?;
    c.ok("the MCU answers it", answered.is_some())?;
    c.ok("the device sync: F2/0A", synced.is_some())?;
    c.ok("the DSP reaches main's first IDLE", s.first_idle.is_some())?;
    c.eq("every access decoded by the DSP's views", s.unmapped, (0, 0))?;
    c.eq("no port left to the RHEA bus's latch", s.latched, 0)?;
    frontier(build, &mut a, &s, (&stop, &t), pin, c)
}

/// The frontier, the L1's answers as `pin` counts them.
fn frontier(
    build: &str,
    a: &mut Assembled,
    s: &Seen,
    (stop, t): (&RunStop, &Transcript),
    pin: Frontier,
    c: &mut Checks,
) -> Result<(), Failed> {
    let rx = upp(a).fab().devs().lle().unwrap().mfi.rx.clone();
    let answered = |msg: u8| {
        t.records()
            .filter(|x| {
                let e = x.as_entry();
                x.dir == Dir::D2m && e.resource() == res::L1_DSP && e.msg_id() == msg
            })
            .count()
    };
    let (search, scan) = (answered(l1::NO_PSW_FOUND), answered(l1::ALL_RSSI_RESULTS));
    let text = s.stop.clone().unwrap_or_default();
    say(&format!(
        "{build}: the frontier -- {} RX window(s), the last opened at step {}; {} block(s), {} request(s) ({} merged), {} \
         word(s) read, {} overrun(s), {} underrun(s); the L1's answers 3C/8A x{search}, 3C/8B x{scan}; the DSP at pc \
         0x{:06X}: {}; the run ended at step {} ({stop:?})",
        rx.windows,
        rx.start,
        rx.n_blocks,
        rx.n_requests,
        rx.n_merged,
        rx.n_read,
        rx.n_overrun,
        rx.n_underrun,
        s.pc,
        if text.is_empty() { "no stop" } else { text.as_str() },
        s.steps,
    ));
    c.ok("the receive path's windows run", rx.windows >= 1 && rx.n_blocks > 1)?;
    c.eq(
        "every block a request, no word dropped, no empty read",
        (rx.n_requests, rx.n_merged, rx.n_overrun, rx.n_underrun),
        (rx.n_blocks, 0, 0, 0),
    )?;
    c.eq("no reset", s.reset.clone(), None)?;
    c.eq(
        "the L1's answers: the search's (3C/8A) and the band scans' (3C/8B)",
        (search, scan),
        (pin.search, pin.scans),
    )?;
    c.eq("no stop", s.stop.clone(), None)?;
    c.eq("the run reaches the budget", format!("{stop:?}"), "Reached".to_owned())
}

/// The control, the gate off (`RingsGate::Off`): the registration is posted long before the rings are ready and wiped
/// by `hw_mdi_reset`; the reset `0x18` (`DSP_STARTUP_FAILED`) comes at `control_reset`, pinned on every build.
fn control(build: &str, image: &[u8], control_reset: u64, c: &mut Checks) -> Result<(), Failed> {
    let mut k = machine(image, true)?;
    upp(&mut k).set_rings_gate(RingsGate::Off);
    upp(&mut k).record_mdi_transcript(&Header {
        mode: Mode::Lle,
        firmware: 0,
    });
    let mut rk = runner();
    let (kstop, bytes) = run_to(&mut k, &mut rk, CONTROL_BUDGET);
    let ks = seen(&mut k, &rk);
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let registered = t
        .records()
        .find(|x| x.dir == Dir::D2m && x.as_entry().resource() == 0xD0)
        .map(|x| x.at);
    say(&format!(
        "{build}: the control, the rings' gate off: the DSP released at step {}, its registration @{}, the rings \
         ready at step {}; {} d2m record(s) posted; the run ended at step {} ({kstop:?}){}",
        opt(ks.released_at),
        opt(registered),
        opt(ks.rings_at),
        ks.posted,
        ks.steps,
        ks.reset.as_deref().map_or_else(String::new, |t| format!(": {t}"))
    ));
    c.ok(
        "the registration posted before the rings are ready",
        registered.zip(ks.rings_at).is_some_and(|(p, b)| p < b),
    )?;
    c.ok(
        "the control takes the reset 0x18",
        ks.reset.as_deref().is_some_and(|t| t.contains("0x18")),
    )?;
    c.eq("at the control's pinned step", ks.steps, control_reset)
}
/// The first fetch without the boot window's alias (the reset vector then read from the flash window's top), past the
/// rings ready: what the core does is printed.
fn first_fetch(build: &str, image: &[u8], c: &mut Checks) -> Result<(), Failed> {
    let mut b = machine(image, false)?;
    let mut rb = runner();
    let _ = b.machine.run(&mut rb, FETCH_BUDGET);
    let nb = seen(&mut b, &rb);
    say(&format!(
        "{build}: without the boot window's alias of 0xFFFF00 the DSP ran {} instruction(s), pc 0x{:06X}, {}",
        nb.instret,
        nb.pc,
        match (&nb.stop, nb.first_idle) {
            (Some(stop), _) => format!("and stopped: {stop}"),
            (None, Some(n)) => format!("and reached main's first IDLE at step {n}"),
            (None, None) => "and neither stopped nor idled".to_owned(),
        }
    ));
    c.eq("released there too", nb.releases, 1)
}

/// Determinism: two machines side by side, byte-identical with the DSP held, at `mid_boot`, and past the device sync in
/// the receive path's first windows; both runs end alike, at the same step.
fn determinism(image: &[u8], mid_boot: u64, c: &mut Checks) -> Result<(), Failed> {
    let (mut x, mut y) = (machine(image, true)?, machine(image, true)?);
    let (mut rx, mut ry) = (runner(), runner());
    for p in [POINTS[0], mid_boot, POINTS[1]] {
        let ex = x.machine.run(&mut rx, p);
        let ey = y.machine.run(&mut ry, p);
        let (at, ay) = (upp(&mut x).fab().ctx().steps, upp(&mut y).fab().ctx().steps);
        c.eq(
            &format!("both runs toward step {p} end alike"),
            (format!("{ey:?}"), ay),
            (format!("{ex:?}"), at),
        )?;
        let (sx, sy) = (x.machine.save().map_err(fail)?, y.machine.save().map_err(fail)?);
        c.ok(&format!("two runs byte-identical at step {at}"), sx == sy)?;
    }
    Ok(())
}

/// The fast variants: plain batches and sleep skips byte-identical to the general-only run over the MCU's boot with
/// the DSP held, the gate's opening, the DSP's boot and its first `IDLE`, to `variants_to`.
fn variants(image: &[u8], variants_to: u64, c: &mut Checks) -> Result<(), Failed> {
    let (mut g, mut f) = (machine(image, true)?, machine(image, true)?);
    g.machine.set_general_only(true);
    let (mut rg, mut rf) = (runner(), runner());
    let sg = g.machine.run(&mut rg, variants_to);
    let _ = f.machine.run(&mut rf, variants_to);
    c.eq(
        "the general-only run reaches the stretch's end",
        format!("{sg:?}"),
        "Reached".to_owned(),
    )?;
    let gl = upp(&mut g).lle().unwrap();
    c.ok(
        "the DSP released at the rings ready ran to its first IDLE in the stretch",
        gl.first_idle.is_some() && gl.agent.stats().releases == 1,
    )?;
    let (bg, bf) = (g.machine.save().map_err(fail)?, f.machine.save().map_err(fail)?);
    c.ok(
        &format!("the plain batches and sleep skips equal the general step at {variants_to}"),
        bg == bf,
    )
}

/// The full audit (each skip checked against the work it replaces) with no finding over [`AUDIT_TO`]'s stretch, with
/// no DSP timing (`DspTiming::NONE`) and reading (b): the release, the DSP's boot, its stall and the MCU going on with
/// the DSP stalled. It checks the node's due functions and item 16b's place in the skips and batches, which neither the
/// timing nor the gate touches. Under reading (a) the DSP runs only from the rings ready, 8–14 M steps in, and under
/// LLE mode's timing nearly every access leaves a quiet window to audit, too many to run, so `variants` covers both.
fn audit(image: &[u8], c: &mut Checks) -> Result<(), Failed> {
    let mut u = machine(image, true)?;
    upp(&mut u).set_dsp_timing(DspTiming::NONE);
    upp(&mut u).set_rings_gate(RingsGate::Access);
    u.machine.audit_mode(Audit::Full);
    let mut ru = runner();
    let su = u.machine.run(&mut ru, AUDIT_TO);
    c.eq("the audited run finds nothing", format!("{su:?}"), "Reached".to_owned())?;
    c.ok(
        "the DSP ran to its stall in the audited stretch",
        upp(&mut u).lle().unwrap().first_stall.is_some(),
    )
}

fn one_build(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    boot(b.name, &image, b.frontier, c)?;
    control(b.name, &image, b.control_reset, c)?;
    first_fetch(b.name, &image, c)?;
    determinism(&image, b.mid_boot, c)?;
    variants(&image, b.variants_to, c)?;
    audit(&image, c)
}

fn main() {
    let mut trials = Vec::new();
    for b in builds() {
        let name = format!(
            "lle_machine {}: the MCU's start releases the Lead3 at the rings ready; the device sync; the frontier; the \
             control; the first fetch; determinism",
            b.name
        );
        trials.push(trial::on_die(&name, b.name, false, move |c| one_build(b, c)));
    }
    trial::run_within_jobs(trials);
}
