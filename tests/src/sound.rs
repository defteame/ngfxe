// SPDX-License-Identifier: MPL-2.0

//! The sound's rig: the builds and their pins, the flows' keys, the machine.
//!
//! `tests/tests/lle_sound.rs` describes the machine and the flows; `ngfxe-lab sound` uses this module too.

use crate::builds::upp::{Chain, Gallery, ProgramFamily};
use ngfxe_assembly::Assembled;
use ngfxe_dsp::ports::McuPeek;
use ngfxe_ip_upp::uif::codec::UifCodec;
use ngfxe_mdi::transcript::{Dir, Record};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::fabric::Fab;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::trial::Failed;

/// The machine's UPP node (from the rig).
pub use crate::rig::upp;
use crate::rig::{Rig, press};

// --- the builds ----------------------------------------------------------------------------------------------------

/// A target build, its keys and the sound's pins, from its row in `crate::builds::upp`.
#[derive(Clone, Copy)]
pub struct Build {
    /// The build.
    pub name: &'static str,
    /// Family A (RH-20): the speech server's clients.
    pub family_a: bool,
    /// Its keys to the Gallery's tones (`gallery-tone`'s script).
    pub gallery: Gallery,
    /// The dialogues' pending counts at the end of each flow, `(flow, class, pending predicted, pending posted)`,
    /// pinned as measured.
    pub pending: &'static [(&'static str, &'static str, u64, u64)],
    /// The pre-registered onset clause's verdict for the start-up tune and the Gallery tone, pinned as measured.
    pub onsets_met: [bool; 2],
    /// Where its audio chain is read (the lab's `sound`).
    pub chain: Chain,
}

/// Every tested `upp` build whose DSP program runs on the emulated Lead3, with its Gallery keys and sound pins.
pub fn builds() -> Vec<Build> {
    crate::builds()
        .trialled()
        .family("upp")
        .lle()
        .upp()
        .into_iter()
        .filter_map(|b| {
            let (g, pins) = (b.gallery.as_ref()?, b.sound.as_ref()?);
            Some(Build {
                name: b.name,
                family_a: b.program == Some(ProgramFamily::A),
                gallery: *g,
                pending: pins.pending,
                onsets_met: pins.onsets_met,
                chain: pins.chain,
            })
        })
        .collect()
}

// --- the flows -----------------------------------------------------------------------------------------------------

/// The first key's step: past the start-up tune's end, with the idle screen up on every build (by ~325 M steps).
pub const KEYS_FROM: u64 = 350_000_000;
/// A key held (the scenarios' default).
pub const KEY_HOLD: u64 = 3_000_000;
/// Steps per run while the codec interface is off.
pub const CHUNK: u64 = 100_000;
/// Steps per millisecond (the UPP's system clock).
pub const STEPS_A_MS: u64 = ngfxe_ip_upp::clock::SYSCLK_HZ / 1_000;
/// The codec path's run: past the start-up tune's end on every build (~7.9 s at most).
pub const BOOT_SOUNDS: u64 = 230_000_000;
/// The tones' flow's run: past the menu tone's stop and end.
pub const TONES_BUDGET: u64 = 1_150_000_000;

/// The tones' flow: steps between keys (1.15 s), the phone's pace.
const TONES_GAP: u64 = 30_000_000;
/// The tones' flow: extra time where the phone opens a folder or the player.
const TONES_SLOW: u64 = 30_000_000;
/// The tone heard for this long before the stop: ~4.6 s.
const LISTEN: u64 = 120_000_000;
/// The speech flows: steps between keys, the phone's pace.
const SPEECH_GAP: u64 = 32_000_000;
/// The speech flows: extra time where the phone opens a folder, an application or a note.
const SPEECH_SLOW: u64 = 40_000_000;
/// The recording: ~6.2 s from Record to Stop.
const RECORD_FOR: u64 = 160_000_000;
/// Voice dialling, after the voice tag's last key: End (the tag saved by then, ~8 s), then the right soft key held (a
/// long press starts voice dialling).
const DIAL_END: u64 = 260_000_000;
const DIAL_AT: u64 = 300_000_000;
const DIAL_HOLD: u64 = 60_000_000;
/// The dial's run after the tag's last key: the name heard or given up (~4 s of listening) and played back.
const DIAL_BUDGET: u64 = 900_000_000;

/// A flow a trial runs: its keys and what it sounds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flow {
    /// `boot-idle`, a key's tones, then `gallery-tone` with the build's keys.
    Tones(Gallery),
    /// `voice-recorder`: record ~6 s, Stop, Replay last.
    Recorder,
    /// `voice-tag`: a contact added, then Add voice tag › Start.
    VoiceTag,
    /// [`Flow::VoiceTag`], then voice dialling: the phone's tone, the DSP listening for a name, then playing back the
    /// one it matched.
    Dial,
}

impl Flow {
    /// Its name, as trial names use it.
    pub const fn name(self) -> &'static str {
        match self {
            Flow::Tones(_) => "tones",
            Flow::Recorder => "recorder",
            Flow::VoiceTag => "voice-tag",
            Flow::Dial => "dial",
        }
    }
}

