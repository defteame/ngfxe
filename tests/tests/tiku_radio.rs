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
//! - a short message out: typed on the phone and sent, the network receives its text;
//! - the echo test: the microphone's sound goes up and comes back from the far end, heard in the earpiece;
//! - the voice recorder: the microphone's sound recorded, then played back;
//! - the phone left alone for four minutes of its time: it keeps the cell throughout, and a message and a call reach it;
//! - its packet data, GPRS and what it carries ([`packet`]);
//! - the DSPs' quiet ports off: the trials' machines end the same ([`quiet`]); and the machine's audit over a packet
//!   transfer, the home page's fetch ([`packet`]).
//!
//! The camp, a call in, a message in and out and the GPRS attach run by default; the rest are ignored trials, which
//! `--include-ignored` runs too (`cargo xtask validate`'s long tier). Run them in the profile `gate`: `firmware` leaves
//! the node unoptimised, many times slower.

use std::cell::RefCell;
use std::sync::OnceLock;

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_factory::procedure::dct4_tiku;
use ngfxe_emu_factory::{Host, NoLibrary, Options, die_path, ensure, medium_path};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{ImageSource, MicOptions, NetHost, NetHostEvent, NetOptions, SessionOptions};
use ngfxe_emu_proto::payload::{MmsPart, Pcm};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::factory_host::MemHost;
use ngfxe_tests::fail;
use ngfxe_tests::session::Frontend;
use ngfxe_tests::tiku::{ZIP, installer};

#[path = "tiku_radio/packet.rs"]
mod packet;
#[path = "tiku_radio/quiet.rs"]
mod quiet;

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
/// The camp's deadline: the phone registers by about step 132 M from the factory's die, and its idle screen shows the
/// operator's name from about 400 M.
const CAMPED_BY: u64 = 420_000_000;
/// The idle screen at [`CAMPED_BY`]: the operator's name and the bars.
const CAMPED_FNV: u64 = 0xDA19_9047_C10E_D33E;
/// Where the calls and the short messages start: the phone camped.
const CALL_AT: u64 = CAMPED_BY;
/// From the network's call to the phone's ringing (about 2.0 guest seconds on 05.50).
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
/// paces (the adapter completes each command at once), and its messaging comes up a few seconds after the idle screen:
/// Messages opened before that leaves an editor that cannot send ("Sending message", no channel asked for, then "Message
/// sending failed"), while a walk well past it sends. The same walk sends earlier with the NAND laid erased and on the
/// bring-up lay, and nothing the emulation models waits meanwhile: the phone's own start-up \[C:run: 05.50\].
const SMS_OUT_AT: u64 = 600_000_000;
/// From the service centre's message to the network's line and the phone's note.
const SMS_WITHIN: u64 = 3 * SECOND;
/// From the walk's last key to the network's line: "Sending message", then "Message sent" (about 3 guest seconds).
const SENT_WITHIN: u64 = 6 * SECOND;
/// The short message the phone receives.
const TEXT_IN: &str = "Hello";
/// The echo test's number (`ngfxe-vnet`'s far end: its cue, then the phone's own speech 160 ms later).
const ECHO: &str = "5550100";
/// The microphone's rate in the echo test.
const MIC_HZ: u32 = 8_000;
/// The echo test's tone, Hz: inside the telephone band, far from the cue's notes.
const TONE_HZ: f64 = 800.0;
/// The tone's level, of full scale.
const TONE_LEVEL: f64 = 12_000.0;
/// From the far end's answer to the echo: its cue (1 s) and a little more.
const ECHO_AFTER: u64 = 3 * SECOND / 2;
/// The tone's strength in a 10 ms block of the earpiece (a Goertzel amplitude, full scale 32767) above which the block
/// carries the echo \[S\]: the phone's own sidetone of the tone alone measures 149, the echo with it mostly 300 to 520,
/// at its loudest 767 \[C:run: 05.50\]. All of that is 6 dB down, as the board's earpiece is (`earpiece_below_db`): as
/// loud as the other outputs it is twice as much (297, mostly 600 to 1,040, 1,531), and the level between them 600.
const ECHO_LEVEL: f64 = 300.0;
/// Blocks of 10 ms with the echo in [`TALK`] for the echo to count as heard: the tone is on 0.4 s of each second, so
/// about 25 a second come back above [`ECHO_LEVEL`] \[C:run\].
const ECHO_BLOCKS: usize = 40;

