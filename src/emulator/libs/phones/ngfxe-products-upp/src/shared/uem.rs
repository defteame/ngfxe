// SPDX-License-Identifier: MPL-2.0

//! How the GSM UPP8M boards set up their UEM: the default scenario's ADC readings, the charger and accessory levels,
//! the charged backup cell, the light routing, and the phone's own draw the battery scenario discharges at.
//!
//! Every board of the family shares them. The RM-37 board's ADC scenario is measured too: VBAT on channel 12 gives full
//! bars and no low-battery note, the detect line on channel 5 at `0x3FF` makes the radio ask for a headset and `0` lets
//! it run (\[C\] for the effects); its UEM power-up tests, BACKUP_BATT included, pass unforced. The charger and
//! accessory levels are measured on RH-20's board alone and reused: the same UEMK interface and firmware thresholds
//! \[D\]. The 7250i's boards take the 6610i's literals: the same UEMK, its 37-entry `uem_bits[]` table the 6610i's
//! byte for byte \[C:run\]. On them the 3220's UEMEK, whose first device is the UEM's file, reaches its idle screen,
//! registers and takes a call \[C:run\]; the 5140's takes them as the 3220's board does \[D\].

use ngfxe_desc::companion::uem::{AdcReading, ChargerLevels, HeadsetLevels, LightOutput, LightRouting, StatusBits};
use ngfxe_desc::{Ev, Fact};

/// The default scenario: a charged battery, nothing plugged into the accessory connector. Every other channel keeps
/// the UEM model's default, which clears the LOCAL (BSI, channel 6) and TEST (BTEMP, channel 1) start-up gates.
pub static ADC_CHARGED_NOTHING_PLUGGED: [AdcReading; 2] = [
    // VBAT: at the model's 0x0180 both builds raise "Battery low" (~160 M steps); at 0x240 or more the note never
    // appears (06.34) [C]. 0x300 is well above that [S] and reads 4584 mV by the default calibration, so a charger
    // plugged in charges for about a minute and ends in "Battery full". `--battery` replaces it with a cell that
    // charges.
    AdcReading {
        channel: 12,
        value: 0x0300,
        ev: Ev::s("survey:boards (the threshold 0x240 measured [C])"),
    },
    // The headset detect line: at 0x000 and 0x0180 the idle screen shows the headset icon; at 0x3FF (pulled up,
    // nothing plugged in) it does not.
    AdcReading {
        channel: 5,
        value: 0x03FF,
        ev: Ev::c("survey:boards (the headset icon: the effect measured)"),
    },
];

/// The charger input. VCHAR (channel 9) reads `0x0174` with a charger and `0x0002` without, the only channel that
/// changes when one is plugged in (a real-hardware capture); `0x0174` is 5818 mV by the default calibration, inside
/// the 5250..9550 mV the charger identification accepts. ICHAR (channel 10), the current through the UEM's charge
/// switch, reads `0x0004` open (the same capture) and `0x0180` = 544 mA closed, inside the manual chargers'
/// 200..850 mA and the identification's 170..930 mA.
pub const CHARGER_LEVELS: ChargerLevels = ChargerLevels {
    vchar_in: Fact::d(0x0174, "survey:boards (the window [C])"),
    vchar_out: Fact::d(0x0002, "survey:boards"),
    ichar_on: Fact::s(0x0180, "survey:boards (544 mA; the accepted ranges [C])"),
    ichar_off: Fact::d(0x0004, "survey:boards"),
};

/// The accessory connector (Pop-Port) as the ADC sees it. Channel 5 is the ACI line, also HEADINT (X101 pin 3 → R109
/// 100k to VFLASH1 → UEM HEADINT); channel 13 is HookInt. The ADC's full scale is taken as VFLASH1, 2.78 V: both
/// firmware thresholds then fall between the levels they separate (`0x27F` = 1.73 V, `0x200` = 1.39 V).
pub const HEADSET_LEVELS: HeadsetLevels = HeadsetLevels {
    detect_in: Fact::c(0x0000, "survey:boards (\"non-ACI accessory => ACI line ~0 V\")"),
    detect_out: Fact::r(0x03F0, "survey:boards (a real phone's power-on capture)"),
    hook_open: Fact::r(0x03F5, "survey:boards (the same capture)"),
    hook_up: Fact::d(0x0296, "survey:boards (1.8 V of microphone bias on a 2.78 V scale)"),
    hook_down: Fact::d(0x0195, "survey:boards (the button shorts the bias to 1.1 V)"),
};

/// A charged backup cell: BACKUP_BATT passes iff UEMStatusR bit 11 = 1 and bit 5 = 0 (both builds, `0x014482E0` /
/// `0x0127E07E`); the board fits the G300 cell on the UEM's VBACK, charged to 3.2 V. What the two bits mean is \[S\].
pub const BACKUP_CHARGED: Fact<StatusBits> = Fact::c(
    StatusBits {
        set: 0x0800,
        clear: 0x0020,
    },
    "survey:boards (the bits' meaning [S])",
);

/// DLIGHT, the firmware's display light, lights the display's LEDs and the keypad's (one white-LED boost converter
/// on one output).
pub const DLIGHT_LIGHTS_BOTH: LightRouting = LightRouting {
    display: LightOutput::Dlight,
    keypad: LightOutput::Dlight,
};

/// The phone's own draw while on (`Board::draw_ma`): the load a `--battery` cell discharges at. One unmeasured
/// stand-in for every board of the family \[S\].
pub const DRAW_MA: Fact<u32> = Fact::s(
    15,
    "survey:boards (an idle phone camped on a cell; nothing measures it)",
);
