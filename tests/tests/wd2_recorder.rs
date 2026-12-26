// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones' voice recorder (the 7610's and the 6600's, [`PHONES`]) records the microphone and plays it back.
//! Needs `--features wd2` and each one's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4
//! nhl10-v5.53.0` makes them): a loud skip of the phone without it.
//!
//! The die its build pins, started again as a session runs it, no cell on the air, the DSP's own code running (LLE
//! mode), the power key pressed as the factory's procedure presses it, the microphone hearing [`tones`] (as
//! `--mic FILE.wav`). S60's two questions at its first start (the time, the date) answered with OK, then from the idle
//! screen: Menu, Extras, Recorder ([`WALKS`]), Record; after [`RECORD`], Stop; then Play, the recorder's first button.
//! Each key waits for the screen it is meant for, never for a count of steps: a view S60 hasn't drawn whole drops keys.
//!
//! Record waits for one thing more, so that the phone searches for a network while it records: with no cell on the air
//! it searches again and again, 3.4 s each: every 14 s at first on the 7610, every 24 s on the 6600 \[C:run\]. Record
//! comes a while after the DSP's report of one ([`Walk::before_search`]). During a search the DSP works in frames of a
//! quarter of the usual length beside the recorder, and on the 7610 its waits at its ports have to take their time for
//! the encoder to keep up: where an access cost nothing, of 5 s it handed over about 3.5. The 6600 loses nothing either
//! way \[C:run\]. Both keep whole blocks of 0.7 s of what they recorded: here 4.9 s on the 7610 and 4.2 s on the 6600,
//! whose microphone starts 0.3 s after Record \[C:run\]. The trial holds:
//!
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer;
//! - the DSP read the microphone's words while the recorder recorded, and a search was asked for beside it;
//! - over [`PLAYED_BLOCKS`] blocks of 10 ms in [`TALK`] of the playback carry the tone above [`PLAYED_LEVEL`]: the
//!   whole recording, not a part of it. So the microphone's sound went into the codec interface, the DSP's encoder and
//!   the phone's file, and back out.
//!
//! The walk's transcript of the MDI, by which it knows the searches, keeps the MCU's lead and the DSP's batches off. So
//! the phone runs once more as an app runs it, every speed switch on and no transcript: the same keys at the same steps
//! give the same sound and the same machine to the byte, and the MCU did run ahead of the DSP.
//!
//! A second trial ends sounds in the middle of them, on the built-in network with its card in, the microphone hearing
//! the tone without a pause: a recording played to its end on the loudspeaker, then through a headset, and a call to the
//! music on hold that the network ends, through the headset, then at the earpiece. The phone switches its loudspeaker off
//! as the sound ends and leaves the headset's output selected, while its DSP writes on for some 50 ms \[C:run\], which
//! nobody hears without a headset. So no block of 10 ms at a sound's end is louder than those before it, but for the step
//! by which the phones themselves set a headset louder as a recording or a call ends in it ([`Walk::headset_end`],
//! [`Walk::headset_call`]).
//! The headset itself is followed at once: a phone saved while it plays into one plays into it again; pulled out in the
//! middle of the tone, it takes the sound along until the phone has its loudspeaker on; put back in, the tone is heard
//! in it again.
//!
//! It prints the tone's level and the codec interface's counts, never a sample. No firmware byte is kept.

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{HostPath, KeyId};
use ngfxe_emu_proto::options::{ImageSource, MicOptions, SessionOptions};
use ngfxe_emu_proto::payload::Pcm;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_host::sounds::Sounds;
use ngfxe_mdi::mdit;
use ngfxe_mdi::msg::{l1, res};
use ngfxe_mdi::transcript::Dir;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::{Frontend, sections_differing, steady};
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::phone::panel_took_all;
use ngfxe_tests::wd2::{ASKED_SHA256, IDLE_SHA256, PHONES};
use ngfxe_tests::{fail, read_image};