/// To the voice recorder's first item from the idle screen: Menu, Media (the sixth), Voice recorder (the fifth).
const TO_RECORDER: &[(&str, u64)] = &[
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("select", VIEW),
];
/// A menu's key in the recorder's walk: the steps after it.
const KEY: u64 = 7_000_000;
/// A key that opens another view: the steps after it.
const VIEW: u64 = 27_000_000;
/// How long the recorder records.
const RECORD: u64 = 5 * SECOND;
/// From Stop to the recorder's menu again: its note "Saved to Recordings" and the save.
const SAVED_AFTER: u64 = 3 * SECOND;
/// The tone's strength in a 10 ms block of the playback for the block to carry it \[S\]: the recording plays back at
/// about 1,850 \[C:run: 05.50\]; nothing else in the earpiece holds the tone while the microphone's path is off.
const PLAYED_LEVEL: f64 = 1_000.0;
/// Blocks of 10 ms with the tone in [`TALK`] for the recording to count as played: the tone is on 0.4 s of each
/// second, about 40 blocks a second.
const PLAYED_BLOCKS: usize = 80;

/// The key before the message of [`sms_after_a_key`].
const KEY_BEFORE: u64 = 5_000_000;
/// How long the phone is left alone: four guest minutes after it camped.
const ALONE: u64 = 4 * 60 * SECOND;
/// How often its screen is looked at meanwhile.
const LOOK: u64 = 2 * SECOND;
/// The phone's own screen saver as it comes, two minutes after the last key: the clock, not set (it moves about the glass
/// later).
const SAVER_FNV: u64 = 0xF1A9_F8C1_79C7_B29D;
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

/// A phone's machine as it is dropped: its step, its snapshot, and the DSPs' quiet port accesses so far
/// (`ngfxe_node_tiku::run_ends`).
type End = (u64, Vec<u8>, [u64; 4], Vec<(u64, String)>);

thread_local! {
    /// The node's speed switches each session of this thread opens with (`SessionInputs::speed`): none, as built,
    /// unless [`quiet`] sets them.
    static SPEED: RefCell<Vec<(String, bool)>> = const { RefCell::new(Vec::new()) };
    /// While [`quiet`] keeps them, each phone's machine as it is dropped ([`End`]).
    static ENDS: RefCell<Option<Vec<End>>> = const { RefCell::new(None) };
}

