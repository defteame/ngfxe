// SPDX-License-Identifier: MPL-2.0

//! The TDMA timing engine under the DSP's own code, on the tested builds' dies. The rig's bare Lead3 (`lle/mod.rs`)
//! boots through LLE mode's devices to `main`'s first idle, with the CTSI clocked (the 26 MHz tick, the 32,768 Hz sleep
//! clock), ticked and its raises applied as the UPP node does, and runs on from that idle.
//!
//! What the DSP's code does there \[C, the six builds\]: its main loop (`main`'s last call, 04.08 `0x856F24`) arms the
//! frame-timing compare `CTSIGPFTCITR1` a few hundred quarter bits ahead of FTC (the idle wait `0x42976B`) and idles
//! until v10's handler, taking the compare's `HW_GenFTCInt1` (IIDR7 bit 1, unmasked by the timing initialisation)
//! through the routes, sets the wait's flag and disarms the compare. With no m2d record pending the loop then sleeps
//! (`0x42166A`): every mask closed but the m2d state machine's, `IER0` v12 and v14 only, the deep `IDLE`, until the MCU
//! posts. The 1600's 07.02 waits for two such compares a pass before it sleeps, and its compare has matched once
//! before `main`'s first idle (its row's `frame_waits`). The trial holds that in three phases:
//!
//! - A, no MCU: the DSP's own compare produces the frame interrupt v10 takes; the main loop passes its `IDLE`, then
//!   sleeps;
//! - B, the MCU's side in miniature: every few milliseconds the MCU's time server posts an `F2/03` request for the
//!   sleep-clock calibration ([`post`]). Each time the loop wakes on v14, answers, takes v10 and sleeps again, and
//!   every `F2/04` answer says "not calibrated": the DSP measures the sleep clock only in its deep sleep (`0x420D94` →
//!   `0x421283`/`0x4212BE`), which needs the MCU's L1 dialogue;
//! - C, no MCU again, to 4.1 s: the DSP's registered events (RET as its timing initialisation wrote it, counted from
//!   the CTSI's reset, then from each event as SCC restarts) arrive at 2 s and `RET + 1` sleep clocks later, as the
//!   engine's captures measure. Each pends `0x407` for the MCU (the heartbeat its REG_EVENT timers ride on, with no L1
//!   schedule) and `0x41F` and the latch for the DSP, which has them masked (they are its deep sleep's).
//!
//! The DSP never enables the DSP timers' sources (IIDR6 bits 9–10), so DSPTIM has nothing to drive \[C\].
//!
//! It prints only counts, vectors, bits and the engine's counting, no value the firmware writes. An absent die is a
//! loud skip (`NGFXE_CACHE/dies`, default `%LOCALAPPDATA%\ngfxe`). `NGFXE_LLE_TIMING_DEBUG` prints each idle.

#![allow(clippy::print_stderr)]

use ngfxe_tests::lle;

use std::collections::BTreeMap;

use lle::{CURSORS, DspBus, M2D_RING};
use ngfxe_cpu_c55x::{Config, Lead3, Step};
use ngfxe_emu_core::{BusChange, Ctx, EffectSink, NetId, Processor, ResetKind, Time};
use ngfxe_ip_upp::clock::{MASTER_HZ, MASTER_PER_TICK, SYSCLK_HZ};
use ngfxe_ip_upp::ctsi::tdma;
use ngfxe_ip_upp::mdi::sm::MdiSm;
use ngfxe_ip_upp::{dspmif, lead3mmi};
use ngfxe_mdi as mdi;
use ngfxe_mdi::msg::{ctrl, res};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;

/// The tested `upp` LLE builds of the first DSP generation, whose main loop this trial holds, each with the die id
/// `DSP_UPPIdR` answers and its UPP generation's `DSP_DMIfCtrlR2` start value.
fn builds() -> Vec<(&'static str, u16, u16)> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .first_dsp_generation()
        .upp()
        .into_iter()
        .map(|b| (b.name, b.upp_id, b.dmif_ctrl_r2))
        .collect()
}

