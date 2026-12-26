// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds the host gives (the node's [`SoundStore`](ngfxe_emu_core::surface::SoundStore), never state),
//! played at the outputs' cadence:
//!
//! - the FM receiver's station ([`ngfxe_part_wireless::air`]) on the mixer's buzzer source, while the power chip
//!   routes the receiver to the outputs; with a second mixer (`crate::headset`), a stereo station's half difference
//!   there while a headset gets both channels;
//! - the call's far end, by its number's [`Plan`]: in LLE mode as frames for the call's codec, given to the
//!   [`Network`] for the burst front end; with the stand-in, which has no decoder, as 8 kHz samples played here
//!   ([`far_with_the_stand_in`]);
//! - the microphone's default (no `--mic`): the built-in "Test phrase" (7.5 s of plain tones), repeated after
//!   [`MIC_PAUSE`]. It is asked for from the machine's start, so it is loaded before the phone first listens, in an
//!   unbroken run as in a restored one.
//!
//! A streamed sound continues from where its source's last clip ends ([`window`]), [`AHEAD`] of the machine, so nothing
//! here is state: a restore resumes from the mixer's saved clips and the guest's time.

use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bts::Network;
use ngfxe_bts::speech::{ECHO_CUE, ECHO_CUE_FRAMES, FRAMES_PER_S, FarForm, Plan};
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::surface::SoundContent;
use ngfxe_part_audio::{AUDIO_RATE, Audio, MIC_RATE, Mic, SourceId};
use ngfxe_part_wireless::air;
use ngfxe_pmic_uem::level;

use crate::devs::Devs;
use crate::node::UppNode;

/// How far ahead of the machine a streamed sound is posted, in mixer samples: 20 ms.
pub(crate) const AHEAD: u64 = (AUDIO_RATE / 50) as u64;
/// The quiet before the microphone's built-in sample repeats: 2 s.
pub(crate) const MIC_PAUSE: usize = 2 * MIC_RATE as usize;
/// How long before a station's piece ends the next is asked for: 30 s, time for a browser to fetch it.
pub(crate) const FM_PREFETCH_S: u64 = 30;
/// The echo's delay with the stand-in, samples at [`MIC_RATE`]: 160 ms (`ngfxe_bts::speech::ECHO_DELAY`, eight
/// blocks).
const ECHO_SAMPLES: u32 = MIC_RATE / 50 * ngfxe_bts::speech::ECHO_DELAY;

/// The microphone's built-in sample, decoded at [`MIC_RATE`].
#[must_use]
pub(crate) fn mic_sample() -> Option<&'static ngfxe_sounds::Form> {
    ngfxe_sounds::MIC_TEST_PHRASE.form(MIC_RATE, 1)
}

/// The stream samples to post on `src` now: from its last clip's end (or now) to [`AHEAD`] past now; `None` when
/// already posted.
#[must_use]
pub(crate) fn window(a: &Audio, src: SourceId, now: u64) -> Option<(u64, u64)> {
    let at = a.sample_of(now);
    let from = a.clips_end(src).map_or(at, |e| e.max(at));
    let to = at + AHEAD;
    (from < to).then_some((from, to))
}

/// Posts `pcm`, at the mixer's rate, on `src` as a clip starting at stream sample `from`; a full queue refuses and
/// counts it.
pub(crate) fn post(a: &mut Audio, src: SourceId, from: u64, pcm: &[i16]) {
    let _ = a.pcm(src, a.tick_of(from), AUDIO_RATE, pcm);
}

/// The station the FM receiver plays, its mixer source ([`crate::outputs::Outputs::fm_source`]) and how loud it plays,
/// Q16 ([`fm_level`]); `None` unless the board has the receiver, the phone is on and the power chip lets the receiver
/// through to an output.
fn fm_station(d: &Devs) -> Option<(usize, SourceId, u32)> {
    let fm = d.tuner.as_ref()?;
    let src = d.outputs.fm_source()?;
    let gain = fm_level(d)?;
    Some((fm.playing()?, src, gain))
}

