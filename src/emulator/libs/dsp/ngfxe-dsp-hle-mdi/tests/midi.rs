// SPDX-License-Identifier: MPL-2.0

//! The MIDI player over the DSP's synthesiser, on the layer-1 bench (`support/`), each case ending with the `dsp`
//! section's round trip. A golden move's expectations are the phone's: a stop reports the song's end, the player's own
//! sequence runs, and the synthesiser is the DSP's own, its song a bank made in code (`synth::fixture`), its sound the
//! DSP's slices.
//!
//! A recording mixer says what the synthesiser's slices sound, their pitch by their zero crossings.

mod support;

use ngfxe_dsp_hle_mdi::synth::fixture;
use support::{Bench, FakeBank, HZ, MS};

/// Machine ticks a synthesiser's slice, 10 ms.
const SLICE_TICKS: u64 = HZ / 100;
/// The fixture's song rendered whole: the checksum the DSP's end reports (`E9/14`), pinned from this model, whose every
/// sample is the DSP's on the phones' own songs \[C:run\]; the fixture's song itself never ran on a DSP.
const SONG_SUM: u32 = 26_844;
/// A4 and A5 on the fixture's instrument: its 64-word sine at 22,050 Hz for key 60, in mHz.
const A4_MHZ: u64 = 579_422;
const A5_MHZ: u64 = 1_158_844;

/// The bank made in code (`synth::fixture`): a two-track song — A4 for 0.5 s (its off a note-on of velocity 0 under
/// running status), A5 for 0.25 s (a real note-off), the song over at 0.75 s — on one instrument, a looped sine, its
/// descriptor at DSP word 0x2000 for 16 voices and a mix level of 10. Returns the bank and the descriptor's DSP
/// address.
fn midi_bank() -> (FakeBank, u32) {
    let (bytes, desc) = fixture::bank(16, 10);
    (FakeBank(bytes), desc)
}

/// The synthesiser's blocks on the MIDI source (1), in the order sent: `(tick, rate, samples)`.
fn midi_blocks(b: &Bench) -> Vec<(u64, u32, usize)> {
    b.mixer
        .as_ref()
        .unwrap()
        .events
        .iter()
        .filter_map(|e| match e {
            support::VoiceEv::Pcm {
                src: 1,
                at,
                rate,
                samples,
            } => Some((*at, *rate, samples.len())),
            _ => None,
        })
        .collect()
}

/// The MIDI source's stream from `from` to `to` (16 kHz).
fn midi_stream(b: &Bench, from: u64, to: u64) -> Vec<i32> {
    b.mixer.as_ref().unwrap().stream(1, from, to, 16_000)
}

/// A steady tone's pitch in mHz, by its up-going zero crossings at 16 kHz.
fn pitch_mhz(x: &[i32]) -> u64 {
    let n = x.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count() as u64;
    n * 16_000_000 / x.len() as u64
}

/// `got` within 1% of `want`.
fn near(got: u64, want: u64) -> bool {
    got.abs_diff(want) * 100 <= want
}

/// The loudest sample.
fn peak(x: &[i32]) -> i32 {
    x.iter().map(|v| v.abs()).max().unwrap_or(0)
}

/// The descriptor's handle (its first word), as the MCU writes it for a tune.
fn set_handle(b: &mut Bench, desc: u32, h: u16) {
    let o = 0x120 + (desc as usize - 0x90) * 2;
    b.bank.as_mut().unwrap().0[o..o + 2].copy_from_slice(&h.to_be_bytes());
}