/// The build's frame compare waits a pass and the compare's matches before `main`'s first idle: its row's
/// (`Facts::frame_waits`), else the first generation's one and none.
fn frame_waits(build: &str) -> (u64, u64) {
    ngfxe_tests::builds()
        .get(build)
        .and_then(|b| b.upp())
        .and_then(|f| f.frame_waits)
        .map_or((1, 0), |w| (w.per_pass, w.before_idle))
}

/// The boot's budget to `main`'s first idle (the bare harness's, `lead3::BOOT_BUDGET`).
const BOOT_BUDGET: u64 = ngfxe_tests::lead3::BOOT_BUDGET;
/// Phase A's guest time from the first idle, in milliseconds.
const PHASE_A_MS: u64 = 20;
/// Phase B's guest time, in milliseconds, and the MCU's posts' period.
const PHASE_B_MS: u64 = 60;
const POST_MS: u64 = 5;
/// Phase C runs to these guest milliseconds from the CTSI's reset: past the first registered event (2 s), then past the
/// second.
const PHASE_C1_MS: u64 = 3_000;
const PHASE_C2_MS: u64 = 4_100;
/// Master ticks a millisecond.
const MASTER_PER_MS: u64 = MASTER_HZ / 1_000;
/// Machine ticks a quarter bit (13 MHz / 12 on the 26 MHz tick) \[D\].
const QB_TICKS: u64 = 24;
/// The d2m ring's first element, the DSP's data word (`BSA45`).
const D2M_RING: u32 = 0x60FA;

/// The MCU time server's `F2/03` request: media `0x12` (the MDI link), the DSP's device `0x7C` from the MCU's `0x00`,
/// resource `0xF2`, length 6, the DSP's object `0x01` from the server's, transaction `0x01`, message `0x03`, two zero
/// octets.
const F2_03: [u8; 12] = [0x12, 0x7C, 0x00, 0xF2, 0x00, 0x06, 0x01, 0x31, 0x01, 0x03, 0x00, 0x00];

/// The fabric's queue: raises and lowers as a device phase leaves them.
struct Queue(Vec<(u16, bool)>);

impl EffectSink for Queue {
    fn raise(&mut self, n: NetId) {
        self.0.push((n.0, true));
    }
    fn lower(&mut self, n: NetId) {
        self.0.push((n.0, false));
    }
    fn bus_change(&mut self, _: BusChange) {}
}

/// Every raise and lower queued, applied to the CTSI as the node's fabric applies them.
fn apply(bus: &mut DspBus, q: Vec<(u16, bool)>) {
    let r = &mut bus.rig;
    for (id, up) in q.into_iter().chain(r.d.nets.drain(..)) {
        if up {
            let _ = r.d.ctsi.raise_source(u32::from(id));
        } else {
            r.d.ctsi.lower_source(u32::from(id));
        }
    }
}

/// The node's device phase at the core's time, in miniature: the PLLs' settles (the rig's `settle`), the CTSI's tick,
/// every raise applied to the CTSI, and the Lead3's lines from the CTSI's DSP-side requests.
fn phase(core: &mut Lead3<DspBus>, bus: &mut DspBus) {
    let now = core.local();
    bus.rig.settle(now, core);
    let r = &mut bus.rig;
    r.d.ctsi.tick(now.0 / MASTER_PER_TICK, &mut r.cx.fx, &mut ());
    let mut q = Queue(Vec::new());
    r.cx.drain(&mut q);
    apply(bus, q.0);
    core.set_irq_inputs(bus.rig.dsp_lines());
}

/// The node's next due, in master ticks: the CTSI's (its sleep clock's next edge, the engine's next compare) and the
/// PLLs' settles.
fn next_due(bus: &DspBus) -> Time {
    let d = &bus.rig.d;
    let tick = d
        .pll
        .iter()
        .map(ngfxe_ip_upp::pll::Pll::tick_due)
        .fold(d.ctsi.tick_due(), u64::min);
    Time(tick.saturating_mul(MASTER_PER_TICK))
}

