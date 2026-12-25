// SPDX-License-Identifier: MPL-2.0

//! The far end's speech on a TCH/F's downlink, sent in every traffic block no FACCH block steals. A frame is 45.003
//! §3.1's d(0..259), the channel form of a full-rate (46.010, `ngfxe_gsm::coding::tch_fs::fr`) or enhanced full-rate
//! (46.060, `…::efr`) speech frame, coded as [`Codec`] says.
//!
//! | Source (`--net speech=`) | Downlink speech frames |
//! |---|---|
//! | [`Speech::Idle`] (`idle`) | the idle frame, every bit 0 \[S\] |
//! | [`Speech::Echo`] (`echo`) | the phone's frames [`ECHO_DELAY`] blocks later, as decoded; idle where one failed its check or never came |
//! | [`Speech::Number`] (`number`, the default) | from activation, what the number plays by the dial plan (`ngfxe-vnet`'s `farend`, via [`crate::Engine::far_frame`]): the echo test, music on hold, a contact's tune, built-in sounds the host gives |
//! | [`Speech::Sequence`] (`seq`) | the frames given to [`FarEnd::push`] in order, then idle; a block a FACCH block steals keeps its frame for the next, so a sequence arrives whole \[S\]. Tests push the 3GPP/ETSI test sequences through the node (`tests/tests/lle_codecs.rs`); a run cannot |
//!
//! The echo returns the channel's bits, not sound, as an echo test number transcoding without loss would \[S\].
//!
//! [`Plan`] (what a number plays) and [`FarForm`] (the form its sounds reach the phone in) are here because both sides
//! of the radio boundary read them: the dial plan chooses the plan, the handset's node plays or hands on its sounds.

use ngfxe_emu_core::net_options::{FarSpeech, SpeechCodec};
use ngfxe_gsm::coding::tch_afs::Mode;
use ngfxe_gsm::coding::{bits_of_octets, octets_of_bits};
use ngfxe_sounds::Item;

use super::schedule::GROUPS;

/// The bits of a speech frame, d(0..259).
pub const FRAME_BITS: usize = 260;
/// A frame packed into octets, d(k) as bit k mod 8 of octet k div 8 (44.004 §7.10's order).
const FRAME_OCTETS: usize = 33;
/// **\[S\]** The echo's delay in 20 ms traffic blocks: 160 ms, a far end's round trip across a network. At least two:
/// a block the phone sends is complete only at the end of the group after the one it began in.
pub const ECHO_DELAY: u32 = 8;
/// Frames the echo holds (a power of two above [`ECHO_DELAY`]).
pub const ECHO_RING: usize = 16;
/// **\[S\]** Host frames the sequence holds: 64 blocks, 1.28 s.
pub const SEQ_MAX: usize = 64;

/// A speech frame, d(0..259).
pub type Frame = [u8; FRAME_BITS];

/// The idle frame: every bit 0.
pub const IDLE: Frame = [0; FRAME_BITS];

/// Where the downlink's speech comes from.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum Speech {
    /// The idle frame.
    Idle = 0,
    /// The echo far end.
    Echo = 1,
    /// The host's frames.
    Sequence = 2,
    /// What the call's number plays ([`crate::Engine::far_frame`]); the default.
    #[default]
    Number = 3,
}

/// The source `--net speech=` names.
impl From<FarSpeech> for Speech {
    fn from(f: FarSpeech) -> Speech {
        match f {
            FarSpeech::Idle => Speech::Idle,
            FarSpeech::Echo => Speech::Echo,
            FarSpeech::Sequence => Speech::Sequence,
            FarSpeech::Number => Speech::Number,
        }
    }
}

impl Speech {
    /// The source a stored value names, for a copy of the network's settings ([`crate::Network::facts`]); `net.air` stores
    /// it as a fact and never reads it back.
    #[must_use]
    pub const fn from_u8(v: u8) -> Option<Speech> {
        match v {
            0 => Some(Speech::Idle),
            1 => Some(Speech::Echo),
            2 => Some(Speech::Sequence),
            3 => Some(Speech::Number),
            _ => None,
        }
    }
}