/// Steps a slice runs at most before the trial looks at the session's events.
const SLICE: u64 = 4_000_000;
/// How long a key is held: `ngfxe run --keys`' default.
const HOLD: u64 = 3_000_000;
/// The stream's rate.
const RATE: u64 = ngfxe_part_audio::AUDIO_RATE as u64;
/// The microphone's rate.
const MIC_HZ: u32 = 8_000;
/// The tone, Hz: inside the telephone band.
const TONE_HZ: f64 = 800.0;
/// The tone's level, of full scale.
const TONE_LEVEL: f64 = 12_000.0;
/// How long the playback is listened to, from Play: the whole of it, which lasts 4.9 s at most \[C:run\].
const TALK: u64 = 6 * SECOND;
/// How long the walk waits for the DSP's next report of a search: one comes every 14 s to 24 s \[C:run\].
const SEARCHED_BY: u64 = 30 * SECOND;
/// Steps between the walk's looks at the screen while it waits for one.
const LOOK: u64 = 1_000_000;
/// How long a screen stands unchanged before the walk takes it as drawn.
const STILL: u64 = SECOND / 2;
/// How long the recorder's view stands unchanged before the walk takes the recording as stopped: while it records, the
/// view's clock moves every second.
const STOPPED_STILL: u64 = 2 * SECOND;
/// How long the walk waits for S60's first question from the start \[C:run: it stands by 580 M steps\].
const ASKED_BY: u64 = 60 * SECOND;
/// How long the walk waits for a key's answer on the screen.
const DRAWN_BY: u64 = 10 * SECOND;

/// A phone's way from its idle screen to the recorder: the screens the walk waits for, each as the RGB888 SHA-256 of
/// the session's frame.
struct Walk {
    /// The idle screen after the two questions.
    idle: &'static str,
    /// The main menu drawn whole, its first entry chosen. It stands 39 M to 76 M steps after Menu's key, and a key
    /// before it is lost \[C:run: two of six downs lost where the walk gave the 7610's menu 40 M steps\].
    menu: &'static str,
    /// The menu's rows from its first down to Extras.
    to_extras: usize,
    /// Extras, its first entry chosen: the recorder is one row down from it.
    extras: &'static str,
    /// The voice recorder, no clip yet, Record chosen.
    recorder: &'static str,
    /// How long after the DSP's report of a search Record is pressed: the next search begins 2 to 3 s into the
    /// recording \[C:run: from a report to the next search 10.6 s on the 7610, 20.5 s on the 6600, recording or not\].
    before_search: u64,
    /// How much louder the phone itself sets a headset for some 18 ms as a recording ends in it, while its DSP writes the
    /// rest: the 7610 takes the output's code from 14 to 13, 2 dB, the 6600 from 12 to 10, 4 dB, then down to 14
    /// \[C:run\].
    headset_end: f64,
    /// ... and as the network ends a call in it: the 7610 takes the code from 14 over 15 to 0, the loudest, for 10 ms,
    /// 22 dB, then on to 5; the 6600 only goes down \[C:run\].
    headset_call: f64,
}

/// Each of [`PHONES`]' walk \[C:run: the first build's die under the WD2 node's behaviour 31, `nhl10-v5.53.0`'s under
/// 35, and its idle screen, whose wallpaper is the variant's, on the Euro-A die under 43\].
const WALKS: [Walk; 2] = [
    Walk {
        idle: IDLE_SHA256,
        menu: "a68b6fda9c5fe5cc77ce562de270c4a721506c6802d98861e51d61fa4ab0f616",
        to_extras: 6,
        extras: "94beb6fae62e556bf041c7928ff30d63d97d3666104a50ed113caf2553a5c5b7",
        recorder: "b4d4bf8dc18b8b2e817df6cb76255e2583d19c4ffd57eb45c065954db33c292b",
        before_search: 8 * SECOND,
        headset_end: 1.259,
        headset_call: 12.59,
    },
    Walk {
        idle: "6d05608aa761629c34bb460fcf767124e7d033924228b1aa45f42b7067cfbbd3",
        menu: "e4b02f62143359bd9fbc1d8450267b3aaac9514eb282df29782347c9de197d7d",
        to_extras: 5,
        extras: "23f4f5cc0bfe12bdce5b62333bf68223e6d51b0a9831f6c638c04d75133fd15f",
        recorder: "7a21dc5f428f9c4f7ca37c0d2ea144ef77f076a4655637ea60b9c023531f30ba",
        before_search: 18 * SECOND,
        headset_end: 1.585,
        headset_call: 1.0,
    },
];

/// How long the recorder records.
const RECORD: u64 = 5 * SECOND;
/// The tone's strength in a 10 ms block of the playback for the block to carry it \[S\]: the recording plays back at
/// about 5,600 \[C:run: 4.0421.4\]; nothing else in the earpiece holds the tone while the microphone's path is off, and
/// the recorder plays nothing while it records.
const PLAYED_LEVEL: f64 = 1_000.0;
/// Blocks of 10 ms with the tone in [`TALK`] for the recording to count as played whole: the tone is on 0.4 s of each
/// second, and the whole recording plays with 192 on the 7610 and 164 on the 6600 \[C:run\]. Four of its five tones
/// alone have fewer.
const PLAYED_BLOCKS: usize = 160;

