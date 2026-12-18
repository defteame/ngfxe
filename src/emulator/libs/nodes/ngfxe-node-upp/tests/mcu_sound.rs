// SPDX-License-Identifier: MPL-2.0

//! The main processor's sound in the node (`ngfxe_ip_upp::uif::wave`): a ring of words in the PDRAM, through BRAIN's
//! channel 1 and the UIF to the mixer, beside both kinds of DSP; its state carried in the middle of a tone; the DSP's
//! own words meanwhile; and a die without it.

mod support;

use ngfxe_device_bench::Bench;
use ngfxe_emu_core::{AccessKind, Origin};
use ngfxe_ip_upp::brain;
use ngfxe_ip_upp::clock::MASTER_PER_TICK;
use ngfxe_ip_upp::pup;
use ngfxe_ip_upp::uif::codec::{BATCH, CLIP};
use ngfxe_ip_upp::uif::wave::UifWave;
use ngfxe_ip_upp::uif::{CRDB, CSER};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::board::{BoardFacts, SpeakerAmp};
use ngfxe_node_upp::config::{DspSetup, MemoryMap, UppOptions};
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::DspFabricConfig;
use ngfxe_part_audio::SourceId;
use ngfxe_pmic_uem::{audio, reg};
use support::{carry, facts, node_from, sections_of, tone};

const BOARD: &str = "rh20-0901";
/// The machine's clock, and the ticks of five words at 40,000 a second.
const HZ: u64 = 26_000_000;
const FRAME: u64 = 3_250;
/// The mixer's source of both the DSP's words and the main processor's.
const DSP: SourceId = SourceId(1);

/// A node on `bf` with the stand-in DSP, or with the DSP's own code's blocks (no program: the DSP never starts).
fn node(bf: &BoardFacts, own_code: bool) -> UppNode {
    let o = if own_code {
        UppOptions {
            memory: MemoryMap::OneFabric(DspFabricConfig::default()),
            dsp: DspSetup::Lle,
            ..UppOptions::default()
        }
    } else {
        UppOptions::default()
    };
    node_from(bf, &o, 0x0100_0100)
}

/// 240 words, no two neighbours alike: 6 ms of a 1,000 Hz triangle with a slow slope on it, so that a word out of its
/// place is seen.
fn words() -> Vec<i16> {
    (0..240i16)
        .map(|k| {
            let p = k % 40;
            let up = if p < 20 { p } else { 40 - p };
            1_000 * (up - 10) + 3 * k
        })
        .collect()
}

/// What the interface alone makes of `words` sent round and round after the first by hand, over `frames`.
fn alone(words: &[i16], frames: usize) -> Vec<i16> {
    let mut f = Bench::new("uif.wave").ticks(MASTER_PER_TICK);
    f.as_mcu();
    let mut w = UifWave::new(HZ);
    let wr = |w: &mut UifWave, off, v| {
        let a = f.access(off, 2, AccessKind::Write);
        w.write(&a, v, ngfxe_ip_upp::fixture::wiring::DSP);
    };
    wr(&mut w, CSER, 1);
    wr(&mut w, CRDB, u32::from(words[0] as u16));
    let mut stream = words.iter().cycle();
    let mut out = Vec::new();
    for _ in 0..frames {
        while w.dreq_take() {
            wr(&mut w, CRDB, u32::from(*stream.next().unwrap() as u16));
        }
        out.extend(w.end_frame(true).into_iter().flatten());
    }
    out
}

/// The samples the node's mixer plays from its first to `now`.
fn heard(n: &UppNode) -> Vec<i16> {
    let mut mixer = n.fab().devs().audio().clone();
    let mut pcm = Vec::new();
    mixer.render(n.fab().ctx().now + u64::from(CLIP as u32) * HZ / 16_000, |p| {
        pcm.extend_from_slice(p)
    });
    pcm
}

