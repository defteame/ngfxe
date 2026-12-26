// SPDX-License-Identifier: MPL-2.0

//! The FM radio in stereo (`ngfxe_node_upp::headset`), on the loudspeaker and at its volumes, on nodes built from registered boards on a
//! blank die: the tuner and the headset's amplifier are sent their words over the GenIO lines, the power chip's route is
//! poked, and the phone's sound is rendered as a host takes it. The host's sounds here are made up: a mono decoding, and
//! one in two channels whose left and right lie as far to either side of it.

mod support;

use ngfxe_emu_core::Node as _;
use ngfxe_emu_core::surface::{PhoneIo, SoundContent};
use ngfxe_ip_upp::pup;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::accline::AccessoryFit;
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_part_wireless::air;
use ngfxe_pmic_uem::{level, mode, reg, uemek};
use support::{carry, facts, load_section, node_from, sections_of, tone};

const PC: u32 = 0x0100_0100;
/// The machine's clock.
const HZ: u64 = 26_000_000;
/// Boards whose headset hangs on the LM4855. Their power chip, a UEMK, routes the receiver to its outputs while
/// `AudioCtrlR`'s route is clear.
const LM4855: [&str; 3] = ["rh20-0901", "rm37", "nhl4jx-1040"];
/// The board whose headset hangs on the UEMEK.
const UEMEK: &str = "npl5-r1";
/// The UEMEK's register `0x16` with the FM input to a headset's one output, and to both, at the volume the radio starts
/// with: the station as its file.
const ONE: u16 = 0xE8E7;
const BOTH: u16 = 0xF8E7;
/// The LM4855's step at which a station plays as its file: eight above the one the radio starts with.
const AS_THE_FILE: u8 = 20;
/// The tuner's third byte: high-side injection and a search up, in stereo or with mono forced.
const STEREO: u8 = 0xB0;
const MONO: u8 = 0xB8;

/// Moves GenIO `pin` to `level` by its bank's set or clear register.
fn pin(n: &mut UppNode, pin: u8, level: bool) {
    let off = match (pin < 16, level) {
        (true, true) => pup::PSR1,
        (true, false) => pup::PCR1,
        (false, true) => pup::PSR2,
        (false, false) => pup::PCR2,
    };
    n.fab_mut().write(By::Cpu(PC), 2, pup::BASE + off, 1 << (pin % 16));
}

/// Tunes the TEA5767 to the first station, 87.5 MHz, with the third byte `third`.
fn tune(n: &mut UppNode, third: u8) {
    let word = air::pll_for(&[0, 0, third, 0x10, 0], 87_500_000).to_be_bytes();
    pin(n, 8, true);
    for byte in [word[0], word[1], third, 0x10, 0] {
        for k in (0..8).rev() {
            pin(n, 12, byte >> k & 1 != 0);
            pin(n, 11, true);
            pin(n, 11, false);
        }
    }
    pin(n, 8, false);
}

/// Sends the LM4855 `word`, the least significant bit first.
fn amp(n: &mut UppNode, word: u8) {
    pin(n, 14, true);
    for k in 0..8 {
        pin(n, 16, word >> k & 1 != 0);
        pin(n, 15, true);
        pin(n, 15, false);
    }
    pin(n, 14, false);
}

/// A phone on `board` that is on, its radio at the first station and routed to the outputs; with the accessory line
/// (ready and empty) or without.
fn radio(board: &str, line: bool, third: u8) -> UppNode {
    let o = UppOptions {
        accessory: line.then_some(AccessoryFit::EMPTY),
        ..UppOptions::default()
    };
    let mut n = node_from(&facts(board), &o, PC);
    let u = n.fab_mut().devs_mut().uem_mut();
    u.power_mode = mode::PWR_ON;
    if board == UEMEK {
        u.uemek_mut().expect("a UEMEK").reg[uemek::INPUT_REG] = ONE;
    } else {
        u.reg[reg::AUDIO_CTRL] = 0;
    }
    tune(&mut n, third);
    n
}

/// Sends `n`'s radio to the loudspeaker with the registers its software writes, at the volume it starts with or one
/// press of the volume key below it.
fn to_the_loudspeaker(n: &mut UppNode, board: &str, quieter: bool) {
    let u = n.fab_mut().devs_mut().uem_mut();
    if board == UEMEK {
        let ek = u.uemek_mut().expect("a UEMEK");
        (ek.reg[uemek::CODEC_REG], ek.reg[uemek::CAL_REG]) = if quieter { (0x30C0, 0x0FDB) } else { (0x38C0, 0x0FDF) };
        ek.reg[uemek::INPUT_REG] = 0x80E7;
    } else {
        u.reg[reg::AUDIO_CTRL] = if quieter { 0x736D } else { 0x737C };
    }
}