/// How a phone's session runs ([`Phone::open_with`]).
#[derive(Clone, Copy)]
enum Runs<'a> {
    /// Interactive, as the apps run a phone: a run goes past its slice by a skip taken whole.
    AsItGoes,
    /// From the snapshot given, with no budget: each run stops where it was asked to.
    Exact(&'a [u8]),
    /// Its keys scheduled (`--keys`' spelling) and its run ending at the step given.
    Scripted(&'a str, u64),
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
    /// Every multimedia message the phone sent so far: its recipients and its parts.
    mms: Vec<(Vec<String>, Vec<MmsPart>)>,
    /// The internet that answers the gateway's requests; none: they wait.
    internet: Option<ngfxe_host_fetch::Canned>,
}

impl Phone {
    /// The session on the die and its NAND, on the default cell, with the host's script `script` (the network's
    /// options' `--sms-in`, `--call-in`, `--hangup`).
    fn open(test: &str, media: Media, script: Vec<NetHostEvent>) -> Result<Phone, Failed> {
        let net = NetOptions {
            host: script,
            ..NetOptions::default()
        };
        Phone::open_on(test, media, net)
    }

    /// The session on the die and its NAND with the network `net`; the microphone hears the built-in sample.
    fn open_on(test: &str, media: Media, net: NetOptions) -> Result<Phone, Failed> {
        Phone::open_hearing(test, media, net, None)
    }

    /// [`Phone::open_on`], the microphone hearing `mic` at [`MIC_HZ`] when given (as `--mic FILE.wav`).
    fn open_hearing(test: &str, media: Media, net: NetOptions, mic: Option<Vec<i16>>) -> Result<Phone, Failed> {
        Phone::open_with(test, media, net, mic, Runs::AsItGoes)
    }

    /// [`Phone::open_on`] with its keys scheduled (`--keys`' spelling, absolute steps) and its run ending at step `end`:
    /// each key lands at its own step and the run's last skip stops at `end`, however the machine skips. A key sent as
    /// the trial goes lands where its last run stopped, and a run goes past its slice by a skip taken whole.
    fn open_scripted(test: &str, media: Media, net: NetOptions, keys: &str, end: u64) -> Result<Phone, Failed> {
        Phone::open_with(test, media, net, None, Runs::Scripted(keys, end))
    }

    /// [`Phone::open_on`] started from `snapshot` (as `--snapshot-in`) in a session with no budget of its own, not an
    /// interactive one: each run stops where it was asked to, a skip ending there, so a key sent as the trial goes lands
    /// at the same step however the machine skips.
    fn open_exact(test: &str, media: Media, net: NetOptions, snapshot: &[u8]) -> Result<Phone, Failed> {
        Phone::open_with(test, media, net, None, Runs::Exact(snapshot))
    }

    /// The session of [`Phone::open_hearing`], [`Phone::open_scripted`] and [`Phone::open_exact`].
    fn open_with(
        test: &str,
        (die, nand): Media,
        net: NetOptions,
        mic: Option<Vec<i16>>,
        runs: Runs<'_>,
    ) -> Result<Phone, Failed> {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
        let mut restore = None;
        match runs {
            Runs::AsItGoes => o.run.interactive = true,
            Runs::Exact(snapshot) => {
                o.snapshots.restore = Some(HostPath(String::from("start.snap")));
                restore = Some(Ok(snapshot.to_vec()));
            }
            Runs::Scripted(keys, end) => {
                o.run.steps = end;
                o.scripts.keys = Some(keys.to_owned());
            }
        }
        o.net = net;
        // the network sends no time: the walks and the screens were read on a phone whose clock is not set
        o.net.cell.time.on = false;
        o.mic = mic.is_some().then(|| MicOptions {
            wav: HostPath(String::from("tones.wav")),
        });
        let inputs = SessionInputs {
            image: Some(Ok(die)),
            media: vec![(MediaSlot(String::from(NAND_SLOT)), Ok(nand))],
            sounds: true,
            mic: mic.map(|samples| Ok(Pcm { rate: MIC_HZ, samples })),
            speed: SPEED.with(|s| s.borrow().clone()),
            restore,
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
            mms: Vec::new(),
            internet: None,
        };
        p.take();
        Ok(p)
    }

    /// Takes the session's events: the network's lines and the multimedia messages sent kept, the built-in sounds and
    /// the sites asked for answered, the sound kept.
    fn take(&mut self) {
        let (mut asked, mut sites) = (Vec::new(), Vec::new());
        let (net, mms) = (&mut self.net, &mut self.mms);
        self.f.drain_with(|e| match e {
            Event::Net(n) => net.push((n.step, n.line.text.clone())),
            Event::MmsSent { to, parts, .. } => mms.push((to.clone(), parts.clone())),
            Event::SoundRequest { sha256 } => asked.push(*sha256),
            Event::InternetRequest(r) => sites.push(r.clone()),
            _ => {}
        });
        if let Some(internet) = &self.internet {
            for r in sites {
                let a = ngfxe_host_fetch::Internet::answer(internet, &r);
                self.f.s.command(Command::InternetAnswer(Box::new(a)));
            }
        }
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

    /// Presses the keys of `walk` in turn, each with the steps run after it.
    fn walk(&mut self, walk: &[(&str, u64)]) -> Result<(), Failed> {
        for &(key, after) in walk {
            self.press(key, after)?;
        }
        Ok(())
    }

    /// Runs until the network has said a line that starts with `prefix` from step `from` on, for at most `within` steps
    /// from now.
    fn until(&mut self, prefix: &str, from: u64, within: u64) -> Result<(), Failed> {
        let by = self.f.s.steps() + within;
        while self.line(prefix, from).is_none() {
            if self.f.s.steps() >= by {
                self.say_lines(from);
                return Err(fail(format!("by step {by} the network has not said: {prefix}")));
            }
            self.run_to((self.f.s.steps() + SLICE).min(by))?;
        }
        Ok(())
    }

    /// The glass's FNV-1a 64 over an area now: x, y, width, height.
    fn area(&self, [x, y, w, h]: [usize; 4]) -> u64 {
        self.f.s.frames().first().map_or(0, |f| {
            let row = usize::from(f.width) * 3;
            let cut: Vec<u8> = f
                .rgb
                .chunks_exact(row)
                .skip(y)
                .take(h)
                .flat_map(|r| r[3 * x..3 * (x + w)].iter().copied())
                .collect();
            fnv1a64_of(&cut)
        })
    }

    /// Ends the run and gives its report's lines.
    fn report(&mut self) -> Vec<String> {
        self.f.s.end();
        let mut out = Vec::new();
        self.f.drain_with(|e| {
            if let Event::Report(r) = e {
                out.extend(r.sections.iter().flat_map(|s| &s.lines).map(|l| l.text.clone()));
            }
        });
        out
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

    /// The 10 ms blocks of the stream heard between steps `from` and `to`, and the loudest block's RMS. It counts the
    /// sound from step 0: a phone resumed from a snapshot hears from the restore point (`packet::sample_at` reckons it).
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
    p.walk(SMS_WALK)?;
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

/// The phone left alone for [`ALONE`]: at every look the glass shows the idle screen with the operator's name and the
/// same bars ([`CAMPED_FNV`]), whatever the tune, the deep sleeps and the lights did, until the phone's own screen saver
/// ([`SAVER_FNV`]); then, the saver still on, a short message is delivered, and a call rings, is answered, is heard and
/// is cleared.
fn alone(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (sms, call) = (CAMPED_BY + ALONE, CAMPED_BY + ALONE + 2 * SMS_WITHIN);
    let script = vec![
        host(
            sms,
            NetHost::Sms {
                from: String::from(PEER),
                text: String::from(TEXT_IN),
            },
        ),
        host(
            call,
            NetHost::Call {
                from: String::from(PEER),
            },
        ),
    ];
    let mut p = Phone::open("left alone", media_of(fw)?, script)?;
    p.run_to(CAMPED_BY)?;
    c.eq("camped: the idle screen", p.screen(), CAMPED_FNV)?;
    let mut now = CAMPED_FNV;
    while now == CAMPED_FNV && p.f.s.steps() < sms {
        p.run_to((p.f.s.steps() + LOOK).min(sms))?;
        now = p.screen();
    }
    trial::say(&format!("another screen by step {}: {now:016X}", p.f.s.steps()));
    c.eq(
        "the idle screen with its name and bars at every look, then the screen saver",
        now,
        SAVER_FNV,
    )?;
    p.run_to(sms + SMS_WITHIN)?;
    c.ok(
        "a message delivered",
        p.line(&format!("NET  sms delivered to the phone (from {PEER})"), sms)
            .is_some(),
    )?;
    p.run_to(call + RING_WITHIN)?;
    p.say_lines(sms);
    c.ok(
        "a call rings",
        p.line(&format!("NET  the phone rings (call from {PEER})"), call)
            .is_some(),
    )?;
    p.press("send", ANSWER_WITHIN)?;
    let from = p.f.s.steps();
    p.run_to(from + TALK)?;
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
    c.ok(
        "End clears it",
        p.line("NET  call cleared by the phone after ", end).is_some(),
    )?;
    Ok(())
}

/// A short message just after a key: the phone awake, its lights on, the menu's key pressed and left
/// ([`KEY_BEFORE`] steps before the message); it is delivered at the first paging.
fn sms_after_a_key(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let at = SMS_OUT_AT;
    let script = vec![host(
        at,
        NetHost::Sms {
            from: String::from(PEER),
            text: String::from(TEXT_IN),
        },
    )];
    let mut p = Phone::open("sms after a key", media_of(fw)?, script)?;
    p.run_to(at - KEY_BEFORE)?;
    p.press("select", 0)?;
    p.run_to(at + SMS_WITHIN)?;
    p.say_lines(at);
    c.ok("no page unanswered", p.line("NET  paging unanswered", at).is_none())?;
    c.ok(
        "delivered to the phone",
        p.line(&format!("NET  sms delivered to the phone (from {PEER})"), at)
            .is_some(),
    )?;
    Ok(())
}

/// The microphone's sound for the echo test: [`TONE_HZ`] 0.4 s of each second, quiet the rest, for 60 s.
#[allow(
    clippy::disallowed_methods,
    reason = "the host's test tone, synthesised: a test's analysis in floating point, never the machine's"
)]
fn tones() -> Vec<i16> {
    let rate = u64::from(MIC_HZ);
    (0..60 * rate)
        .map(|i| {
            if i % rate < rate * 2 / 5 {
                let t = i as f64 / rate as f64;
                (TONE_LEVEL * (2.0 * core::f64::consts::PI * TONE_HZ * t).sin()) as i16
            } else {
                0
            }
        })
        .collect()
}

/// The tone's amplitude in `x` at the mixer's rate (Goertzel).
#[allow(
    clippy::disallowed_methods,
    reason = "the tone's level in the phone's sound: a test's analysis in floating point, never the machine's"
)]
fn tone_in(x: &[i16]) -> f64 {
    let k = 2.0 * core::f64::consts::PI * TONE_HZ / RATE as f64;
    let c = 2.0 * k.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &v in x {
        let s0 = f64::from(v) + c * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0).sqrt() / x.len() as f64
}

