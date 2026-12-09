// SPDX-License-Identifier: MPL-2.0

//! The 6230 on the virtual network: the die and the NAND the factory's first boot makes from 05.50's package
//! (`ngfxe_emu_factory::procedure::dct4_tiku`), made once for the run, in a session as `ngfxe run` opens them, the
//! default GSM 900 cell on the air, the built-in sounds answered from the repository's folder. Firmware trials, skipped
//! without `NGFXE_FIRMWARES`. Needs `--features tiku`. No firmware byte is kept; the screens are FNV-1a 64 of the
//! glass's RGB888 rows.
//!
//! - the camp: the phone registers with the cell and its idle screen shows the operator's name and the bars;
//! - a call in: the network rings the phone, Send answers, the far end's voice is heard through the phone's speaker,
//!   End clears it;
//! - a call out: the number typed and sent, the far end answers and is heard, the network clears the call;
//! - a short message in: the service centre delivers it, the phone shows it received and Show shows its sender and
//!   text;
//! - a short message out: typed on the phone and sent, the network receives its text.

use std::sync::OnceLock;

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_factory::procedure::dct4_tiku;
use ngfxe_emu_factory::{Host, NoLibrary, Options, die_path, ensure, medium_path};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{ImageSource, NetHost, NetHostEvent, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::factory_host::MemHost;
use ngfxe_tests::fail;
use ngfxe_tests::session::Frontend;
use ngfxe_tests::tiku::{ZIP, installer};

/// The build.
const BUILD: &str = "rh12-v0550";
/// Steps a slice runs at most before the trial looks at the session's events.
const SLICE: u64 = 4_000_000;
/// How long a key is held: `ngfxe run --keys`' default.
const HOLD: u64 = 3_000_000;
/// The caller and the number the phone calls: the far end plays "Arpeggio" by the last digit, 4.
const PEER: &str = "+15551234";
/// The number typed on the phone.
const DIALLED: &str = "5551234";
/// The stream's rate.
const RATE: u64 = ngfxe_part_audio::AUDIO_RATE as u64;
/// A 10 ms block of the stream counts as heard above this RMS (full scale 32767) \[S\].
const HEARD_RMS: f64 = 100.0;
/// The steps a guest second takes.
const SECOND: u64 = 26_000_000;
/// The camp's deadline: the phone registers by about step 104 M from the factory's die.
const CAMPED_BY: u64 = 300_000_000;
/// The idle screen at [`CAMPED_BY`]: the operator's name and the bars.
const CAMPED_FNV: u64 = 0xDA19_9047_C10E_D33E;
/// Where the calls and the short messages start: the phone camped.
const CALL_AT: u64 = CAMPED_BY;
/// From the network's call to the phone's ringing (about 2.4 guest seconds on 05.50).
const RING_WITHIN: u64 = 4 * SECOND;
/// From Send to the call's next state, at either end.
const ANSWER_WITHIN: u64 = SECOND;
/// From Send on a call out to the far end's answer: the call set up, the far end rings, then answers (about 5.6
/// guest seconds on 05.50).
const FAR_ANSWERS_WITHIN: u64 = 7 * SECOND;
/// How long the call is listened to: 4 guest seconds, two of the far end's tunes.
const TALK: u64 = 4 * SECOND;
/// Blocks of 10 ms heard in [`TALK`] for the far end to count as heard.
const CALL_BLOCKS: usize = 50;
/// From the clearing to the network's line.
const CLEAR_WITHIN: u64 = 2 * SECOND;
/// The digits' time: each key [`HOLD`] down and as long up.
const DIAL: u64 = 2 * HOLD * DIALLED.len() as u64;
/// Where the short messages start.
const SMS_AT: u64 = CAMPED_BY;
/// Where the walk of a short message out starts. From the factory's die the phone reads its NAND in bursts its firmware
/// paces (1,355 commands by step 50 M, then 1,464 by 300 M and 1,509 by 350 M; the adapter completes each at once), and
/// its messaging comes up a few seconds after the idle screen: Messages opened before that leaves an editor that cannot
/// send ("Sending message", no channel asked for, then "Message sending failed": a walk from 300 M), while a walk from
/// 450 M sends. The same walk from 300 M sends with the NAND laid erased and on the bring-up lay, and nothing the
/// emulation models waits meanwhile: the phone's own start-up \[C:run: 05.50\].
const SMS_OUT_AT: u64 = 600_000_000;
/// From the service centre's message to the network's line and the phone's note.
const SMS_WITHIN: u64 = 3 * SECOND;
/// From the walk's last key to the network's line: "Sending message", then "Message sent" (about 3 guest seconds).
const SENT_WITHIN: u64 = 6 * SECOND;
/// The short message the phone receives.
const TEXT_IN: &str = "Hello";
/// The note "1 message received" with Show and Exit.
const RECEIVED_FNV: u64 = 0xB1C4_8665_00AF_FB32;
/// The message shown: its sender and its text.
const SHOWN_FNV: u64 = 0xA933_FE61_94F0_D1F0;
/// The short message the walk types: "Hi" in the editor's multi-tap mode (H is 4 twice, i 4 three times).
const TEXT_OUT: &str = "Hi";
/// The walk from the idle screen to the message sent, each key with the steps run after its release: Menu, Messages,
/// Text messages, Create message; "Hi"; Send; the number; OK.
const SMS_WALK: &[(&str, u64)] = &[
    ("select", 17_000_000),
    ("select", 17_000_000),
    ("select", 17_000_000),
    ("select", 7_000_000),
    ("4", HOLD),
    ("4", 61_000_000),
    ("4", HOLD),
    ("4", HOLD),
    ("4", 65_000_000),
    ("select", 17_000_000),
    ("5", HOLD),
    ("5", HOLD),
    ("5", HOLD),
    ("1", HOLD),
    ("2", HOLD),
    ("3", HOLD),
    ("4", 21_000_000),
    ("select", 0),
];

/// The board's slot of the NAND, the die's second medium.
const NAND_SLOT: &str = "tiku.nand";

/// The factory's die and its NAND, made once and shared by the trials.
static MADE: OnceLock<Result<Media, String>> = OnceLock::new();

/// A die and the NAND beside it.
type Media = (Vec<u8>, Vec<u8>);

/// The factory's die of `fw`'s library and the NAND beside it: 05.50's package's first boot, made once for every trial
/// of the run.
fn media_of(fw: &Corpus) -> Result<Media, Failed> {
    MADE.get_or_init(|| made(fw).map_err(|e| e.message().unwrap_or("the die is not made").to_owned()))
        .clone()
        .map_err(fail)
}

/// [`media_of`]'s making.
fn made(fw: &Corpus) -> Result<Media, Failed> {
    let (product, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail(format!("{BUILD} is not registered")))?;
    let pins = build.pins.ok_or_else(|| fail("05.50 has no pins"))?;
    let package = installer(fw, pins.package.name)?;
    let r = dct4_tiku::recipe(product, build, &NoLibrary).ok_or_else(|| fail("no recipe"))?;
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), package);
    let opts = Options {
        rebuild: false,
        keep_work: false,
    };
    let _ = ensure(&r, &host, &opts).map_err(fail)?;
    let die = host
        .read(&die_path(&r.build))
        .ok_or_else(|| fail("no die in the cache"))?;
    let nand = host
        .read(&medium_path(&r.build, NAND_SLOT))
        .ok_or_else(|| fail("no NAND beside the die"))?;
    Ok((die, nand))
}