/// The buffer goes round through channel 1, five words each 125 us, and reaches the mixer as the interface alone makes
/// it, word for word. The channel's count moves with it, and each round's end raises the channel's interrupt.
#[test]
fn a_ring_of_words_reaches_the_mixer() {
    for own_code in [false, true] {
        let mut n = node(&tone::sounding(BOARD), own_code);
        let from = n.fab().ctx().now;
        tone::start(&mut n, &words());
        assert!(!(0..2).any(|g| n.fab().devs().ctsi().pending_of(g) != 0));
        tone::run(&mut n, 480 * FRAME);
        let w = n.fab().devs().wave().expect("the interface").clone();
        assert_eq!((w.start, w.n_frames, w.n_short, w.n_over), (from, 480, 0, 0));
        // one word by hand, four more for the first frame, then five at each frame's end
        let units = 4 + 5 * 480;
        let count = |n: &UppNode| u64::from(n.fab().brain().reg(brain::CH1COUNTR));
        let c = n.fab().brain().dma[1];
        assert_eq!((c.active, c.n_units, c.n_completed), (true, units, units / 240));
        assert_eq!(count(&n), units % 240);
        assert!(
            (0..2).any(|g| n.fab().devs().ctsi().pending_of(g) != 0),
            "the rounds' interrupt"
        );
        tone::run(&mut n, FRAME - 1);
        assert_eq!(count(&n), units % 240, "nothing moves within a frame");
        tone::run(&mut n, 1);
        assert_eq!(count(&n), units % 240 + 5);
        // the mixer's samples
        let mixed = n.fab().devs().audio().source_counters(DSP).unwrap();
        assert_eq!((mixed.n_clips, mixed.n_late, mixed.n_dropped), (30, 0, 0));
        let pcm = heard(&n);
        let first = n.fab().devs().audio().sample_of(from + BATCH as u64 * FRAME) as usize;
        let want = alone(&words(), 480);
        assert_eq!(want.len(), 30 * CLIP);
        assert!(pcm[..first].iter().all(|&v| v == 0));
        assert_eq!(pcm[first..first + want.len()], want, "own code: {own_code}");
        // stopped: no frame, no unit, no due of its own
        tone::stop(&mut n);
        tone::run(&mut n, 10 * FRAME);
        let w = n.fab().devs().wave().unwrap();
        assert_eq!((w.on, w.n_frames, w.due()), (false, 481, u64::MAX));
        let c = n.fab().brain().dma[1];
        assert_eq!((c.active, c.n_units, c.n_aborted), (false, units + 5, 1));
    }
}

/// A machine saved in the middle of a tone goes on with the right word in another, with both kinds of DSP: both end
/// alike, and what the second plays is the rest of what one machine plays alone.
#[test]
fn a_tone_goes_on_in_a_machine_it_is_carried_to() {
    let bf = tone::sounding(BOARD);
    for own_code in [false, true] {
        let mut n = node(&bf, own_code);
        tone::start(&mut n, &words());
        // in the middle of a frame, of a clip and of a round
        tone::run(&mut n, 57 * FRAME + 1_234);
        let mut b = node(&bf, own_code);
        carry(&mut n, &mut b);
        let at = b.fab().devs().wave().unwrap().clone();
        assert_eq!(
            (at.running, at.n_frames, usize::from(at.clip_frames)),
            (true, 57, 57 % BATCH)
        );
        assert_eq!(b.fab().brain().dma[1].done, (4 + 5 * 57) % 240);
        tone::run(&mut n, 200 * FRAME);
        tone::run(&mut b, 200 * FRAME);
        assert_eq!(sections_of(&mut n), sections_of(&mut b), "own code: {own_code}");
        let (want, from) = (alone(&words(), 256), BATCH * 2);
        let pcm = heard(&b);
        assert_eq!(pcm[from..from + want.len()], want);
    }
}