/// The echo test: the microphone hears [`tones`]; [`ECHO`] dialled and sent, the far end answers, plays its cue and
/// then sends back what the phone sent it; from [`ECHO_AFTER`] on, over [`ECHO_BLOCKS`] blocks of 10 ms in [`TALK`]
/// carry the tone above [`ECHO_LEVEL`], which the phone's own sidetone does not reach. So the microphone's sound went
/// into the codec interface, through the A-DSP's speech encoder and the C-DSP's uplink, and back.
fn echo_test(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::open_hearing("echo test", media_of(fw)?, NetOptions::default(), Some(tones()))?;
    p.run_to(CALL_AT)?;
    p.type_digits(ECHO)?;
    p.press("send", FAR_ANSWERS_WITHIN)?;
    let answered = p.line(&format!("NET  {ECHO} answers"), CALL_AT);
    c.ok("the echo test answers", answered.is_some())?;
    let from = answered.unwrap_or(CALL_AT) + ECHO_AFTER;
    p.run_to(from + TALK)?;
    let at = |step: u64| ((step * RATE / SECOND) as usize).min(p.pcm.len());
    let block = (RATE / 100) as usize;
    let levels: Vec<f64> = p.pcm[at(from)..at(from + TALK)]
        .chunks_exact(block)
        .map(tone_in)
        .collect();
    let echoed = levels.iter().filter(|l| **l > ECHO_LEVEL).count();
    let loudest = levels.iter().copied().fold(0.0f64, f64::max);
    trial::say(&format!(
        "the tone in the earpiece: {echoed} block(s) of 10 ms over {ECHO_LEVEL:.0}, the loudest {loudest:.0}"
    ));
    c.ok(
        &format!("the microphone's tone comes back, over {ECHO_BLOCKS} blocks"),
        echoed > ECHO_BLOCKS,
    )?;
    let end = p.f.s.steps();
    p.press("end", CLEAR_WITHIN)?;
    c.ok(
        "End clears it",
        p.line("NET  call cleared by the phone after ", end).is_some(),
    )?;
    Ok(())
}