/// The phone in a session, with the network's lines and the sound kept.
struct Phone {
    f: Frontend,
    /// The built-in sounds' folder, which answers the machine's asks.
    sounds: Option<ngfxe_host::sounds::Sounds>,
    /// Every network line so far: its step and its text.
    net: Vec<(u64, String)>,
    /// The phone's sound so far, at [`RATE`] from step 0.
    pcm: Vec<i16>,
}

impl Phone {
    /// The session on the die and its NAND with the host's script `script` (the network's options' `--sms-in`,
    /// `--call-in`, `--hangup`).
    fn open(test: &str, (die, nand): Media, script: Vec<NetHostEvent>) -> Result<Phone, Failed> {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
        o.run.interactive = true;
        o.net.host = script;
        let inputs = SessionInputs {
            image: Some(Ok(die)),
            media: vec![(MediaSlot(String::from(NAND_SLOT)), Ok(nand))],
            sounds: true,
            ..SessionInputs::default()
        };
        let s = Session::open(o, inputs).map_err(|e| fail(format!("the session does not open: {:?}", e.lines)))?;
        let sounds = ngfxe_host::sounds::Sounds::find(None);
        if sounds.is_none() {
            return Err(fail("no built-in sounds' folder (modules/ngfxe-assets/sounds)"));
        }
        let mut p = Phone {
            f: Frontend::new(test, s),
            sounds,
            net: Vec::new(),
            pcm: Vec::new(),
        };
        p.take();
        Ok(p)
    }

