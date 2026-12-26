// SPDX-License-Identifier: MPL-2.0

//! The UIF's codec interface in LLE mode (`ngfxe_ip_upp::uif::codec`): its frames, the MCU's start and the companion's
//! power, the DSP's words, the frame sync, the microphone's path and what the mixer hears.

mod support;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::AccessKind;
use ngfxe_ip_upp::fixture::wiring::DSP;
use ngfxe_ip_upp::uif::codec::{
    self, BATCH, CLIP, CRCR, CRDB, CSER, CSTR, CTDB, FRAME_HZ, FRAME_WORDS, RUN_BITS, UifCodec,
};
use support::bench;

/// The UPP's 26 MHz machine tick.
const MACHINE_HZ: u64 = 26_000_000;

/// A dither's amplitude (synthetic): the filters null any amplitude alternating word by word.
const DITHER: i16 = 6_000;

fn codec() -> UifCodec {
    UifCodec::new(MACHINE_HZ)
}

/// `sin x` by its Taylor series past a reduction to [-π, π]: plain arithmetic, the same on every platform (the
/// workspace's lints bar `f64::sin`, `clippy.toml`).
fn sin(x: f64) -> f64 {
    let tau = 2.0 * core::f64::consts::PI;
    let x = x - tau * (x / tau).round();
    let (x2, mut term, mut sum) = (x * x, x, x);
    for n in 1..=14u32 {
        term *= -x2 / f64::from((2 * n) * (2 * n + 1));
        sum += term;
    }
    sum
}

/// `f`'s access at `off` at machine tick `now`, by the MCU or the DSP.
fn access(f: &mut Bench, dsp: bool, now: u64, off: u32, kind: AccessKind) -> ngfxe_emu_core::Access {
    f.cx.now = now;
    if dsp {
        f.as_dsp(DSP);
    } else {
        f.as_mcu();
    }
    f.access(off, 2, kind)
}

fn wr(c: &mut UifCodec, f: &mut Bench, dsp: bool, now: u64, off: u32, v: u16) {
    let a = access(f, dsp, now, off, AccessKind::Write);
    c.write(&a, u32::from(v), DSP);
}

fn rd(c: &mut UifCodec, f: &mut Bench, dsp: bool, now: u64, off: u32) -> u16 {
    let a = access(f, dsp, now, off, AccessKind::Read);
    c.read(&a, DSP) as u16
}

/// A started, powered interface at machine tick `at`.
fn running(f: &mut Bench, at: u64) -> UifCodec {
    let mut c = codec();
    wr(&mut c, f, false, at, CRCR, 0x3C00);
    c.set_powered(at, true);
    c
}

#[test]
fn a_frame_is_one_audio_sample_at_8_khz_and_the_registers_are_five() {
    let c = codec();
    // 26 MHz / 8 kHz: 3,250 steps a frame; five words each way (the DSP's v4, RPT #4 on both ports)
    assert_eq!((c.frame_ticks, FRAME_HZ, FRAME_WORDS), (3_250, 8_000, 5));
    assert_eq!(UifCodec::new(13_000_000).frame_ticks, 1_625);
    assert_eq!((BATCH, CLIP), (16, 32));
    assert_eq!((CTDB, CRDB, CRCR, CSER, CSTR), (0x36, 0x38, 0x3A, 0x3C, 0x3E));
    for (off, owned) in [
        (0x34, false),
        (0x36, true),
        (0x38, true),
        (0x3E, true),
        (0x3F, true),
        (0x40, false),
    ] {
        assert_eq!(codec::owns(off), owned, "{off:#x}");
    }
}