/// How much louder `a` is than `b`: their RMS, one over the other.
fn louder(a: &[i16], b: &[i16]) -> f64 {
    let power = |s: &[i16]| s.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>() / s.len() as f64;
    (power(a) / power(b)).sqrt()
}

/// `halves` half dB as such a ratio.
fn half_db(halves: i32) -> f64 {
    // 10^(0.5/20)
    let up = (0..halves.abs()).fold(1.0, |ratio, _| ratio * 1.059_253_725_177_288_9);
    if halves < 0 { 1.0 / up } else { up }
}

/// `got` is `halves` half dB, within 0.1 dB.
fn assert_db(got: f64, halves: i32, what: &str) {
    let want = half_db(halves);
    assert!(
        (got / want - 1.0).abs() < 0.011,
        "{what}: {got:.4} times as loud for {want:.4}"
    );
}

/// The made-up station's sample `k`, and how far its left and right are from it.
fn station(k: usize) -> (i16, i16) {
    (1_000 + (k % 501) as i16, 300 + (k % 7) as i16)
}

/// `tenths` tenths of a second of what the phone plays, the host giving what it asks for.
fn play(n: &mut UppNode, tenths: u32) -> Vec<i16> {
    let mut out = Vec::new();
    for _ in 0..10 * tenths {
        tone::run(n, HZ / 100);
        n.tick_outputs();
        let mut wants = Vec::new();
        n.sound_wants(&mut wants);
        for sha256 in wants {
            let Some(ngfxe_sounds::Want::Pcm { form, .. }) = ngfxe_sounds::find(&sha256) else {
                continue;
            };
            let pcm: Vec<i16> = (0..2 * air::RATE as usize)
                .flat_map(|k| {
                    let (m, d) = station(k);
                    if form.channels == 2 {
                        vec![m + d, m - d]
                    } else {
                        vec![m]
                    }
                })
                .collect();
            assert!(n.sound_supply(sha256, &SoundContent::Pcm(pcm.into())));
        }
        n.render_sound(0, &mut |b| out.extend_from_slice(b));
    }
    out
}

/// The stream's left and right.
fn sides(pcm: &[i16]) -> Vec<(i16, i16)> {
    pcm.chunks_exact(2).map(|p| (p[0], p[1])).collect()
}

/// A stream in two channels that are the same: what a phone without the line plays as `mono`.
fn alike(mono: &[i16]) -> Vec<(i16, i16)> {
    mono.iter().map(|&m| (m, m)).collect()
}

/// `mono` as the boards with the LM4855 play it at the volume the radio starts with, 12 dB below its file.
fn as_it_starts(mono: &[i16]) -> Vec<i16> {
    let gain = i32::try_from(level::q16(-12)).unwrap();
    mono.iter()
        .map(|&x| ((i32::from(x) * gain + 0x8000) >> 16) as i16)
        .collect()
}

/// How many samples of `pcm` have their channels as far apart as the station's; every other has none between them.
fn apart(pcm: &[(i16, i16)]) -> usize {
    let mut n = 0;
    for &(l, r) in pcm {
        if l != r {
            assert!((600..=612).contains(&(l - r)), "{l} {r}");
            n += 1;
        }
    }
    n
}

/// The mean of the two channels is, sample for sample, what the phone plays without the line, at the volume that plays
/// the file as it is; the channels differ once the amplifier takes the receiver's pair to the headset, and not while it
/// does not, when the station plays as the radio starts, or the phone forces mono.
#[test]
fn a_headset_on_the_amplifier_has_both_channels() {
    for board in LM4855 {
        let mut plain = radio(board, false, STEREO);
        assert_eq!(plain.sound(0).unwrap().channels, 1, "{board}");
        let mono = play(&mut plain, 3);
        let heard = mono.iter().filter(|&&x| x >= 1_000).count();
        assert!(heard > 4_000, "{board}: the station, {heard} of {}", mono.len());
        let mut n = radio(board, true, STEREO);
        assert_eq!(n.sound(0).unwrap().channels, 2, "{board}");
        assert_eq!(
            sides(&play(&mut n, 3)),
            alike(&as_it_starts(&mono)),
            "{board}: every path off"
        );
        // the headset from the power chip, then from the pair
        amp(&mut n, AS_THE_FILE << 3 | 2);
        let same = play(&mut n, 2);
        assert_eq!(
            sides(&same),
            alike(&as_it_starts(&play(&mut plain, 2))),
            "{board}: the power chip's sound"
        );
        amp(&mut n, AS_THE_FILE << 3 | 4);
        // what was posted before the word, 20 ms at most, plays as it was
        play(&mut n, 1);
        play(&mut plain, 1);
        let (two, mono) = (sides(&play(&mut n, 3)), play(&mut plain, 3));
        assert_eq!(apart(&two), mono.len(), "{board}");
        let mean: Vec<i16> = two.iter().map(|&(l, r)| l.midpoint(r)).collect();
        assert_eq!(mean, mono, "{board}: the mean");
        // the phone forces mono
        let mut n = radio(board, true, MONO);
        amp(&mut n, AS_THE_FILE << 3 | 4);
        assert_eq!(apart(&sides(&play(&mut n, 3))), 0, "{board}: mono forced");
    }
}