/// The number the phone calls: music on hold, over and over, without a pause.
const HOLD_MUSIC: &str = "5550102";
/// How long the phone may take to register on the network, from power-on, and a call to be answered.
const REGISTERED_BY: u64 = 40 * SECOND;
/// How long a sound that is to be cut off plays first.
const PLAYS: u64 = 4 * SECOND;
/// The tone is listened to for so long before its last blocks. Music is for [`PLAYS`], as its notes differ.
const CUT_BEFORE: u64 = 3 * SECOND / 10;
/// A sound's last blocks of 10 ms: the DSP writes on for 86 ms at most once the loudspeaker is off \[C:run\].
const LAST_BLOCKS: usize = 10;
/// How much louder than the loudest block before them a sound's last blocks may be: 1 dB, as the speech codec's frames
/// differ among themselves \[S\].
const CUT_LEVEL: f64 = 1.122;
/// How long the recorder records what is played to its end: with 4 to 11 s the DSP still writes as the phones switch their
/// loudspeaker off, with 12 s the 7610's has nothing left to write \[C:run\].
const LONG: u64 = 10 * SECOND;
/// A headset's sound has gone so long after it is pulled out, what the mixer had already with it, and for so long at
/// least: the phone looks at its connector first \[C:run\].
const PULLED: [u64; 2] = [SECOND / 100, SECOND / 20];
/// The tone in a block for the sound to count as heard \[S\]: the quietest, the 6600's earpiece, plays it
/// at about 500 \[C:run\].
const CUT_HEARD: f64 = 150.0;

/// The phone in a session, with its sound kept.
struct Phone {
    f: Frontend,
    /// The phone's sound so far, at [`RATE`] from step 0.
    pcm: Vec<i16>,
    /// The MDI's transcript so far.
    mdi: Vec<u8>,
    /// The die it started from.
    die: Vec<u8>,
    /// The keys so far: each one's step, the key, and whether it went down.
    keys: Vec<(u64, KeyId, bool)>,
    /// The built-in sounds, for a call's far end; none without their folder.
    sounds: Option<Sounds>,
    /// Whether the far end of the phone's call has answered.
    answered: bool,
}

/// A sound that ends in the middle of itself ([`Phone::ends`]).
struct Cut {
    /// Its name.
    name: &'static str,
    /// How loud a block of 10 ms carries it.
    level: fn(&[i16]) -> f64,
    /// Its last blocks are held against those of so long before them.
    before: u64,
    /// Whether it is cut off now, from outside, and every block from now on is its last; or else it ends by itself.
    now: bool,
    /// How much louder the phone itself sets the output as it ends.
    sets: f64,
}

impl Phone {
    /// The session on the die, the microphone hearing `mic` at [`MIC_HZ`] (as `--mic FILE.wav`), with a transcript.
    fn open_hearing(test: &str, die: Vec<u8>, mic: Vec<i16>) -> Result<Phone, Failed> {
        Phone::opened(test, die, mic, false)
    }

    /// ... or, where `app`, with the speed switches as an app sets them and no transcript.
    fn opened(test: &str, die: Vec<u8>, mic: Vec<i16>, app: bool) -> Result<Phone, Failed> {
        let mut o = SessionOptions::default();
        // no cell on the air, as the factory's runs
        o.net.cell.on = false;
        Phone::started(test, die, mic, app, o, None)
    }

    /// ... or on the built-in network with its card in, and no transcript; going on from the save `from`, if
    /// one is given.
    fn on_the_air(test: &str, die: Vec<u8>, mic: Vec<i16>, from: Option<Vec<u8>>) -> Result<Phone, Failed> {
        let mut o = SessionOptions::default();
        o.sim.spec = String::from(dct4_wd2::SIM);
        Phone::started(test, die, mic, true, o, from)
    }