#[test]
fn the_interface_runs_while_the_mcu_has_started_it_and_the_companion_is_powered() {
    let mut f = bench("uif.codec");
    let mut c = codec();
    assert_eq!(c.due(), u64::MAX);
    // ESIM's reset word (bits 0 and 9) is none of the run bits; the firmware's 0x3C00 is
    assert_eq!(0x0201 & RUN_BITS, 0);
    wr(&mut c, &mut f, false, 1_000, CRCR, 0x0201);
    c.set_powered(1_000, true);
    assert!(!c.on && c.due() == u64::MAX, "powered, not started");
    // the MCU's start while powered: frames from the write's tick
    wr(&mut c, &mut f, false, 2_000, CRCR, 0x3C00);
    assert!(c.on);
    assert_eq!((c.start, c.due(), c.n_starts), (2_000, 5_250, 1));
    assert_eq!(
        rd(&mut c, &mut f, false, 2_100, CRCR),
        0x3C00,
        "the MCU reads its latch back"
    );
    // the companion's codec powered down: stopped, no due
    c.set_powered(4_000, false);
    assert!(!c.on && c.due() == u64::MAX);
    assert_eq!(c.n_stops, 1);
    // powered again: frames from that tick
    c.set_powered(9_000, true);
    assert_eq!((c.start, c.frames, c.due(), c.n_starts), (9_000, 0, 12_250, 2));
    // the run bits cleared: stopped
    wr(&mut c, &mut f, false, 10_000, CRCR, 0);
    assert!(!c.on);
    assert_eq!(c.n_stops, 2);
    // the other latches latch and do nothing
    wr(&mut c, &mut f, false, 10_100, CSER, 0x1234);
    wr(&mut c, &mut f, false, 10_200, CSTR, 0x5678);
    assert_eq!(
        (rd(&mut c, &mut f, false, 0, CSER), rd(&mut c, &mut f, false, 0, CSTR)),
        (0x1234, 0x5678)
    );
    assert!(!c.on);
}

/// `UIFCSTR` bit 2, the frame sync: high for half a frame from one word slot (650 ticks) after each frame's end, low
/// otherwise, for either reader, with the latch's other bits kept; a stopped interface reads its latch. The handler's
/// wait for the rise and its `UIFCRCR` ← `0x7C00` (3220 06.22 `0x01D373`–`0x01D385`) leave the interface running.
#[test]
fn uifcstr_bit_2_is_the_frame_sync_from_the_interfaces_start() {
    use codec::SYNC;
    let mut f = bench("uif.codec");
    let mut c = codec();
    // stopped: the latch, no sync
    wr(&mut c, &mut f, false, 100, CSTR, 0x0010);
    assert_eq!(rd(&mut c, &mut f, true, 200, CSTR), 0x0010);
    assert!(!c.sync(200));
    // started at 1,000: 3,250 ticks a frame, the sync high for 1,625 of each from 650 after the frame's start
    wr(&mut c, &mut f, false, 1_000, CRCR, 0x3C00);
    c.set_powered(1_000, true);
    assert!(c.on);
    assert_eq!(c.sync_rise(), 650, "one word slot of the frame's five");
    for (now, high) in [
        (1_000, false),
        (1_649, false),
        (1_650, true),
        (3_274, true),
        (3_275, false),
        (4_899, false),
        (4_900, true),
        (6_524, true),
        (6_525, false),
        (1_000 + 100 * 3_250 + 649, false),
        (1_000 + 100 * 3_250 + 650, true),
        (1_000 + 100 * 3_250 + 650 + 1_625, false),
    ] {
        let want = 0x0010 | if high { SYNC } else { 0 };
        assert_eq!(c.sync(now), high, "at {now}");
        assert_eq!(rd(&mut c, &mut f, true, now, CSTR), want, "the DSP at {now}");
        assert_eq!(rd(&mut c, &mut f, false, now, CSTR), want, "the MCU at {now}");
    }
    // the handler's wait as the DSP's code makes it, its first read 385 ticks after the frame's end at 4,250 (the
    // boot's, waking from deep sleep): the first loop passes at once, the second waits for the rise one word slot
    // after the frame's end
    let mut t = 4_250 + 385;
    while rd(&mut c, &mut f, true, t, CSTR) & SYNC != 0 {
        t += 7;
    }
    assert_eq!(t, 4_635, "the first loop passes at once");
    while rd(&mut c, &mut f, true, t, CSTR) & SYNC == 0 {
        t += 7;
    }
    assert!((4_900..4_907).contains(&t), "the rise at {t}");
    // the DSP's write after it keeps the interface running; the reads changed no frame and no count
    let (frames, starts, due) = (c.frames, c.n_starts, c.due());
    wr(&mut c, &mut f, true, t, CRCR, 0x7C00);
    assert!(c.on && c.enabled);
    assert_eq!((c.frames, c.n_starts, c.due()), (frames, starts, due));
    assert_eq!(rd(&mut c, &mut f, false, t, CRCR), 0x7C00);
    // stopped again: the latch
    c.set_powered(9_000, false);
    assert_eq!(rd(&mut c, &mut f, true, 9_100, CSTR), 0x0010);
}

