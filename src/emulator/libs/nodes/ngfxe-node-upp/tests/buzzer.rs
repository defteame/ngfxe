// SPDX-License-Identifier: MPL-2.0

//! The buzzer in the node (`ngfxe_desc::BuzzerPart`), on nodes built from registered boards on a blank die: the power
//! chip's buzzer registers are written as the firmware writes them, and the mixer is rendered. A board that describes
//! its buzzer is heard through it, in the sound the host chose; one that doesn't is heard as it always was.

mod support;

use ngfxe_emu_core::surface::{BuzzerTone, PhoneIo};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_part_audio::{AUDIO_RATE, SourceId, Wave};
use ngfxe_pmic_uem::{buzzfreq_word, mode};
use support::{facts, node_from, sections_of};

/// The 8310's board, whose buzzer is described.
const NHM7: &str = "nhm7-0801";
/// Boards of the phones released before it, with no buzzer described.
const PLAIN: [&str; 5] = ["rh20-0901", "rm37", "rh37-6253", "npl5-r1", "nhl4jx-1040"];
/// The machine's clock.
const HZ: u64 = 26_000_000;
/// The buzzer's source in the node's mixer, the first.
const BUZZER: SourceId = SourceId(0);

/// The pulse widths the NHM-7's 06.20 writes for its five ringing volumes: at a tune's low notes and at its high ones.
const LOW: [u16; 5] = [1, 2, 3, 5, 63];
const HIGH: [u16; 5] = [1, 2, 4, 8, 32];

/// Switches the power chip on with the buzzer at `hz`, its pulse `pwm` of 128 of the period wide.
fn buzz(n: &mut UppNode, hz: u32, pwm: u16) {
    let f = n.fab_mut();
    let u = f.devs_mut().uem_mut();
    u.power_mode = mode::PWR_ON;
    u.reg[0x10] = 0x0083;
    u.reg[0x13] = pwm;
    u.reg[0x18] = buzzfreq_word(hz, 13_000_000, 0x4B);
    f.uem_output();
}

/// Half a second of what the node's mixer plays from here on, after a first half.
fn heard(n: &UppNode) -> Vec<i16> {
    let mut mixer = n.fab().devs().audio().clone();
    let mut pcm = Vec::new();
    mixer.render(HZ, |p| pcm.extend_from_slice(p));
    assert!(pcm.iter().all(|v| v.unsigned_abs() < 0x7FFF), "nothing clips");
    pcm.split_off(AUDIO_RATE as usize / 2)
}

/// The mean square of `x`.
fn power(x: &[i16]) -> f64 {
    x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64
}

/// Each ringing volume sounds louder than the one before it: by 3 dB and more in the sound the phone comes with; in the
/// other, where a bare buzzer gives a low note's widest pulse back little louder than a thin one, by 1 dB and more.
#[test]
fn each_ringing_volume_is_louder_in_both_sounds() {
    let bf = facts(NHM7);
    for (tone, step) in [(BuzzerTone::Soft, 1.99), (BuzzerTone::Bright, 1.25)] {
        for (hz, pwms) in [(523, LOW), (740, LOW), (1_110, LOW), (1_319, HIGH), (2_217, HIGH)] {
            let mut before = 0.0;
            for pwm in pwms {
                let mut n = node_from(&bf, &UppOptions::default(), 0x0100_0100);
                assert!(n.set_buzzer_tone(tone));
                buzz(&mut n, hz, pwm);
                let p = power(&heard(&n));
                assert!(p > step * before, "{tone:?}, {hz} Hz, pulse {pwm}: {p} after {before}");
                before = p;
            }
        }
    }
}

/// The host's choice is heard in the middle of a note, is answered back, and is no state: every section of the node
/// stays byte for byte what it was.
#[test]
fn the_choice_is_heard_at_once_and_moves_no_state() {
    let mut n = node_from(&facts(NHM7), &UppOptions::default(), 0x0100_0100);
    assert_eq!(n.buzzer_tone(), Some(BuzzerTone::Soft), "softer unless told");
    buzz(&mut n, 740, 5);
    let (soft, saved) = (heard(&n), sections_of(&mut n));
    assert!(n.set_buzzer_tone(BuzzerTone::Bright));
    assert_eq!(n.buzzer_tone(), Some(BuzzerTone::Bright));
    let bright = heard(&n);
    assert_ne!(soft, bright, "the note that was sounding sounds otherwise");
    assert!(sections_of(&mut n) == saved, "no section moved");
    assert!(n.set_buzzer_tone(BuzzerTone::Soft));
    assert_eq!(heard(&n), soft, "and back again");
}

/// A board that describes no buzzer has nothing to choose, and the mixer gets the pulse itself at the level it always
/// had.
#[test]
fn a_board_without_a_described_buzzer_plays_the_pulse() {
    for board in PLAIN {
        let mut n = node_from(&facts(board), &UppOptions::default(), 0x0100_0100);
        assert_eq!(n.buzzer_tone(), None, "{board}");
        assert!(!n.set_buzzer_tone(BuzzerTone::Bright), "{board}");
        buzz(&mut n, 740, 5);
        let (_, off, t) = n.fab().devs().audio().last_pending(BUZZER).expect("the buzzer's note");
        assert!(!off, "{board}");
        assert_eq!((t.wave, t.duty, t.level), (Wave::Pulse as u8, 10, 0x3000), "{board}");
    }
    let mut n = node_from(&facts(NHM7), &UppOptions::default(), 0x0100_0100);
    buzz(&mut n, 740, 5);
    let (_, _, t) = n.fab().devs().audio().last_pending(BUZZER).expect("the buzzer's note");
    assert_eq!((t.wave, t.duty, t.level), (Wave::Sounder as u8, 10, 0x1800), "{NHM7}");
}
