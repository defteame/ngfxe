// SPDX-License-Identifier: MPL-2.0

//! The DSP's speech server (resource `0xE8`): the recorder, its player and voice tags, as the MCU's voice recognition
//! and recording server (`vrr_isi.c`, PhoNet resource `0x57`) and the video recorder's sound source use them,
//! **answered as the DSP's own code answers** (a golden move). Addresses are 04.08's DSP program bytes; 06.34 runs the
//! same server and recogniser at the same addresses \[C\].
//!
//! **The server** (`0x839B95`, a switch on the message id) \[C: read; every answer measured in LLE mode on 04.08 and
//! 06.34; each handler's address is at its arm in `requests`, each limit on its constant below\]:
//!
//! - an acknowledgement carries no payload (the ISI length 4): `E8/02`, `E8/05`, `E8/0D`, `E8/1A`, `E8/1F`, `E8/21`,
//!   `E8/24`, `E8/2B`, `E8/2D`; `E8/27` carries `[u16 1]`; a refusal `[u16 cause]`;
//! - the handler answers at once, when the DSP takes the request (at its TDMA frame interrupt's look at the mailbox,
//!   1.4–4.4 ms after the MCU wrote it, or at the mailbox's own interrupt, 56–131 µs; layer 1 models both as its next
//!   frame's tick), but for `E8/24` (after the player's overlays load, 2.2–2.6 ms more) and the deferred `E8/27`,
//!   `E8/2D` and `E8/08`/`E8/09` \[C: the mailbox's cursors every microsecond, 04.08\]; answered sooner, the MCU's
//!   video player fails its clip ("Unable to open file");
//! - `E8/04` starts the recogniser (`0x435255`, `0x435700`; state word `0x7FE8`) and answers `E8/05`, a listening, not
//!   a word heard; the recogniser runs on 10 ms frames from the listening's start and ends the utterance by its
//!   end-pointer (`0x85E07F`, an 8-band median-filtered detector);
//! - `E8/07` answers the result once the recogniser has decided (`0x839EFA`): `E8/08 [u16 start/2][u16
//!   (start+length)/2]` (20 ms frames) or `E8/09 [u16 cause]` (`0x839EE1`; the phone says "Voice too quiet, try again?"
//!   for cause 8);
//! - the word's model ([`states_for`], [`model_bytes`]) goes in pieces, `E8/0A`'s transaction id naming the piece;
//! - the recorder sends `E8/1D` every 80 ms after `E8/1C`; a voice tag's word (after `E8/2C`) ends with the
//!   recogniser's decision: the 4-frame group holding its frame goes out ~20 ms late, then `E8/2D`;
//! - the player acknowledges an `E8/26` at once while fewer than three are held, else when it has consumed two; `E8/2A`
//!   stops it at once, what is held unplayed;
//! - voice dialling: `E8/0E` loads the stored models → `E8/0F`; `E8/11` listens for a name → `E8/12`; `E8/14` is
//!   answered at the decision (the name's end as a word's, or 400 frames with none heard) with `E8/15`, the match and
//!   the score; `E8/17` → `E8/18` (read; the MCU sends no `E8/17` after `E8/15` in any flow measured).
//!
//! **What the model cannot be** \[S\]: the DSP decides "speech" from its own front end (eight bands against their
//! tracked floors), which is not modelled. Here a frame is loud when its energy on the microphone's samples passes a
//! threshold calibrated on a voiced vowel against the DSP in LLE mode (refused at −35.7 dBFS RMS, taken at −34.3), its
//! edges at a low threshold above the floor measured in the recogniser's first 30 frames; the DSP takes broadband noise
//! as speech at levels this model calls silence. Which stored model a name matches, and the score, are the DSP
//! recogniser's; here a length rule and this model's own scores stand in ([`SCORE_MATCH`]; the DSP's differs even for
//! nothing heard, `0xFDBC` on 04.08, `0xFE7B` on 06.34). The recording is AMR's silence in the asked mode, whatever the
//! microphone hears (no encoder), and the player makes no sound (no decoder); the model's bytes are this model's own
//! (each state's loudness), in the DSP's size. The microphone is heard from the listening's start (`E8/04`, `E8/11`);
//! LLE mode hears it from the listen tone's end, ~90 ms later on 04.08, so the same sound's word bounds differ by ~4
//! frames between the modes, and a name's decision comes ~110 ms sooner.
//!
//! Pure: a request may answer at once ([`Speech::request`]); [`Speech::service`] hands over what is due, one at a time;
//! layer 1 posts both.
//!
//! **Parts**: this file holds the vocabulary (the recogniser's frames, the recorder's and the player's figures,
//! [`Speech`]), its construction and answers; `recogniser`, `audio` and `requests` each add an `impl Speech`.