/// The handler's two bounds. Read from any tick of a frame up to the rise, its masked wait ends at the rise, one word
/// slot after the frame's end; with the handler's 9 ticks after it, that is under one MFI receive block (16 samples of
/// 24 system clocks, 768 machine ticks). Its first read, 113–438 ticks after the frame's end \[C:run\], finds the sync
/// low.
#[test]
fn the_handlers_wait_ends_one_word_slot_after_the_frames_end() {
    let mut f = bench("uif.codec");
    let c = running(&mut f, 1_000);
    let block = ngfxe_ip_upp::mfi::BLOCK_SAMPLES as u64 * ngfxe_ip_upp::mfi::SAMPLE_SYS_CLOCKS * 2;
    assert_eq!(block, 768);
    assert!(
        c.sync_rise() + 9 < block,
        "the masked wait and the handler's 9 ticks after the rise"
    );
    for frame in [1u64, 2, 77, 10_000] {
        let end = 1_000 + frame * 3_250;
        for first in end..end + c.sync_rise() {
            assert!(!c.sync(first), "frame {frame}: low at {first}");
            assert_eq!(c.sync_steady(first), end + c.sync_rise(), "frame {frame}: from {first}");
        }
        assert!(c.sync(end + c.sync_rise()), "frame {frame}: high at the rise");
        assert!(!c.sync(end + 438), "frame {frame}: the latest first read measured");
    }
}

/// [`UifCodec::sync_steady`] is the first tick after `now` at which [`UifCodec::sync`] changes, as asking tick by tick
/// finds it: before the start, inside either half of a frame and at its edges. Stopped, it is `u64::MAX`, whatever the
/// latch.
#[test]
fn the_frame_sync_holds_until_its_next_edge() {
    let mut f = bench("uif.codec");
    let mut c = codec();
    assert_eq!(c.sync_steady(0), u64::MAX, "stopped");
    wr(&mut c, &mut f, false, 100, CSTR, 0x0010);
    assert_eq!(c.sync_steady(200), u64::MAX, "stopped, a latch written");
    c = running(&mut f, 1_000);
    for now in (0..12_000).chain([1_000 + 77 * 3_250 - 1, 1_000 + 77 * 3_250, 1_000 + 77 * 3_250 + 1_624]) {
        let e = c.sync_steady(now);
        assert!(e > now, "at {now}: after it");
        let s = c.sync(now);
        let mut t = now + 1;
        while c.sync(t) == s {
            t += 1;
        }
        assert_eq!(e, t, "from {now}: the first tick the sync answers otherwise");
    }
    c.set_powered(20_000, false);
    assert_eq!(c.sync_steady(20_000), u64::MAX, "stopped again");
}

/// Either path runs the interface. The sound's path cleared while the microphone's stays powered (a prompt's end, as
/// after a voice tag's listen tone: RH-20 04.08 `AudioCtrlR` `0x3DCF` → `0x2DCF`) starts a sound given to the
/// microphone again from the next frame; clearing both does not. An interface start starts it too.
#[test]
fn the_microphone_starts_again_when_the_phones_own_sound_ends() {
    let mut f = bench("uif.codec");
    let mut c = codec();
    wr(&mut c, &mut f, false, 0, CRCR, 0x3C00);
    c.set_paths(0, true, true);
    assert!(c.on && c.powered && c.earpiece && c.mic_path);
    for _ in 0..10 {
        let _ = c.end_frame(0);
    }
    assert_eq!((c.frames, c.mic_sample()), (10, 10), "from the start");
    // the prompt's end, the microphone still powered: the sound starts again
    c.set_paths(33_000, false, true);
    assert!(c.on, "the microphone's path alone runs it");
    assert_eq!((c.mic_from, c.mic_sample(), c.n_mic_starts), (10, 0, 1));
    let _ = c.end_frame(0);
    assert_eq!(c.mic_sample(), 1);
    // a key's click: the sound's path again, then off: again
    c.set_paths(40_000, true, true);
    assert_eq!(c.mic_sample(), 1, "the sound's path set: nothing moves");
    let _ = c.end_frame(0);
    c.set_paths(45_000, false, true);
    assert_eq!((c.mic_sample(), c.n_mic_starts), (0, 2));
    // both cleared: stopped, no start of the microphone's sound
    c.set_paths(50_000, false, false);
    assert!(!c.on);
    assert_eq!(c.n_mic_starts, 2);
    // powered again: the interface starts, the microphone's sound from its start
    c.set_paths(60_000, false, true);
    assert!(c.on);
    assert_eq!((c.frames, c.mic_from, c.mic_sample()), (0, 0, 0));
    // powered with no path named: frames counted from the start, no second start
    let mut d = running(&mut f, 0);
    let _ = d.end_frame(0);
    assert_eq!((d.mic_sample(), d.n_mic_starts), (1, 0));
}