/// The speech codec the network assigns the TCH/F (`AirConfig::codec`): its ASSIGNMENT COMMAND's channel mode (44.018
/// §10.5.2.6) and the TCH/F's coding. Full rate and EFR frames are coded as TCH/FS (45.003 §3.1); a [`Frame`] is
/// d(0..259), for EFR its 244 bits after preliminary coding (§3.1.1, `ngfxe_gsm::coding::tch_fs::efr`). AMR is coded as
/// TCH/AFS in one codec mode (§3.9.4; the MultiRate configuration names only that mode, so every frame's in-band data
/// is CODEC_MODE_1); a [`Frame`] holds the codec's bits s(1..Kd), in 26.090's order, in its first Kd places.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum Codec {
    /// `fr`, the default: speech full rate version 1 (46.010), what HLE mode's network assigns.
    #[default]
    Fr,
    /// `efr`: speech full rate version 2, the enhanced full rate (46.060).
    Efr,
    /// `amr…`: speech full rate version 3, the adaptive multi-rate (26.090), in one codec mode.
    Amr(Mode),
}

impl Codec {
    /// The stored value: 0 full rate, 1 EFR, AMR 2 + the mode's place in [`Mode::ALL`].
    #[must_use]
    pub fn to_u8(self) -> u8 {
        match self {
            Codec::Fr => 0,
            Codec::Efr => 1,
            Codec::Amr(m) => 2 + mode_index(m),
        }
    }

    /// The codec a stored value names, as [`Speech::from_u8`].
    #[must_use]
    pub fn from_u8(v: u8) -> Option<Codec> {
        match v {
            0 => Some(Codec::Fr),
            1 => Some(Codec::Efr),
            _ => Mode::ALL.get(usize::from(v).checked_sub(2)?).map(|&m| Codec::Amr(m)),
        }
    }

    /// The channel mode the ASSIGNMENT COMMAND carries (44.018 §10.5.2.6): speech full rate version 1, 2 or 3.
    #[must_use]
    pub const fn channel_mode(self) -> u8 {
        match self {
            Codec::Fr => CHANNEL_MODE_FR,
            Codec::Efr => CHANNEL_MODE_EFR,
            Codec::Amr(_) => CHANNEL_MODE_AMR,
        }
    }

    /// The MultiRate configuration's set of codec modes (44.018 §10.5.2.21aa, octet 4: bit 8 12.2 … bit 1 4.75) for
    /// AMR; `None` otherwise.
    #[must_use]
    pub fn amr_set(self) -> Option<u8> {
        match self {
            Codec::Amr(m) => Some(0x80 >> mode_index(m)),
            Codec::Fr | Codec::Efr => None,
        }
    }
}

/// The channel mode of speech full rate version 1 (44.018 §10.5.2.6), the network's default.
const CHANNEL_MODE_FR: u8 = 0x01;
/// The channel mode of speech full rate version 2, EFR (44.018 §10.5.2.6).
const CHANNEL_MODE_EFR: u8 = 0x21;
/// The channel mode of speech full rate version 3, AMR (44.018 §10.5.2.6).
const CHANNEL_MODE_AMR: u8 = 0x41;

/// A codec mode's place in [`Mode::ALL`] (12.2 first).
fn mode_index(m: Mode) -> u8 {
    Mode::ALL.iter().position(|&x| x == m).unwrap_or(0) as u8
}

/// The codec `--net codec=` names (AMR in one mode).
impl From<SpeechCodec> for Codec {
    fn from(c: SpeechCodec) -> Codec {
        match c {
            SpeechCodec::Fr => Codec::Fr,
            SpeechCodec::Efr => Codec::Efr,
            SpeechCodec::Amr12_2 => Codec::Amr(Mode::Afs12_2),
            SpeechCodec::Amr10_2 => Codec::Amr(Mode::Afs10_2),
            SpeechCodec::Amr7_95 => Codec::Amr(Mode::Afs7_95),
            SpeechCodec::Amr7_4 => Codec::Amr(Mode::Afs7_4),
            SpeechCodec::Amr6_7 => Codec::Amr(Mode::Afs6_7),
            SpeechCodec::Amr5_9 => Codec::Amr(Mode::Afs5_9),
            SpeechCodec::Amr5_15 => Codec::Amr(Mode::Afs5_15),
            SpeechCodec::Amr4_75 => Codec::Amr(Mode::Afs4_75),
        }
    }
}

/// Speech frames a second: a traffic block's 20 ms.
pub const FRAMES_PER_S: u64 = 50;
/// The echo test's cue: its frames before the echo comes back (one second).
pub const ECHO_CUE_FRAMES: u32 = 50;
/// The echo test's cue, as the built-in set holds it.
pub static ECHO_CUE: &Item = &ngfxe_sounds::CALLS_ECHO_CUE;