/// The MCU's m2d post of an ISI message, as `hw_mdi_m2d_write` posts it: its bytes as big-endian halfwords from the
/// head on, the head advanced, then the m2d state machine's look (its raise applied).
fn post(bus: &mut DspBus, sm: &mut MdiSm, msg: &[u8]) {
    let head = bus.word(CURSORS);
    let words: Vec<u16> = msg
        .chunks(2)
        .map(|c| u16::from_be_bytes([c[0], c.get(1).copied().unwrap_or(0)]))
        .collect();
    for (k, w) in words.iter().enumerate() {
        bus.put(M2D_RING + u32::from((head + k as u16) % mdi::SLOTS), *w);
    }
    bus.put(CURSORS, (head + words.len() as u16) % mdi::SLOTS);
    let mut cx = Ctx::new("mcu");
    sm.look(&bus.api_ram(), &mut cx.fx);
    let mut q = Queue(Vec::new());
    cx.drain(&mut q);
    apply(bus, q.0);
}

/// A d2m record as the MCU reads it: resource, message id, the payload's first octet.
type D2m = (u8, u8, u8);

/// The MCU's d2m read (`hw_mdi_d2m_read`): every record the DSP has posted, the tail advanced.
fn read_d2m(bus: &mut DspBus) -> Vec<D2m> {
    let mut out = Vec::new();
    loop {
        let (head, tail) = (bus.word(CURSORS + 2), bus.word(CURSORS + 3));
        if head == tail {
            return out;
        }
        let at = |k: u16| D2M_RING + u32::from((tail + k) % mdi::SLOTS);
        let h: Vec<[u8; 2]> = (0..6).map(|k| bus.word(at(k)).to_be_bytes()).collect();
        let len = u16::from_be_bytes(h[2]) & 0x7FFF;
        let total = 3 + len.div_ceil(2);
        out.push((h[1][1], h[4][1], h[5][0]));
        bus.put(CURSORS + 3, (tail + total) % mdi::SLOTS);
    }
}

/// What a run saw.
#[derive(Debug, Default)]
struct Tally {
    insns: u64,
    idles: u64,
    wakes: u64,
    vectors: BTreeMap<u8, u64>,
    /// Master ticks from the run's start to the first v10 entry.
    first_v10: Option<u64>,
    stop: Option<String>,
    posts: u64,
    d2m: Vec<D2m>,
}

/// The node's loop in miniature from an idle core, for `ms` of guest time: a step, then a device phase; an idle core
/// skips to the next due (the machine's sleep skip). With `post_ms`, the MCU posts `F2/03` that often.
fn run(core: &mut Lead3<DspBus>, bus: &mut DspBus, ms: u64, post_ms: Option<u64>, build: &str) -> Tally {
    let mut t = Tally::default();
    let (t0, i0) = (core.local(), core.instret());
    let end = Time(t0.0 + ms * MASTER_PER_MS);
    let mut sm = MdiSm::new(ngfxe_node_upp::wiring::mdi_sm(), &bus.api_ram());
    let mut next_post = post_ms.map(|p| Time(t0.0 + p * MASTER_PER_MS));
    let mut idle = true;
    while core.local() < end {
        if let Some(p) = next_post
            && core.local() >= p
        {
            post(bus, &mut sm, &F2_03);
            t.posts += 1;
            next_post = post_ms.map(|q| Time(p.0 + q * MASTER_PER_MS));
            core.set_irq_inputs(bus.rig.dsp_lines());
        }
        match core.step(bus) {
            Step::Ran => {
                if idle {
                    t.wakes += 1;
                    idle = false;
                }
                if let Some((v, _)) = core.last().entry {
                    *t.vectors.entry(v).or_default() += 1;
                    if v == 10 && t.first_v10.is_none() {
                        t.first_v10 = Some(core.local().0 - t0.0);
                    }
                }
                phase(core, bus);
            }
            Step::Idle => {
                if !idle {
                    t.idles += 1;
                    idle = true;
                    debug_idle(core, bus, build, &t);
                }
                let mut due = next_due(bus).max(Time(core.local().0 + 1)).min(end);
                if let Some(p) = next_post {
                    due = due.min(p.max(Time(core.local().0 + 1)));
                }
                core.set_local(due);
                phase(core, bus);
            }
            Step::Stopped => {
                t.stop = Some(core.stopped().map(ToString::to_string).unwrap_or_default());
                break;
            }
        }
        t.d2m.extend(read_d2m(bus));
    }
    t.insns = core.instret() - i0;
    t
}