/// An interface that runs whatever the companion powers (TIKU's) goes on with both paths off, and the microphone's
/// sound starts as on the others: where its path comes on, and again where the phone's own sound ends.
#[test]
fn the_microphone_starts_the_same_where_the_paths_do_not_run_the_interface() {
    let mut f = bench("uif.codec");
    let mut c = codec();
    wr(&mut c, &mut f, false, 0, CRCR, 0x3C00);
    c.set_paths_beside(0, false, false);
    assert!(c.on && c.powered && !c.earpiece && !c.mic_path);
    for _ in 0..10 {
        let _ = c.end_frame(0);
    }
    // a voice tag's prompt: the microphone's path, the listen tone's, the tone's off again
    c.set_paths_beside(40_000, false, true);
    assert_eq!((c.mic_sample(), c.n_mic_starts), (0, 1));
    let _ = c.end_frame(0);
    c.set_paths_beside(45_000, true, true);
    assert_eq!((c.mic_sample(), c.n_mic_starts), (1, 1), "the tone starts nothing");
    let _ = c.end_frame(0);
    c.set_paths_beside(50_000, false, true);
    assert_eq!((c.mic_sample(), c.n_mic_starts), (0, 2), "after the tone");
    let _ = c.end_frame(0);
    c.set_paths_beside(55_000, false, false);
    assert_eq!((c.on, c.frames, c.n_starts, c.n_mic_starts), (true, 13, 1, 2));
}

/// On the later DSP generation (the 3220's 06.22) a call's answer powers the microphone's path while the ring's
/// interface runs on: the sound starts there, not at the ring's start. A restart while the path stays on does not start
/// it again; the path off and on again does.
#[test]
fn the_microphone_starts_when_its_path_comes_on_and_runs_on_through_a_restart() {
    let mut f = bench("uif.codec");
    let mut c = codec();
    wr(&mut c, &mut f, false, 0, CRCR, 0x3C00);
    // the ring: the sound's path alone
    c.set_paths(0, true, false);
    assert!(c.on && !c.mic_path);
    for _ in 0..10 {
        let _ = c.end_frame(0);
    }
    // the answer: the microphone's path comes on while the interface runs
    c.set_paths(40_000, true, true);
    assert_eq!(
        (c.frames, c.mic_sample(), c.n_mic_starts),
        (10, 0, 1),
        "from the path's coming on"
    );
    for _ in 0..5 {
        let _ = c.end_frame(0);
    }
    assert_eq!(c.mic_sample(), 5);
    // the interface stopped and started again (`UIFCRCR` cleared and set), the path on throughout: the sound runs on
    wr(&mut c, &mut f, false, 60_000, CRCR, 0);
    assert!(!c.on);
    wr(&mut c, &mut f, false, 70_000, CRCR, 0x3C00);
    assert!(c.on);
    assert_eq!(
        (c.frames, c.mic_sample(), c.n_mic_starts),
        (0, 5, 1),
        "a restart does not start it again"
    );
    let _ = c.end_frame(0);
    assert_eq!(c.mic_sample(), 6);
    // both paths off, then the microphone's on: the interface's start, the sound from its beginning (no start again)
    c.set_paths(80_000, false, false);
    assert!(!c.on);
    c.set_paths(90_000, false, true);
    assert!(c.on);
    assert_eq!((c.frames, c.mic_sample(), c.n_mic_starts), (0, 0, 1));
}

