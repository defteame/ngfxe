// SPDX-License-Identifier: MPL-2.0

//! D190 and its connections. The readings describe a charged BL-5C with no accessory inserted.

use ngfxe_desc::companion::uem::{
    AdcReading, AdcScale, ChargerLevels, HeadsetLevels, LightOutput, LightRouting, StatusBits, UemSetup,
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
const PLUG: &str = "survey:boards (the levels on other UEMK boards stand in for the charger input and the \
                    headset's button on X381)";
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
        vchar_in: Fact::s(0x0174, PLUG),
        vchar_out: Fact::s(0x0002, PLUG),
        ichar_on: Fact::s(0x0180, PLUG),
        ichar_off: Fact::s(0x0004, PLUG),
    },
    headset: HeadsetLevels {
        detect_in: Fact::d(JACK_PLUGGED, JACK),
        detect_out: Fact::d(JACK_EMPTY, JACK),
        hook_open: Fact::s(0x03F5, PLUG),
        hook_up: Fact::s(0x0296, PLUG),
        hook_down: Fact::s(0x0195, PLUG),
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
    mic_gain: None,
    earpiece_below_db: None,
    volume: &[],
    scale: Some(Fact::c(
        AdcScale {
            vbat_uv: 2_526_379,
            vbat_uv_per_count: 2_877,
            ichar_ua: 3_174,
            ichar_ua_per_count: 1_090,
        },
        SCALE,
    )),
};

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
