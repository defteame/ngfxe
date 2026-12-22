// SPDX-License-Identifier: MPL-2.0

//! The 7610 (WD2, `RH-51`) on the built-in network. Needs `--features wd2` and the first build's die in the die cache
//! (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4` makes it): a loud skip without it.
//!
//! The die its build pins, started again as a session runs it with the built-in SIM card in and the default cell on the
//! air, the DSP's own code running (LLE mode), the power key pressed as the factory's procedure presses it. The cellular
//! software finds the cell in its first scan and camps on it; with a card in it asks for a location update about 16 s
//! after power-on \[C:run\]. The run goes on until the network has accepted it and two seconds more have passed, at
//! most 40 s of phone time, and holds:
//!
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer;
//! - the network has the phone registered: one location update accepted, from the built-in card's subscriber;
//! - the phone's access bursts reached the network's random access channel, and every block of its own the network
//!   took passed its check: the uplink's coding, its fire code the burst coder's (`ngfxe_ip_upp::coder`), and its bursts
//!   at the network's frames;
//! - the burst coder checked the blocks the DSP received, every one good, and encoded the ones it sent.
//!
//! S60's two questions at its first start (the time, the date) are then answered with OK, and the phone idles for a minute
//! and a few seconds at its idle screen, the cellular software asleep between the network's pages, and holds:
//!
//! - the frame it broadcasts on its MBUS once the questions are answered has gone out and none waits: with no cable on
//!   the bus nobody answers it. While one waits the phone does not sleep;
//! - its clock keeps the machine's time: over a minute the kernel's count of ticks and the machine's steps agree within
//!   one tick, 15.625 ms. A sleep is counted at its end, so what is compared is the least the count is behind in the
//!   first and in the last seconds;
//! - its MCU is stopped for most of that time;
//! - a key pressed while it is stopped starts it within a millisecond, a text from the network is delivered and a call
//!   rings.
//!
//! The call is then answered and held for a minute: the network hears a speech frame of the phone's every 20 ms, each
//! passing its check, and the call is still up at its end. The transmit sequencer runs some 13,000 programs in that
//! time, each with entries that hold what the DSP's stack held (`ngfxe_ip_upp::mfi::fsm`).
//!
//! It prints the counts and the step of the network's acceptance, never a block's bytes. No firmware byte is kept.

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{HostPath, KeyId};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_node_wd2::Wd2Node;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::BUILD;
use ngfxe_tests::{fail, read_image};

/// The run's bound: 40 s of phone time, past the location update's 16 s with room \[C:run\].
const LONGEST: u64 = 40 * SECOND;
/// How far it goes on past the network's acceptance: the phone's release of its link and the channel's.
const AFTER: u64 = 2 * SECOND;
/// The steps a chunk of the run.
const CHUNK: u64 = SECOND;

/// The kernel's tick, 15,625 µs, in steps.
const TICK: u64 = SECOND / 64;
/// The kernel's count of its ticks since the phone's time was set, 64 bits, at its virtual address \[C:fw: the light
/// and the deep sleep add the ticks slept to it, and the system's time is its base and 15,625 µs for each\].
const TICKS: u32 = 0x8000_0508;
/// The MBUS driver's bytes at their virtual addresses \[C:fw\]: the frames it holds, which its check whether the phone may
/// sleep reads (`0x528B0C70`), and the number it gave the last one it took up to send (`0x528B0B18`).
const MBUS: (u32, u32) = (0x8000_ACA5, 0x800C_58B4);
/// How long the phone idles, and the seconds at its start and at its end in which the clock is read.
const IDLE: u64 = 60 * SECOND;
/// See [`IDLE`].
const READ: u64 = 5 * SECOND;
/// The longest a text may take to be delivered and a call to ring: a page, its answer and what follows \[S\].
const ANSWERS: u64 = 10 * SECOND;
/// How long the call is held, from [`SETTLES`] after its answer.
const CALL: u64 = 60 * SECOND;
/// How long the phone rings before the call is answered: it takes the key once it shows the call \[S\].
const RINGS: u64 = 2 * SECOND;
/// The network's assignment of the traffic channel and the phone's first speech on it \[S\].
const SETTLES: u64 = 2 * SECOND;
/// Speech frames a second on a full-rate channel.
const SPEECH: u64 = 50;
/// Who sends the text and calls.
const PEER: &str = "+15551234";
/// The steps between two looks at the idle phone.
const LOOK: u64 = TICK / 10;