/// The voice recorder: the microphone hears [`tones`]; Menu, Media, Voice recorder, Record; after [`RECORD`], Stop;
/// then Play last recorded, the menu's third item: over [`PLAYED_BLOCKS`] blocks of 10 ms in [`TALK`] carry the tone
/// above [`PLAYED_LEVEL`]. So the microphone's sound went into the codec interface, the A-DSP's encoder and the phone's
/// file, and back out.
fn voice_recorder(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::open_hearing("voice recorder", media_of(fw)?, NetOptions::default(), Some(tones()))?;
    p.run_to(CAMPED_BY)?;
    p.walk(TO_RECORDER)?;
    p.press("select", RECORD)?;
    p.press("rsk", SAVED_AFTER)?;
    p.press("down", KEY)?;
    p.press("down", KEY)?;
    p.press("select", 0)?;
    let from = p.f.s.steps() + SECOND / 2;
    p.run_to(from + TALK)?;
    let at = |step: u64| ((step * RATE / SECOND) as usize).min(p.pcm.len());
    let block = (RATE / 100) as usize;
    let levels: Vec<f64> = p.pcm[at(from)..at(from + TALK)]
        .chunks_exact(block)
        .map(tone_in)
        .collect();
    let played = levels.iter().filter(|l| **l > PLAYED_LEVEL).count();
    let loudest = levels.iter().copied().fold(0.0f64, f64::max);
    trial::say(&format!(
        "the tone in the playback: {played} block(s) of 10 ms over {PLAYED_LEVEL:.0}, the loudest {loudest:.0}"
    ));
    c.ok(
        &format!("the recording plays the microphone's tone back, over {PLAYED_BLOCKS} blocks"),
        played > PLAYED_BLOCKS,
    )?;
    Ok(())
}

