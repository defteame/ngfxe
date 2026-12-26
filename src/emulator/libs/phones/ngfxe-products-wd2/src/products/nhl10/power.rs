// SPDX-License-Identifier: MPL-2.0

//! D190 and its connections. The readings describe a charged BL-5C with no accessory inserted.

use ngfxe_desc::companion::uem::{
    AdcReading, AdcScale, ChargerLevels, HeadsetLevels, LightOutput, LightRouting, MicGain, SoundOutput, StatusBits,
    UemSetup, VolumeRef,
};
use ngfxe_desc::light::{self, Light, LightKind, LightPlace, LightSource, PmicLight};
use ngfxe_desc::{Companion, CompanionSetup, Endpoint, Ev, Fact, Link, LinkKind, NetRole};
use ngfxe_parts::uem;

const fn net(role: NetRole, die: &'static str, pin: &'static str) -> Link {
    Link {
        kind: LinkKind::Net(role),
        a: Endpoint::Soc(die),
        b: Endpoint::Companion(0, pin),
        ev: Ev::d(
            "doc:nhl10/Schematics_4.0 pp. 2–3 (D100 and D190), the same nine start-up tests as 4.0421.4 \
             [C:fw]. The connections use the modelled UEMK loop pins",
        ),
    }
}

pub(super) static NETS: [Link; 15] = [
    net(NetRole::Signal, "EarData", "EARDATA"),
    net(NetRole::Signal, "MicData", "MICDATA"),
    net(NetRole::Signal, "TxID", "TXID"),
    net(NetRole::Signal, "RxID", "RXID"),
    net(NetRole::Signal, "TxQD", "TXQD"),
    net(NetRole::Signal, "RxQD", "RXQD"),
    net(NetRole::Signal, "AuxDa", "AUXD"),
    net(NetRole::Signal, "UEMInt", "UEMINT"),
    net(NetRole::Signal, "SleepX", "SLEEPX"),
    net(NetRole::Signal, "SleepClk", "SLEEPCLK"),
    net(NetRole::Signal, "SIMCLK", "SIMCLKI"),
    net(NetRole::Signal, "SIMIODa", "SIMIODAI"),
    net(NetRole::Signal, "SIMIOCTRL", "SIMIOCTRL"),
    net(NetRole::MbusTx, "MBusTx", "MBUSTX"),
    net(NetRole::MbusRx, "MBusRx", "MBUSRX"),
];

const CELL: &str = "doc:nhl10/Iss4/07-nhl10-sysmod p. 12 and doc:nhl10/Schematics_4.0 p. 2 (BL-5C, 75 kOhm \
                    BSI and 47 kOhm thermistor). The WD2 charged-cell readings stand in pending measurements [S]";
const PLUG: &str = "survey:boards (the levels on other UEMK boards stand in for the inputs with no charger and no \
                    headset's button on X381)";
/// A headset's readings on the button's line: another board's, inside this software's windows.
const BUTTON: &str = "survey:boards (a UEM board's HookInt with a headset in, its button up and down, by the \
                      microphone's bias); V 5.53.0's accessory server takes a count of 0x0276 to 0x0308 for a \
                      headset, at 0x52A574B2, and 0x015C to 0x01F1 for its button down, at 0x52990784 and 0x52990A0E \
                      [C:fw]; this board's own readings are not taken [S]";
const CHARGER: &str = "doc:nhl10/Iss4/07-nhl10-sysmod p. 11 (the ACP-12 and the LCH-12), its plate 5.7 V and 800 mA \
                       [W], which charges a BL-5C in an hour and a half by Nokia's user guides [W]; by V 5.53.0's own \
                       values (from 0x52AC99E4: 6.0132 times a reading's mV for VCHAR, 0.3968 mA a mV for ICHAR) \
                       0x0156 is 5,697 mV and 0x02DB 800 mA; the charger's identification wants an average VCHAR of \
                       5250 to 9550 mV, at 0x52992EA0, and an ICHAR of 170 to 930 mA, at 0x52992EFA [C:fw]";