    /// Takes the session's events: the network's lines kept, the built-in sounds asked for answered, the sound kept.
    fn take(&mut self) {
        let mut asked = Vec::new();
        let net = &mut self.net;
        self.f.drain_with(|e| match e {
            Event::Net(n) => net.push((n.step, n.line.text.clone())),
            Event::SoundRequest { sha256 } => asked.push(*sha256),
            _ => {}
        });
        if let Some(folder) = self.sounds.as_mut() {
            for w in asked {
                if let Ok(d) = folder.answer(&w) {
                    let a = ngfxe_hostlink::frontend::inputs::sound_answer(w, d);
                    self.f.s.command(Command::SoundAnswer(Box::new(a)));
                }
            }
        }
        self.f.drain();
        self.f.s.drain_audio(&mut self.pcm);
    }

    /// Runs to step `to`.
    fn run_to(&mut self, to: u64) -> Result<(), Failed> {
        while self.f.s.steps() < to {
            let n = (to - self.f.s.steps()).min(SLICE);
            let stop = self.f.s.run(GuestDuration::Steps(n));
            self.take();
            match stop {
                RunStop::Budget => {}
                other => {
                    return Err(fail(format!(
                        "the session stopped at step {}: {other:?}",
                        self.f.s.steps()
                    )));
                }
            }
        }
        Ok(())
    }

    /// Presses `name` for [`HOLD`] steps, then runs `after` steps more.
    fn press(&mut self, name: &str, after: u64) -> Result<(), Failed> {
        let key = self.f.key(name);
        self.f.s.command(Command::Key { key, down: true });
        self.take();
        let to = self.f.s.steps() + HOLD;
        self.run_to(to)?;
        self.f.s.command(Command::Key { key, down: false });
        self.take();
        let to = self.f.s.steps() + after;
        self.run_to(to)
    }

    /// Types `digits` on the keypad, each key [`HOLD`] steps down and as long up.
    fn type_digits(&mut self, digits: &str) -> Result<(), Failed> {
        for d in digits.chars() {
            self.press(&d.to_string(), HOLD)?;
        }
        Ok(())
    }

    /// The glass's FNV-1a 64 now.
    fn screen(&self) -> u64 {
        self.f.s.frames().first().map_or(0, |f| fnv1a64_of(f.rgb))
    }

    /// The step of the first network line from `from` on that starts with `prefix`.
    fn line(&self, prefix: &str, from: u64) -> Option<u64> {
        self.net
            .iter()
            .find(|(step, t)| *step >= from && t.starts_with(prefix))
            .map(|(step, _)| *step)
    }

    /// The network as the person sees it: registered, the cell's level, its name.
    fn network(&self) -> Option<(bool, i32, String)> {
        self.f.s.network().map(|n| (n.registered, n.rx_dbm, n.name))
    }

    /// The 10 ms blocks of the stream heard between steps `from` and `to`, and the loudest block's RMS.
    fn heard(&self, from: u64, to: u64) -> (usize, f64) {
        let at = |step: u64| ((step * RATE / SECOND) as usize).min(self.pcm.len());
        let block = (RATE / 100) as usize;
        let (mut n, mut loudest) = (0, 0.0f64);
        for w in self.pcm[at(from)..at(to)].chunks_exact(block) {
            let rms = (w.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / block as f64).sqrt();
            loudest = loudest.max(rms);
            if rms > HEARD_RMS {
                n += 1;
            }
        }
        (n, loudest)
    }

