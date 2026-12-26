// SPDX-License-Identifier: MPL-2.0

//! The FM radio heard: the station the tuner plays ([`ngfxe_part_wireless::air`], the same five on every phone), on a
//! mixer source of its own while the power chip carries the receiver to its outputs (`Uem::fm_route`).
//!
//! The tuner itself is on the GPIO pins (`crate::ports::TunerPins`): the firmware tunes it, starts its search and reads
//! its station, level and stereo flag there. Its sound is analog, from the tuner into the UEME's third microphone pair
//! and out through its earpiece or headset paths, and never through the DSPs, so it is played here from the host's
//! built-in sounds (the node's [`SoundStore`](ngfxe_emu_core::surface::SoundStore)), as the UPP node plays it: a
//! function of the guest's time alone, at the files' level with the phone's setting at its default.
//!
//! The phone sends it two ways: the receiver's own input to a headset's outputs (`Uem::fm_route`), and with the
//! loudspeaker chosen the third microphone pair through the chip's converters to the loudspeaker
//! (`Uem::mic3_to_loudspeaker`). The volume keys set the way out's amplifier as they do for the codec's sounds, and on
//! the way to the loudspeaker the microphone path's too ([`level_q16`]).
//!
//! A piece that is in stereo is heard so while the station is broadcast so, the tuner is not told to give mono
//! (`air::in_stereo`) and the power chip sends the receiver to both of a headset's outputs (`Uem::fm_stereo`); on any
//! other way out as the mean of its channels.
//!
//! The stream is posted up to [`AHEAD`] past now from where its last clip ends, so nothing here is state: a restored
//! machine goes on from the mixer's saved clips and its own time. A piece the host has not given is quiet and asked
//! for, as is the next one once the playing one has [`PREFETCH_S`] left.

use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_part_audio::{AUDIO_RATE, Audio, SourceId};
use ngfxe_part_wireless::air;
use ngfxe_pmic_uem::level::{SoundOut, radio_q16, scale};
use ngfxe_sounds::{Form, Item};

use crate::devs::Devs;

/// The mixer source the station plays on, the second ([`crate::codec::SOURCE`] the first).
pub(crate) const SOURCE: SourceId = SourceId(1);
/// Its name in the mixer's report.
pub(crate) const SOURCE_NAME: &str = "fm";

/// How far ahead of the machine the station is posted, in mixer samples: 20 ms.
const AHEAD: u64 = (AUDIO_RATE / 50) as u64;
/// How long before a piece ends the next is asked for: 30 s, time for a browser to fetch it.
const PREFETCH_S: u64 = 30;

/// The station heard now: the tuner's, while the power chip carries the receiver to its outputs.
fn station(d: &Devs) -> Option<usize> {
    let tuner = d.tuner.as_ref()?;
    if d.uem.fm_route() || d.uem.mic3_to_loudspeaker() {
        air::playing_at(tuner.tuner.registers())
    } else {
        None
    }
}

/// How loud the station plays, Q16: on a way out the board has its codes for (`Devs::fm_starts`, the loudspeaker), as
/// far from them as the phone's are now, in the amplifiers' own steps. On any other it plays as a sound of the codec's
/// does there without the microphone's converter.
fn level_q16(d: &Devs) -> u32 {
    d.uem
        .radio_out()
        .and_then(|now| radio_q16(&d.fm_starts, now))
        .unwrap_or_else(|| {
            d.volume
                .gain(d.uem.sound_out().map(|out| SoundOut { mic: false, ..out }))
        })
}

/// The stream samples to post now: from the last clip's end (or now) to [`AHEAD`] past now; `None` when posted.
fn window(a: &Audio, now: u64) -> Option<(u64, u64)> {
    let at = a.sample_of(now);
    let from = a.clips_end(SOURCE).map_or(at, |e| e.max(at));
    let to = at + AHEAD;
    (from < to).then_some((from, to))
}

/// A piece as the host gave it: its id, its decoding's channels, and their samples once they are there.
type Given = (&'static str, usize, Option<Arc<[i16]>>);

/// The decoding of `piece` this node plays: in two channels where the set has it so.
fn form(piece: &'static Item) -> Option<&'static Form> {
    air::piece_form_stereo(piece).or_else(|| air::piece_form(piece))
}

/// The pieces station `i` plays over `from..to`, then the next once the first has [`PREFETCH_S`] left; each once.
fn pieces(i: usize, from: u64, to: u64) -> Vec<&'static Item> {
    let mut out: Vec<&'static Item> = Vec::new();
    let mut add = |p: &'static Item| {
        if !out.iter().any(|q| q.id == p.id) {
            out.push(p);
        }
    };
    for s in [from, to - 1] {
        if let Some((piece, _)) = air::programme_at(i, s) {
            add(piece);
        }
    }
    if let Some((piece, at)) = air::programme_at(i, from)
        && let Some(form) = air::piece_form(piece)
        && u64::from(form.samples).saturating_sub(at) < PREFETCH_S * u64::from(air::RATE)
        && let Some((next, _)) = air::programme_at(i, from + u64::from(form.samples) - at)
    {
        add(next);
    }
    out
}