/// X381's switch joins HEADINT to the HF line until a plug opens it.
const JACK: &str = "doc:nhl10/Iss4/07-nhl10-sysmod p. 16 (under 0.8 V with no plug in, by the HF line's pull-down; \
                    pulled up to 2.7 V with a plug in), at the counts of the 8310's connector, the same kind [D]; the \
                    accessory server takes a count above 0x2E0 for a plug (V 5.53.0 at 0x5298FF8E) [C:fw]";
const SCALE: &str = "survey:wd2-6600: V 5.53.0's own values, laid from 0x52AC99E4, used with no calibration in the \
                     permanent memory (8 mV + 2.7469 mV a count of a reading, then 2,518 mV + 1.0474 times that of \
                     VBAT and 0.3968 mA a mV of ICHAR: the 7610's table with this phone's numbers) [C:fw]";
const LIGHTS_SOURCE: &str = "doc:nhl10/Schematics_4.0 p. 5 (D140 enabled from DLIGHT through V164, N140 by CALLED1)";

/// HEADINT's count with nothing in the connector, and with a plug in it.
const JACK_EMPTY: u16 = 0x0126;
const JACK_PLUGGED: u16 = 0x03F0;

const fn sample(channel: u8, value: u16, source: &'static str) -> AdcReading {
    AdcReading {
        channel,
        value,
        ev: Ev::s(source),
    }
}

static SETUP: UemSetup = UemSetup {
    adc: &[
        sample(12, 0x0228, CELL),
        sample(6, 0x01B6, CELL),
        sample(1, 0x0147, CELL),
        AdcReading {
            channel: 5,
            value: JACK_EMPTY,
            ev: Ev::d(JACK),
        },
        sample(13, 0x03F5, PLUG),
    ],
    charger: ChargerLevels {
        vchar_in: Fact::d(0x0156, CHARGER),
        vchar_out: Fact::s(0x0002, PLUG),
        ichar_on: Fact::d(0x02DB, CHARGER),
        ichar_off: Fact::s(0x0004, PLUG),
    },
    headset: HeadsetLevels {
        detect_in: Fact::d(JACK_PLUGGED, JACK),
        detect_out: Fact::d(JACK_EMPTY, JACK),
        hook_open: Fact::s(0x03F5, PLUG),
        hook_up: Fact::s(0x0296, BUTTON),
        hook_down: Fact::s(0x0195, BUTTON),
    },
    backup: Fact::s(
        StatusBits {
            set: 0x0800,
            clear: 0x0020,
        },
        "survey:boards (charged backup cell on other UEMK boards)",
    ),
    lights: Fact::c(
        LightRouting {
            display: LightOutput::Dlight,
            keypad: LightOutput::Called1,
        },
        LIGHTS_SOURCE,
    ),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: Some(MicGain {
        call: Fact::c(13, SOUND_RUN),
        clip: None,
    }),
    earpiece_below_db: Some(Fact::s(6, EARPIECE)),
    volume: &VOLUME,
    scale: Some(Fact::c(
        AdcScale {
            vbat_uv: 2_526_379,
            vbat_uv_per_count: 2_877,
            ichar_ua: 3_174,
            ichar_ua_per_count: 1_090,
        },
        SCALE,
    )),
    radio: &[],
};

/// Where the board's gains and volumes were read.
const SOUND_RUN: &str = "ngfxe:src/emulator/apps/ngfxe-cli (`ngfxe run --uem-log 0x15-0x18` on 5.53.0 from its idle \
                         screen: a key, a call answered at the defaults on the phone, on its loudspeaker and through a \
                         headset; the recorder recording and playing, with the headset and without). The microphone's \
                         gain code is 13 in a call on the phone's own microphone and while it records, 15 on the \
                         headset's [C:run]";