/// With `NGFXE_LLE_TIMING_DEBUG` set: where each idle is, and what the engine has armed.
fn debug_idle(core: &Lead3<DspBus>, bus: &DspBus, build: &str, t: &Tally) {
    if !ngfxe_host::roots::flag("NGFXE_LLE_TIMING_DEBUG") {
        return;
    }
    let h = bus.rig.d.ctsi.dsp_half().unwrap();
    let armed: Vec<String> = tdma::CHANNELS
        .iter()
        .filter_map(|ch| {
            let v = h.latch[usize::from(ch.off >> 1)];
            h.tdma.until_ftc(&h.latch, v).map(|d| format!("{:03X}(+{d})", ch.off))
        })
        .collect();
    eprintln!(
        "{build}: idle {} at pc {:06X}, {} instructions; ftc {} fc {}; ier {:04X}/{:04X}; masks {:04X?}; armed {armed:?}",
        t.idles,
        core.regs().pc,
        core.instret(),
        h.tdma.ftc,
        h.tdma.fc,
        core.regs().ier[0],
        core.regs().ier[1],
        h.mask
    );
}

/// The MCU's start of the DSP and the DSP's boot to `main`'s first idle, through the devices (`lle_boot.rs`'s), with
/// the CTSI as the node builds it.
fn boot(build: &str, asic: u16, r2: u16, c: &mut Checks) -> Result<(Box<Lead3<DspBus>>, DspBus), Failed> {
    let nor = read_image(build)?;
    let mut bus = DspBus::die(build, &nor, asic);
    bus.rig.d.ctsi.set_clock(SYSCLK_HZ, 32_768).map_err(fail)?;
    let mut core: Box<Lead3<DspBus>> = Box::new(Lead3::new(Config::lead3()));
    for (off, v) in [
        (lead3mmi::CR, 0),
        (lead3mmi::ACR0, 2),
        (lead3mmi::ACR1, 2),
        (lead3mmi::ACR2, 0),
        (lead3mmi::ACR3, 0),
    ] {
        bus.rig.mcu_write(lead3mmi::BASE + off, v);
    }
    bus.rig.mcu_write(dspmif::BASE + dspmif::CTRL2, 0);
    bus.rig.mcu_write(dspmif::BASE + dspmif::CTRL2, r2);
    bus.rig.mcu_write(dspmif::BASE + dspmif::CTRL1, dspmif::START);
    c.ok("released", !bus.rig.d.dspmif.dsp_nets().unwrap().hold)?;
    let mut seen = 0u64;
    loop {
        let nets = bus.rig.d.dspmif.dsp_nets().unwrap();
        if nets.resets != seen {
            core.reset(ResetKind::PowerOn);
            seen = nets.resets;
        }
        if core.instret() >= BOOT_BUDGET {
            return Err(fail(format!("{build}: no first idle in {BOOT_BUDGET} instructions")));
        }
        match core.step(&mut bus) {
            Step::Ran => phase(&mut core, &mut bus),
            Step::Idle => return Ok((core, bus)),
            Step::Stopped => {
                return Err(fail(format!(
                    "{build}: the boot stopped: {}",
                    core.stopped().map(ToString::to_string).unwrap_or_default()
                )));
            }
        }
    }
}