/// What the session's node holds of the radio: the network's uplink counts (access bursts to the RACH, blocks taken,
/// blocks failing their check; speech frames taken, and failing theirs) and the burst coder's (blocks checked, of them
/// good, blocks encoded).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Radio {
    rach: u32,
    taken: u32,
    bad: u32,
    speech: u32,
    speech_bad: u32,
    checked: u64,
    good: u64,
    encoded: u64,
}

/// The radio's counts as the session's node holds them now; `None` without a WD2 node, its DSP side or a cell.
fn radio_of(s: &Session) -> Option<Radio> {
    let Some(AnyNode::Wd2(n)) = s.assembled().machine.nodes().first() else {
        return None;
    };
    let l = n.fab().d.lle.as_deref()?;
    let c = l.cell.as_deref()?;
    let st = c.bts.stats();
    let u = &l.coder.unit;
    Some(Radio {
        rach: st.rach,
        taken: st.ul_blocks,
        bad: st.ul_bad,
        speech: st.ul_speech,
        speech_bad: st.ul_speech_bad,
        checked: u.n_checks,
        good: u.n_good,
        encoded: u.n_encodes,
    })
}

/// The session's WD2 node.
fn node_of(s: &Session) -> Result<&Wd2Node, Failed> {
    match s.assembled().machine.nodes().first() {
        Some(AnyNode::Wd2(n)) => Ok(n),
        _ => Err(fail("no WD2 node")),
    }
}

/// The kernel's count of its ticks.
fn ticks_of(s: &Session) -> Result<u64, Failed> {
    let n = node_of(s)?;
    let word = |at: u32| {
        let pa = n.core().mmu().peek_pa(at, |pa| n.fab().word(pa))?;
        n.fab().word(pa)
    };
    match (word(TICKS), word(TICKS + 4)) {
        (Some(low), Some(high)) => Ok(u64::from(low) | u64::from(high) << 32),
        _ => Err(fail("the kernel's count of its ticks is not mapped")),
    }
}

/// The MBUS driver's frames waiting, and the last frame's number ([`MBUS`]).
fn mbus_of(s: &Session) -> Result<(u8, u8), Failed> {
    let n = node_of(s)?;
    let byte = |at: u32| {
        let pa = n.core().mmu().peek_pa(at, |pa| n.fab().word(pa))?;
        n.fab().peek(pa, 1)?.first().copied()
    };
    match (byte(MBUS.0), byte(MBUS.1)) {
        (Some(waiting), Some(last)) => Ok((waiting, last)),
        _ => Err(fail("the MBUS driver's bytes are not mapped")),
    }
}

/// The key `name`'s id.
fn key_of(s: &Session, name: &str) -> Result<KeyId, Failed> {
    let keys = s.keypad().ok_or_else(|| fail("no keypad"))?.keys;
    let key = keys.iter().position(|k| k.name == name);
    key.map(|key| KeyId(key as u16))
        .ok_or_else(|| fail("no key of that name"))
}

/// Runs `s` for `steps`, which nothing may stop.
fn on(s: &mut Session, steps: u64) -> Result<(), Failed> {
    match s.run(GuestDuration::Steps(steps)) {
        RunStop::Budget => Ok(()),
        stop => Err(fail(format!("step {}: the run stopped: {stop:?}", s.steps()))),
    }
}

/// The least the kernel's count is behind the machine's steps over `for_steps`, in steps, and at how many of how many
/// looks the MCU was stopped.
fn behind(s: &mut Session, for_steps: u64) -> Result<(i64, u64, u64), Failed> {
    let (end, mut least, mut stopped, mut looks) = (s.steps() + for_steps, i64::MAX, 0, 0);
    while s.steps() < end {
        on(s, LOOK)?;
        let counted = ticks_of(s)?.wrapping_mul(TICK);
        least = least.min(s.steps().wrapping_sub(counted) as i64);
        stopped += u64::from(node_of(s)?.core().waiting());
        looks += 1;
    }
    Ok((least, stopped, looks))
}

