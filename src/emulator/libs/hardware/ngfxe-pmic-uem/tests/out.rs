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

/// The UEMCLite's one light, its buzzer and its vibra in the words the Nokia 1600's 7.02 writes.
#[test]
fn the_uemclite_s_outputs() {
    let mut u = Uem::new(Backend::UemcLite, 1_000_000).unwrap();
    // the light's level alone switches it; the upper half and the UEMK's DriverR bits say nothing
    for (percent, word, level) in [(0i32, 0x0000u16, 0u8), (50, 0x0007, 46), (100, 0x000F, 100)] {
        assert_eq!(
            i32::from(word),
            (16 * percent - 50) / 100,
            "the firmware's level for {percent} %"
        );
        u.reg[0x0F] = word;
        assert_eq!(
            u.lights(),
            ngfxe_pmic_uem::Lights {
                dlight: level,
                ..Default::default()
            }
        );
    }
    u.reg[0x0F] = 0x00F0;
    u.reg[0x10] = 0x0087;
    assert_eq!(u.lights(), ngfxe_pmic_uem::Lights::default());
    // the buzzer: the word and the PWM first, then bit 14 of the word's register
    let word = buzzfreq_word(1000, 13_000_000, 0x4B);
    u.reg[0x13] = 0x0049;
    u.reg[0x18] = word;
    assert!(!u.buzzer(1_000_000).on, "the UEMK's switch does not sound it");
    u.reg[0x18] = word | 0x4000;
    let b = u.buzzer(1_000_000);
    assert!(b.on && b.pwm == 9 && b.word == word, "{b:?}");
    assert!((999_700..=1_000_100).contains(&b.freq_mhz), "{b:?}");
    u.reg[0x18] = 0x4000;
    assert!(!u.buzzer(1_000_000).on, "no word: silent");
    // the vibra: level 6, level 15, off
    for (v, on, level) in [(0x006Bu16, true, 6u8), (0x000D, true, 15), (0x0063, false, 6)] {
        u.reg[0x11] = v;
        let r = u.vibra();
        assert_eq!((r.on, r.level), (on, level), "VCLKR={v:#06x}");
    }
}

/// On a board whose lights follow the level as it is, 15 is full and 0 is dark, whatever `DriverR` bit 0 says. On the
/// others the bit switches them and 15 is dark.
#[test]
fn a_board_s_lights_can_follow_the_level_alone() {
    for by_level in [false, true] {
        let mut u = zeroed();
        u.set_light_by_level(by_level);
        for (driver, word, level) in [(0, 0x0F, 100), (0, 0x08, 53), (0, 0x00, 0), (1, 0x0F, 100)] {
            (u.reg[0x10], u.reg[0x0F]) = (driver, word);
            assert_eq!(
                u.lights().dlight,
                if by_level { level } else { 0 },
                "{driver} {word:#x}"
            );
        }
        (u.reg[0x10], u.reg[0x0F]) = (1, 0x00);
        assert_eq!(u.lights().dlight, if by_level { 0 } else { 100 });
    }
}

/// On a board whose KLIGHT is lit at any level (the 1100's torch), a level above 0 lights it full whatever `DriverR`
/// bit 1 says, and the display light is left as it was: 08.11 writes `0x00FF` and then `0x001F` with the bit clear,
/// and `0x000F` to put it out \[C:run\]. On the others the bit switches it and its level is written inverted.
#[test]
fn a_board_s_klight_can_be_lit_by_any_level() {
    for by_level in [false, true] {
        let mut u = zeroed();
        u.set_light_by_level(true);
        u.set_klight_by_level(by_level);
        // (DriverR, DriverPWMR, KLIGHT lit at any level, KLIGHT switched by bit 1 and written inverted)
        for (driver, word, level, switched) in [
            (0, 0x00FF, 100, 0),
            (0, 0x001F, 100, 0),
            (0, 0x007F, 100, 0),
            (0, 0x000F, 0, 0),
            (2, 0x00FF, 100, 0),
            (2, 0x000F, 0, 100),
        ] {
            (u.reg[0x10], u.reg[0x0F]) = (driver, word);
            let l = u.lights();
            assert_eq!(l.dlight, 100, "{driver} {word:#x}");
            assert_eq!(l.klight, if by_level { level } else { switched }, "{driver} {word:#x}");
        }
    }
}