/// What a call's far end plays by the dial plan ([`Speech::Number`]; `ngfxe-vnet`'s `farend` picks a number's plan).
/// The handset's node reads it too, to play the far end itself (the stand-in has no decoder) or hand its sounds on.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Nothing.
    Silent,
    /// The echo test: [`ECHO_CUE`], then the phone's own speech [`ECHO_DELAY`] traffic blocks later.
    Echo,
    /// A built-in item over and over, `pause` frames of quiet between.
    Item {
        /// The item.
        item: &'static Item,
        /// Frames of quiet after it.
        pause: u32,
    },
}

/// The form the far end's sound reaches the phone in: codec frames for LLE mode's burst front end, or samples for HLE
/// mode's stand-in, which has no decoder.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FarForm {
    /// The call's codec's frames.
    Frames(Codec),
    /// 8 kHz samples.
    Pcm,
}

/// The far end: the frames heard (for the echo) and the host's frames waiting (for the sequence). [`FarEnd::next`]
/// takes the source, [`AirConfig::speech`](super::AirConfig::speech).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FarEnd {
    /// The frames heard, each at its traffic block's group index modulo [`ECHO_RING`].
    pub(crate) ring: [[u8; FRAME_OCTETS]; ECHO_RING],
    /// Each slot's group index plus one; 0: empty (or a frame that failed its check).
    pub(crate) tags: [u32; ECHO_RING],
    /// The host's frames, a ring from `seq_r`.
    pub(crate) seq: [[u8; FRAME_OCTETS]; SEQ_MAX],
    /// The next of the host's frames to play.
    pub(crate) seq_r: u16,
    /// The host's frames waiting.
    pub(crate) seq_n: u16,
}

impl FarEnd {
    /// A far end having heard nothing.
    #[must_use]
    pub const fn new() -> FarEnd {
        FarEnd {
            ring: [[0; FRAME_OCTETS]; ECHO_RING],
            tags: [0; ECHO_RING],
            seq: [[0; FRAME_OCTETS]; SEQ_MAX],
            seq_r: 0,
            seq_n: 0,
        }
    }

    /// Records the phone's frame for the traffic block whose first group has index `index` (`schedule::group_index`);
    /// `None` when it failed its check.
    pub fn heard(&mut self, index: u32, frame: Option<&Frame>) {
        let k = index as usize % ECHO_RING;
        match frame {
            Some(d) => {
                octets_of_bits(d, &mut self.ring[k]);
                self.tags[k] = index % GROUPS + 1;
            }
            None => self.tags[k] = 0,
        }
    }

    /// Queues one of the host's frames for the sequence; false when [`SEQ_MAX`] are waiting.
    pub fn push(&mut self, frame: &Frame) -> bool {
        if usize::from(self.seq_n) >= SEQ_MAX {
            return false;
        }
        let k = (usize::from(self.seq_r) + usize::from(self.seq_n)) % SEQ_MAX;
        octets_of_bits(frame, &mut self.seq[k]);
        self.seq_n += 1;
        true
    }

    /// The host's frames waiting.
    #[must_use]
    pub const fn waiting(&self) -> usize {
        self.seq_n as usize
    }

    /// The echo's frame for the downlink block whose first group has index `index`: the phone's frame [`ECHO_DELAY`]
    /// blocks before, or the idle frame where that failed its check or never came.
    #[must_use]
    pub fn echo(&self, index: u32) -> Frame {
        let mut d = IDLE;
        let want = (index % GROUPS + GROUPS - ECHO_DELAY) % GROUPS;
        let k = want as usize % ECHO_RING;
        if self.tags[k] == want + 1 {
            bits_of_octets(&self.ring[k], &mut d);
        }
        d
    }

    /// The frame of the downlink traffic block whose first group has index `index`, from source `mode`.
    pub fn next(&mut self, mode: Speech, index: u32) -> Frame {
        let mut d = IDLE;
        match mode {
            // the number's frames come from `Engine::far_frame`; here, the idle frame
            Speech::Idle | Speech::Number => {}
            Speech::Echo => d = self.echo(index),
            Speech::Sequence => {
                if self.seq_n != 0 {
                    bits_of_octets(&self.seq[usize::from(self.seq_r)], &mut d);
                    self.seq_r = ((usize::from(self.seq_r) + 1) % SEQ_MAX) as u16;
                    self.seq_n -= 1;
                }
            }
        }
        d
    }
}