/// The MIDI player's dialogue over the DSP's synthesiser (a golden move), on a bank made in code: the open answered; a
/// descriptor outside the bank refused (status 1), the real one loaded; the play answered, its first slice at the
/// answer and one every 10 ms, each a block of 160 samples at 16 kHz with the mixer one slice later; A4 then A5 at the
/// instrument's pitch; the end (`E9/14 [handle][checksum]`) at the slice after the song's last, nothing rendered after
/// it; played again and stopped half way: the answer, then the end at the next slice, and nothing more rendered; the
/// close.
#[test]
fn dsp_midi() {
    let (bank, desc) = midi_bank();
    let mut b = Bench::fresh(None);
    b.boot();
    b.attach_mixer();
    b.bank = Some(bank);

    let open = [0x00, 0x03, 0x00, 0x10, 0x00, 0x0A];
    b.mcu_send(0xE9, 0x00, 0x41, &open);
    let m = b.mcu_wait(0xE9, 0x01, 10).unwrap();
    assert_eq!(m.len(), 12);
    assert!(m[10] == 0x00 && m[11] == 0x00);
    assert_eq!(b.dsp.midi.poly, 16);

    // a descriptor outside the bank fails (status 1); the real one loads (status 0), the handle echoed
    b.mcu_send(0xE9, 0x04, 0x41, &[0x00, 0x07, 0x00, 0x00, 0x00, 0x10]);
    let m = b.mcu_wait(0xE9, 0x05, 10).unwrap();
    assert_eq!(m.len(), 14);
    assert!(m[10] == 0x01 && m[11] == 0x04 && m[12] == 0x00 && m[13] == 0x07);
    let load = [0x00, 0x01, 0x00, 0x00, (desc >> 8) as u8, desc as u8];
    b.mcu_send(0xE9, 0x04, 0x41, &load);
    let m = b.mcu_wait(0xE9, 0x05, 10).unwrap();
    assert_eq!(m.len(), 14);
    assert!(m[10] == 0x00 && m[11] == 0x04 && m[12] == 0x00 && m[13] == 0x01);
    assert!(b.dsp.midi.loaded && !b.dsp.midi.playing);

    let play = [0x00, 0x01];
    let t_req = b.now;
    b.mcu_send(0xE9, 0x06, 0x41, &play);
    let m = b.mcu_wait(0xE9, 0x07, 10).unwrap();
    assert_eq!(m.len(), 14);
    assert!(m[10] == 0x00 && m[11] == 0x06 && m[13] == 0x01);
    let t0 = t_req + 5 * MS; // the answer's time: the first slice
    assert_eq!(b.dsp.midi.t0, t0);

    // the end, once, at the slice after the last rendered: the descriptor's handle, the DSP's checksum of its output
    let e = b.mcu_wait(0xE9, 0x14, 200).unwrap();
    assert_eq!(e.len(), 16);
    assert!(e[6] == 0x41 && e[10] == 0x00 && e[11] == 0x01);
    let sum = u32::from_be_bytes([e[12], e[13], e[14], e[15]]);
    assert_eq!(sum, b.dsp.midi.synth.checksum());
    assert_eq!(sum, SONG_SUM, "the fixture's song as the DSP renders it");
    let blocks = midi_blocks(&b);
    let n = blocks.len() as u64;
    for (k, &blk) in blocks.iter().enumerate() {
        assert_eq!(blk, (t0 + (k as u64 + 1) * SLICE_TICKS, 16_000, 160), "slice {k}");
    }
    assert!((75..=77).contains(&n), "0.75 s of song: {n} slices");
    assert_eq!(
        b.dsp.midi.end_at,
        t0 + n * SLICE_TICKS,
        "the end at the slice after the last"
    );
    assert_eq!(b.dsp.midi_ends, 1);

    // silent until the first note's slice sounds; A4, then A5, at the instrument's pitch
    assert!(midi_stream(&b, t0, t0 + 2 * SLICE_TICKS).iter().all(|&x| x == 0));
    let a4 = midi_stream(&b, t0 + 100 * MS, t0 + 450 * MS);
    let a5 = midi_stream(&b, t0 + 600 * MS, t0 + 740 * MS);
    assert!(near(pitch_mhz(&a4), A4_MHZ), "A4: {} mHz", pitch_mhz(&a4));
    assert!(near(pitch_mhz(&a5), A5_MHZ), "A5: {} mHz", pitch_mhz(&a5));
    assert!(peak(&a4) > 1_000 && peak(&a5) > 1_000);

    b.run_frames(100);
    assert!(b.mcu_read().is_none(), "one end per song");
    assert_eq!(midi_blocks(&b).len() as u64, n, "nothing rendered after the end");

    // played again, and stopped half way: answered, then its end at the answer's tick (the DSP's next dispatch of the
    // synthesiser, right after its answer: LLE mode), nothing rendered after it
    b.mcu_send(0xE9, 0x04, 0x41, &load);
    assert_eq!(b.mcu_wait(0xE9, 0x05, 10).map(|m| m.len()), Some(14));
    b.mcu_send(0xE9, 0x06, 0x41, &play);
    assert_eq!(b.mcu_wait(0xE9, 0x07, 10).map(|m| m.len()), Some(14));
    b.run_frames(40);
    let t_stop = b.now;
    b.mcu_send(0xE9, 0x08, 0x41, &play);
    let m = b.mcu_wait(0xE9, 0x09, 10).unwrap();
    assert_eq!(m.len(), 14);
    assert!(m[11] == 0x08 && m[13] == 0x01);
    let m = b
        .mcu_wait(0xE9, 0x14, 4)
        .expect("the stopped song's end, after the answer");
    assert!(m.len() == 16 && m[6] == 0x41 && m[10] == 0x00 && m[11] == 0x01);
    assert_eq!(
        u32::from_be_bytes([m[12], m[13], m[14], m[15]]),
        b.dsp.midi.synth.checksum()
    );
    assert_eq!(b.dsp.midi.end_at, t_stop + 5 * MS, "at the answer");
    let last = midi_blocks(&b).last().unwrap().0;
    assert!(last <= t_stop + SLICE_TICKS, "no slice after the stop's");
    b.run_frames(200);
    assert!(b.mcu_read().is_none(), "one end per song");
    assert_eq!(midi_blocks(&b).last().unwrap().0, last);
    assert_eq!(b.dsp.midi_ends, 2);

    // the close carries no handle and is answered with none
    b.mcu_send(0xE9, 0x12, 0x41, &[]);
    let m = b.mcu_wait(0xE9, 0x13, 10).unwrap();
    assert_eq!(m.len(), 12);
    assert!(m[10] == 0x00 && m[11] == 0x12);
    assert_eq!(b.dsp.unhandled, 0);
    b.roundtrip();
}