mod audio;
mod recogniser;
mod requests;

use ngfxe_dsp::ports::MicPort;
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::Visitor;
use ngfxe_mdi::isi;
// the server's message ids: the mailbox's vocabulary
use ngfxe_mdi::msg::speech::*;

/// `E8/15`'s low byte: a stored model matched (`0x83A546`) \[C\].
pub const MATCH: u8 = 1;
/// None did (`0x83A541`, `0x83A54D`) \[C\].
pub const NO_MATCH: u8 = 2;
/// The models a voice dialling holds, at most: the handler's tables (`0x83A1F3`, 25 addresses on its stack) \[D\].
pub const MAX_MODELS: usize = 25;

/// Frames per message.
pub const SLOTS: usize = 4;
/// A slot's bytes.
pub const SLOT_BYTES: usize = 36;
/// A data message's header.
pub const DATA_HDR: usize = 4;
/// A data message's payload.
pub const DATA_BYTES: usize = DATA_HDR + SLOTS * SLOT_BYTES;
/// A recording's frame.
pub const FRAME_MS: u32 = 20;
/// The DSP's speech sampling, Hz.
pub const RATE: u32 = 8000;
/// Answers that come later, at most.
pub const PENDING: usize = 6;
/// The largest model: 25 states (`length` 150), `2 · (1 + 14 · 25)` bytes — the `0x2BE` bytes the MCU's server keeps
/// for it (`0x01464550`) \[C\].
pub const MODEL_BYTES: usize = 702;
/// A piece of it: 50 words (`0x83A040`) \[C\].
pub const MODEL_CHUNK: usize = 100;
/// `E8/0B`'s first word while more pieces follow, and for the last (`0x83A063`, `0x83A068`) \[C\].
pub const MODEL_MORE: u8 = 2;
/// See [`MODEL_MORE`].
pub const MODEL_LAST: u8 = 1;
/// `E8/09`'s cause for a word shorter than [`MIN_WORD`] (or starting before the listening) \[C\].
pub const CAUSE_SHORT: u8 = 0x06;
/// For one longer than [`MAX_WORD`] \[C\].
pub const CAUSE_LONG: u8 = 0x07;
/// For nothing heard within [`LISTEN_FRAMES`] \[C\].
pub const CAUSE_NONE: u8 = 0x08;
/// `E8/1B` and `E8/22`'s cause for a mode the recorder or the player does not take (`0x83A6CB`, `0x83A9D8`) \[C\].
pub const CAUSE_MODE: u8 = 0x0A;

// --- the recogniser, in 10 ms frames from the listening's start ([C] where the code shows it) ---