#[test]
fn the_dsp_reads_five_microphone_words_and_writes_five_earpiece_words_a_frame() {
    let mut f = bench("uif.codec");
    let mut c = running(&mut f, 0);
    // the first frame's end: the microphone's sample of the next frame, five times
    assert_eq!(c.end_frame(1_234), None, "a clip only when one is full");
    assert_eq!((c.frames, c.due(), c.mic_sample()), (1, 6_500, 1));
    let words: Vec<u16> = (0..5).map(|_| rd(&mut c, &mut f, true, 3_300, CTDB)).collect();
    assert_eq!(words, [1_234; 5]);
    // a sixth: 0, counted
    assert_eq!(rd(&mut c, &mut f, true, 3_300, CTDB), 0);
    assert_eq!((c.n_read, c.n_underrun), (6, 1));
    // the MCU reads the latch and takes nothing
    assert_eq!(rd(&mut c, &mut f, false, 3_300, CTDB), 1_234);
    assert_eq!(c.n_read, 6);
    // five earpiece words; a sixth is dropped
    for k in 0..6u16 {
        wr(&mut c, &mut f, true, 3_400, CRDB, 100 + k);
    }
    assert_eq!((c.tx_n, c.n_written, c.n_overrun), (5, 6, 1));
    assert_eq!(c.tx, [100, 101, 102, 103, 104]);
    // the MCU's CRDB write latches and joins no frame
    wr(&mut c, &mut f, false, 3_450, CRDB, 7);
    assert_eq!(c.tx_n, 5);
    let _ = c.end_frame(0);
    assert_eq!((c.n_played, c.n_short, c.tx_n, c.rx_n), (1, 0, 0, 0));
    // a short frame is counted and filled with zeros
    wr(&mut c, &mut f, true, 6_600, CRDB, 5);
    let _ = c.end_frame(0);
    assert_eq!((c.n_played, c.n_short), (2, 1));
}

/// Feeds `frames` frames of the words `word(n)` (n counting words from the first frame) and returns the clips.
fn feed(c: &mut UifCodec, f: &mut Bench, frames: usize, word: impl Fn(usize) -> i16) -> Vec<[i16; CLIP]> {
    let mut clips = Vec::new();
    for k in 0..frames {
        for j in 0..FRAME_WORDS {
            wr(c, f, true, 0, CRDB, word(k * FRAME_WORDS + j) as u16);
        }
        if let Some(clip) = c.end_frame(0) {
            clips.push(clip);
        }
    }
    clips
}