    /// The session with `o`'s network, pressed on, or going on from the save `from`.
    fn started(
        test: &str,
        die: Vec<u8>,
        mic: Vec<i16>,
        app: bool,
        mut o: SessionOptions,
        from: Option<Vec<u8>>,
    ) -> Result<Phone, Failed> {
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
        // the sound kept for the trial, as for an app
        o.run.interactive = true;
        o.machine.power_hold = from.is_none().then_some(dct4_wd2::POWER_PRESS);
        o.mic = Some(MicOptions {
            wav: HostPath(String::from("tones.wav")),
        });
        o.snapshots.restore = from.is_some().then(|| HostPath(String::from("from.snap")));
        let inputs = SessionInputs {
            image: Some(Ok(die.clone())),
            mic: Some(Ok(Pcm {
                rate: MIC_HZ,
                samples: mic,
            })),
            restore: from.map(Ok),
            ..SessionInputs::default()
        };
        let opened = if app {
            Session::open_app(o, inputs)
        } else {
            Session::open(o, inputs)
        };
        let mut s = opened.map_err(|e| fail(format!("the session does not open: {:?}", e.lines)))?;
        if !app {
            s.record_mdi_transcript();
        }
        let mut p = Phone {
            f: Frontend::new(test, s),
            pcm: Vec::new(),
            mdi: Vec::new(),
            die,
            keys: Vec::new(),
            sounds: Sounds::find(None),
            answered: false,
        };
        p.take();
        Ok(p)
    }

    /// Takes the session's events and keeps the sound. The host gives the far end's sounds the machine asks for.
    fn take(&mut self) {
        let (mut wanted, mut answered) = (Vec::new(), false);
        self.f.drain_with(|e| match e {
            Event::SoundRequest { sha256 }
                if matches!(ngfxe_sounds::find(sha256), Some(ngfxe_sounds::Want::Frames { .. })) =>
            {
                wanted.push(*sha256);
            }
            Event::Net(n) => answered |= n.line.text == format!("NET  {HOLD_MUSIC} answers"),
            _ => {}
        });
        self.answered |= answered;
        for sha256 in wanted {
            if let Some(Ok(d)) = self.sounds.as_mut().map(|s| s.answer(&sha256)) {
                let a = ngfxe_hostlink::frontend::inputs::sound_answer(sha256, d);
                self.f.s.command(Command::SoundAnswer(Box::new(a)));
            }
        }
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
        steady(&self.f.s)
    }

    /// Gives the phone `key`, pressed or let go.
    fn key(&mut self, key: KeyId, down: bool) {
        self.keys.push((self.f.s.steps(), key, down));
        self.f.s.command(Command::Key { key, down });
        self.take();
    }

    /// The whole machine, as a snapshot holds it.
    fn state(&mut self) -> Result<Vec<u8>, Failed> {
        self.f.s.schema().map(|(file, _)| file).map_err(fail)
    }

    /// Presses `name` for [`HOLD`] steps, then runs `after` steps more.
    fn press(&mut self, name: &str, after: u64) -> Result<(), Failed> {
        let key = self.f.key(name);
        self.key(key, true);
        let to = self.f.s.steps() + HOLD;
        self.run_to(to)?;
        self.key(key, false);
        let to = self.f.s.steps() + after;
        self.run_to(to)
    }

    /// Presses `name` `times` times, each time waiting for the screen to answer it.
    fn moves(&mut self, name: &str, times: usize, what: &str) -> Result<(), Failed> {
        for _ in 0..times {
            let was = self.screen();
            self.press(name, 0)?;
            self.until(what, DRAWN_BY, |now, still| now != was && still >= STILL)?;
        }
        Ok(())
    }

    /// Runs until the screen is `pin` and has stood [`STILL`] steps, for at most `within` steps from now.
    fn until_screen(&mut self, what: &str, pin: &str, within: u64) -> Result<(), Failed> {
        self.until(what, within, |now, still| now == pin && still >= STILL)
    }

    /// Runs [`LOOK`] steps at a time until `drawn` holds for the screen and the steps it has stood unchanged, for at
    /// most `within` steps from now: `what` names the screen awaited.
    fn until(&mut self, what: &str, within: u64, drawn: impl Fn(&str, u64) -> bool) -> Result<(), Failed> {
        let by = self.f.s.steps() + within;
        let (mut seen, mut since) = (self.screen(), self.f.s.steps());
        loop {
            let now = self.screen();
            if now != seen {
                (seen, since) = (now, self.f.s.steps());
            }
            if drawn(&seen, self.f.s.steps() - since) {
                return Ok(());
            }
            if self.f.s.steps() >= by {
                return Err(fail(format!(
                    "by step {by} the screen is not {what}: its sha256 is {seen}"
                )));
            }
            self.run_to((self.f.s.steps() + LOOK).min(by))?;
        }
    }

