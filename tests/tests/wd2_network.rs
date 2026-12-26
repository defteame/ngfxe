// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones (the 7610 and the 6600, [`PHONES`]) on the built-in network. Needs `--features wd2` and each one's
//! die in the die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4 nhl10-v5.53.0` makes them): a loud skip of
//! the phone without it.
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
//! S60's two questions at its first start (the time, the date) are then answered with OK, each once it stands on the
//! screen, and the phone idles for a minute and a few seconds at its idle screen, the cellular software asleep between
//! the network's pages, and holds:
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
//! time, each with entries that hold what the DSP's stack held (`ngfxe_ip_upp::mfi::fsm`). The far end is heard at the
//! phone's earpiece all through that minute: the network's frames for the caller's number, the only sound the host gives
//! here, decoded by the DSP. A snapshot taken at its end, started in a session of its own, still hears it. The phone then
//! ends the call and dials: the far end answers and is heard again.
//!
//! The phone ends that call too, and somebody calls it right after: 300 ms after the key the network is still clearing the
//! ended call, so the caller hears busy, and the phone calls out as before; 500 ms after the key it rings.
//!
//! It prints the counts and the step of the network's acceptance, never a block's bytes. No firmware byte is kept.

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{HostPath, KeyId};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_host::sounds::Sounds;
use ngfxe_node_wd2::Wd2Node;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::steady;
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::{ASKED_SHA256, PHONES};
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
/// The MBUS driver's bytes at their virtual addresses in each of [`PHONES`] \[C:fw\]: the frames it holds, which its check
/// whether the phone may sleep reads (the 7610's at `0x528B0C70`, the 6600's at `0x9E54C` of the core), and the number it
/// gave the last one it took up to send (`0x528B0B18`, `0x9E3F4`).
const MBUS: [(u32, u32); 2] = [(0x8000_ACA5, 0x800C_58B4), (0x8000_A989, 0x800C_0094)];
/// How long the phone idles, and the seconds at its start and at its end in which the clock is read.
const IDLE: u64 = 60 * SECOND;
/// See [`IDLE`].
const READ: u64 = 5 * SECOND;
/// How long the trial waits for each of S60's questions: the 6600 asks the first some 4 s after its registration
/// \[C:run\].
const ASKED_BY: u64 = 30 * SECOND;
/// How long a question stands unchanged on the screen before it is answered.
const STANDS: u64 = SECOND / 2;
/// The longest a text may take to be delivered and a call to ring: a page, its answer and what follows \[S\].
const ANSWERS: u64 = 10 * SECOND;
/// How long the call is held, from [`SETTLES`] after its answer.
const CALL: u64 = 60 * SECOND;
/// How long the phone rings before the call is answered: it takes the key once it shows the call \[S\].
const RINGS: u64 = 2 * SECOND;
/// A call that comes in so long after the End key finds the ended one still being cleared: the caller hears busy \[C:run\].
const STILL_BUSY: u64 = 300 * SECOND / 1_000;
/// So long after the key it is cleared, and the phone rings \[C:run\].
const FREE_AGAIN: u64 = 500 * SECOND / 1_000;
/// How long the network calls a phone that doesn't answer it.
const PAGED: u64 = 15 * SECOND;
/// The network's assignment of the traffic channel and the phone's first speech on it \[S\].
const SETTLES: u64 = 2 * SECOND;
/// Speech frames a second on a full-rate channel.
const SPEECH: u64 = 50;
/// Who sends the text and calls. The far end's sound goes by the last digit, here a tune.
const PEER: &str = "+15551234";
/// The number the phone dials, the same tune.
const DIALLED: &str = "5551234";
/// How long a key is held, and as long up between two digits.
const HOLD: u64 = SECOND / 10;
/// The sound is judged over so long, two of the far end's tunes.
const TALK: u64 = 4 * SECOND;
/// A block of 10 ms of the earpiece counts as heard above this RMS (full scale 32767) \[S\].
const HEARD_RMS: f64 = 100.0;
/// Blocks heard in every [`TALK`] for the far end to count as heard.
const HEARD: usize = 50;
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