/// A golden move: the MIDI player's own sequence as the firmware runs it (04.08's states 28 and 32): a playing tune
/// stopped is answered, and its end (`E9/14`, the descriptor's handle and the checksum, to the play request's objects)
/// reported after the answer at its tick; the player closes, and the next tune opens, loads and plays to its own end. A
/// stop with nothing playing is answered alone.
#[test]
fn midi_stop_reports_the_end_and_the_next_tune_plays() {
    let (bank, desc) = midi_bank();
    let mut b = Bench::fresh(None);
    b.boot();
    b.attach_mixer();
    b.bank = Some(bank);
    let open = [0x00, 0x03, 0x00, 0x10, 0x00, 0x0A];

    // the first tune: open, load, play, and a stop 40 frames in, while it sounds
    b.mcu_send(0xE9, 0x00, 0x41, &open);
    assert!(b.mcu_wait(0xE9, 0x01, 10).is_some());
    b.mcu_send(
        0xE9,
        0x04,
        0x41,
        &[0x00, 0x01, 0x00, 0x00, (desc >> 8) as u8, desc as u8],
    );
    assert!(b.mcu_wait(0xE9, 0x05, 10).is_some_and(|m| m[10] == 0x00));
    b.mcu_send(0xE9, 0x06, 0x41, &[0x00, 0x01]);
    assert!(b.mcu_wait(0xE9, 0x07, 10).is_some());
    b.run_frames(40);
    assert!(b.dsp.midi.playing);
    let t_stop = b.now;
    assert!(peak(&midi_stream(&b, t_stop - 50 * MS, t_stop)) > 1_000, "it sounds");
    b.mcu_send(0xE9, 0x08, 0x41, &[0x00, 0x01]);
    assert!(b.mcu_read().is_none(), "answered after the DSP's 5 ms");
    assert_eq!(b.dsp.midi.end_at, t_stop + 5 * MS, "to end at the answer");
    b.run_to(t_stop + 5 * MS);
    let a = b.mcu_read().expect("the answer");
    assert_eq!((a[3], a[9], &a[10..]), (0xE9, 0x09, &[0x00, 0x08, 0x00, 0x01][..]));
    let e = b.mcu_read().expect("the end, after the answer, at its tick");
    assert_eq!(
        (e[3], e[6], e[7], e[8], e[9], &e[10..12]),
        (0xE9, 0x41, 0x01, 0x00, 0x14, &[0x00, 0x01][..]),
        "E9/14 [handle][checksum], to the play request's objects, as at a song's own end"
    );
    assert_eq!(e.len(), 16);
    assert!(!b.dsp.midi.playing);
    assert!(b.mcu_read().is_none());
    assert_eq!((b.dsp.midi_stops, b.dsp.midi_ends), (1, 1));
    b.run_frames(200);
    assert!(b.mcu_read().is_none(), "one end per song");
    assert!(midi_stream(&b, t_stop + 2 * SLICE_TICKS, b.now).iter().all(|&x| x == 0));

    // the player closes; the next tune (its descriptor's handle 2) opens, loads, plays, and ends by itself
    b.mcu_send(0xE9, 0x12, 0x41, &[]);
    assert!(b.mcu_wait(0xE9, 0x13, 10).is_some());
    set_handle(&mut b, desc, 2);
    b.mcu_send(0xE9, 0x00, 0x41, &open);
    assert!(b.mcu_wait(0xE9, 0x01, 10).is_some());
    b.mcu_send(
        0xE9,
        0x04,
        0x41,
        &[0x00, 0x02, 0x00, 0x00, (desc >> 8) as u8, desc as u8],
    );
    assert!(
        b.mcu_wait(0xE9, 0x05, 10)
            .is_some_and(|m| m[10] == 0x00 && m[13] == 0x02)
    );
    b.mcu_send(0xE9, 0x06, 0x41, &[0x00, 0x02]);
    assert!(b.mcu_wait(0xE9, 0x07, 10).is_some());
    let e = b.mcu_wait(0xE9, 0x14, 250).expect("the second tune's own end");
    assert_eq!(&e[10..12], &[0x00, 0x02]);
    assert_eq!(
        u32::from_be_bytes([e[12], e[13], e[14], e[15]]),
        SONG_SUM,
        "the second tune played whole"
    );
    assert_eq!((b.dsp.midi_stops, b.dsp.midi_ends), (1, 2));

    // a stop with nothing playing: the answer alone
    b.mcu_send(0xE9, 0x08, 0x41, &[0x00, 0x02]);
    assert!(b.mcu_wait(0xE9, 0x09, 10).is_some());
    b.run_frames(20);
    assert!(b.mcu_read().is_none(), "no song, no end");
    assert_eq!((b.dsp.midi_stops, b.dsp.midi_ends), (2, 2));
    assert_eq!(b.dsp.unhandled, 0);
    b.roundtrip();
}