/// Runs `s` until the network says a line that starts with `line`, for at most `within` steps: the step of the line.
fn heard(s: &mut Session, line: &str, within: u64) -> Result<Option<u64>, Failed> {
    let by = s.steps() + within;
    let mut events = Vec::new();
    loop {
        s.drain_events(&mut events);
        let at = events.iter().find_map(|e| match e {
            Event::Net(n) if n.line.text.starts_with(line) => Some(n.step),
            _ => None,
        });
        if at.is_some() || s.steps() >= by {
            return Ok(at);
        }
        events.clear();
        on(s, SECOND / 10)?;
    }
}

/// The registered phone's minute of idle, a key, a text and a call (the module's text).
fn idles(c: &mut Checks, s: &mut Session, build: &str) -> Result<(), Failed> {
    let t0 = std::time::Instant::now();
    let ok = key_of(s, "lsk")?;
    for _ in 0..2 {
        s.command(Command::Key { key: ok, down: true });
        on(s, SECOND / 10)?;
        s.command(Command::Key { key: ok, down: false });
        on(s, 4 * SECOND)?;
    }
    let from = s.steps();
    let (first, a, of_a) = behind(s, READ)?;
    let (_, b, of_b) = behind(s, IDLE - READ)?;
    let (last, d, of_d) = behind(s, READ)?;
    let (stopped, looks) = (a + b + d, of_a + of_b + of_d);
    let drift = last - first;
    let (waiting, sent) = mbus_of(s)?;
    say(&format!(
        "wd2_network {build}: idle from step {from} to step {}, {:.0} s of host time: over {} s the phone's clock lost \
         {:.3} ms; the MCU stopped at {stopped} of {looks} looks; frames on the MBUS: {sent} sent, {waiting} waiting",
        s.steps(),
        t0.elapsed().as_secs_f64(),
        IDLE / SECOND,
        drift as f64 * 1_000.0 / SECOND as f64,
    ));
    c.ok(
        &format!("the frame for the MBUS has gone out and none waits ({sent} sent, {waiting} waiting)"),
        sent > 0 && waiting == 0,
    )?;
    c.ok(
        &format!("the phone's clock keeps the machine's time over a minute, within a tick ({drift} steps)"),
        drift.unsigned_abs() <= TICK,
    )?;
    c.ok(
        &format!("the MCU is stopped most of the time ({stopped} of {looks} looks)"),
        2 * stopped > looks,
    )?;
    // a key, pressed while the MCU is stopped
    let by = s.steps() + SECOND;
    while !node_of(s)?.core().waiting() && s.steps() < by {
        on(s, LOOK)?;
    }
    c.ok("the MCU stopped before the key", node_of(s)?.core().waiting())?;
    let key = key_of(s, "right")?;
    s.command(Command::Key { key, down: true });
    let pressed = s.steps();
    while node_of(s)?.core().waiting() && s.steps() < pressed + SECOND {
        on(s, 100)?;
    }
    let took = s.steps() - pressed;
    c.ok(
        &format!("the key starts the MCU within a millisecond ({took} steps)"),
        took <= SECOND / 1_000,
    )?;
    on(s, SECOND / 10)?;
    s.command(Command::Key { key, down: false });
    on(s, 2 * SECOND)?;
    // a text, then a call
    let sent = s.steps();
    s.command(Command::SmsIn {
        from: String::from(PEER),
        text: String::from("Hello"),
    });
    let came = heard(s, "NET  sms delivered to the phone", ANSWERS)?;
    let took = came.map(|at| at.saturating_sub(sent) as f64 / SECOND as f64);
    c.ok(
        &format!("the text is delivered, {took:.1?} s after the network has it"),
        came.is_some(),
    )?;
    on(s, 5 * SECOND)?;
    let called = s.steps();
    s.command(Command::CallIn {
        from: String::from(PEER),
    });
    let rang = heard(s, "NET  the phone rings", ANSWERS)?;
    let took = rang.map(|at| at.saturating_sub(called) as f64 / SECOND as f64);
    c.ok(
        &format!("the call rings, {took:.1?} s after the network has it"),
        rang.is_some(),
    )?;
    holds(c, s)
}