    /// The phone's searches for a network so far: the steps the software asked its DSP for one at, and the steps the
    /// DSP reported one at.
    fn searches(&mut self) -> Result<(Vec<u64>, Vec<u64>), Failed> {
        self.f.s.drain_mdi_transcript(&mut self.mdi);
        let (_, t) = mdit::decode(&self.mdi).map_err(fail)?;
        let (mut asked, mut reported) = (Vec::new(), Vec::new());
        for r in t.records() {
            let e = r.as_entry();
            match (r.dir, e.resource(), e.msg_id()) {
                (Dir::M2d, res::GSM_DSP_CS, l1::SCAN_CHANNELS) => asked.push(r.at),
                (Dir::D2m, res::L1_DSP, l1::ALL_RSSI_RESULTS) => reported.push(r.at),
                _ => {}
            }
        }
        Ok((asked, reported))
    }

    /// Runs until the DSP reports a search it hadn't reported before.
    fn until_searched(&mut self) -> Result<(), Failed> {
        let before = self.searches()?.1.len();
        let by = self.f.s.steps() + SEARCHED_BY;
        while self.searches()?.1.len() == before {
            if self.f.s.steps() >= by {
                return Err(fail(format!("the DSP reports no search for a network by step {by}")));
            }
            self.run_to(self.f.s.steps() + SLICE)?;
        }
        Ok(())
    }

    /// The screen: the RGB888 SHA-256 of the session's frame.
    fn screen(&self) -> String {
        self.f
            .s
            .frames()
            .first()
            .map_or_else(String::new, |f| sha256_hex(f.rgb).to_string())
    }

    /// Runs until the screen has changed from `was` and stood `still` steps.
    fn until_new(&mut self, what: &str, was: &str, stands: u64) -> Result<(), Failed> {
        self.until(what, DRAWN_BY, |now, still| now != was && still >= stands)
    }

    /// Presses Down and waits for the screen to answer it, again where the phone was not ready for the key.
    fn down(&mut self) -> Result<(), Failed> {
        for _ in 0..3 {
            let was = self.screen();
            self.press("down", 0)?;
            if self.until("another row", 2 * SECOND, |now, _| now != was).is_ok() {
                return self.run_to(self.f.s.steps() + SECOND);
            }
        }
        Err(fail("the phone takes no key"))
    }

    /// Calls the music on hold and waits for its answer; the call then plays for [`PLAYS`] twice.
    fn call_the_music(&mut self) -> Result<(), Failed> {
        for digit in HOLD_MUSIC.chars() {
            // the first opens the number's window, and the phone takes no other key until it is drawn
            self.press(&digit.to_string(), SECOND)?;
        }
        self.answered = false;
        self.press("send", 0)?;
        let by = self.f.s.steps() + REGISTERED_BY;
        while !self.answered {
            if self.f.s.steps() >= by {
                return Err(fail(format!("by step {by} the far end has not answered")));
            }
            self.run_to(self.f.s.steps() + SLICE)?;
        }
        self.run_to(self.f.s.steps() + 2 * PLAYS)
    }

    /// The tone's loudest block of 10 ms from step `from` to step `to`, of the sound since step `since`.
    fn loudest(&self, since: u64, from: u64, to: u64) -> f64 {
        self.loudest_of(tone_in, since, from, to)
    }

    /// The loudest block of 10 ms from step `from` to step `to`, of the sound since step `since`, by `level`.
    fn loudest_of(&self, level: fn(&[i16]) -> f64, since: u64, from: u64, to: u64) -> f64 {
        let block = (RATE / 100) as usize;
        let sample = |step: u64| (((step - since) * RATE / SECOND) as usize).min(self.pcm.len());
        let blocks = self.pcm[sample(from)..sample(to)].chunks_exact(block);
        blocks.map(level).fold(0.0f64, f64::max)
    }

    /// The whole machine now, as an app keeps it.
    fn save(&mut self) -> Result<Vec<u8>, Failed> {
        self.f.saves.clear();
        self.f.s.command(Command::SaveSnapshot);
        self.take();
        let saved = self.f.saves.pop().map(|(_, bytes)| bytes);
        saved.ok_or_else(|| fail(format!("no save at step {}", self.f.s.steps())))
    }