/// A board that wires its FM receiver to MIC3 hears the station by the MIC3 route on a UEMK_EDGE too, and not by the
/// chip's own; a board with the receiver on the chip's own input the reverse (the 2300's 08.11 opens `0x7234`, the
/// 6220's 06.34 `0x00DC`).
#[test]
fn a_board_with_its_receiver_on_mic3_is_heard_by_the_mic3_route() {
    for mic3 in [false, true] {
        let mut u = zeroed();
        u.set_fm_by_mic3(mic3);
        for (word, by_mic3, by_own) in [
            (0x7234, true, false),
            (0x723A, true, false),
            (0xF234, true, false),
            (0x00DC, false, true),
            (0x30DC, false, false),
            (0x1BDC, false, false),
            (0x7CAC, false, false),
        ] {
            u.reg[ngfxe_pmic_uem::reg::AUDIO_CTRL] = word;
            assert_eq!(
                u.fm_route(),
                if mic3 { by_mic3 } else { by_own },
                "mic3={mic3} AudioCtrlR={word:#06x}"
            );
        }
        // the station's level: the route's amplifiers on a MIC3 board, as it comes on the chip's own input
        u.reg[ngfxe_pmic_uem::reg::AUDIO_CTRL] = 0x7234;
        let loud = u.fm_gain();
        u.reg[ngfxe_pmic_uem::reg::AUDIO_CTRL] = 0x723A;
        let soft = u.fm_gain();
        assert_eq!(soft < loud, mic3, "mic3={mic3}: {loud} then {soft}");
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

/// The radio's ten volumes on the Nokia 8310, as 06.20 writes them from the quietest to the loudest: each is heard
/// louder than the one before, and the loudest plays the station as it comes.
#[test]
fn the_early_uem_s_radio_volumes_differ() {
    let mut u = Uem::new(Backend::Uem44, 1_000_000).unwrap();
    let heard = [
        0x720Fu16, 0x723F, 0x726F, 0x729F, 0x72AE, 0x72AC, 0x72AA, 0x72A8, 0x72A6, 0x72A4,
    ]
    .map(|word| {
        u.reg[ngfxe_pmic_uem::reg::AUDIO_CTRL] = word;
        assert!(u.fm_route(), "AudioCtrlR={word:#06x}");
        f64::from(u.fm_gain())
    });
    assert_eq!(heard[9], 65_536.0);
    for pair in heard.windows(2) {
        // 3.5 dB is 1.496 times as loud, 4.5 dB 1.679 times
        let step = pair[1] / pair[0];
        assert!((1.49..1.69).contains(&step), "{step:.3} times between {pair:?}");
    }
    // nothing is louder than the station itself
    u.reg[ngfxe_pmic_uem::reg::AUDIO_CTRL] = 0x72F0;
    assert_eq!(u.fm_gain(), 65_536);

    // the later companion plays it as it comes, whatever the two fields hold
    let mut later = zeroed();
    for word in [0x00DC, 0x00D9, 0x000F] {
        later.reg[ngfxe_pmic_uem::reg::AUDIO_CTRL] = word;
        assert!(later.fm_route());
        assert_eq!(later.fm_gain(), 65_536);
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

/// A UEM whose board records its own microphone's gain: the input is silence while nothing is on it, and the gain is
/// the reference where the phone sets the board's.
#[test]
fn the_uem_s_microphone_is_the_one_connected() {
    use ngfxe_pmic_uem::{audio, reg};
    let mut u = zeroed();
    u.set_mic_gain(Some(12));
    // the internal microphone in a recording, then MIC2 with no headset
    u.reg[reg::AUDIO_CTRL] = 0x3DC7;
    assert_eq!(u.codec_control(), 0x3DC7);
    u.reg[reg::AUDIO_CTRL] = 0x3BD7;
    assert_eq!(u.codec_control(), 0x3BD7 & !audio::MIC_SEL);
    assert_eq!(u.codec_control_with(true), 0x3BD7, "one on the accessory line");
    u.headset_present = true;
    assert_eq!(u.codec_control(), 0x3BD7, "a headset's microphone, a step louder");
}

/// The phone listens to a microphone while the converter is on with one's input selected: in a call and a recording, on
/// a headset too, and not with its radio on, whose sound passes the same converter on the loudspeaker. The values are
/// `AudioCtrlR`'s as the software leaves it \[C:run\].
#[test]
fn a_radio_is_no_microphone_on_the_uem() {
    let mut u = zeroed();
    for gain in [None, Some(12)] {
        u.set_mic_gain(gain);
        for (what, v, want) in [
            ("at rest", 0u16, false),
            ("the recorder, its tone and then the microphone alone", 0x3DC7, true),
            ("the recorder", 0x2DCF, true),
            ("the recorder stopped", 0x0DCF, false),
            ("the 7710 ringing with a headset in", 0x1BE6, false),
            ("its call on the headset", 0x3BE6, true),
            ("its call at the phone", 0x3DC5, true),
            ("its radio on the headset", 0x32E6, false),
            ("its radio on the loudspeaker", 0x33E6, false),
            ("its radio back after a call", 0x30E6, false),
            ("the 8310's radio", 0x72AC, false),
            ("the 6220's radio on a headset", 0x00DC, false),
        ] {
            u.reg[ngfxe_pmic_uem::reg::AUDIO_CTRL] = v;
            assert_eq!(u.microphone_on(), want, "{what}: {v:#06X}");
        }
    }
    // the 1600's own microphone is on another input, where the UEM's phones have none
    for (backend, want) in [(Backend::UemcLite, true), (Backend::UemkEdge, false)] {
        let mut u = Uem::new(backend, 1_000_000).unwrap();
        for (v, want) in [(0xF577, want), (0xF077, false), (0x7234, false), (0, false)] {
            u.reg[ngfxe_pmic_uem::reg::AUDIO_CTRL] = v;
            assert_eq!(u.microphone_on(), want, "{backend:?}: {v:#06X}");
        }
    }
}