/// The ringing phone answers, and the call holds (the module's text).
fn holds(c: &mut Checks, s: &mut Session) -> Result<(), Failed> {
    on(s, RINGS)?;
    let key = key_of(s, "send")?;
    s.command(Command::Key { key, down: true });
    on(s, SECOND / 10)?;
    s.command(Command::Key { key, down: false });
    c.ok(
        "the phone answers",
        heard(s, "NET  the phone answers", ANSWERS)?.is_some(),
    )?;
    on(s, SETTLES)?;
    let from = radio_of(s).unwrap_or_default();
    on(s, CALL)?;
    let to = radio_of(s).unwrap_or_default();
    let ended = heard(s, "NET  call", 0)?;
    let (speech, bad) = (to.speech - from.speech, to.speech_bad - from.speech_bad);
    c.ok(
        &format!(
            "the call holds for {} s ({speech} speech frames taken from the phone, {bad} failing their check; the \
             network's end of it at {ended:?})",
            CALL / SECOND
        ),
        bad == 0 && u64::from(speech) + 1 >= CALL / SECOND * SPEECH && ended.is_none(),
    )
}

/// The die started again with the built-in card in and the default cell, run to its registration and on (the module's
/// text).
fn registers(c: &mut Checks) -> Result<(), Failed> {
    let die = read_image(BUILD)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail("the first build is not registered"))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    o.sim.spec = String::from(dct4_wd2::SIM);
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).map_err(|e| fail(format!("the session: {:?}", e.lines)))?;
    let t0 = std::time::Instant::now();
    let mut registered_at = None;
    let (stop, steps) = loop {
        let stop = s.run(GuestDuration::Steps(CHUNK));
        let steps = s.steps();
        if registered_at.is_none() && s.status().network.registered {
            registered_at = Some(steps);
        }
        let over = !matches!(stop, RunStop::Budget);
        if over || steps >= LONGEST || registered_at.is_some_and(|at| steps >= at + AFTER) {
            break (stop, steps);
        }
    };
    let net = s.status().network;
    let r = radio_of(&s).unwrap_or_default();
    say(&format!(
        "wd2_network {BUILD}: the run ended at step {steps} ({stop:?}) after {:.0} s of host time; the network's \
         acceptance at step {registered_at:?}; cell {}, registered {}; {} access burst(s) on the RACH, {} block(s) \
         taken, {} failing their check; the coder: {} block(s) checked, {} good, {} encoded",
        t0.elapsed().as_secs_f64(),
        net.cell,
        net.registered,
        r.rach,
        r.taken,
        r.bad,
        r.checked,
        r.good,
        r.encoded
    ));
    c.ok(
        &format!("no stop: the run went its way to step {steps} ({stop:?})"),
        matches!(stop, RunStop::Budget),
    )?;
    c.ok(
        "the cell on the air and the phone registered: the network accepted its location update",
        net.cell && net.registered && registered_at.is_some(),
    )?;
    c.ok(
        &format!(
            "the phone's access bursts on the random access channel ({}) and every block of its own the network took \
             passing its check ({} taken, {} failing)",
            r.rach, r.taken, r.bad
        ),
        r.rach >= 1 && r.taken >= 2 && r.bad == 0,
    )?;
    c.ok(
        &format!(
            "the burst coder: the blocks the DSP received checked, every one good ({} of {}), and the ones it sent \
             encoded ({})",
            r.good, r.checked, r.encoded
        ),
        r.checked > 0 && r.good == r.checked && r.encoded >= u64::from(r.taken),
    )?;
    idles(c, &mut s, BUILD)
}

fn main() {
    let name = "wd2: the 7610 registers on the built-in network with the built-in SIM card in: its location update \
                accepted, its access bursts heard, every block of its own taken good, the burst coder's fire code both \
                ways; then a minute of idle by its own clock and the machine's, a key, a text and a call held for a \
                minute";
    trial::run(vec![trial::on_die(name, BUILD, false, registers)]);
}