/// Why the earpiece is heard below the other outputs.
const EARPIECE: &str = "ngfxe:src/emulator/libs/hardware/ngfxe-pmic-uem/src/level.rs (chosen as the 6230's: a \
                        call on the loudspeaker is to stand out from one at the ear; the levels of the 6600's earpiece \
                        and loudspeaker are in no document read, and the loudspeaker has an amplifier of its own) [S]";

/// The 6600's sounds at their defaults (`ngfxe_pmic_uem::level`), as 5.53.0 writes them to `AudioCtrlR`. HF carries the
/// loudspeaker's sound while N330 is on and the headset's while it is off. The recorder plays on the loudspeaker at 1,
/// a step above the ringing tone \[C:run\].
static VOLUME: [VolumeRef; 6] = [
    VolumeRef {
        name: "key tones",
        output: SoundOutput::Ear,
        mic: Fact::c(false, SOUND_RUN),
        code: Fact::c(8, SOUND_RUN),
    },
    VolumeRef {
        name: "ringing tone",
        output: SoundOutput::Loudspeaker,
        mic: Fact::c(false, SOUND_RUN),
        code: Fact::c(2, SOUND_RUN),
    },
    VolumeRef {
        name: "a call",
        output: SoundOutput::Ear,
        mic: Fact::c(true, SOUND_RUN),
        code: Fact::c(9, SOUND_RUN),
    },
    VolumeRef {
        name: "a call on the loudspeaker",
        output: SoundOutput::Loudspeaker,
        mic: Fact::c(true, SOUND_RUN),
        code: Fact::c(6, SOUND_RUN),
    },
    VolumeRef {
        name: "a call through a headset",
        output: SoundOutput::Hf,
        mic: Fact::c(true, SOUND_RUN),
        code: Fact::c(12, SOUND_RUN),
    },
    VolumeRef {
        name: "a recording through a headset",
        output: SoundOutput::Hf,
        mic: Fact::c(false, SOUND_RUN),
        code: Fact::c(7, SOUND_RUN),
    },
];

/// The power chip, 4370825 \[C:fw: level 3/4 parts list, issue 4, D190\].
pub(super) const D190: Companion = Companion {
    part: &uem::UEMK_4_4,
    setup: CompanionSetup::Uem(&SETUP),
};

pub(super) static LIGHTS: [Light; 2] = [
    Light {
        id: light::DISPLAY,
        kind: LightKind::Display,
        group: light::DISPLAY,
        leds: 4,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::OutputLow(PmicLight::Uem(LightOutput::Dlight)),
        ev: Ev::d(LIGHTS_SOURCE),
    },
    Light {
        id: light::KEYPAD,
        kind: LightKind::Keypad,
        group: light::KEYPAD,
        leds: 0,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::Output(PmicLight::Uem(LightOutput::Called1)),
        ev: Ev::c(LIGHTS_SOURCE),
    },
];

#[cfg(test)]
mod tests {
    use super::SETUP;

    /// The accessory server's limit: a count above it is a plug in the connector (V 5.53.0 at 0x5298FF8E).
    const PLUG_ABOVE: u16 = 0x02E0;

    /// With nothing in the connector the phone finds no headset, so a call goes to the earpiece and its loudspeaker
    /// key works; with a plug in, it finds one.
    #[test]
    fn the_empty_connector_is_no_headset() {
        let empty = SETUP
            .adc
            .iter()
            .find(|a| a.channel == 5)
            .expect("HEADINT's reading")
            .value;
        let value = |f: &ngfxe_desc::Fact<u16>| f.value().expect("a level");
        assert!(empty <= PLUG_ABOVE, "{empty:#x}");
        assert_eq!(value(&SETUP.headset.detect_out), empty);
        assert!(value(&SETUP.headset.detect_in) > PLUG_ABOVE);
    }
}