/// The recogniser's frame.
pub const RFRAME_MS: u32 = 10;
/// Frames the recogniser examines nothing in: the floor's estimate (`0x435730`: `[7FEA] < 30`) \[C\].
pub const NOISE_FRAMES: u32 = 30;
/// No speech by this frame: nothing heard (`0x435771`: `[7FEA] >= 200`, `[8B08]` still 0) \[C\].
pub const LISTEN_FRAMES: u32 = 200;
/// The utterance ends this many frames after the word's end (its start plus length) \[C: measured, 04.08, eleven
/// vowels of 0.3–1.4 s: every one\].
pub const END_HANG: u32 = 86;
/// Not before this frame \[C: measured, the same runs\].
pub const END_MIN: u32 = 197;
/// Nor after this one: the end-pointer's limit (`0x85E087`: `[8783] >= 400`) \[C: measured, continuous noise\].
pub const END_MAX: u32 = 402;
/// Voice dialling hears no name by this frame: no match (3.97 s after `E8/11` in LLE mode on 04.08, 3.98 s on 06.34)
/// \[C\].
pub const RECOGNISE_FRAMES: u32 = 400;
/// `E8/15`'s score for a match and for none. The DSP's recogniser has its own measure, which this model lacks
/// (measured in LLE mode: 204 to 945 matched; −580 for nothing heard on 04.08, −389 on 06.34, −140 for a 300 ms sound
/// on 04.08) \[S\].
pub const SCORE_MATCH: u16 = 900;
/// See [`SCORE_MATCH`].
pub const SCORE_NONE: u16 = 0xFDBC;
/// The word's start is its detected onset less this margin (`0x85C585`: 59 → 57) \[C\].
pub const START_MARGIN: u32 = 7;
/// Its end is its last loud frame and this many more \[D: fitted to the DSP's lengths, ±1 frame\].
pub const END_MARGIN: u32 = 3;
/// A word is at least this long (`0x4352E3`, `0x839F79`: `[8788] < 30` refused) \[C\].
pub const MIN_WORD: u32 = 30;
/// And at most this (`0x4352F1`, `0x839F87`: `[8788] > 150` refused) \[C\].
pub const MAX_WORD: u32 = 150;
/// Loud frames in a row that make an utterance: the end-pointer's median over 11 frames (`0x85E26D`) needs 6 \[D\].
pub const SPEECH_RUN: u32 = 6;
/// A frame is loud when its mean square reaches this — RMS 580 of 32,767, −35.0 dBFS \[D: calibrated against the DSP
/// in LLE mode: a voiced vowel at −35.7 dBFS RMS refused, at −34.3 taken, 04.08 and 06.34\].
pub const SPEECH_ENERGY: u64 = 580 * 580;
/// Its edges are where the mean square reaches this — RMS 60, −54.7 dBFS \[S\] — or three times the floor's RMS.
pub const EDGE_ENERGY: u64 = 60 * 60;

// --- the recorder and the player ([C] measured unless said) ---

/// The first `E8/1D` after the MCU wrote `E8/1C`: 39–43 ms after the DSP took it (04.08 and 06.34; 29 ms once on
/// 06.34), which is 0.4–4.4 ms after the MCU wrote it \[D\].
const FIRST_DATA_MS: u32 = 45;
/// How late the last `E8/1D` of a word's recording comes: the group after the decision, 100.8 ms after the one before
/// (04.08 and 06.34).
const LAST_DATA_LATE_MS: u32 = 20;
/// `E8/24` after `E8/23`: the player's overlays (2.2–4.5 ms).
const PLAY_GO_MS: u32 = 2;
/// The player's first consumption after `E8/24` (109.3 ms: a voice tag's and a video clip's playback; 124.7: the
/// recorder's).
const PLAY_FIRST_MS: u32 = 110;
/// Then every 160 ms (±4.6: TDMA frames), two messages each time.
const PLAY_EVERY_MS: u32 = 160;
/// The messages the player holds before an `E8/26` waits for its answer.
const PLAY_HOLD: u32 = 2;

/// Digital silence as AMR-NB codes it once settled, 5.9 kbit/s, storage format — the frame the 3GPP reference encoder
/// (OpenCORE) repeats for a zero input [C: run 2026-09-23]. Not Nokia data.
const SILENCE_59: [u8; 16] = [
    0x14, 0x1D, 0x8D, 0x79, 0xFF, 0xFF, 0xE7, 0xEB, 0xF9, 0x9F, 0xFA, 0xEE, 0xAA, 0xE8, 0x7B, 0xF8,
];
/// The same at 12.2 kbit/s.
const SILENCE_122: [u8; 32] = [
    0x3C, 0x54, 0xFD, 0x1F, 0xB6, 0x66, 0x79, 0xE1, 0xE0, 0x01, 0xE7, 0xCF, 0xF0, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// A frame index that is none yet.
const NONE: u32 = u32::MAX;

/// The requester an answer goes back to.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Peer {
    /// Its device byte (the object's bits 8..9 in the low two).
    pub rdev: u8,
    /// Its object.
    pub robj: u8,
    /// Ours, as it addressed us.
    pub sobj: u8,
    /// The request's transaction id.
    pub tid: u8,
}

impl Peer {
    /// The requester of `req`, a whole ISI record.
    pub(crate) const fn of(req: &[u8]) -> Peer {
        Peer {
            rdev: req[isi::OFF_SEND_DEV],
            robj: req[isi::OFF_SEND_OBJ],
            sobj: req[isi::OFF_RECV_OBJ],
            tid: req[isi::OFF_TID],
        }
    }
}