/// The 5140's power chip sends the receiver to a headset's one output or to both.
#[test]
fn a_headset_on_the_uemek_has_both_channels() {
    let mut plain = radio(UEMEK, false, STEREO);
    let mut n = radio(UEMEK, true, STEREO);
    assert!(n.sections().iter().all(|d| d.name != "lm4855"));
    let mono = play(&mut plain, 3);
    assert!(mono.iter().any(|&x| x >= 1_000), "the station");
    assert_eq!(sides(&play(&mut n, 3)), alike(&mono), "one output");
    for x in [&mut plain, &mut n] {
        x.fab_mut().devs_mut().uem_mut().uemek_mut().unwrap().reg[uemek::INPUT_REG] = BOTH;
    }
    let (two, mono) = (sides(&play(&mut n, 3)), play(&mut plain, 3));
    assert!(apart(&two) >= mono.len() - 480, "{} of {}", apart(&two), mono.len());
    let mean: Vec<i16> = two.iter().map(|&(l, r)| l.midpoint(r)).collect();
    assert_eq!(mean, mono);
}

/// A phone saved while its radio plays in stereo goes on with the same samples in another.
#[test]
fn a_radio_in_stereo_goes_on_in_a_phone_it_is_carried_to() {
    let board = LM4855[0];
    let mut n = radio(board, true, STEREO);
    amp(&mut n, AS_THE_FILE << 3 | 4);
    play(&mut n, 2);
    let mut twin = radio(board, true, STEREO);
    // the host's sounds are no state: the twin asks for them, and has them, before the load
    amp(&mut twin, 9 << 3 | 4);
    play(&mut twin, 1);
    carry(&mut n, &mut twin);
    let (a, b) = (play(&mut n, 2), play(&mut twin, 2));
    assert!(apart(&sides(&a)) > 3_000);
    assert_eq!(a, b);
    assert!(sections_of(&mut n) == sections_of(&mut twin));
}

