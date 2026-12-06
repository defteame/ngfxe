// SPDX-License-Identifier: MPL-2.0

//! The DSP's MIDI synthesiser (`ngfxe_dsp_hle_mdi::midi`) driving the mixer through the node's voice port
//! ([`Voices`]): a stop ends the song at the next slice.
//!
//! The song is the synthesiser's test bank (`synth::fixture`): A4 for 0.5 s, then A5 for 0.25 s, on a looped sine. It
//! is serviced every TDMA frame, as by the HLE's tick, and each slice reaches the mixer 10 ms after its time (the
//! DSP's output ring). A stop arrives between two frames, as the MCU's request does.

use ngfxe_dsp::ports::McuPeek;
use ngfxe_dsp_hle_mdi::midi::{Event, Midi};
use ngfxe_dsp_hle_mdi::synth::fixture;
use ngfxe_node_upp::ports::Voices;
use ngfxe_part_audio::{AUDIO_RATE, Audio, SourceId};

/// The machine clock.
const HZ: u64 = 26_000_000;
/// A TDMA frame, in ticks.
const TPF: u64 = 120_000;
/// A millisecond, in ticks.
const MS: u64 = 26_000;
/// The song's start.
const T0: u64 = 10 * TPF;

/// The bank the DSP shares with the MCU: MCU `0x000C0000..0x000CFFFF`.
struct Bank(Vec<u8>);

impl McuPeek for Bank {
    fn peek(&self, a: u32, out: &mut [u8]) -> bool {
        if a < 0x000C_0000 || u64::from(a) + out.len() as u64 > 0x000D_0000 {
            return false;
        }
        let o = (a - 0x000C_0000) as usize;
        out.copy_from_slice(&self.0[o..o + out.len()]);
        true
    }
}

/// A run's result: the stream from tick 0, the mixer and the song's end (its tick and `[handle][checksum]`).
struct Run {
    pcm: Vec<i16>,
    audio: Audio,
    end: Option<(u64, [u8; 6])>,
}

/// Plays the song from [`T0`] frame by frame to `end`, stopped at `stop` if given.
fn play(stop: Option<u64>, end: u64) -> Run {
    let (bytes, desc) = fixture::bank(16, 10);
    let bank = Bank(bytes);
    let mut audio = Audio::new(HZ as u32).unwrap();
    let src = audio.source("dsp-midi").unwrap().0;
    let mut m = Midi::open(3, 16, 10, HZ);
    assert!(m.load(Some(&bank), desc));
    assert!(m.play(Some(&bank), T0));
    let mut pcm = Vec::new();
    let mut ended = None;
    // no DSP image or layout: the default audio server
    let mut server = ngfxe_dsp_hle_mdi::audio::AudioServer::default();
    let mut service = |m: &mut Midi, audio: &mut Audio, now: u64| {
        m.service(
            Some(&bank),
            Some(&mut Voices(audio)),
            src,
            now,
            &mut |e| {
                if let Event::Ended(t, p) = e {
                    ended = Some((t, p));
                }
            },
            &mut server,
            false,
        );
    };
    let mut now = T0;
    let mut stop = stop;
    while now < end {
        let next = now + TPF;
        // the HLE's tick takes the slices due by the stop before the MCU's records; the answer follows 5 ms later
        if let Some(s) = stop
            && s < next
        {
            service(&mut m, &mut audio, s);
            m.stop(s + 5 * MS);
            stop = None;
        }
        now = next;
        service(&mut m, &mut audio, now);
        audio.render(now, |p| pcm.extend_from_slice(p));
    }
    audio.render(end, |p| pcm.extend_from_slice(p));
    Run { pcm, audio, end: ended }
}

/// The stream's sample at tick `t`.
fn at(t: u64) -> usize {
    usize::try_from(t * u64::from(AUDIO_RATE) / HZ).unwrap()
}

fn peak(x: &[i16]) -> i32 {
    x.iter().map(|&v| i32::from(v).abs()).max().unwrap_or(0)
}

/// Stopped 21 ms before A5: A4 sounds up to the stop, then silence from 20 ms after it; the end is reported at the
/// stop's answer.
#[test]
fn a_stop_is_silent_after_the_last_slice() {
    let stop = T0 + 479 * MS;
    let r = play(Some(stop), stop + 2_000 * MS);
    assert!(peak(&r.pcm[at(T0 + 100 * MS)..at(stop)]) > 1_000, "A4 up to the stop");
    let quiet = &r.pcm[at(stop + 20 * MS) + 1..];
    assert!(quiet.len() > 31_000);
    assert_eq!(peak(quiet), 0, "silent after the stop's slice");
    let (t, p) = r.end.expect("the end");
    assert_eq!(t, stop + 5 * MS, "at the answer");
    assert_eq!(&p[..2], &[0x00, 0x01]);
    let c = r.audio.source_counters(SourceId(0)).unwrap();
    assert_eq!((c.n_tones, c.n_offs, c.n_late, c.n_dropped, c.clips), (0, 0, 0, 0, 0));
    assert_eq!(c.n_clips, 48, "the slices up to the stop's, 0.48 s");
}

/// Stopped 10 ms before A5's end: A5 sounds up to the stop and not past the slice after it.
#[test]
fn a_stop_while_a_note_sounds_ends_it() {
    let stop = T0 + 740 * MS;
    let r = play(Some(stop), stop + 500 * MS);
    assert!(peak(&r.pcm[at(T0 + 600 * MS)..at(stop)]) > 1_000, "A5 up to the stop");
    assert_eq!(
        peak(&r.pcm[at(stop + 20 * MS) + 1..]),
        0,
        "silent after the stop's slice"
    );
}

/// Unstopped, the song ends at 0.75 s: the next slice reports the end with the checksum of what was rendered (the
/// device test's), no slice is late, and silence follows.
#[test]
fn the_songs_own_end() {
    let r = play(None, T0 + 2_000 * MS);
    assert!(peak(&r.pcm[at(T0 + 600 * MS)..at(T0 + 749 * MS)]) > 1_000, "A5");
    let (t, p) = r.end.expect("the end");
    assert_eq!(t, T0 + 770 * MS, "slice 77");
    assert_eq!(p, [0x00, 0x01, 0x00, 0x00, 0x68, 0xDC]);
    assert_eq!(peak(&r.pcm[at(t + 10 * MS) + 1..]), 0, "then silence");
    let c = r.audio.source_counters(SourceId(0)).unwrap();
    assert_eq!((c.n_clips, c.n_late, c.n_dropped, c.clips), (77, 0, 0, 0));
}