/// A key: its name, the step it goes down at, how long it is held.
pub type Key = (&'static str, u64, u64);

/// The keys of `flow` and the run's budget: each key held [`KEY_HOLD`], except voice dialling's right soft key.
pub fn keys(flow: Flow) -> (Vec<Key>, u64) {
    let mut out = Vec::new();
    let mut t = KEYS_FROM;
    let gap = if matches!(flow, Flow::Tones(_)) {
        TONES_GAP
    } else {
        SPEECH_GAP
    };
    let mut press = |name: &'static str, extra: u64, out: &mut Vec<Key>| {
        out.push((name, t, KEY_HOLD));
        t += gap + extra;
    };
    match flow {
        Flow::Tones(g) => {
            // `5` and `end` in the idle screen, then Menu › Gallery › (the folders) › Tones › the first tone › Options
            // › Open, and the stop
            press("5", 0, &mut out);
            press("end", 0, &mut out);
            press("lsk", 0, &mut out);
            for _ in 0..g.to_gallery {
                press("down", 0, &mut out);
            }
            press("lsk", TONES_SLOW, &mut out);
            press("lsk", TONES_SLOW, &mut out);
            for _ in 0..g.to_tones {
                press("down", 0, &mut out);
            }
            press("lsk", TONES_SLOW, &mut out);
            press("lsk", 0, &mut out);
            press("lsk", LISTEN, &mut out);
            press("rsk", 0, &mut out);
            (out, TONES_BUDGET)
        }
        Flow::Recorder => {
            press("lsk", 0, &mut out);
            for _ in 0..5 {
                press("down", 0, &mut out);
            }
            press("lsk", SPEECH_SLOW, &mut out);
            press("down", 0, &mut out);
            press("down", 0, &mut out);
            press("lsk", SPEECH_SLOW, &mut out);
            // Record: the recording runs until Stop
            press("lsk", RECORD_FOR - SPEECH_GAP, &mut out);
            press("rsk", 2 * SPEECH_SLOW, &mut out);
            press("down", 0, &mut out);
            press("down", 0, &mut out);
            // Replay last: the recording plays to its end
            press("lsk", 0, &mut out);
            (out, t + RECORD_FOR + 2 * SPEECH_SLOW)
        }
        Flow::VoiceTag => {
            press("lsk", 0, &mut out);
            press("down", 0, &mut out);
            press("down", 0, &mut out);
            press("lsk", SPEECH_SLOW, &mut out);
            press("down", 0, &mut out);
            press("lsk", SPEECH_SLOW, &mut out);
            // the name: A, n, n (the multi-tap waits between the two n's)
            press("2", 0, &mut out);
            press("6", 0, &mut out);
            press("6", 45_000_000, &mut out);
            press("6", 0, &mut out);
            press("6", 60_000_000, &mut out);
            press("lsk", SPEECH_SLOW, &mut out);
            for d in ["5", "5", "5", "1", "2", "3", "4"] {
                press(d, 0, &mut out);
            }
            press("lsk", 150_000_000, &mut out);
            // the card: Options, Add voice tag, Start (the listen tone, then the DSP listens)
            press("lsk", SPEECH_SLOW, &mut out);
            press("lsk", SPEECH_SLOW, &mut out);
            press("lsk", 0, &mut out);
            (out, t + 500_000_000)
        }
        Flow::Dial => {
            let (mut out, _) = keys(Flow::VoiceTag);
            let last = out.last().map_or(KEYS_FROM, |k| k.1);
            out.push(("end", last + DIAL_END, KEY_HOLD));
            out.push(("rsk", last + DIAL_AT, DIAL_HOLD));
            (out, last + DIAL_BUDGET)
        }
    }
}

// --- the machine ---------------------------------------------------------------------------------------------------

/// The UIF codec of the machine in LLE mode, as it stands.
pub fn codec_of(a: &mut Assembled) -> UifCodec {
    upp(a).fab().devs().lle().unwrap().codec.clone()
}

/// Whether `r` is the message `msg` of the resource `res`, going `dir`.
pub fn is(r: &Record, dir: Dir, res: u8, msg: u8) -> bool {
    r.dir == dir && r.as_entry().resource() == res && r.as_entry().msg_id() == msg
}

/// The song as the DSP sees it: MCU byte `0x000C0000 + o` of the bank the MIDI player writes (bank 8 in bank 2's
/// window while the DSP holds banks 2 and 7, the one fabric's bank windows) read at the DSP's program byte
/// `0x400000 + o` (bank 8), with nothing counted (`Fab::dsp_peek_program`).
pub struct Bank8<'a>(pub &'a Fab);

impl McuPeek for Bank8<'_> {
    fn peek(&self, mcu_addr: u32, out: &mut [u8]) -> bool {
        (0x000C_0000..0x000D_0000).contains(&mcu_addr)
            && self.0.dsp_peek_program(0x0040_0000 + (mcu_addr - 0x000C_0000), out) == out.len()
    }
}

pub use crate::read_image;
/// `ngfxe run --dsp <dsp> --net off --wdt-permissive` on the die, the transcript recorded, `keys` queued, `mic` heard.
pub fn machine(image: &[u8], dsp: DspSetup, keys: &[Key], mic: Option<Vec<i16>>) -> Result<Box<Assembled>, Failed> {
    // `--dsp` picks the map: the one fabric in LLE mode, HLE mode's own map (its songs at the MCU's addresses)
    let mut a = Rig {
        mic: mic.map(|m| (m, 8_000)),
        transcript: true,
        ..Rig::of(dsp)
    }
    .machine(image)?;
    for &(name, at, hold) in keys {
        press(&mut a, name, at, hold)?;
    }
    Ok(a)
}