/// An answer at once.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Answer {
    /// The message id.
    pub msgid: u8,
    /// Where it goes.
    pub peer: Peer,
    /// Its payload (at most a data message).
    pub pl: [u8; DATA_BYTES],
    /// Its length.
    pub pln: usize,
}

impl Answer {
    fn new(msgid: u8, peer: Peer, pl: &[u8]) -> Answer {
        let mut a = Answer {
            msgid,
            peer,
            pl: [0; DATA_BYTES],
            pln: pl.len().min(DATA_BYTES),
        };
        a.pl[..a.pln].copy_from_slice(&pl[..a.pln]);
        a
    }

    /// Its payload.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        &self.pl[..self.pln]
    }
}

/// An answer that comes later.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Later {
    /// Its id.
    pub msgid: u8,
    /// Where it goes.
    pub peer: Peer,
    /// When.
    pub due: u64,
    /// Its payload.
    pub pl: [u8; 4],
    /// Its length.
    pub pln: u8,
}

/// `[u16 v]`.
fn be16(v: u32) -> [u8; 2] {
    [(v >> 8) as u8, v as u8]
}

/// The model's states for a word of `len` frames (`0x8666D6` with FRCT set: `MPYKR #2222h` on `(len − 30) << 16`,
/// `+ 64 << 16`, the high word the divisor; `0x8666B2`: sixteen `SUBC` of `16 · len` by it, the quotient) \[C\].
#[must_use]
pub fn states_for(len: u32) -> u32 {
    let p = (i64::from(len) - 30) * 0x2222 * 2;
    let div = ((p + 0x8000) >> 16) + 64;
    if div <= 0 {
        return 0;
    }
    (i64::from(len) * 16 / div).clamp(0, 25) as u32
}

/// The model's bytes for `states` states: `1 + 14 · states` words.
#[must_use]
pub fn model_bytes(states: u32) -> usize {
    (2 * (1 + 14 * states as usize)).min(MODEL_BYTES)
}

/// A stored model's word length (10 ms frames) from its size in bytes: the middle of the lengths [`states_for`] gives
/// its states \[D\]; 0 for a size no length gives.
#[must_use]
pub fn length_of(bytes: usize) -> u32 {
    let (mut lo, mut hi) = (0u32, 0u32);
    for len in MIN_WORD..=MAX_WORD {
        if model_bytes(states_for(len)) == bytes {
            if lo == 0 {
                lo = len;
            }
            hi = len;
        }
    }
    (lo + hi) / 2
}