/// A golden move: a song stopped (`E9/08`) or closed (`E9/12`) while it sounds, 20 ms before its next note, falls
/// silent and stays silent: no slice is rendered after the stop's, and the last one rendered (its output ring's) plays
/// out. The DSP's own stop (its reset, the power) withdraws the slice sent ahead; the one sounding plays out.
#[test]
fn midi_stop_falls_silent_within_a_slice() {
    let (bank, desc) = midi_bank();
    let mut b = Bench::fresh(None);
    b.boot();
    b.attach_mixer();
    b.bank = Some(bank);
    let open = [0x00, 0x03, 0x00, 0x10, 0x00, 0x0A];
    let load = [0x00, 0x01, 0x00, 0x00, (desc >> 8) as u8, desc as u8];
    for stop in [0x08u8, 0x12, 0x00] {
        b.mcu_send(0xE9, 0x00, 0x41, &open);
        assert!(b.mcu_wait(0xE9, 0x01, 10).is_some());
        b.mcu_send(0xE9, 0x04, 0x41, &load);
        assert!(b.mcu_wait(0xE9, 0x05, 10).is_some_and(|m| m[10] == 0x00));
        let t_req = b.now;
        b.mcu_send(0xE9, 0x06, 0x41, &[0x00, 0x01]);
        assert!(b.mcu_wait(0xE9, 0x07, 10).is_some());
        let t0 = t_req + 5 * MS;
        b.run_to(t0 + 480 * MS);
        let t_stop = b.now;
        assert!(peak(&midi_stream(&b, t_stop - 50 * MS, t_stop)) > 1_000, "A4 sounds");
        if stop == 0x00 {
            b.with(|d, p| d.silence(t_stop, p));
        } else {
            let handle: &[u8] = if stop == 0x08 { &[0x00, 0x01] } else { &[] };
            b.mcu_send(0xE9, stop, 0x41, handle);
        }
        b.run_to(t_stop + 2_000 * MS);
        // the hard stop withdraws the slice sent ahead; the one already sounding plays out, as after a stop
        let quiet_from = if stop == 0x00 {
            t_stop + SLICE_TICKS
        } else {
            t_stop + 2 * SLICE_TICKS
        };
        let s = midi_stream(&b, quiet_from, b.now);
        assert!(
            s.iter().all(|&x| x == 0),
            "{stop:02X}: silent from {} ms",
            (quiet_from - t_stop) / MS
        );
        assert!(midi_blocks(&b).last().unwrap().0 <= t_stop + SLICE_TICKS);
        // the player's own sequence after a stop: its answer, the end, the close
        while b.mcu_read().is_some() {}
        if stop != 0x12 {
            b.mcu_send(0xE9, 0x12, 0x41, &[]);
            assert!(b.mcu_wait(0xE9, 0x13, 10).is_some());
        }
    }
    assert_eq!(b.dsp.unhandled, 0);
    b.roundtrip();
}