    /// The headset while a recording plays into it (the module's text), up to its being in again.
    fn headset_moved(&mut self, c: &mut Checks, build: &str, headset: KeyId) -> Result<(), Failed> {
        let at = self.f.s.steps();
        let before = self.loudest(0, at - CUT_BEFORE, at);
        c.ok(&format!("in the headset: heard ({before:.0})"), before > CUT_HEARD)?;
        let saved = self.save()?;
        let mut again = Phone::on_the_air("a headset kept", self.die.clone(), steady_tone(), Some(saved))?;
        again.run_to(at + SECOND)?;
        let kept = again.loudest(at, at + SECOND - CUT_BEFORE, at + SECOND);
        c.ok(
            &format!("in the headset of a phone kept: heard as loud ({kept:.0} against {before:.0})"),
            kept <= before * CUT_LEVEL && before <= kept * CUT_LEVEL,
        )?;
        self.key(headset, false);
        let out = self.f.s.steps();
        self.run_to(out + 2 * SECOND)?;
        let quiet = self.loudest(0, out + PULLED[0], out + PULLED[1]);
        let end = self.f.s.steps();
        let loudspeaker = self.loudest(0, end - CUT_BEFORE, end);
        self.key(headset, true);
        let end = end + 2 * SECOND;
        self.run_to(end)?;
        let back = self.loudest(0, end - CUT_BEFORE, end);
        say(&format!(
            "wd2_recorder {build}: a recording playing into a headset at step {at} ({}): {before:.0}, from a save \
             {kept:.0}; pulled out {quiet:.0}, then on the loudspeaker {loudspeaker:.0}; put back in {back:.0}",
            secs(at)
        ));
        c.ok(
            &format!("pulled out: silent at once ({quiet:.0})"),
            quiet < CUT_HEARD / 10.0,
        )?;
        c.ok(
            &format!("pulled out: on the loudspeaker ({loudspeaker:.0})"),
            loudspeaker > CUT_HEARD,
        )?;
        c.ok(&format!("put back in: heard ({back:.0})"), back > CUT_HEARD)
    }

    /// Runs until `cut`, which plays now, has ended: its last blocks no louder than those before them, but for what the
    /// phone itself sets louder.
    fn ends(&mut self, c: &mut Checks, build: &str, cut: &Cut) -> Result<(), Failed> {
        let Cut {
            name,
            level,
            before,
            now,
            sets,
        } = *cut;
        let from = self.f.s.steps() - before;
        let by = from + 2 * LONG;
        while self.loudest_of(level, 0, self.f.s.steps() - CUT_BEFORE, self.f.s.steps()) > CUT_HEARD / 10.0 {
            if self.f.s.steps() >= by {
                return Err(fail(format!("{name} has not ended by step {by}")));
            }
            self.run_to(self.f.s.steps() + SLICE)?;
        }
        let blocks: Vec<f64> = (from..self.f.s.steps() - SECOND / 100)
            .step_by((SECOND / 100) as usize)
            .map(|at| self.loudest_of(level, 0, at, at + SECOND / 100))
            .collect();
        let played = (before * 100 / SECOND) as usize;
        let heard = blocks.iter().rposition(|&b| b > CUT_HEARD).map_or(0, |last| last + 1);
        let last = if now { played } else { heard.saturating_sub(LAST_BLOCKS) };
        let heard = heard.max(last);
        let first = last.saturating_sub(played);
        let loudest = |b: &[f64]| b.iter().fold(0.0f64, |a, &b| a.max(b));
        let (was, end) = (loudest(&blocks[first..last]), loudest(&blocks[last..heard]));
        let at = from + heard as u64 * (SECOND / 100);
        say(&format!(
            "wd2_recorder {build}: {name}, ended at step {at} ({}): its loudest block of 10 ms {was:.0}, of its last {} \
             {end:.0}",
            secs(at),
            heard - last
        ));
        c.ok(&format!("{name}: heard ({was:.0})"), was > CUT_HEARD)?;
        c.ok(
            &format!("{name}: no louder at its end ({end:.0} against {was:.0})"),
            end <= was * sets * CUT_LEVEL,
        )
    }

    /// The microphone's words the DSP has read so far.
    fn mic_read(&self) -> u64 {
        match self.f.s.assembled().machine.nodes().first() {
            Some(AnyNode::Wd2(n)) => n.fab().d.sound.codec.n_read,
            _ => 0,
        }
    }
}

/// The microphone's sound: [`TONE_HZ`] 0.4 s of each second, quiet the rest, for 60 s.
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