/// The speech server; the microphone port is the caller's.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Speech {
    /// The machine clock (a fact).
    pub machine_hz: u64,

    // the recorder
    /// A recording's frame bytes: 16 (5.9 kbit/s), 32 (12.2), 0 none open.
    pub frame_bytes: u8,
    /// `E8/1C` taken: the frames go out.
    pub recording: bool,
    /// Machine tick `E8/1C` was taken at.
    pub rec_from: u64,
    /// `E8/1D` of this recording sent.
    pub rec_sent: u32,
    /// The last `E8/1D` of a word's recording once the recogniser has decided; [`u32::MAX`] until then.
    pub rec_last: u32,
    /// `E8/1C`'s requester: the frames'.
    pub rec_peer: Peer,
    /// `E8/2C` taken, `E8/2D` owed.
    pub prompt: bool,
    /// Its requester.
    pub prompt_peer: Peer,

    // the recogniser
    /// A voice tag begun (`E8/01`), not yet answered (`E8/07`) nor given up (`E8/0C`).
    pub train_open: bool,
    /// Listening (the DSP's `0x7FE8` bit 0).
    pub listening: bool,
    /// Machine tick `E8/04` was taken at: frame 0's start.
    pub listen_from: u64,
    /// Frames heard.
    pub frames: u32,
    /// The sum of the first [`NOISE_FRAMES`]' mean squares, then their mean: the floor.
    pub floor: u64,
    /// The current region of frames at the edge's level: its first, or none.
    pub region: u32,
    /// Loud frames in a row.
    pub run: u32,
    /// The utterance's onset (its region's first frame), or none.
    pub onset: u32,
    /// Its last frame at the edge's level.
    pub last: u32,
    /// Decided (`0x7FE8` bit 11), at frame [`Speech::decision`].
    pub decided: bool,
    /// The frame count at the decision.
    pub decision: u32,
    /// The word's start (`0x8789`) and length (`0x8788`), 10 ms frames.
    pub start: u32,
    /// See [`Speech::start`].
    pub len: u32,
    /// The refusal's cause, 0 when the word was taken.
    pub cause: u8,
    /// `E8/07` came before the decision: its answer is owed (`0x7FE8` bit 5).
    pub info_owed: bool,
    /// Its requester.
    pub info_peer: Peer,
    /// Voice dialling: listening for a name (`0x7FE8` bit 6).
    pub recognising: bool,
    /// The stored models loaded (`E8/0E`).
    pub n_models: u8,
    /// Their words' lengths, from their sizes (10 ms frames).
    pub model_lens: [u16; MAX_MODELS],
    /// `E8/14` came before the decision: its answer is owed (`0x7FE8` bit 9).
    pub result_owed: bool,
    /// Its requester.
    pub result_peer: Peer,
    /// `E8/15`'s payload once decided.
    pub result: [u8; 4],
    /// The model's states (`0x8B07`), and its bytes.
    pub states: u32,
    /// The model.
    pub model: [u8; MODEL_BYTES],
    /// Each state's loudness in the making: the frames' log energies summed (the model's own content) \[S\].
    pub loud_sum: u64,

    // the player
    /// `E8/23` taken: the player consumes.
    pub playing: bool,
    /// Its next consumption's machine tick.
    pub play_next: u64,
    /// Messages held.
    pub held: u32,
    /// An `E8/26` waits for its answer.
    pub ack_owed: bool,
    /// Its requester.
    pub ack_peer: Peer,

    /// Answers that come later.
    pub pend: [Later; PENDING],
    /// How many.
    pub npend: u32,

    /// Requests.
    pub requests: u32,
    /// Answers.
    pub answers: u32,
    /// Recordings opened.
    pub records: u32,
    /// Frames sent.
    pub frames_out: u32,
    /// `E8/1D` sent.
    pub chunks: u32,
    /// Players opened.
    pub plays: u32,
    /// Frames taken by the player.
    pub play_in: u32,
    /// Voice tags begun (`E8/01`).
    pub trains: u32,
    /// Words taken (`E8/08`).
    pub train_oks: u32,
    /// Words refused (`E8/09`).
    pub train_fails: u32,
    /// Aborts.
    pub aborts: u32,
    /// Opens refused.
    pub refused: u32,
    /// Requests out of turn.
    pub out_of_turn: u32,
    /// Ids not known.
    pub unknown: u32,
    /// Answers dropped (the queue full).
    pub dropped: u32,
    /// The last request's id.
    pub last_msg: u8,
}

impl Speech {
    /// A fresh server on a machine of `machine_hz`, not 0 (the HLE's clock, resolved once: [`crate::HleDsp::new`]).
    #[must_use]
    pub fn new(machine_hz: u64) -> Speech {
        Speech {
            machine_hz,
            frame_bytes: 0,
            recording: false,
            rec_from: 0,
            rec_sent: 0,
            rec_last: NONE,
            rec_peer: Peer::default(),
            prompt: false,
            prompt_peer: Peer::default(),
            train_open: false,
            listening: false,
            listen_from: 0,
            frames: 0,
            floor: 0,
            region: NONE,
            run: 0,
            onset: NONE,
            last: 0,
            decided: false,
            decision: 0,
            start: 0,
            len: 0,
            cause: 0,
            info_owed: false,
            info_peer: Peer::default(),
            recognising: false,
            n_models: 0,
            model_lens: [0; MAX_MODELS],
            result_owed: false,
            result_peer: Peer::default(),
            result: [0; 4],
            states: 0,
            model: [0; MODEL_BYTES],
            loud_sum: 0,
            playing: false,
            play_next: 0,
            held: 0,
            ack_owed: false,
            ack_peer: Peer::default(),
            pend: [Later::default(); PENDING],
            npend: 0,
            requests: 0,
            answers: 0,
            records: 0,
            frames_out: 0,
            chunks: 0,
            plays: 0,
            play_in: 0,
            trains: 0,
            train_oks: 0,
            train_fails: 0,
            aborts: 0,
            refused: 0,
            out_of_turn: 0,
            unknown: 0,
            dropped: 0,
            last_msg: 0,
        }
    }