/// Pause (`E9/0A`) and resume (`E9/0C`), the DSP's (0x0444C1, 0x0444DF): paused 0.2 s in, the sounding note is released
/// and the song holds — slices still come, silent once the release is over; resumed, the song goes on from where it
/// held: A5 at 0.3 s after the resume, the end 0.55 s after it.
#[test]
fn midi_pause_holds_the_song() {
    let (bank, desc) = midi_bank();
    let mut b = Bench::fresh(None);
    b.boot();
    b.attach_mixer();
    b.bank = Some(bank);
    b.mcu_send(0xE9, 0x00, 0x41, &[0x00, 0x03, 0x00, 0x10, 0x00, 0x0A]);
    assert!(b.mcu_wait(0xE9, 0x01, 10).is_some());
    b.mcu_send(
        0xE9,
        0x04,
        0x41,
        &[0x00, 0x01, 0x00, 0x00, (desc >> 8) as u8, desc as u8],
    );
    assert!(b.mcu_wait(0xE9, 0x05, 10).is_some_and(|m| m[10] == 0x00));
    let t_req = b.now;
    b.mcu_send(0xE9, 0x06, 0x41, &[0x00, 0x01]);
    assert!(b.mcu_wait(0xE9, 0x07, 10).is_some());
    let t0 = t_req + 5 * MS;

    b.run_to(t0 + 200 * MS);
    let t_pause = b.now;
    b.mcu_send(0xE9, 0x0A, 0x41, &[0x00, 0x01]);
    let a = b.mcu_wait(0xE9, 0x0B, 10).expect("the pause answered");
    assert_eq!(&a[10..], &[0x00, 0x0A, 0x00, 0x01]);
    b.run_to(t_pause + 1_000 * MS);
    assert!(b.dsp.midi.playing, "paused, not ended");
    assert!(b.mcu_read().is_none());
    assert!(
        midi_blocks(&b).last().unwrap().0 > t_pause + 900 * MS,
        "the slices go on"
    );
    let held = midi_stream(&b, t_pause + 100 * MS, t_pause + 1_000 * MS);
    assert!(held.iter().all(|&x| x == 0), "released, then silent");

    let t_resume = b.now;
    b.mcu_send(0xE9, 0x0C, 0x41, &[0x00, 0x01]);
    let a = b.mcu_wait(0xE9, 0x0D, 10).expect("the resume answered");
    assert_eq!(&a[10..], &[0x00, 0x0C, 0x00, 0x01]);
    let e = b.mcu_wait(0xE9, 0x14, 200).expect("the end");
    assert_eq!(&e[10..12], &[0x00, 0x01]);
    let end = b.dsp.midi.end_at;
    let rest = 550 * MS;
    assert!(
        end >= t_resume + rest && end <= t_resume + rest + 3 * SLICE_TICKS,
        "the song's 0.55 s left, from the resume: {} ms",
        (end - t_resume) / MS
    );
    let a5 = midi_stream(&b, t_resume + 400 * MS, t_resume + 540 * MS);
    assert!(
        near(pitch_mhz(&a5), A5_MHZ),
        "A5 after the resume: {} mHz",
        pitch_mhz(&a5)
    );
    assert_eq!(b.dsp.unhandled, 0);
    b.roundtrip();
}