/// The frames waiting in `build`'s MBUS driver, and the last frame's number ([`MBUS`]).
fn mbus_of(s: &Session, build: &str) -> Result<(u8, u8), Failed> {
    let phone = PHONES.iter().position(|&(b, _)| b == build);
    let mbus = MBUS[phone.ok_or_else(|| fail("no such phone"))?];
    let n = node_of(s)?;
    let byte = |at: u32| {
        let pa = n.core().mmu().peek_pa(at, |pa| n.fab().word(pa))?;
        n.fab().peek(pa, 1)?.first().copied()
    };
    match (byte(mbus.0), byte(mbus.1)) {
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

/// Presses the key `name` for [`HOLD`], then runs `after` steps.
fn press(s: &mut Session, name: &str, after: u64) -> Result<(), Failed> {
    let key = key_of(s, name)?;
    s.command(Command::Key { key, down: true });
    on(s, HOLD)?;
    s.command(Command::Key { key, down: false });
    on(s, after)
}

/// Runs `s` for `steps`, which nothing may stop.
fn on(s: &mut Session, steps: u64) -> Result<(), Failed> {
    match s.run(GuestDuration::Steps(steps)) {
        RunStop::Budget => steady(s),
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

/// The host's side of the phone's sound: it gives the far end's when the machine asks for it, and no other (the
/// microphone's own phrase would come back in the earpiece), and listens at the earpiece.
struct Ear(Sounds);

impl Ear {
    /// The built-in sounds' folder.
    fn new() -> Result<Ear, Failed> {
        let sounds = Sounds::find(None);
        sounds
            .map(Ear)
            .ok_or_else(|| fail("no built-in sounds' folder (modules/ngfxe-assets/sounds)"))
    }

    /// Answers the sounds asked for in `events`.
    fn answer(&mut self, s: &mut Session, events: &[Event]) {
        for e in events {
            if let Event::SoundRequest { sha256 } = e
                && matches!(ngfxe_sounds::find(sha256), Some(ngfxe_sounds::Want::Frames { .. }))
                && let Ok(d) = self.0.answer(sha256)
            {
                let a = ngfxe_hostlink::frontend::inputs::sound_answer(*sha256, d);
                s.command(Command::SoundAnswer(Box::new(a)));
            }
        }
    }

    /// Runs `s` for `steps`, whole [`TALK`]s: the fewest blocks of 10 ms heard in one of them, and the loudest block's
    /// RMS.
    fn listen(&self, s: &mut Session, steps: u64) -> Result<(usize, f64), Failed> {
        let block = ngfxe_part_audio::AUDIO_RATE as usize / 100;
        let mut pcm = Vec::new();
        s.drain_audio(&mut pcm);
        let (end, mut fewest, mut loudest) = (s.steps() + steps, usize::MAX, 0.0f64);
        while s.steps() < end {
            pcm.clear();
            on(s, TALK)?;
            s.drain_audio(&mut pcm);
            let mut blocks = 0;
            for b in pcm.chunks_exact(block) {
                let rms = (b.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>() / block as f64).sqrt();
                loudest = loudest.max(rms);
                blocks += usize::from(rms > HEARD_RMS);
            }
            fewest = fewest.min(blocks);
        }
        Ok((fewest, loudest))
    }
}

/// Runs `s` until the network says a line that starts with `line`, for at most `within` steps: the step of the line.
/// The sounds asked for meanwhile are `ear`'s to give.
fn heard(s: &mut Session, ear: &mut Ear, line: &str, within: u64) -> Result<Option<u64>, Failed> {
    let by = s.steps() + within;
    let mut events = Vec::new();
    loop {
        s.drain_events(&mut events);
        ear.answer(s, &events);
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

/// Everything the network says in the next `steps` steps.
fn lines(s: &mut Session, ear: &mut Ear, steps: u64) -> Result<Vec<String>, Failed> {
    let (by, mut events, mut said) = (s.steps() + steps, Vec::new(), Vec::new());
    while s.steps() < by {
        on(s, SECOND / 10)?;
        s.drain_events(&mut events);
        ear.answer(s, &events);
        said.extend(events.drain(..).filter_map(|e| match e {
            Event::Net(n) => Some(n.line.text),
            _ => None,
        }));
    }
    Ok(said)
}

/// Runs until the question `asked` (its frame's RGB888 SHA-256) has stood [`STANDS`] on the screen, then answers it with
/// OK.
fn answers(s: &mut Session, asked: &str) -> Result<(), Failed> {
    let (by, mut stood) = (s.steps() + ASKED_BY, 0);
    while stood < STANDS {
        let step = SECOND / 20;
        on(s, step)?;
        let frame = s.frames().first().map(|f| sha256_hex(f.rgb).to_string());
        stood = if frame.as_deref() == Some(asked) {
            stood + step
        } else {
            0
        };
        if s.steps() >= by {
            return Err(fail(format!(
                "by step {by} the screen is not the question {asked}: {frame:?}"
            )));
        }
    }
    press(s, "lsk", 0)
}

/// The registered phone's minute of idle, a key, a text and a call (the module's text).
fn idles(c: &mut Checks, s: &mut Session, ear: &mut Ear, build: &str) -> Result<(), Failed> {
    let t0 = std::time::Instant::now();
    let phone = PHONES.iter().position(|&(b, _)| b == build);
    for asked in ASKED_SHA256[phone.ok_or_else(|| fail("no such phone"))?] {
        answers(s, asked)?;
    }
    on(s, 4 * SECOND)?;
    let from = s.steps();
    let (first, a, of_a) = behind(s, READ)?;
    let (_, b, of_b) = behind(s, IDLE - READ)?;
    let (last, d, of_d) = behind(s, READ)?;
    let (stopped, looks) = (a + b + d, of_a + of_b + of_d);
    let drift = last - first;
    let (waiting, sent) = mbus_of(s, build)?;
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
    let came = heard(s, ear, "NET  sms delivered to the phone", ANSWERS)?;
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
    let rang = heard(s, ear, "NET  the phone rings", ANSWERS)?;
    let took = rang.map(|at| at.saturating_sub(called) as f64 / SECOND as f64);
    c.ok(
        &format!("the call rings, {took:.1?} s after the network has it"),
        rang.is_some(),
    )?;
    holds(c, s, ear)
}

/// The ringing phone answers, and the call holds with the far end heard (the module's text).
fn holds(c: &mut Checks, s: &mut Session, ear: &mut Ear) -> Result<(), Failed> {
    on(s, RINGS)?;
    press(s, "send", 0)?;
    c.ok(
        "the phone answers",
        heard(s, ear, "NET  the phone answers", ANSWERS)?.is_some(),
    )?;
    on(s, SETTLES)?;
    let from = radio_of(s).unwrap_or_default();
    let sound = ear.listen(s, CALL)?;
    let to = radio_of(s).unwrap_or_default();
    let ended = heard(s, ear, "NET  call", 0)?;
    let (speech, bad) = (to.speech - from.speech, to.speech_bad - from.speech_bad);
    c.ok(
        &format!(
            "the call holds for {} s ({speech} speech frames taken from the phone, {bad} failing their check; the \
             network's end of it at {ended:?})",
            CALL / SECOND
        ),
        bad == 0 && u64::from(speech) + 1 >= CALL / SECOND * SPEECH && ended.is_none(),
    )?;
    is_heard(c, "all through the call", sound)
}

/// The far end was heard: `sound` is [`Ear::listen`]'s.
fn is_heard(c: &mut Checks, when: &str, (fewest, loudest): (usize, f64)) -> Result<(), Failed> {
    c.ok(
        &format!(
            "the far end heard {when}: {fewest} block(s) of 10 ms or more in every {} s, the loudest at RMS {loudest:.0}",
            TALK / SECOND
        ),
        fewest > HEARD,
    )
}

/// The call [`holds`] left: a snapshot of it still hears the far end in a session of its own; the phone ends it, then
/// calls out and hears the far end that answers.
fn calls_out(c: &mut Checks, s: &mut Session, ear: &mut Ear, die: Vec<u8>) -> Result<(), Failed> {
    s.command(Command::SaveSnapshot);
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let saved = events.into_iter().find_map(|e| match e {
        Event::Snapshot(t) => Some(t.bytes),
        _ => None,
    });
    let mut again = open(die, Some(saved.ok_or_else(|| fail("no snapshot"))?))?;
    heard(&mut again, ear, "", 0)?;
    let sound = ear.listen(&mut again, 2 * TALK)?;
    is_heard(c, "from a snapshot of the call", sound)?;
    drop(again);
    press(s, "end", 0)?;
    c.ok(
        "the phone ends the call",
        heard(s, ear, "NET  call cleared by the phone", ANSWERS)?.is_some(),
    )?;
    on(s, 5 * SECOND)?;
    dials(c, s, ear, "the phone calls out and the far end answers")?;
    let sound = ear.listen(s, 2 * TALK)?;
    is_heard(c, "in the call out", sound)?;
    called_after(c, s, ear)
}

/// The idle phone calls [`DIALLED`], which answers.
fn dials(c: &mut Checks, s: &mut Session, ear: &mut Ear, what: &str) -> Result<(), Failed> {
    for digit in DIALLED.chars() {
        press(s, &digit.to_string(), HOLD)?;
    }
    press(s, "send", 0)?;
    c.ok(
        what,
        heard(s, ear, &format!("NET  {DIALLED} answers"), ANSWERS)?.is_some(),
    )?;
    on(s, SETTLES)
}

/// The phone ends its call and [`PEER`] calls it `after` steps later: everything the network then says.
fn ended_and_called(s: &mut Session, ear: &mut Ear, after: u64) -> Result<Vec<String>, Failed> {
    press(s, "end", after - HOLD)?;
    s.command(Command::CallIn {
        from: String::from(PEER),
    });
    lines(s, ear, PAGED)
}

/// The phone ends its call and somebody calls it right after, twice (the module's text).
fn called_after(c: &mut Checks, s: &mut Session, ear: &mut Ear) -> Result<(), Failed> {
    let has = |said: &[String], line: &str| said.iter().any(|l| l.starts_with(line));
    let (busy, rings) = (
        format!("NET  call for the phone from {PEER}: a call is in progress"),
        format!("NET  the phone rings (call from {PEER})"),
    );
    let said = ended_and_called(s, ear, STILL_BUSY)?;
    c.ok(
        &format!("a call 300 ms after End: the caller hears busy, the ended call is cleared, nothing rings ({said:?})"),
        has(&said, &busy) && has(&said, "NET  call cleared by the phone") && !has(&said, &rings),
    )?;
    dials(c, s, ear, "the phone calls out after it as before")?;
    let said = ended_and_called(s, ear, FREE_AGAIN)?;
    c.ok(
        &format!("a call 500 ms after End rings ({said:?})"),
        has(&said, &rings) && !has(&said, &busy),
    )
}

/// The session on `die` with the built-in card in and the default cell, started again as [`registers`] says, or from
/// `snapshot`. It keeps its sound.
fn open(die: Vec<u8>, snapshot: Option<Vec<u8>>) -> Result<Session, Failed> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    o.sim.spec = String::from(dct4_wd2::SIM);
    o.outputs.audio_out = Some(HostPath(String::from("heard.wav")));
    o.snapshots.restore = snapshot.is_some().then(|| HostPath(String::from("in-the-call.snap")));
    // as the apps' sessions, whose snapshots name the die they were taken on
    o.run.interactive = true;
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        restore: snapshot.map(Ok),
        sounds: true,
        ..SessionInputs::default()
    };
    Session::open(o, inputs).map_err(|e| fail(format!("the session: {:?}", e.lines)))
}

/// The die started again with the built-in card in and the default cell, run to its registration and on (the module's
/// text).
fn registers(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let die = read_image(build)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(build)
        .ok_or_else(|| fail(format!("{build}: not registered")))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    let mut ear = Ear::new()?;
    let mut s = open(die.clone(), None)?;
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
        "wd2_network {build}: the run ended at step {steps} ({stop:?}) after {:.0} s of host time; the network's \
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
    steady(&s)?;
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
    idles(c, &mut s, &mut ear, build)?;
    calls_out(c, &mut s, &mut ear, die)
}

fn main() {
    let phone = |(build, phone): (&'static str, &'static str)| {
        let name = format!(
            "wd2: the {phone} registers on the built-in network with the built-in SIM card in: its location update \
             accepted, its access bursts heard, every block of its own taken good, the burst coder's fire code both \
             ways; then a minute of idle by its own clock and the machine's, a key, a text and a call held for a \
             minute, and one out, the far end heard in both"
        );
        trial::on_die(&name, build, false, move |c| registers(c, build))
    };
    trial::run(PHONES.map(phone).into());
}