/// How loud the FM receiver is let through, Q16; `None` while it is not. The ways to an output:
///
/// - through the power chip's amplifiers ([`ngfxe_pmic_uem::Uem::radio_out`]), on a board that describes the way
///   (`d.radio`): as far from its reference as the codes written now are ([`level::radio_q16`]);
/// - the chip's route for the receiver ([`ngfxe_pmic_uem::Uem::fm_route`]): at the volume of the headset's amplifier
///   where one is fitted ([`crate::headset::HeadsetAmp::radio_q16`]), which has the receiver's left and right, and else
///   at the route's own gain ([`ngfxe_pmic_uem::Uem::fm_gain`]).
///
/// All are read from the registers and the amplifier's word, so a restored phone plays on as loud as it was.
fn fm_level(d: &Devs) -> Option<u32> {
    let amp = d.stereo.as_deref().and_then(|s| s.amp.as_ref());
    d.uem
        .radio_out()
        .and_then(|now| level::radio_q16(&d.radio, now))
        .or_else(|| {
            d.uem
                .fm_route()
                .then(|| amp.map_or_else(|| d.uem.fm_gain(), crate::headset::HeadsetAmp::radio_q16))
        })
}

/// Streams the FM station onto the buzzer's source. Its programme is a function of the guest's time alone, as loud as
/// it is let through ([`fm_level`]). A piece the host has not given is quiet and asked for, as is the next
/// once the playing one has [`FM_PREFETCH_S`] left.
fn fm_air(d: &mut Devs, now: u64) {
    let Some((i, src, gain)) = fm_station(d) else {
        return;
    };
    let a = &mut *d.audio;
    let Some((from, to)) = window(a, src, now) else {
        return;
    };
    // the window's pieces and the next, asked for where not given
    let pcm: Vec<(&'static str, Option<Arc<[i16]>>)> = fm_pieces(i, from, to)
        .into_iter()
        .filter_map(|piece| Some((piece.id, d.sounds.pcm(&air::piece_form(piece)?.sha256))))
        .collect();
    let samples: Vec<i16> = (from..to)
        .map(|s| {
            air::programme_at(i, s)
                .and_then(|(piece, at)| {
                    let p = pcm.iter().find(|(id, _)| *id == piece.id)?.1.as_ref()?;
                    p.get(usize::try_from(at).ok()?).copied()
                })
                .map_or(0, |sample| at_gain(sample, gain))
        })
        .collect();
    post(a, src, from, &samples);
    // on a headset's left and right, half their difference beside it
    if let Some(forms) = fm_stereo_forms(d, i, from, to)
        && let Some(s) = d.stereo.as_deref_mut()
    {
        let given: Vec<(&'static str, Option<Arc<[i16]>>)> = forms
            .into_iter()
            .map(|(id, form)| (id, d.sounds.pcm(&form.sha256)))
            .collect();
        let side: Vec<i16> = (from..to)
            .map(|s| {
                air::programme_at(i, s)
                    .and_then(|(piece, at)| {
                        let p = given.iter().find(|(id, _)| *id == piece.id)?.1.as_ref()?;
                        half_apart(p, usize::try_from(at).ok()?)
                    })
                    .map_or(0, |x| at_gain(x, gain))
            })
            .collect();
        if side.iter().any(|&x| x != 0) {
            post(&mut s.side.mixer, src, from, &side);
        }
    }
}

/// The decodings in two channels of the pieces station `i` plays over `from..to`, by the piece's id, and of the next as
/// [`fm_pieces`] names it; `None` unless a headset gets both channels: the station is broadcast so, the phone has not
/// told the receiver to give mono, and the headset's amplifier, or the power chip where the board has none, sends the
/// receiver's left and right out.
fn fm_stereo_forms(d: &Devs, i: usize, from: u64, to: u64) -> Option<Vec<(&'static str, &'static ngfxe_sounds::Form)>> {
    let stereo = d.stereo.as_deref()?;
    let two = match &stereo.amp {
        Some(a) => a.chip().paths().pair,
        None => d.uem.fm_stereo(),
    };
    (two && d.tuner.as_ref()?.in_stereo(i)).then(|| {
        fm_pieces(i, from, to)
            .into_iter()
            .filter_map(|piece| Some((piece.id, air::piece_form_stereo(piece)?)))
            .collect()
    })
}

/// Half of what sample `at` of `pcm`, in two channels with the left first, has more on the left than on the right.
fn half_apart(pcm: &[i16], at: usize) -> Option<i16> {
    let (l, r) = (i32::from(*pcm.get(2 * at)?), i32::from(*pcm.get(2 * at + 1)?));
    Some(((l - r) >> 1) as i16)
}

/// `sample` at `gain`, Q16: 65,536 leaves it as it is, and above that it is held within 16 bits.
fn at_gain(sample: i16, gain: u32) -> i16 {
    let y = (i64::from(sample) * i64::from(gain) + 0x8000) >> 16;
    y.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16
}

/// The known-limitations row of the loudspeaker amplifier's level in the mix (`ngfxe-node-upp::speaker-amp`): a board's
/// level is matched to a measured loudness, not computed from the output stages.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[Fidelity {
    device: "speaker-amp",
    rung: Rung::L1,
    target: Rung::L2,
}];