/// ... and without a pause.
#[allow(
    clippy::disallowed_methods,
    reason = "the host's test tone, synthesised: a test's analysis in floating point, never the machine's"
)]
fn steady_tone() -> Vec<i16> {
    let rate = f64::from(MIC_HZ);
    (0..240 * MIC_HZ)
        .map(|i| (TONE_LEVEL * (2.0 * core::f64::consts::PI * TONE_HZ * f64::from(i) / rate).sin()) as i16)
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

/// The level of `x`, RMS.
fn rms_of(x: &[i16]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64).sqrt()
}

/// `first`'s walk once more as an app runs the phone (the module's text).
fn as_an_app(c: &mut Checks, first: &mut Phone) -> Result<(), Failed> {
    let t0 = std::time::Instant::now();
    let mut p = Phone::opened("voice recorder, as an app", first.die.clone(), tones(), true)?;
    for &(at, key, down) in &first.keys {
        p.run_to(at)?;
        p.key(key, down);
    }
    p.run_to(first.f.s.steps())?;
    let leads = match p.f.s.assembled().machine.nodes().first() {
        Some(AnyNode::Wd2(n)) => n.lead_stats().leads,
        _ => 0,
    };
    say(&format!(
        "wd2_recorder: as an app runs the phone, {leads} lead(s) of the MCU; {:.0} s of host time",
        t0.elapsed().as_secs_f64()
    ));
    c.ok("the MCU ran ahead of the DSP", leads > 0)?;
    c.ok("the same sound as in the walk with its transcript", p.pcm == first.pcm)?;
    let (got, want) = (p.state()?, first.state()?);
    c.ok(
        &format!("the same machine; what differs: {}", sections_differing(&got, &want)),
        got == want,
    )
}

/// The die `build` pins.
fn pinned_die(c: &mut Checks, build: &str) -> Result<Vec<u8>, Failed> {
    let die = read_image(build)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(build)
        .ok_or_else(|| fail(format!("{build} is not registered")))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    Ok(die)
}

/// Sounds ended in the middle of a tone (the module's text).
fn cut_off(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let ((build, _), walk) = (PHONES[at], &WALKS[at]);
    let die = pinned_die(c, build)?;
    let mut p = Phone::on_the_air("sounds cut off", die, steady_tone(), None)?;
    while !p.f.s.status().network.registered {
        if p.f.s.steps() >= REGISTERED_BY {
            return Err(fail("the phone does not register"));
        }
        p.run_to(p.f.s.steps() + SLICE)?;
    }
    let [time, date] = ASKED_SHA256[at];
    p.until_screen("S60's first question, the time", time, ASKED_BY)?;
    p.press("lsk", 0)?;
    p.until_screen("its second, the date", date, DRAWN_BY)?;
    p.press("lsk", 0)?;
    p.until_new("the idle screen", date, 2 * SECOND)?;
    // the screens carry the network's signs here, so each is known by its change and its standing still
    let opens = |p: &mut Phone, key: &str| {
        let was = p.screen();
        p.press(key, 0)?;
        p.until_new(key, &was, 2 * SECOND)
    };
    let recording = |name, sets| Cut {
        name,
        level: tone_in,
        before: CUT_BEFORE,
        now: false,
        sets,
    };
    let call = |name, sets| Cut {
        name,
        level: rms_of,
        before: PLAYS,
        now: true,
        sets,
    };
    opens(&mut p, "menu")?;
    for _ in 0..walk.to_extras {
        p.down()?;
    }
    opens(&mut p, "select")?;
    p.down()?;
    opens(&mut p, "select")?;
    p.press("select", LONG)?;
    let records = p.screen();
    p.press("rsk", 0)?;
    p.until_new("the recorder stopped", &records, STOPPED_STILL)?;
    p.press("select", PLAYS / 2)?;
    p.ends(c, build, &recording("a recording on the loudspeaker", 1.0))?;
    let headset = p.f.key("headset");
    p.key(headset, true);
    p.run_to(p.f.s.steps() + 3 * SECOND)?;
    p.press("select", PLAYS / 2)?;
    p.headset_moved(c, build, headset)?;
    p.ends(c, build, &recording("a recording through a headset", walk.headset_end))?;
    opens(&mut p, "end")?;
    p.call_the_music()?;
    p.f.s.command(Command::Hangup);
    p.ends(c, build, &call("a call through a headset", walk.headset_call))?;
    p.key(headset, false);
    p.run_to(p.f.s.steps() + 3 * SECOND)?;
    p.call_the_music()?;
    p.f.s.command(Command::Hangup);
    p.ends(c, build, &call("a call at the earpiece", 1.0))
}