    /// The DSP stopped (its reset, the power): it drops whatever it was doing.
    pub fn reset(&mut self) {
        self.frame_bytes = 0;
        self.recording = false;
        self.rec_last = NONE;
        self.prompt = false;
        self.train_open = false;
        self.stop_listening();
        self.decided = false;
        self.cause = 0;
        self.info_owed = false;
        self.recognising = false;
        self.result_owed = false;
        self.stop_playing();
        self.npend = 0;
    }

    /// Whether the server hears the microphone now (a live microphone's sound is then taken in): a recorder open or
    /// recording, a voice tag begun or listening, voice dialling listening (`E8/11` to the recogniser's decision).
    #[must_use]
    pub fn hears(&self) -> bool {
        self.frame_bytes != 0 || self.recording || self.train_open || self.listening
    }

    fn ms(&self, n: u32) -> u64 {
        u64::from(n).wrapping_mul(self.machine_hz / 1000)
    }

    fn later(&mut self, msgid: u8, peer: Peer, due: u64, pl: &[u8]) {
        if self.npend as usize >= PENDING {
            self.dropped = self.dropped.wrapping_add(1);
            return;
        }
        let a = &mut self.pend[self.npend as usize];
        self.npend += 1;
        *a = Later {
            msgid,
            peer,
            due,
            pl: [0; 4],
            pln: pl.len().min(4) as u8,
        };
        a.pl[..usize::from(a.pln)].copy_from_slice(&pl[..usize::from(a.pln)]);
    }

    fn answer(&mut self, msgid: u8, peer: Peer, pl: &[u8]) -> Option<Answer> {
        self.answers = self.answers.wrapping_add(1);
        Some(Answer::new(msgid, peer, pl))
    }
}

/// A requester's four bytes.
fn visit_peer(v: &mut dyn Visitor, name: &'static str, p: &mut Peer) {
    v.field(name);
    v.u8(&mut p.rdev);
    v.u8(&mut p.robj);
    v.u8(&mut p.sobj);
    v.u8(&mut p.tid);
}

/// `8 · log2 e`, integer (a frame's loudness for the model's content).
fn log2_8(e: u64) -> u32 {
    if e == 0 {
        return 0;
    }
    let lg = 63 - e.leading_zeros();
    // the next three bits of the mantissa
    let frac = if lg >= 3 {
        (e >> (lg - 3)) & 7
    } else {
        (e << (3 - lg)) & 7
    };
    lg * 8 + frac as u32
}

impl ngfxe_emu_state::Visit for Speech {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.visit_state(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model's size from the word's length, as the DSP's code computes it (`0x8666D6`) and LLE mode measured it
    /// (04.08: eleven vowels; the length `[8788]`, the states `[8B07]`, the bytes of `E8/0B`).
    #[test]
    fn the_models_size_is_the_dsps() {
        for (len, states, bytes) in [
            (39, 9, 254),
            (49, 11, 310),
            (59, 13, 366),
            (69, 14, 394),
            (78, 16, 450),
            (79, 16, 450),
            (86, 17, 478),
            (89, 17, 478),
            (110, 20, 562),
            (129, 22, 618),
            (149, 24, 674),
        ] {
            assert_eq!(states_for(len), states, "length {len}");
            assert_eq!(model_bytes(states), bytes, "length {len}");
        }
        // the longest word fills the MCU's buffer exactly
        assert_eq!(model_bytes(states_for(MAX_WORD)), MODEL_BYTES);
        assert_eq!(states_for(MIN_WORD), 7);
    }

    /// A stored model's word length, back from its size: the middle of the lengths its states come from.
    #[test]
    fn a_models_length_from_its_size() {
        assert_eq!(length_of(450), 79);
        assert_eq!(length_of(254), 39);
        assert_eq!(length_of(702), 150);
        assert_eq!(length_of(451), 0);
    }

    #[test]
    fn a_frames_loudness_is_its_log() {
        assert_eq!(log2_8(0), 0);
        assert_eq!(log2_8(1), 0);
        assert_eq!(log2_8(8), 24);
        assert_eq!(log2_8(12), 28);
        assert!(log2_8(SPEECH_ENERGY) > log2_8(EDGE_ENERGY));
    }
}
