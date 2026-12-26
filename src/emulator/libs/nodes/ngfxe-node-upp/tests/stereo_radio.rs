// SPDX-License-Identifier: MPL-2.0

//! The FM radio in stereo (`ngfxe_node_upp::headset`), on nodes built from registered boards on a blank die: the tuner
//! and the headset's amplifier are sent their words over the GenIO lines, the power chip's route is poked, and the
//! phone's sound is rendered as a host takes it. The host's sounds here are made up: a mono decoding, and one in two
//! channels whose left and right lie as far to either side of it.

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
use ngfxe_pmic_uem::{mode, reg, uemek};
use support::{carry, facts, load_section, node_from, sections_of, tone};

const PC: u32 = 0x0100_0100;
/// The machine's clock.
const HZ: u64 = 26_000_000;
/// Boards whose headset hangs on the LM4855. Their power chip, a UEMK, routes the receiver to its outputs while
/// `AudioCtrlR`'s route is clear.
const LM4855: [&str; 3] = ["rh20-0901", "rm37", "nhl4jx-1040"];
/// The board whose headset hangs on the UEMEK.
const UEMEK: &str = "npl5-r1";
/// The UEMEK's register `0x16` with the FM input to a headset's one output, and to both.
const ONE: u16 = 0xEA10;
const BOTH: u16 = 0xFA10;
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

/// The mean of the two channels is, sample for sample, what the phone plays without the line; the channels differ once
/// the amplifier takes the receiver's pair to the headset, and not while it does not or the phone forces mono.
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
        assert_eq!(sides(&play(&mut n, 3)), alike(&mono), "{board}: every path off");
        // the headset from the power chip, then from the pair
        amp(&mut n, 20 << 3 | 2);
        let same = play(&mut n, 2);
        assert_eq!(
            sides(&same),
            alike(&play(&mut plain, 2)),
            "{board}: the power chip's sound"
        );
        amp(&mut n, 20 << 3 | 4);
        let (two, mono) = (sides(&play(&mut n, 3)), play(&mut plain, 3));
        // all but what was posted before the word, 20 ms at most
        assert!(
            apart(&two) >= mono.len() - 480,
            "{board}: {} of {}",
            apart(&two),
            mono.len()
        );
        let mean: Vec<i16> = two.iter().map(|&(l, r)| l.midpoint(r)).collect();
        assert_eq!(mean, mono, "{board}: the mean");
        // the phone forces mono
        let mut n = radio(board, true, MONO);
        amp(&mut n, 20 << 3 | 4);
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
    amp(&mut n, 9 << 3 | 4);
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
/// as the phone had its one, until the phone next sets the amplifier.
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
    assert_eq!(sides(&play(&mut n, 2)), alike(&goes_on));
    amp(&mut n, 9 << 3 | 4);
    let (two, mono) = (sides(&play(&mut n, 2)), play(&mut plain, 2));
    assert!(apart(&two) >= mono.len() - 480);
    let mean: Vec<i16> = two.iter().map(|&(l, r)| l.midpoint(r)).collect();
    assert_eq!(mean, mono);
}