fn trial_body(build: &str, asic: u16, r2: u16, c: &mut Checks) -> Result<(), Failed> {
    let (mut core, mut bus) = boot(build, asic, r2, c)?;
    let boot_insns = core.instret();
    let announced = read_d2m(&mut bus);
    let (frames0, ftc0) = {
        let h = bus.rig.d.ctsi.dsp_half().unwrap();
        (h.tdma.n_frames, h.tdma.ftc)
    };
    // phase A: no MCU
    let a = run(&mut core, &mut bus, PHASE_A_MS, None, build);
    let (hits_a, frames_a) = {
        let h = bus.rig.d.ctsi.dsp_half().unwrap();
        (h.tdma.hits, h.tdma.n_frames)
    };
    let sleep_ier = core.regs().ier;
    eprintln!(
        "{build}: first idle at {boot_insns} instructions, the engine at frame {frames0} FTC {ftc0}, {} d2m record(s) \
         before it; phase A ({PHASE_A_MS} ms, no MCU): {} instructions, {} idle(s), {} wake(s), vectors {:?}, the first \
         v10 {:?} master ticks on, GPFTCITR1 matched {}, then idle at pc {:06X} with IER0 {:04X}; stop {:?}",
        announced.len(),
        a.insns,
        a.idles,
        a.wakes,
        a.vectors,
        a.first_v10,
        hits_a[1],
        core.regs().pc,
        sleep_ier[0],
        a.stop
    );
    c.eq("phase A: no stop", a.stop.as_deref(), None)?;
    c.ok(
        "the engine counts frames",
        frames_a >= frames0 + PHASE_A_MS * 1_000 / 4_615 - 1,
    )?;
    let (waits, before) = frame_waits(build);
    c.eq(
        "phase A: GPFTCITR1 matched once a wait (and before the idle as the row says)",
        u64::from(hits_a[1]),
        before + waits,
    )?;
    c.eq(
        "phase A: v10 taken once a wait, nothing else",
        a.vectors.clone(),
        BTreeMap::from([(10u8, waits)]),
    )?;
    let first = a.first_v10.unwrap_or(u64::MAX);
    c.ok(
        "the first v10 within a frame of the idle",
        first < 5_000 * QB_TICKS * MASTER_PER_TICK,
    )?;
    c.eq(
        "phase A: one pass past its waits' IDLEs, then idle again",
        (a.wakes, a.idles),
        (waits, waits),
    )?;
    c.eq("the sleep: IER0 v12 and v14 alone", sleep_ier[0], (1 << 12) | (1 << 14))?;
    let h = bus.rig.d.ctsi.dsp_half().unwrap();
    c.eq("the sleep: nothing armed in the engine", h.tdma.due(&h.latch), u64::MAX)?;
    // phase B: the MCU posts F2/03 every POST_MS
    let b = run(&mut core, &mut bus, PHASE_B_MS, Some(POST_MS), build);
    let (hits, frames, captures) = {
        let h = bus.rig.d.ctsi.dsp_half().unwrap();
        (h.tdma.hits, h.tdma.n_frames, h.tdma.n_captures)
    };
    let f2_04: Vec<&D2m> = b
        .d2m
        .iter()
        .filter(|r| r.0 == res::DSP_CTRL && r.1 == ctrl::CAL_RESP)
        .collect();
    eprintln!(
        "{build}: phase B ({PHASE_B_MS} ms, F2/03 every {POST_MS} ms): {} post(s), {} instructions, {} idle(s), {} \
         wake(s), vectors {:?}, GPFTCITR1 matched {} in all, d2m records {:?}, F2/04 status {:?}; the engine {} frames, \
         {} capture(s); stop {:?}",
        b.posts,
        b.insns,
        b.idles,
        b.wakes,
        b.vectors,
        hits[1],
        b.d2m.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(),
        f2_04.iter().map(|r| r.2).collect::<Vec<_>>(),
        frames,
        captures,
        b.stop
    );
    c.eq("phase B: no stop", b.stop.as_deref(), None)?;
    c.ok("phase B: posts made", b.posts >= PHASE_B_MS / POST_MS - 1)?;
    let (v10, v14) = (
        b.vectors.get(&10).copied().unwrap_or(0),
        b.vectors.get(&14).copied().unwrap_or(0),
    );
    c.eq("phase B: v14 once per post", v14, b.posts)?;
    c.eq("phase B: v10 once a wait, a pass per post", v10, waits * b.posts)?;
    c.eq(
        "phase B: the main loop passes its IDLEs once per post (the sleep's, woken by v14; each wait's, by v10)",
        (b.wakes, b.idles),
        ((1 + waits) * b.posts, (1 + waits) * b.posts),
    )?;
    c.eq("phase B: an F2/04 per F2/03", f2_04.len() as u64, b.posts)?;
    c.ok(
        "phase B: every F2/04 says not calibrated",
        f2_04.iter().all(|r| r.2 == 1),
    )?;
    // phase C: no MCU again, through two registered events
    let to = |core: &Lead3<DspBus>, ms: u64| ms.saturating_sub(core.local().0 / MASTER_PER_MS);
    let ms1 = to(&core, PHASE_C1_MS);
    let c1 = run(&mut core, &mut bus, ms1, None, build);
    let first = capture_pos(&bus);
    let events1 = bus.rig.d.ctsi.n_regev;
    let ms2 = to(&core, PHASE_C2_MS);
    let c2 = run(&mut core, &mut bus, ms2, None, build);
    let second = capture_pos(&bus);
    let r = &bus.rig.d.ctsi;
    let h = r.dsp_half().unwrap();
    eprintln!(
        "{build}: phase C (to {PHASE_C2_MS} ms, no MCU): {} instructions, vectors {:?}; registered events {} then {}, \
         captures {}, the captures' positions (system clocks) {first} and {second}, {} apart; pending IIDR3 {:04X} \
         IIDR5 {:04X}; stops {:?} {:?}",
        c1.insns + c2.insns,
        c2.vectors,
        events1,
        r.n_regev,
        h.tdma.n_captures,
        second - first,
        r.pending[2],
        r.pending[4],
        c1.stop,
        c2.stop
    );
    c.eq(
        "phase C: no stop",
        (c1.stop.as_deref(), c2.stop.as_deref()),
        (None, None),
    )?;
    c.eq("phase C: the first registered event by 3 s", events1, 1)?;
    c.eq("phase C: a second, captured", (r.n_regev, h.tdma.n_captures), (2, 2))?;
    // RET + 1 sleep clocks in system clocks (13 MHz / 32,768 Hz), RET as the DSP left it
    let beat = u64::from(r.ret) + 1;
    let want = beat * 13_000_000 / 32_768;
    c.ok(
        "phase C: the events RET + 1 sleep clocks apart, by the engine's own captures",
        (second - first).abs_diff(want) <= 1,
    )?;
    c.eq("phase C: 0x407 for the MCU", r.pending[2] & 0x0100, 0x0100)?;
    c.eq(
        "phase C: 0x41F and the latch for the DSP",
        r.pending[4] & 0x0600,
        0x0600,
    )?;
    c.eq(
        "phase C: masked on the DSP's side: no vector",
        (c1.vectors.len(), c2.vectors.len()),
        (0, 0),
    )?;
    // IIDR6 bits 9-10: the DSP timers' sources
    c.eq("the DSP timers never unmasked", h.ever_unmasked[5] & 0x0600, 0)?;
    Ok(())
}

/// The last capture as the DSP reads it: `12 × (5,000 × FC + FTC)` plus the normalised prescaler (`0x421979`), in
/// system clocks from FC 0.
fn capture_pos(bus: &DspBus) -> u64 {
    let cap = bus.rig.d.ctsi.dsp_half().unwrap().tdma.cap;
    (u64::from(cap[2]) * 5_000 + u64::from(cap[1])) * 12 + (u64::from(cap[0]) + 9) % 12
}

fn main() {
    let mut trials = Vec::new();
    for (build, asic, r2) in builds() {
        let name = format!(
            "lle_timing {build}: from main's first idle the DSP's own compares drive v10 and its main loop past IDLE"
        );
        trials.push(trial::on_die(&name, build, false, move |c| {
            trial_body(build, asic, r2, c)
        }));
    }
    trial::run(trials);
}