/// The voice recorder (the module's text).
fn voice_recorder(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let ((build, _), walk) = (PHONES[at], &WALKS[at]);
    let die = pinned_die(c, build)?;
    let t0 = std::time::Instant::now();
    let mut p = Phone::open_hearing("voice recorder", die, tones())?;
    let [time, date] = ASKED_SHA256[at];
    p.until_screen("S60's first question, the time", time, ASKED_BY)?;
    p.press("lsk", 0)?;
    p.until_screen("its second, the date", date, DRAWN_BY)?;
    p.press("lsk", 0)?;
    p.until_screen("the idle screen", walk.idle, DRAWN_BY)?;
    p.press("menu", 0)?;
    p.until_screen("the main menu", walk.menu, DRAWN_BY)?;
    p.moves("down", walk.to_extras, "the main menu's next row")?;
    p.press("select", 0)?;
    p.until_screen("Extras", walk.extras, DRAWN_BY)?;
    p.moves("down", 1, "Extras' next row")?;
    p.press("select", 0)?;
    p.until_screen("the voice recorder", walk.recorder, DRAWN_BY)?;
    // the next search falls into the recording (the module's text)
    p.until_searched()?;
    p.run_to(p.f.s.steps() + walk.before_search)?;
    let (before, record_from) = (p.mic_read(), p.f.s.steps());
    p.press("select", RECORD)?;
    let recorded = p.mic_read() - before;
    let record_end = p.f.s.steps();
    let beside = p.searches()?.0.iter().filter(|at| **at >= record_from).count();
    let recording = p.screen();
    // Stop; then Play, the first button of the recorder's view once it stands
    p.press("rsk", 0)?;
    p.until("the recorder stopped", DRAWN_BY, |now, still| {
        now != recording && still >= STOPPED_STILL
    })?;
    p.press("select", 0)?;
    let from = p.f.s.steps();
    p.run_to(from + TALK)?;
    let at = |step: u64| ((step * RATE / SECOND) as usize).min(p.pcm.len());
    let block = (RATE / 100) as usize;
    // the tone's blocks in each second from the recording's start, for a look when the walk goes astray
    let start = record_end - RECORD - HOLD;
    let by_second: Vec<usize> = (start..from + TALK)
        .step_by(SECOND as usize)
        .map(|s| {
            p.pcm[at(s)..at(s + SECOND)]
                .chunks_exact(block)
                .filter(|b| tone_in(b) > PLAYED_LEVEL)
                .count()
        })
        .collect();
    say(&format!(
        "wd2_recorder {build}: {} s of sound kept; the tone's blocks by second from step {start} ({}): {by_second:?}",
        p.pcm.len() as u64 / RATE,
        secs(start)
    ));
    let levels: Vec<f64> = p.pcm[at(from)..at(from + TALK)]
        .chunks_exact(block)
        .map(tone_in)
        .collect();
    let played = levels.iter().filter(|l| **l > PLAYED_LEVEL).count();
    let loudest = levels.iter().copied().fold(0.0f64, f64::max);
    say(&format!(
        "wd2_recorder {build}: the DSP read {recorded} microphone word(s) while the recorder recorded; the tone in the \
         playback from step {from} ({}): {played} block(s) of 10 ms over {PLAYED_LEVEL:.0}, the loudest {loudest:.0}; \
         {:.0} s of host time",
        secs(from),
        t0.elapsed().as_secs_f64()
    ));
    c.ok(
        &format!("the DSP read the microphone while the recorder recorded ({recorded} word(s))"),
        recorded > 0,
    )?;
    c.ok(
        &format!("a search for a network was asked for while the recorder recorded ({beside})"),
        beside > 0,
    )?;
    c.ok(
        &format!("the recording plays the microphone's tone back, over {PLAYED_BLOCKS} blocks"),
        played > PLAYED_BLOCKS,
    )?;
    panel_took_all(c, &p.f.s)?;
    as_an_app(c, &mut p)
}

fn main() {
    let phones = PHONES.into_iter().enumerate();
    let trials = phones.flat_map(|(at, (build, phone))| {
        let recorder = format!("wd2: the {phone}'s voice recorder -- the microphone's tone recorded and played back");
        let ends = format!(
            "wd2: the {phone}'s sounds end -- cut off in the middle of a tone, none louder after its end, and a \
             headset followed at once"
        );
        [
            trial::on_die(&recorder, build, false, move |c| voice_recorder(c, at)),
            trial::on_die(&ends, build, false, move |c| cut_off(c, at)),
        ]
    });
    trial::run(trials.collect());
}