/// A gain of 1 in Q16: a sound as it comes.
pub(crate) const AS_IT_COMES: u32 = 1 << 16;

/// How much louder the mix plays the sound now, Q16: `amp`'s level while its GenIO line in `pup` is high, else as it
/// comes.
pub(crate) const fn level_q16(amp: Option<crate::board::SpeakerAmp>, pup: &ngfxe_ip_upp::pup::Pup) -> u32 {
    match amp {
        Some(a) if pup.out(a.shutdown_genio as u32) => a.level_q16,
        _ => AS_IT_COMES,
    }
}

/// `clip` played `level_q16` louder (Q16), rounded and held within 16 bits; at [`AS_IT_COMES`] it is not touched.
pub(crate) fn louder(clip: &mut [i16], level_q16: u32) {
    if level_q16 == AS_IT_COMES {
        return;
    }
    for x in clip {
        let y = (i64::from(*x) * i64::from(level_q16) + 0x8000) >> 16;
        *x = y.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16;
    }
}

/// Asks the store for the pieces [`fm_air`] would ask for now, posting nothing.
fn fm_wants(d: &mut Devs, now: u64) {
    let Some((i, src, _)) = fm_station(d) else {
        return;
    };
    let Some((from, to)) = window(&d.audio, src, now) else {
        return;
    };
    for piece in fm_pieces(i, from, to) {
        if let Some(form) = air::piece_form(piece) {
            let _ = d.sounds.pcm(&form.sha256);
        }
    }
    for (_, form) in fm_stereo_forms(d, i, from, to).into_iter().flatten() {
        let _ = d.sounds.pcm(&form.sha256);
    }
}

/// The pieces a station plays over stream samples `from..to`, then the next once the first has [`FM_PREFETCH_S`]
/// left; each once.
fn fm_pieces(i: usize, from: u64, to: u64) -> Vec<&'static ngfxe_sounds::Item> {
    let mut out: Vec<&'static ngfxe_sounds::Item> = Vec::new();
    let mut add = |p: &'static ngfxe_sounds::Item| {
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
        && u64::from(form.samples).saturating_sub(at) < FM_PREFETCH_S * u64::from(air::RATE)
        && let Some((next, _)) = air::programme_at(i, from + u64::from(form.samples) - at)
    {
        add(next);
    }
    out
}

/// Sample `t` at the mixer's 16 kHz of an 8 kHz sound `p` repeated every `period` samples (0: once), linearly
/// interpolated: `p[t / 2]`, or half-way to the next on odd `t`.
fn at_16k(p: &[i16], period: usize, t: u64) -> i16 {
    let at8 = |k: u64| {
        let k = usize::try_from(k).unwrap_or(usize::MAX);
        let k = if period == 0 { k } else { k % period };
        i32::from(p.get(k).copied().unwrap_or(0))
    };
    let k = t / 2;
    if t.is_multiple_of(2) {
        at8(k) as i16
    } else {
        ((at8(k) + at8(k + 1)) / 2) as i16
    }
}