/// While the main processor has the interface the DSP's own words go nowhere, and they are counted; before it and
/// after it they are heard.
#[test]
fn the_dsps_words_meanwhile_are_counted_and_not_heard() {
    const P_CRDB: u16 = 0x821C;
    let mut n = node(&tone::sounding(BOARD), true);
    n.fab_mut().write(By::Cpu(0x0100_0100), 2, 0x0601_043A, 0x3C00);
    n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = audio::CODEC_ON;
    tone::run(&mut n, 1);
    // sixteen frames of the DSP's: one clip
    let say = |n: &mut UppNode, v: u16| {
        for _ in 0..BATCH {
            for _ in 0..5 {
                ngfxe_cpu_c55x::C55xBus::io_write(n.fab_mut(), P_CRDB, v, Origin::default()).unwrap();
            }
            tone::run(n, FRAME);
        }
    };
    let clips = |n: &UppNode| n.fab().devs().audio().source_counters(DSP).unwrap().n_clips;
    say(&mut n, 1_000);
    assert_eq!(clips(&n), 1, "the DSP's are heard");
    tone::start(&mut n, &[0; 240]);
    say(&mut n, 1_000);
    let w = n.fab().devs().wave().unwrap();
    assert_eq!((w.n_clips, w.n_dsp_words, w.n_dsp_clips), (0, 80, 1));
    assert_eq!(clips(&n), 1, "neither silence nor the DSP's");
    tone::stop(&mut n);
    say(&mut n, 1_000);
    assert_eq!(clips(&n), 2, "heard again");
    assert_eq!(n.fab().devs().wave().unwrap().n_dsp_words, 80);
}

/// On every other die nothing answers the same writes: the channel waits, the latch stays a latch, nothing is heard.
#[test]
fn another_die_has_no_such_path() {
    for own_code in [false, true] {
        let mut n = node(&facts(BOARD), own_code);
        assert!(n.fab().devs().wave().is_none());
        tone::start(&mut n, &words());
        tone::run(&mut n, 100 * FRAME);
        let c = n.fab().brain().dma[1];
        assert_eq!((c.active, c.n_units, c.n_completed), (true, 0, 0));
        assert_eq!(n.fab().brain().reg(brain::MEMCTLR), 0x08);
        assert_eq!(n.fab().devs().audio().source_counters(DSP).unwrap().n_clips, 0);
    }
}

/// The 1600's loudspeaker amplifier: its level is 12 dB, Q16.
const LEVEL: u32 = 260_904;

/// A board's loudspeaker amplifier plays the sound louder by exactly its level while its GenIO line is high, and as it
/// comes while the line is low; the 1600's board has one at GenIO 14, the 6610i's none.
#[test]
fn a_loudspeaker_amplifier_plays_its_path_louder() {
    assert_eq!(
        facts("rh64-r1").speaker_amp,
        Some(SpeakerAmp {
            shutdown_genio: 14,
            level_q16: LEVEL
        })
    );
    assert_eq!(facts("rm37").speaker_amp, None);
    let play = |bf: &BoardFacts, on: bool| {
        let mut n = node(bf, false);
        if on {
            n.fab_mut()
                .write(By::Cpu(0x0100_0100), 2, pup::BASE + pup::PSR1, 1 << 14);
        }
        tone::start(&mut n, &words());
        tone::run(&mut n, 160 * FRAME);
        heard(&n)
    };
    let without = tone::sounding(BOARD);
    let with = BoardFacts {
        speaker_amp: Some(SpeakerAmp {
            shutdown_genio: 14,
            level_q16: LEVEL,
        }),
        ..tone::sounding(BOARD)
    };
    let base = play(&without, true);
    assert!(base.iter().any(|&v| v != 0));
    assert_eq!(play(&with, false), base, "the amplifier off: as it comes");
    let louder: Vec<i16> = base
        .iter()
        .map(|&v| ((i64::from(v) * i64::from(LEVEL) + 0x8000) >> 16).clamp(-32_768, 32_767) as i16)
        .collect();
    assert_eq!(play(&with, true), louder, "on: 12 dB up, rounded");
}