/// Asks the store for the pieces the station calls for now, posting nothing (after a load).
pub(crate) fn wants(d: &mut Devs, now: u64) {
    if let Some(i) = station(d)
        && let Some((from, to)) = window(&d.audio, now)
    {
        for form in pieces(i, from, to).into_iter().filter_map(form) {
            let _ = d.sounds.pcm(&form.sha256);
        }
    }
}

/// Streams the station to [`AHEAD`] past `now`, at the outputs' cadence.
pub(crate) fn tick(d: &mut Devs, now: u64) {
    let Some(i) = station(d) else {
        return;
    };
    let Some((from, to)) = window(&d.audio, now) else {
        return;
    };
    let given: Vec<Given> = pieces(i, from, to)
        .into_iter()
        .filter_map(|p| form(p).map(|f| (p.id, usize::from(f.channels), d.sounds.pcm(&f.sha256))))
        .collect();
    // the mean of a sample's channels and half their difference
    let sample = |s: u64| -> Option<(i16, i16)> {
        let (piece, at) = air::programme_at(i, s)?;
        let (_, channels, pcm) = given.iter().find(|(id, ..)| *id == piece.id)?;
        halves(pcm.as_ref()?, *channels, usize::try_from(at).ok()?)
    };
    let (mut clip, mut side): (Vec<i16>, Vec<i16>) = (from..to).map(|s| sample(s).unwrap_or_default()).unzip();
    let gain = level_q16(d);
    scale(&mut clip, gain);
    // a full queue refuses the clip and counts it
    let at = d.audio.tick_of(from);
    let _ = d.audio.pcm(SOURCE, at, AUDIO_RATE, &clip);
    let two = d.uem.fm_stereo() && d.tuner.as_ref().is_some_and(|t| air::in_stereo(t.tuner.registers(), i));
    if two && side.iter().any(|&x| x != 0) {
        scale(&mut side, gain);
        let _ = d.side.pcm(SOURCE, at, AUDIO_RATE, &side);
    }
}

/// Sample `at` of `pcm` in `channels` (1, or 2 with the left first): their mean and half the left less the right.
fn halves(pcm: &[i16], channels: usize, at: usize) -> Option<(i16, i16)> {
    let of = |k: usize| pcm.get(at * channels + k).map(|&x| i32::from(x));
    if channels != 2 {
        return Some((of(0)? as i16, 0));
    }
    let (l, r) = (of(0)?, of(1)?);
    Some((((l + r) >> 1) as i16, ((l - r) >> 1) as i16))
}

#[cfg(test)]
mod tests {
    use super::{AHEAD, halves, pieces};
    use alloc::vec::Vec;
    use ngfxe_part_wireless::air;

    /// A decoding in two channels gives their mean and half their difference, one in one channel its samples.
    #[test]
    fn a_sample_is_its_channels_mean_and_half_their_difference() {
        let pcm = [300, 100, -5, 6, i16::MAX, i16::MIN];
        let of = |channels, at| halves(&pcm, channels, at);
        assert_eq!([of(2, 0), of(2, 1)], [Some((200, 100)), Some((0, -6))]);
        assert_eq!(of(2, 2), Some((-1, i16::MAX)));
        assert_eq!([of(1, 1), of(2, 3), of(1, 6)], [Some((100, 0)), None, None]);
    }

    /// A station's window names its piece once, and the piece after it only near its end.
    #[test]
    fn the_next_piece_is_asked_for_near_the_end() {
        let (piece, _) = air::programme_at(0, 0).expect("the first station plays");
        let len = u64::from(air::piece_form(piece).expect("its decoding").samples);
        let early = pieces(0, 0, AHEAD);
        assert_eq!(early.iter().map(|p| p.id).collect::<Vec<_>>(), [piece.id]);
        // the station's only piece follows itself: still named once
        let late = pieces(0, len - AHEAD, len);
        assert_eq!(late.iter().map(|p| p.id).collect::<Vec<_>>(), [piece.id]);
        assert!(pieces(99, 0, AHEAD).is_empty(), "no such station");
    }
}