/// The gain the mix plays the codec's sound at now, Q16: how far the code the phone writes for its way out now is from
/// the code it writes there at its defaults (`d.volume`, the board's), in the companion's dB a code
/// ([`ngfxe_pmic_uem::level`]). A sound at its default setting plays as its words come; a way out the board has no
/// default for too.
#[must_use]
pub(crate) fn volume_q16(d: &Devs) -> u32 {
    level::volume_q16(&d.volume, d.uem.sound_out())
}

/// Plays the call's far end with the stand-in on `src` (the `dsp` source) from when the call becomes active, by its
/// number's plan: the item repeated, or the echo test's cue then the microphone's sound 160 ms behind. Silent until the
/// host gives it.
pub(crate) fn far_with_the_stand_in(net: &dyn Network, mic: &Mic, a: &mut Audio, src: SourceId, now: u64) {
    let Some(plan) = net.far_plan() else {
        return;
    };
    let Some((from, to)) = window(a, src, now) else {
        return;
    };
    let active_at = net.call_active_at();
    let base = a.sample_of(active_at);
    let pcm8 = |item: &ngfxe_sounds::Item| match item.form(MIC_RATE, 1).and_then(|f| net.far_content(&f.sha256)) {
        Some(SoundContent::Pcm(p)) => Some(p.clone()),
        _ => None,
    };
    let out: Vec<i16> = match plan {
        Plan::Silent => return,
        Plan::Item { item, pause } => {
            let Some(p) = pcm8(item) else { return };
            let period = p.len() + pause as usize * (MIC_RATE / 50) as usize;
            (from..to).map(|s| at_16k(&p, period, s - base)).collect()
        }
        Plan::Echo => {
            let cue_end = u64::from(ECHO_CUE_FRAMES) * u64::from(AUDIO_RATE) / FRAMES_PER_S;
            let cue = pcm8(ECHO_CUE);
            // the microphone's sound since the call became active, 160 ms behind, at 8 kHz
            let k0 = u32::try_from((from - base) / 2).unwrap_or(u32::MAX);
            let n = usize::try_from((to - from) / 2 + 2).unwrap_or(0);
            let mut heard = alloc::vec![0i16; n];
            if let Some(start) = k0.checked_sub(ECHO_SAMPLES) {
                mic.read_heard(active_at, start, &mut heard);
            }
            (from..to)
                .map(|s| {
                    let t = s - base;
                    if t < cue_end {
                        cue.as_deref().map_or(0, |c| at_16k(c, 0, t))
                    } else if t / 2 < u64::from(ECHO_SAMPLES) {
                        0
                    } else {
                        // `heard` starts at 8 kHz sample k0, an even 16 kHz sample
                        at_16k(&heard, 0, t - 2 * u64::from(k0))
                    }
                })
                .collect()
        }
    };
    post(a, src, from, &out);
}

/// The form the far end is asked for in: frames for the call's codec in LLE mode with the cell on, 8 kHz samples with
/// the stand-in, else none.
fn far_form(d: &Devs) -> Option<FarForm> {
    let codec = d
        .lle
        .as_deref()
        .and_then(|l| l.cell.as_deref())
        .map(|c| c.bts.config().codec);
    match codec {
        Some(c) => Some(FarForm::Frames(c)),
        None if d.dsp.hle().is_some() => Some(FarForm::Pcm),
        None => None,
    }
}

/// Whether the microphone defaults to its built-in sample and holds none.
fn wants_mic_sample(d: &Devs) -> bool {
    d.mic_default && d.mic.samples().is_empty()
}

/// Hands a sound the host has just given to its listener at once (a call item to the network's far end, the
/// microphone's sample to a waiting microphone), so the next step hears it in a restored run as in an unbroken one.
/// The station's pieces are read from the store at each window.
pub(crate) fn given_now(d: &mut Devs, sha256: [u8; 32], content: &SoundContent) {
    let Some(want) = ngfxe_sounds::find(&sha256) else {
        return;
    };
    let item = match want {
        ngfxe_sounds::Want::Pcm { item, .. } | ngfxe_sounds::Want::Frames { item, .. } => item,
    };
    if item.id.starts_with("calls/") {
        d.net.far_give(sha256, content);
    }
    if wants_mic_sample(d)
        && mic_sample().is_some_and(|f| f.sha256 == sha256)
        && let SoundContent::Pcm(p) = content
    {
        d.mic.load_looped(p, MIC_PAUSE);
    }
}