impl Default for FarEnd {
    fn default() -> Self {
        FarEnd::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame that names `k` in its first bits.
    fn frame(k: u32) -> Frame {
        core::array::from_fn(|i| {
            if i < 32 {
                ((k >> i) & 1) as u8
            } else {
                (i % 3 == 0) as u8
            }
        })
    }

    #[test]
    fn the_sequence_plays_in_order_and_holds_sixty_four() {
        let seq = Speech::Sequence;
        let mut f = FarEnd::new();
        for k in 0..SEQ_MAX as u32 {
            assert!(f.push(&frame(k)));
        }
        assert!(!f.push(&frame(99)), "a full sequence refuses");
        assert_eq!(f.waiting(), SEQ_MAX);
        for k in 0..10 {
            assert_eq!(f.next(seq, k), frame(k));
        }
        // the ring wraps: ten more go in behind the fifty-four waiting
        for k in 64..74 {
            assert!(f.push(&frame(k)));
        }
        for k in 10..74 {
            assert_eq!(f.next(seq, 1000 + k), frame(k), "frame {k}");
        }
        assert_eq!(f.waiting(), 0);
        assert_eq!(f.next(seq, 5), IDLE, "then the idle frame");
    }

    #[test]
    fn the_echo_returns_a_block_eight_blocks_on_and_nothing_else() {
        let echo = Speech::Echo;
        let mut f = FarEnd::new();
        f.heard(100, Some(&frame(100)));
        f.heard(101, None);
        assert_eq!(f.next(echo, 100 + ECHO_DELAY), frame(100));
        assert_eq!(
            f.next(echo, 101 + ECHO_DELAY),
            IDLE,
            "a frame that failed its check comes back idle"
        );
        assert_eq!(f.next(echo, 102 + ECHO_DELAY), IDLE, "one never heard too");
        // a slot reused ECHO_RING blocks on is not the old frame's
        assert_eq!(f.next(echo, 100 + ECHO_DELAY + ECHO_RING as u32), IDLE);
        // across the group counter's wrap
        f.heard(GROUPS - 3, Some(&frame(7)));
        assert_eq!(f.next(echo, (GROUPS - 3 + ECHO_DELAY) % GROUPS), frame(7));
        // the idle far end says nothing whatever it heard
        let mut idle = FarEnd::new();
        idle.heard(3, Some(&frame(3)));
        assert!(idle.push(&frame(4)));
        assert_eq!(idle.next(Speech::Idle, 3 + ECHO_DELAY), IDLE);
        assert_eq!(Speech::from(FarSpeech::Sequence), Speech::Sequence);
        assert_eq!(Speech::from(FarSpeech::default()), Speech::default());
        assert_eq!(Speech::from_u8(2), Some(Speech::Sequence));
        assert_eq!(Speech::from_u8(3), Some(Speech::Number));
        assert_eq!(Speech::from_u8(4), None);
        assert_eq!(Speech::default(), Speech::Number);
        assert_eq!(Codec::from(SpeechCodec::Efr), Codec::Efr);
        assert_eq!(Codec::from(SpeechCodec::default()), Codec::default());
        assert_eq!(Codec::from(SpeechCodec::Amr12_2), Codec::Amr(Mode::Afs12_2));
        assert_eq!(Codec::from(SpeechCodec::Amr4_75), Codec::Amr(Mode::Afs4_75));
        let codecs = SpeechCodec::ALL.map(Codec::from);
        assert!(
            codecs.iter().enumerate().all(|(i, c)| !codecs[..i].contains(c)),
            "{codecs:?}"
        );
        assert_eq!((Codec::Fr.channel_mode(), Codec::Efr.channel_mode()), (0x01, 0x21));
        assert_eq!(Codec::Amr(Mode::Afs5_9).channel_mode(), 0x41);
        assert_eq!(Codec::Amr(Mode::Afs12_2).amr_set(), Some(0x80));
        assert_eq!(Codec::Amr(Mode::Afs4_75).amr_set(), Some(0x01));
        assert_eq!(Codec::Efr.amr_set(), None);
        for c in [
            Codec::Fr,
            Codec::Efr,
            Codec::Amr(Mode::Afs7_95),
            Codec::Amr(Mode::Afs4_75),
        ] {
            assert_eq!(Codec::from_u8(c.to_u8()), Some(c));
        }
        assert_eq!(Codec::from_u8(10), None);
    }
}