    /// Says the network's lines from step `from` on.
    fn say_lines(&self, from: u64) {
        for (step, t) in self.net.iter().filter(|(s, _)| *s >= from) {
            trial::say(&format!("step {step}: {t}"));
        }
    }
}

/// A host event at step `at`.
fn host(at: u64, what: NetHost) -> NetHostEvent {
    NetHostEvent { at, what }
}

/// The camp: from the power key's release the phone registers with the default cell by [`CAMPED_BY`], at its level and
/// under its name, and its idle screen then shows the operator's name and the bars ([`CAMPED_FNV`]).
fn camp(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::open("camp", media_of(fw)?, Vec::new())?;
    let mut registered = None;
    while p.f.s.steps() < CAMPED_BY {
        let to = p.f.s.steps() + SLICE;
        p.run_to(to)?;
        if registered.is_none() && p.network().is_some_and(|n| n.0) {
            registered = Some(p.f.s.steps());
        }
    }
    trial::say(&format!("registered by step {registered:?}"));
    c.ok("registered with the cell", registered.is_some())?;
    c.eq(
        "the network as the phone sees it: registered, the cell's level, its name",
        p.network(),
        Some((true, -62, String::from("ngfxe"))),
    )?;
    let got = p.screen();
    trial::say(&format!("the idle screen's FNV-1a 64 {got:016X}"));
    c.eq("the idle screen with the operator's name and the bars", got, CAMPED_FNV)?;
    Ok(())
}

/// A call in: the network calls the phone at [`CALL_AT`]; it rings, Send answers, the far end plays "Arpeggio" and the
/// phone's speaker sounds it for over [`CALL_BLOCKS`] blocks of 10 ms in [`TALK`] steps, End clears the call.
fn call_in(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let script = vec![host(
        CALL_AT,
        NetHost::Call {
            from: String::from(PEER),
        },
    )];
    let mut p = Phone::open("call in", media_of(fw)?, script)?;
    p.run_to(CALL_AT + RING_WITHIN)?;
    let rings = p.line(&format!("NET  the phone rings (call from {PEER})"), CALL_AT);
    c.ok("the phone rings", rings.is_some())?;
    p.press("send", ANSWER_WITHIN)?;
    let answered = p.line("NET  the phone answers: call active", CALL_AT);
    c.ok("Send answers: the call is active", answered.is_some())?;
    let from = p.f.s.steps();
    let wall = std::time::Instant::now();
    p.run_to(from + TALK)?;
    let secs = wall.elapsed().as_secs_f64();
    trial::say(&format!(
        "the call's speed: {:.2} M steps a second of wall time ({:.1}% of real time)",
        TALK as f64 / secs / 1e6,
        100.0 * TALK as f64 / secs / SECOND as f64
    ));
    let (blocks, loudest) = p.heard(from, from + TALK);
    trial::say(&format!(
        "the far end heard: {blocks} block(s) of 10 ms, the loudest at RMS {loudest:.0}"
    ));
    c.ok(
        &format!("the far end's voice heard, over {CALL_BLOCKS} blocks"),
        blocks > CALL_BLOCKS,
    )?;
    let end = p.f.s.steps();
    p.press("end", CLEAR_WITHIN)?;
    p.say_lines(CALL_AT);
    c.ok(
        "End clears it",
        p.line("NET  call cleared by the phone after ", end).is_some(),
    )?;
    Ok(())
}