impl UppNode {
    /// Asks the store for the built-in sounds the state calls for now (the station's pieces, the far end once the call
    /// has a number, the microphone's sample), playing or loading nothing. Called after a load, so the host answers
    /// before the first step.
    pub(crate) fn sounds_called_for(&mut self) {
        let f = &mut self.fab;
        let now = f.cx.now;
        let d = &mut f.d;
        fm_wants(d, now);
        // the call's far end
        if let Some(form) = far_form(d) {
            let mut wants = Vec::new();
            d.net.far_wants(form, &mut wants);
            for w in wants {
                let _ = d.sounds.content(&w);
            }
        }
        // the microphone's sample
        if wants_mic_sample(d)
            && let Some(form) = mic_sample()
        {
            let _ = d.sounds.pcm(&form.sha256);
        }
    }

    /// The built-in sounds at the outputs' cadence, after the outputs tick: the FM station, the far end and the
    /// microphone's default.
    pub(crate) fn sounds_tick(&mut self) {
        let f = &mut self.fab;
        let now = f.cx.now;
        let d = &mut f.d;
        fm_air(d, now);
        // the call's far end
        if let Some(form) = far_form(d) {
            let mut wants = Vec::new();
            d.net.far_wants(form, &mut wants);
            for w in wants {
                if let Some(c) = d.sounds.content(&w) {
                    d.net.far_give(w, &c);
                }
            }
            if form == FarForm::Pcm {
                far_with_the_stand_in(&*d.net, &d.mic, &mut d.audio, crate::build::DSP_SOURCE, now);
            }
        }
        // the microphone's default, loaded once given
        if wants_mic_sample(d)
            && let Some(form) = mic_sample()
            && let Some(p) = d.sounds.pcm(&form.sha256)
        {
            d.mic.load_looped(&p, MIC_PAUSE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_at_8k_is_heard_at_16k_over_and_over() {
        let p = [100i16, 200, 300];
        let got: Vec<i16> = (0..12).map(|t| at_16k(&p, 4, t)).collect();
        // 150 at t = 5 is half-way to the quiet, 50 at t = 7 half-way to the next start
        assert_eq!(got, [100, 150, 200, 250, 300, 150, 0, 50, 100, 150, 200, 250]);
        assert_eq!(AHEAD, 320);
        assert_eq!(ECHO_SAMPLES, 1280);
        assert!(mic_sample().is_some());
    }

    /// At 1 every sample is itself, so a phone whose radio has one loudness plays the files bit for bit.
    #[test]
    fn a_gain_of_one_changes_no_sample() {
        for s in [i16::MIN, -20_000, -1, 0, 1, 20_000, i16::MAX] {
            assert_eq!(at_gain(s, 1 << 16), s);
            assert_eq!(at_gain(s, 0), 0);
        }
        assert_eq!(at_gain(20_000, 1 << 15), 10_000);
        assert_eq!(at_gain(-20_000, 1 << 15), -10_000);
        assert_eq!(
            (at_gain(20_000, 2 << 16), at_gain(-20_000, 2 << 16)),
            (i16::MAX, i16::MIN)
        );
    }

    #[test]
    fn half_the_channels_difference() {
        let pcm = [300, 100, -5, 6, i16::MAX, i16::MIN, 9];
        let of = |at| half_apart(&pcm, at);
        assert_eq!(
            [of(0), of(1), of(2), of(3)],
            [Some(100), Some(-6), Some(i16::MAX), None]
        );
    }

    /// The echo's window heard once (no period): half-way values round toward zero, and past its end is quiet.
    #[test]
    fn a_window_heard_once_is_quiet_past_its_end() {
        let heard = [7i16, -9, 300, -301, 5];
        let got: Vec<i16> = (0..12).map(|t| at_16k(&heard, 0, t)).collect();
        assert_eq!(got, [7, -1, -9, 145, 300, 0, -301, -148, 5, 2, 0, 0]);
    }
}
