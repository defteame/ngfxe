// SPDX-License-Identifier: MPL-2.0

//! The FM radio heard: the station the tuner plays ([`ngfxe_part_wireless::air`], the same five on every phone), on a
//! mixer source of its own while the power chip carries the receiver to its outputs (`Uem::fm_route`).
//!
//! The tuner itself is on the GPIO pins (`crate::ports::TunerPins`): the firmware tunes it, starts its search and reads
//! its station, level and stereo flag there. Its sound is analog, from the tuner into the UEME's third microphone pair
//! and out through its earpiece or headset paths, and never through the DSPs, so it is played here from the host's
//! built-in sounds (the node's [`SoundStore`](ngfxe_emu_core::surface::SoundStore)), as the UPP node plays it: a
//! function of the guest's time alone, in mono, at the files' level with the phone's setting at its default. The
//! stereo pair is not modelled.
//!
//! The phone sends it two ways: the receiver's own input to a headset's outputs (`Uem::fm_route`), and with the
//! loudspeaker chosen the third microphone pair through the chip's converters to the loudspeaker
//! (`Uem::mic3_to_loudspeaker`). The volume keys set the way out's amplifier as they do for the codec's sounds.
//!
//! The stream is posted up to [`AHEAD`] past now from where its last clip ends, so nothing here is state: a restored
//! machine goes on from the mixer's saved clips and its own time. A piece the host has not given is quiet and asked
//! for, as is the next one once the playing one has [`PREFETCH_S`] left.

use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_part_audio::{AUDIO_RATE, Audio, SourceId};
use ngfxe_part_wireless::air;
use ngfxe_pmic_uem::level::{SoundOut, scale};
use ngfxe_sounds::Item;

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

/// The stream samples to post now: from the last clip's end (or now) to [`AHEAD`] past now; `None` when posted.
fn window(a: &Audio, now: u64) -> Option<(u64, u64)> {
    let at = a.sample_of(now);
    let from = a.clips_end(SOURCE).map_or(at, |e| e.max(at));
    let to = at + AHEAD;
    (from < to).then_some((from, to))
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
        for form in pieces(i, from, to).into_iter().filter_map(air::piece_form) {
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
    let given: Vec<(&'static str, Option<Arc<[i16]>>)> = pieces(i, from, to)
        .into_iter()
        .filter_map(|p| Some((p.id, d.sounds.pcm(&air::piece_form(p)?.sha256))))
        .collect();
    let sample = |s: u64| -> Option<i16> {
        let (piece, at) = air::programme_at(i, s)?;
        let pcm = given.iter().find(|(id, _)| *id == piece.id)?.1.as_ref()?;
        pcm.get(usize::try_from(at).ok()?).copied()
    };
    let mut clip: Vec<i16> = (from..to).map(|s| sample(s).unwrap_or(0)).collect();
    // the receiver's sound needs the microphone's converter only to reach the loudspeaker: it is played by the way
    // out's default without one
    let gain = d
        .volume
        .gain(d.uem.sound_out().map(|out| SoundOut { mic: false, ..out }));
    scale(&mut clip, gain);
    // a full queue refuses the clip and counts it
    let at = d.audio.tick_of(from);
    let _ = d.audio.pcm(SOURCE, at, AUDIO_RATE, &clip);
}

#[cfg(test)]
mod tests {
    use super::{AHEAD, pieces};
    use alloc::vec::Vec;
    use ngfxe_part_wireless::air;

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