/// A call out: the number typed and sent at [`CALL_AT`]; the network sees the call, the far end answers and is heard,
/// then hangs up ([`NetHost::Hangup`]) and the call is cleared.
fn call_out(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let hangup = CALL_AT + DIAL + HOLD + FAR_ANSWERS_WITHIN + TALK;
    let mut p = Phone::open("call out", media_of(fw)?, vec![host(hangup, NetHost::Hangup)])?;
    p.run_to(CALL_AT)?;
    p.type_digits(DIALLED)?;
    p.press("send", FAR_ANSWERS_WITHIN)?;
    c.ok(
        "the network sees the call",
        p.line(&format!("NET  call from the phone to {DIALLED}"), CALL_AT)
            .is_some(),
    )?;
    let answers = p.line(&format!("NET  {DIALLED} answers"), CALL_AT);
    c.ok("the far end answers", answers.is_some())?;
    let from = p.f.s.steps();
    p.run_to(hangup)?;
    let (blocks, loudest) = p.heard(from, hangup);
    trial::say(&format!(
        "the far end heard: {blocks} block(s) of 10 ms, the loudest at RMS {loudest:.0}"
    ));
    c.ok(
        &format!("the far end's voice heard, over {CALL_BLOCKS} blocks"),
        blocks > CALL_BLOCKS,
    )?;
    p.run_to(hangup + CLEAR_WITHIN)?;
    p.say_lines(CALL_AT);
    c.ok(
        "the far end hangs up and the call is cleared",
        p.line("NET  call cleared by the far end after ", hangup).is_some(),
    )?;
    Ok(())
}

/// A short message in: the service centre has one for the phone at [`SMS_AT`]; it is delivered and the phone shows it
/// received ([`RECEIVED_FNV`]).
fn sms_in(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let script = vec![host(
        SMS_AT,
        NetHost::Sms {
            from: String::from(PEER),
            text: String::from(TEXT_IN),
        },
    )];
    let mut p = Phone::open("sms in", media_of(fw)?, script)?;
    p.run_to(SMS_AT + SMS_WITHIN)?;
    p.say_lines(SMS_AT);
    c.ok(
        "delivered to the phone",
        p.line(&format!("NET  sms delivered to the phone (from {PEER})"), SMS_AT)
            .is_some(),
    )?;
    let got = p.screen();
    trial::say(&format!("the note's FNV-1a 64 {got:016X}"));
    c.eq("the phone shows the message received", got, RECEIVED_FNV)?;
    p.press("select", SECOND)?;
    let got = p.screen();
    trial::say(&format!("the message's FNV-1a 64 {got:016X}"));
    c.eq("Show shows it: its sender and its text", got, SHOWN_FNV)?;
    Ok(())
}

/// A short message out: from the idle screen at [`SMS_OUT_AT`], [`SMS_WALK`] (the editor, the text, the number,
/// Send); the network receives it with its text.
fn sms_out(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::open("sms out", media_of(fw)?, Vec::new())?;
    p.run_to(SMS_OUT_AT)?;
    for &(key, after) in SMS_WALK {
        p.press(key, after)?;
    }
    p.run_to(p.f.s.steps() + SENT_WITHIN)?;
    p.say_lines(SMS_OUT_AT);
    c.ok(
        "the network receives it",
        p.net.iter().any(|(step, t)| {
            *step >= SMS_OUT_AT
                && t.starts_with(&format!("NET  sms from the phone to {DIALLED} via "))
                && t.ends_with(&format!(": \"{TEXT_OUT}\""))
        }),
    )?;
    Ok(())
}

fn main() {
    trial::run(vec![
        trial::root_trial(
            "tiku: the 6230 camps on the GSM 900 cell -- registered, the operator's name and the bars",
            Root::Firmwares,
            &[ZIP],
            camp,
        ),
        trial::root_trial(
            "tiku: a call in -- it rings, Send answers, the far end heard, End clears it",
            Root::Firmwares,
            &[ZIP],
            call_in,
        ),
        trial::root_trial(
            "tiku: a call out -- dialled and sent, answered, the far end heard, cleared by the far end",
            Root::Firmwares,
            &[ZIP],
            call_out,
        ),
        trial::root_trial(
            "tiku: a short message in -- delivered and shown received",
            Root::Firmwares,
            &[ZIP],
            sms_in,
        ),
        trial::root_trial(
            "tiku: a short message out -- typed, sent and received by the network",
            Root::Firmwares,
            &[ZIP],
            sms_out,
        ),
    ]);
}