/// While [`quiet`] keeps them ([`ENDS`]), a phone's machine as it is dropped, at the next step's top.
impl Drop for Phone {
    fn drop(&mut self) {
        if ENDS.with(|e| e.borrow().is_none()) {
            return;
        }
        // the machine at the trial's last step, the file a save takes there: a save asked for takes the step the
        // machine next stops at, which follows how it runs, not what it is
        let end = self.f.s.schema().map(|(file, _)| (self.f.s.steps(), file));
        // the node's counts: its quiet port accesses, its device phases at a due, the phases that marked nothing stale,
        // the grid points whose phase was light; and the phone's network lines, each at its step
        let counts = match self.f.s.assembled().machine.step_node() {
            ngfxe_assembly::AnyNode::Tiku(n) => {
                let e = &n.fab().ends;
                [e.quiet.iter().flatten().sum(), e.phases[0], e.marked[3], e.grids[0]]
            }
            _ => [0; 4],
        };
        let net = self.net.clone();
        if let Ok((step, snapshot)) = end {
            ENDS.with(|e| e.borrow_mut().as_mut().map(|v| v.push((step, snapshot, counts, net))));
        }
    }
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
        )
        .with_ignored_flag(true),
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
        trial::root_trial(
            "tiku: the echo test -- the microphone's tone sent up and heard back from the far end",
            Root::Firmwares,
            &[ZIP],
            echo_test,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: the voice recorder -- the microphone's tone recorded and played back",
            Root::Firmwares,
            &[ZIP],
            voice_recorder,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: a short message just after a key -- answered at the first paging",
            Root::Firmwares,
            &[ZIP],
            sms_after_a_key,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: left alone for four minutes -- the cell kept, then a message and a call",
            Root::Firmwares,
            &[ZIP],
            alone,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: GPRS -- Always online attaches the phone, with no context",
            Root::Firmwares,
            &[ZIP],
            packet::attach,
        ),
        trial::root_trial(
            "tiku: the operator's settings -- sent by the network itself, shown received, saved and activated",
            Root::Firmwares,
            &[ZIP],
            packet::settings,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: the operator's home page -- a context, the page fetched through the proxy and shown",
            Root::Firmwares,
            &[ZIP],
            packet::home_page,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: streaming at CS-1 -- rtsp://operator in the Media player, AMR 4.75 kbit/s in real time",
            Root::Firmwares,
            &[ZIP],
            packet::stream_cs1,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: streaming at CS-2 -- rtsp://operator in the Media player, AMR 7.95 kbit/s in real time",
            Root::Firmwares,
            &[ZIP],
            packet::stream_cs2,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: streaming at CS-3 -- rtsp://operator in the Media player, AMR 10.2 kbit/s in real time",
            Root::Firmwares,
            &[ZIP],
            packet::stream_cs3,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: streaming at CS-4 -- rtsp://operator in the Media player, AMR 12.2 kbit/s in real time",
            Root::Firmwares,
            &[ZIP],
            packet::stream_cs4,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: a site of the internet -- typed into Go to address, adapted, shown with its pictures",
            Root::Firmwares,
            &[ZIP],
            packet::site_adapted,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: a site of the internet -- typed into Go to address, as served, shown with its pictures",
            Root::Firmwares,
            &[ZIP],
            packet::site_served,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: a multimedia message in -- told of, fetched, its picture and its text shown",
            Root::Firmwares,
            &[ZIP],
            packet::mms_in,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: a multimedia message out -- a text and a picture, taken by the operator, shown sent",
            Root::Firmwares,
            &[ZIP],
            packet::mms_out,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: a Java app over the air -- offered on the home page, fetched, saved and opened",
            Root::Firmwares,
            &[ZIP],
            packet::java,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: the DSPs' quiet ports off -- the attach, a multimedia message in and the echo test end the same",
            Root::Firmwares,
            &[ZIP],
            quiet::off,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: the CTSI ticked at every input edge -- the attach, its keys scheduled, ends the same",
            Root::Firmwares,
            &[ZIP],
            quiet::every_edge,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: every device phase marking both stale -- the attach, a multimedia message in and the echo test end \
             the same",
            Root::Firmwares,
            &[ZIP],
            quiet::marks_off,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: every grid point's device phase full -- the attach, a multimedia message in and the echo test end the \
             same, their network lines at the same steps",
            Root::Firmwares,
            &[ZIP],
            quiet::grid_points,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: the operator's home page under the machine's audit -- sampled over its fetch, full over stretches \
             of it",
            Root::Firmwares,
            &[ZIP],
            packet::home_page_audited,
        )
        .with_ignored_flag(true),
    ]);
}
