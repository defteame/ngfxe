// SPDX-License-Identifier: MPL-2.0

//! The UEM's outputs (the two lights, the vibra, the buzzer) read from its register file as the board's pins see them,
//! with the firmware's encodings, and the section round trip.

mod support;

use ngfxe_device_bench::round_trip_bytes;
use ngfxe_pmic_uem::{Backend, Uem, buzzfreq_word};

/// A register file of zeros (the decoders read nothing else).
fn zeroed() -> Uem {
    let mut u = Uem::new(Backend::UemkEdge, 1_000_000).unwrap();
    u.reg.fill(0);
    u
}

#[test]
fn the_early_uem_drives_klight_from_its_pwm_alone() {
    let mut u = Uem::new(Backend::Uem44, 1_000_000).unwrap();
    for (word, level) in [(0x0000, 0), (0x0080, 53), (0x00F0, 100), (0x0000, 0)] {
        u.reg[0x0F] = word;
        assert_eq!(u.lights().klight, level);
    }
}

#[test]
fn the_early_uem_routes_fm_through_mic3() {
    let mut u = Uem::new(Backend::Uem44, 1_000_000).unwrap();
    for (word, routed) in [
        (0, false),
        (0x30F9, false),
        (0x70F9, true),
        (0x72AC, true),
        (0x7CAC, false),
    ] {
        u.reg[ngfxe_pmic_uem::reg::AUDIO_CTRL] = word;
        assert_eq!(u.fm_route(), routed, "AudioCtrlR={word:#06x}");
    }
}

#[test]
fn the_outputs_decode_the_register_file() {
    let mut u = zeroed();

    // Lights: the inverted nibbles and the two enables (bit 2 is reported, not a gate: RM-37 03.10 lights its
    // display without it).
    u.reg[0x10] = 0x0007;
    u.reg[0x0F] = 0x0000;
    let l = u.lights();
    assert!(l.driver && l.dlight == 100 && l.klight == 100, "{l:?}");
    u.reg[0x0F] = 0x00F8; // keypad off level, display 7/15
    assert_eq!(u.lights().dlight, 46);
    assert_eq!(u.lights().klight, 0);
    u.reg[0x10] = 0x0006; // the display's enable off
    assert_eq!(u.lights().dlight, 0);
    u.reg[0x10] = 0x0001; // 03.10's own: bit 0 alone
    u.reg[0x0F] = 0x0000;
    let l = u.lights();
    assert!(!l.driver && l.dlight == 100 && l.klight == 0, "{l:?}");

    // The vibra, in hw_vibra_write's two encodings and its "off".
    u.reg[0x11] = 0x006A;
    let v = u.vibra();
    assert!(v.on && v.level == 6, "{v:?}");
    u.reg[0x11] = 0x0062; // bit 3 cleared
    let v = u.vibra();
    assert!(!v.on && v.level == 6, "{v:?}");
    u.reg[0x11] = 0x000D; // level 15
    let v = u.vibra();
    assert!(v.on && v.level == 15, "{v:?}");

    // The buzzer: the firmware's word for 1 kHz on a 13 MHz / 0x4B machine (hw_buzzer_write's value on 06.34) and
    // its inverse.
    assert_eq!(buzzfreq_word(1000, 13_000_000, 0x4B), 2099);
    u.reg[0x18] = 2099;
    u.reg[0x13] = 0x49;
    u.reg[0x10] = 0x0087;
    let b = u.buzzer(1_000_000);
    assert!(b.on && b.pwm == 9 && b.word == 2099, "{b:?}");
    assert!((999_700..=1_000_100).contains(&b.freq_mhz), "{b:?}");
    // Over the range a ringer uses, the tone is what the firmware's arithmetic can ask for. It divides the CBUS
    // clock by f in integers, so it programs cbus / floor(cbus / f), less the truncation of its 14-bit word (0.12 %
    // at 200 Hz): within 0.2 % of that, and within 1 % of f up to 7 kHz.
    for f in (200u32..=7000).step_by(97) {
        u.reg[0x18] = buzzfreq_word(f, 13_000_000, 0x4B);
        let b = u.buzzer(1_000_000);
        let got = f64::from(b.freq_mhz) / 1000.0;
        let asked = 1_000_000.0 / f64::from(1_000_000 / f);
        assert!(
            got > asked * 0.998 && got < asked * 1.002,
            "buzzer round trip at {f} Hz: {got}"
        );
        assert!(
            got > f64::from(f) * 0.99 && got < f64::from(f) * 1.01,
            "buzzer near {f} Hz: {got}"
        );
    }
    u.reg[0x10] = 0x0007; // bit 7 off: silent
    let b = u.buzzer(1_000_000);
    assert!(!b.on && b.freq_mhz == 0, "{b:?}");
    u.reg[0x10] = 0x0087;
    u.reg[0x18] = 0; // no word: silent
    assert!(!u.buzzer(1_000_000).on);

    // The section round trip: the twin's pins read the same.
    u.reg[0x18] = 2099;
    let mut twin = zeroed();
    let _ = round_trip_bytes("uem", &mut u, &mut twin);
    assert_eq!(twin.lights(), u.lights());
    assert_eq!(twin.vibra(), u.vibra());
    assert_eq!(twin.buzzer(1_000_000), u.buzzer(1_000_000));
    assert!(twin.buzzer(1_000_000).on);
}

/// On the UEM the codec control the UPP's codec interface reads is `AudioCtrlR` itself, for every value: the paths
/// and the microphone's fields as the six builds write them.
#[test]
fn the_codec_control_is_audioctrlr_on_the_uem() {
    use ngfxe_pmic_uem::{audio, reg};
    let mut u = zeroed();
    assert_eq!(u.codec_control(), 0);
    // RH-20 04.08's start-up beep, its recorder (both paths, the microphone's alone, stopped) and a value of every bit
    for v in [0x1000u16, 0x1DC7, 0x3DC7, 0x2DCF, 0x0DCF, 0xFFFF, 0x8001] {
        u.reg[reg::AUDIO_CTRL] = v;
        assert_eq!(u.codec_control(), v);
    }
    // nothing else of the file moves it: the UEM's device has no second file
    u.reg[reg::AUDIO_CTRL] = audio::CODEC_ON;
    u.reg[0x15] = 0x00C0;
    assert!(u.uemek().is_none());
    assert_eq!(u.codec_control(), audio::CODEC_ON);
}