#[test]
fn the_mixers_clip_nulls_the_dither_and_keeps_the_tone() {
    let mut f = bench("uif.codec");
    // a level with a dither of the DSP's shape on it (v4's `ADD` and `MOV ‖ NEG` loop): a sign alternating word by
    // word, a synthetic amplitude
    let mut c = running(&mut f, 0);
    let clips = feed(&mut c, &mut f, 2 * BATCH, |n| {
        1_000 + if n % 2 == 0 { -DITHER } else { DITHER }
    });
    assert_eq!(clips.len(), 2, "a clip every 16 frames");
    // past the first frame's history (0 before the first word) the dither is gone and the level unity
    let all: Vec<i16> = clips.iter().flatten().copied().collect();
    assert!(all[3..].iter().all(|&s| s == 1_000), "{:?}", &all[..8]);
    // a tone at 988 Hz on the words at 40 kHz: the clip at 16 kHz holds it, 0.3 dB down
    let mut c = running(&mut f, 0);
    let amp = 10_000.0f64;
    let clips = feed(&mut c, &mut f, 8 * BATCH, |n| {
        (amp * sin(2.0 * core::f64::consts::PI * 988.0 * n as f64 / 40_000.0)).round() as i16
    });
    let x: Vec<f64> = clips.iter().flatten().skip(CLIP).map(|&s| f64::from(s)).collect();
    let rms = (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt();
    let gain = rms * core::f64::consts::SQRT_2 / amp;
    assert!((0.95..0.99).contains(&gain), "{gain}");
    assert_eq!(c.n_clips, 8);
}

#[test]
fn silence_makes_no_clip_and_a_heard_frame_makes_one() {
    let mut f = bench("uif.codec");
    let mut c = running(&mut f, 0);
    // the DSP writes nothing (asleep, the source masked): no clip
    for _ in 0..3 * BATCH {
        assert_eq!(c.end_frame(0), None);
    }
    assert_eq!((c.n_frames, c.n_played, c.n_clips), (3 * BATCH as u64, 0, 0));
    // one frame heard among fifteen silent ones: a clip, zeros around it
    let mut got = None;
    for k in 0..BATCH {
        if k == 5 {
            for _ in 0..FRAME_WORDS {
                wr(&mut c, &mut f, true, 0, CRDB, 2_000);
            }
        }
        got = got.or(c.end_frame(0));
    }
    let clip = got.expect("a clip");
    // the heard frame and the silent one after it through the two filters, zeros around them: (2000) / 10, (2 × 3 ×
    // 2000 + 2000) / 12, then (2000 + 2 × 4 × 2000) / 10 and (2000 + 2 × 2 × 2000) / 12 (integer division)
    assert_eq!(&clip[8..18], &[0, 0, 200, 1_166, 1_800, 833, 0, 0, 0, 0]);
    assert_eq!((c.n_played, c.n_clips), (1, 1));
    // the DSP's idle words, its dither alone, are silence past their onset: one clip in three batches
    let clips = feed(&mut c, &mut f, 3 * BATCH, |n| if n % 2 == 0 { -DITHER } else { DITHER });
    assert_eq!(clips.len(), 1, "the onset's clip only");
    assert!(clips[0][2..].iter().all(|&s| s == 0), "{:?}", &clips[0][..4]);
}

#[test]
fn the_upp_reset_stops_it_and_keeps_the_companions_power() {
    let mut f = bench("uif.codec");
    let mut c = running(&mut f, 0);
    let _ = c.end_frame(9);
    wr(&mut c, &mut f, true, 0, CRDB, 3);
    c.reset();
    assert!(!c.on && !c.enabled && c.powered);
    assert_eq!((c.reg, c.tx_n, c.rx, c.frames), ([0; 5], 0, [0; 5], 0));
    assert_eq!((c.n_starts, c.n_frames), (1, 1), "the counts stay");
    // the MCU's start again: the companion still powered
    wr(&mut c, &mut f, false, 50_000, CRCR, 0x3C00);
    assert_eq!((c.on, c.start), (true, 50_000));
}

#[test]
fn the_section_carries_a_frame_in_the_middle() {
    let mut f = bench("uif.codec");
    let mut a = running(&mut f, 1_000);
    for k in 0..BATCH + 3 {
        for j in 0..FRAME_WORDS {
            wr(&mut a, &mut f, true, 0, CRDB, (k * 7 + j) as u16);
        }
        let _ = a.end_frame(k as u16);
    }
    wr(&mut a, &mut f, true, 0, CRDB, 11);
    let _ = rd(&mut a, &mut f, true, 0, CTDB);
    let mut b = codec();
    let bytes = round_trip(codec::SECTION.name, &mut a, &mut b);
    assert!(!bytes.is_empty());
    assert_eq!((b.tx_n, b.rx_n, b.clip_frames, b.frames), (1, 1, 3, BATCH as u64 + 3));
}

/// `AudioCtrlR` as the MCU leaves it for a recording on the internal microphone: `MicSel` 3 (MIC1), `MicGainCtrl` 12,
/// `RXAOSel` 1, `ADCEna`.
const REC_INTERNAL: u16 = 0x2000 | 3 << 10 | 1 << 8 | 12 << 4;
/// And on a headset's: `MicSel` 2 (MIC2 at 20 dB), `MicGainCtrl` 13, `RXAOSel` 3.
const REC_HEADSET: u16 = 0x2000 | 2 << 10 | 3 << 8 | 13 << 4;

#[test]
fn the_microphone_path_puts_the_hosts_full_scale_at_the_dsps_headroom() {
    // the internal microphone as the MCU programs it: ×1/2.265 (v4's decimator's ×2.265 at 1 kHz undone)
    assert_eq!(codec::mic_word(32_767, REC_INTERNAL) as i16, 14_467);
    assert_eq!(codec::mic_word(-32_768, REC_INTERNAL) as i16, -14_467);
    assert_eq!(codec::mic_word(8_000, REC_INTERNAL) as i16, 3_532);
    assert_eq!(codec::MIC_REF_Q16, 28_934, "65536 / 2.265");
    // the headset's one step louder: +1.5 dB
    let h = f64::from(codec::mic_word(20_000, REC_HEADSET) as i16);
    let i = f64::from(codec::mic_word(20_000, REC_INTERNAL) as i16);
    assert!((h / i - 1.188_502).abs() < 1e-3, "{h} / {i}");
    // no input selected, or the converter off: silence
    assert_eq!(codec::mic_word(20_000, REC_INTERNAL & !(3 << 10)), 0);
    assert_eq!(codec::mic_word(20_000, REC_INTERNAL & !0x2000), 0);
    assert_eq!(
        codec::mic_word(20_000, REC_INTERNAL | 0x4000 | 3 << 10),
        0,
        "MicSel 7: none in the table"
    );
    // the inputs: MIC2 and MIC3 at 0 dB are 20 dB under their 20 dB settings
    for (low, high) in [(1u16, 2u16), (4, 5)] {
        let sel = |v: u16| 0x2000 | (v & 4) << 12 | (v & 3) << 10 | 12 << 4;
        let (a, b) = (
            codec::mic_word(30_000, sel(low)) as i16,
            codec::mic_word(30_000, sel(high)) as i16,
        );
        assert!(
            (f64::from(b) / f64::from(a) - 10.0).abs() < 0.05,
            "{low} {high}: {a} {b}"
        );
    }
    // the loudest setting (20 dB + 22.5 dB, ×0.741) keeps the host's full scale inside the converter's
    assert_eq!(codec::mic_word(32_767, 0x2000 | 3 << 10 | 15 << 4) as i16, 24_287);
    assert_eq!(codec::mic_word(i16::MIN, 0x2000 | 3 << 10 | 15 << 4) as i16, -24_287);
}

#[test]
fn the_microphone_gain_table_is_its_formula() {
    // each step 1.5 dB (10^(1.5/20)), each row 20 dB apart, the reference 1/2.265, every entry within rounding
    let step = 1.188_502_227_437_018_5f64;
    for (amp1, row) in codec::MIC_GAIN_Q16.iter().enumerate() {
        for (m, &q) in row.iter().enumerate() {
            let mut want = 65_536.0 / 2.265;
            let steps = m as i32 - 12;
            for _ in 0..steps.unsigned_abs() {
                want = if steps > 0 { want * step } else { want / step };
            }
            if amp1 == 0 {
                want /= 10.0;
            }
            assert!(
                (f64::from(q) - want).abs() <= 0.5 + 1e-9,
                "[{amp1}][{m}] {q} for {want}"
            );
        }
    }
}

/// TIKU's revision (`codec::tiku`): `UIFCSTR` bit 0 reads set while the interface runs and clear while it is stopped,
/// the rest of the word the UPP's; every other register reads as the UPP's.
#[test]
fn tiku_reads_cstr_bit_0_set_while_the_interface_runs() {
    let mut f = bench("codec-tiku");
    let mut stopped = codec();
    let a = access(&mut f, true, 100, CSTR, AccessKind::Read);
    let upp = stopped.read(&a, DSP);
    assert_eq!((upp & codec::tiku::CSTR_READY, stopped.due()), (0, u64::MAX));
    assert_eq!(codec::tiku::read(&mut stopped, &a, DSP), upp);
    let mut c = running(&mut f, 0);
    assert_ne!(c.due(), u64::MAX);
    let a = access(&mut f, true, 100, CSTR, AccessKind::Read);
    let upp = c.read(&a, DSP);
    assert_eq!(upp & codec::tiku::CSTR_READY, 0, "the UPP's reads it clear");
    assert_eq!(codec::tiku::read(&mut c, &a, DSP), upp | codec::tiku::CSTR_READY);
    let a = access(&mut f, false, 100, CRCR, AccessKind::Read);
    assert_eq!(codec::tiku::read(&mut c, &a, DSP), u32::from(RUN_BITS));
}