/// A snapshot made without the line, its radio playing, restores onto a phone with it: the radio goes on, both channels
/// alike and at the volume a phone starts it with, until the phone next sets the amplifier.
#[test]
fn a_snapshot_without_the_sections_restores() {
    let board = LM4855[0];
    let mut plain = radio(board, false, STEREO);
    amp(&mut plain, 9 << 3 | 4);
    play(&mut plain, 2);
    let mut n = radio(board, true, STEREO);
    amp(&mut n, 9 << 3 | 4);
    play(&mut n, 1);
    let optional: Vec<String> = n
        .sections()
        .iter()
        .filter(|d| d.optional)
        .map(|d| d.name.to_string())
        .collect();
    assert_eq!(optional, ["accline", "lm4855", "audio.side"]);
    for (name, bytes) in sections_of(&mut plain) {
        load_section(&mut n, &name, &bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
    n.loaded();
    let goes_on = play(&mut plain, 2);
    assert!(
        goes_on.iter().filter(|&&x| x >= 1_000).count() >= goes_on.len() - 480,
        "the station"
    );
    // what was posted before the snapshot, 20 ms at most, plays as it was
    let heard = sides(&play(&mut n, 2));
    assert_eq!(heard[480..], alike(&as_it_starts(&goes_on))[480..]);
    amp(&mut n, AS_THE_FILE << 3 | 4);
    play(&mut n, 1);
    play(&mut plain, 1);
    let (two, mono) = (sides(&play(&mut n, 2)), play(&mut plain, 2));
    assert_eq!(apart(&two), mono.len());
    let mean: Vec<i16> = two.iter().map(|&(l, r)| l.midpoint(r)).collect();
    assert_eq!(mean, mono);
}

/// On the loudspeaker the radio plays by the power chip's two amplifiers: 12 dB under its file where the phone starts it
/// on the boards with the LM4855, as the file on the 5140, and a press of the volume key 3.5 dB or 7 dB from that. One
/// loudspeaker has one channel.
#[test]
fn the_loudspeaker_follows_the_volume() {
    for board in LM4855.into_iter().chain([UEMEK]) {
        let (starts, press) = if board == UEMEK { (0, 14) } else { (-24, 7) };
        // each from power-on to the same time, so the programme is the same; the file as it is from a phone without
        // the line, to a headset
        let heard = |quieter: Option<bool>| {
            let mut n = radio(board, quieter.is_some(), STEREO);
            if let Some(quieter) = quieter {
                to_the_loudspeaker(&mut n, board, quieter);
            }
            play(&mut n, 2);
            let pcm = play(&mut n, 2);
            if quieter.is_none() {
                return pcm;
            }
            let two = sides(&pcm);
            assert_eq!(apart(&two), 0, "{board}: one channel");
            two.into_iter().map(|(l, _)| l).collect()
        };
        let (file, default, quieter) = (heard(None), heard(Some(false)), heard(Some(true)));
        assert!(file.iter().all(|&x| x >= 1_000), "{board}: the station");
        assert_db(
            louder(&default, &file),
            starts,
            &format!("{board}: the volume it starts with"),
        );
        assert_db(louder(&default, &quieter), press, &format!("{board}: a press louder"));
    }
}

/// On a headset the radio plays by the amplifier that has the receiver's sound: the LM4855's step, 1.5 dB each, or the
/// 5140's attenuator, 2 dB a code. Each is louder than the one before by its steps, and the volume the radio starts with
/// is 12 dB below the file with the LM4855 and the file itself on the 5140.
#[test]
fn a_headset_follows_the_volume() {
    let heard = |board: &str, set: &dyn Fn(&mut UppNode)| {
        let mut n = radio(board, true, MONO);
        set(&mut n);
        play(&mut n, 2);
        play(&mut n, 2)
    };
    for board in LM4855 {
        let file = heard(board, &|n| amp(n, AS_THE_FILE << 3 | 4));
        assert!(file.iter().all(|&x| x >= 1_000), "{board}: the station");
        for step in [4, 8, 12, 14, 16, 18, 24, 28] {
            let got = louder(&heard(board, &|n| amp(n, step << 3 | 4)), &file);
            assert_db(
                got,
                3 * (i32::from(step) - i32::from(AS_THE_FILE)),
                &format!("{board}: step {step}"),
            );
        }
    }
    let attenuated = |code: u16| {
        heard(UEMEK, &|n| {
            let ek = n.fab_mut().devs_mut().uem_mut().uemek_mut().unwrap();
            ek.reg[uemek::INPUT_REG] = 0xF800 | code << 5 | code;
        })
    };
    let file = attenuated(7);
    assert!(file.iter().all(|&x| x >= 1_000), "the station");
    for code in [9u16, 11, 13, 18] {
        assert_db(
            louder(&attenuated(code), &file),
            -4 * (i32::from(code) - 7),
            &format!("code {code}"),
        );
    }
}

/// A phone saved while its radio plays on the loudspeaker, at another volume than it starts with, goes on as loud in
/// another phone: the level is read from the registers, and is no state of its own.
#[test]
fn a_radio_on_the_loudspeaker_goes_on_as_loud_in_a_phone_it_is_carried_to() {
    for board in [LM4855[0], UEMEK] {
        let mut n = radio(board, true, STEREO);
        to_the_loudspeaker(&mut n, board, true);
        play(&mut n, 2);
        let mut twin = radio(board, true, STEREO);
        // the host's sounds are no state: the twin asks for them, and has them, before the load
        to_the_loudspeaker(&mut twin, board, false);
        let before = play(&mut twin, 1);
        carry(&mut n, &mut twin);
        let (a, b) = (play(&mut n, 2), play(&mut twin, 2));
        assert!(a.iter().any(|&x| x != 0), "{board}: the station");
        assert_eq!(a, b, "{board}");
        assert!(
            louder(&before[before.len() / 2..], &b) > half_db(6),
            "{board}: the twin was louder before"
        );
        assert!(sections_of(&mut n) == sections_of(&mut twin), "{board}");
    }
}