/// The MIDI song saved while the first note sounds and restored into a fresh bench: the twin renders the same slices
/// and reports the end at the same tick with the same checksum, as the original goes on to.
#[test]
fn dsp_midi_state() {
    let (bank, desc) = midi_bank();
    let mut b = Bench::fresh(None);
    b.boot();
    b.attach_mixer();
    b.bank = Some(bank.clone());
    b.mcu_send(0xE9, 0x00, 0x41, &[0x00, 0x03, 0x00, 0x10, 0x00, 0x0A]);
    assert_eq!(b.mcu_wait(0xE9, 0x01, 10).map(|m| m.len()), Some(12));
    let load = [0x00, 0x01, 0x00, 0x00, (desc >> 8) as u8, desc as u8];
    b.mcu_send(0xE9, 0x04, 0x41, &load);
    assert_eq!(b.mcu_wait(0xE9, 0x05, 10).map(|m| m.len()), Some(14));
    b.mcu_send(0xE9, 0x06, 0x41, &[0x00, 0x01]);
    assert_eq!(b.mcu_wait(0xE9, 0x07, 10).map(|m| m.len()), Some(14));
    b.run_frames(60); // ~0.28 s: A4
    assert!(peak(&midi_stream(&b, b.now - 50 * MS, b.now)) > 1_000);

    // the synthesiser alone, into a twin opened otherwise
    let mut twin = ngfxe_dsp_hle_mdi::midi::Midi::open(0, 4, 4, HZ);
    let bytes = ngfxe_emu_state::save("dsp midi", &mut b.dsp.midi).unwrap();
    ngfxe_emu_state::load("dsp midi", &mut twin, &bytes).unwrap();
    assert_eq!(twin, b.dsp.midi, "every byte of the synthesiser's state");
    assert_eq!(ngfxe_emu_state::save("dsp midi", &mut twin).unwrap(), bytes);

    let sd = b.save();
    let (ram, win, now, ss) = (b.ram.clone(), b.win.clone(), b.now, b.ss);
    let events_before = b.mixer.as_ref().unwrap().events.len();
    let e = b.mcu_wait(0xE9, 0x14, 120).unwrap();
    let t_end = b.now;
    let (end_at, ends) = (b.dsp.midi.end_at, b.dsp.midi_ends);
    let after: Vec<_> = b.mixer.as_ref().unwrap().events[events_before..].to_vec();
    assert_eq!(u32::from_be_bytes([e[12], e[13], e[14], e[15]]), SONG_SUM);

    let mut c = Bench::fresh(None);
    c.attach_mixer();
    c.bank = Some(bank);
    ngfxe_emu_state::load("dsp", &mut *c.dsp, &sd).unwrap();
    c.ram = ram;
    c.win = win;
    c.now = now;
    c.ss = ss;
    let ce = c.mcu_wait(0xE9, 0x14, 120).unwrap();
    assert_eq!(ce, e, "the same end, the same checksum");
    assert_eq!(c.now, t_end);
    assert_eq!((c.dsp.midi.end_at, c.dsp.midi_ends), (end_at, ends));
    assert_eq!(
        c.mixer.as_ref().unwrap().events,
        after,
        "the twin's slices are the original's"
    );
    c.roundtrip();
}
