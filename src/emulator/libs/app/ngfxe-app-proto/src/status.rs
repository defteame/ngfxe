// SPDX-License-Identifier: MPL-2.0

//! The machine at a glance as the session driver reports it ([`PhoneStatus`], the protocol's `status` event), and the
//! screen's dimming ([`dim_factor`]). The driver fills a [`PhoneStatus`] after each slice (on the desktop's core
//! thread, in the web's worker); the page only words it (`src/emulator/apps/ngfxe-app-ui/src/model/status/status.ts`).

#![cfg_attr(
    feature = "ts",
    allow(
        clippy::large_stack_frames,
        reason = "ts-rs's derive builds a large type's declaration in one frame (PhoneStatus, 24-28 KiB); the feature \
                  is the generator's alone"
    )
)]

use serde::{Deserialize, Serialize};

/// The SIM holder.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SimHolder {
    /// No card fitted at all (`--sim none`).
    #[default]
    None,
    /// A card in the holder.
    In,
    /// The card out of the holder.
    Out,
}

/// The phone's compass as the status shows it: what its software is doing with the part.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CompassView {
    /// No compass: the board fits none.
    #[default]
    None,
    /// Powered down: the phone's compass application is closed.
    Off,
    /// Calibrating: the phone asks to be turned.
    Calibrating,
    /// Measuring: calibrated, reading the heading.
    Measuring,
}

/// The network as the status shows it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum NetView {
    /// No cell on the air (`--net off`).
    #[default]
    Off,
    /// A cell; the phone not registered yet.
    Searching,
    /// Registered on the cell.
    Registered,
}

/// The call as the network sees it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CallView {
    /// No call.
    #[default]
    None,
    /// A call for the phone is ringing.
    Ringing,
    /// The phone is calling out.
    Calling,
    /// A call is up.
    Active,
    /// A call is up and the phone has it on hold.
    Held,
    /// The call is being cleared.
    Clearing,
}

/// The machine at a glance, for the window.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneStatus {
    /// The UEM keeps the phone on.
    pub powered: bool,
    /// The display in sight has shown a picture since the phone was switched on: until then it is blank, or cleared to
    /// one colour.
    #[serde(default)]
    pub drawn: bool,
    /// The light behind the display in sight, percent: its LEDs' level, or, on a phone whose software usually lights them
    /// at less than their full level, its share of that usual level (100 above it).
    pub display_light: u8,
    /// The keypad LEDs' level, percent.
    pub keypad_light: u8,
    /// The vibra runs.
    pub vibra: bool,
    /// Its level, 0..15.
    pub vibra_level: u8,
    /// Anything is audible on the mixer.
    pub sound: bool,
    /// The loudest voice's frequency, hertz, as the phone's sound model names it (its inspector's `sound.pitch`, not
    /// part of the user's surface); 0: none named.
    pub sound_hz: u32,
    /// A charger is in.
    pub charger: bool,
    /// The charge switch passes the charger's current.
    pub charging: bool,
    /// A headset is in.
    pub headset: bool,
    /// The headset's button is held.
    pub hook: bool,
    /// A USB cable is in.
    #[serde(default)]
    pub usb_cable: bool,
    /// The SIM holder.
    pub sim: SimHolder,
    /// What is in each of the phone's connectors, in the face's order (`Face::connectors`): the accessory's id, or null
    /// where empty; what the *Phone* menu's accessory items and the configuration's rows show.
    #[serde(default)]
    pub attached: Vec<Option<String>>,
    /// VBAT by the phone's default calibration, mV.
    pub vbat_mv: u32,
    /// A Li-ion cell (`--battery`), else VBAT pinned.
    pub battery_cell: bool,
    /// The cell's charge, ‰.
    pub battery_permille: u32,
    /// The network.
    pub net: NetView,
    /// What the phone receives, dBm.
    pub net_dbm: i32,
    /// The cell's name.
    pub net_name: String,
    /// The call.
    pub call: CallView,
    /// The other party.
    pub call_peer: String,
    /// The other call beside it: waiting, being made, or on hold.
    #[serde(default)]
    pub other_call: CallView,
    /// Its other party.
    #[serde(default)]
    pub other_call_peer: String,
    /// Whether the network can ask the phone where it is (*Position request*): false where it sends no such request, or
    /// the phone told it that its software takes none; `None` until the phone told.
    #[serde(default)]
    pub takes_positions: Option<bool>,
    /// Machine time since the session opened, milliseconds.
    pub guest_ms: u64,
    /// The step count.
    pub steps: u64,
    /// Machine time per wall time over the last second or more, percent (0: not measured yet).
    pub speed_pct: u32,
    /// Guest time stopped.
    pub paused: bool,
    /// Not paced: as fast as it goes.
    pub fast: bool,
    /// Offscreen (a `--shot` rendering): never paced.
    pub offscreen: bool,
    /// The phone keys down, by their index in the face's `names`, in order (the translator's view).
    pub keys_down: Vec<u16>,
    /// The position the phone is in, by its index in the face's `poses`, as the machine has it: its lid may have moved by
    /// a snapshot loaded. Omitted on a phone of one shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pose: Option<u32>,
    /// Whether the telephone is on, on a phone whose power key switches that alone (`Face::power_key`): the rest of it
    /// runs either way, and `powered` says so. Omitted as long as its modem has not told, while a start is switching it
    /// on, and on every other phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub telephone: Option<bool>,
    /// How far a start that switches the telephone on is, permille of the time it takes, by the phone's own time: 1000
    /// until the display in sight has shown a picture too. Omitted once it is over, or the telephone is off after all,
    /// and on every other phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub starting: Option<u16>,
    /// Whether the phone is switched off, on a phone whose processors run on then and `powered` says so: its display
    /// sleeps, and the power key brings it back without a start. Omitted on every other phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub switched_off: Option<bool>,
    /// The host camera the phone sees live, by name, while it does (the window shows it).
    pub live_camera: Option<String>,
    /// The host microphone the phone hears live, by name, while it does (the window shows it).
    pub live_mic: Option<String>,
    /// The phone uses its camera now (its viewfinder, a still), held in machine time (a sustained stream of pictures,
    /// never one): a page that asks for the camera on demand then asks the host for it. Reported only for a phone whose
    /// options ask (`ask`).
    #[serde(default)]
    pub camera_in_use: bool,
    /// The phone listens to its microphone now (a call, the voice recorder, a voice tag), held like the camera's use.
    /// Reported only for a phone whose options ask.
    #[serde(default)]
    pub mic_in_use: bool,
    /// The loudest sample the phone read from its microphone since the last status (0 to 32,768: silence, or not
    /// listening), its own sound or the live one: a level meter's value. It sends no status by itself; each status
    /// carries the loudest since the previous one.
    #[serde(default)]
    pub mic_level: u16,
    /// The internet through this computer (`--net internet=host`), while the phone has it: what the host has fetched
    /// for it.
    #[serde(default)]
    pub internet: Option<Box<InternetView>>,
    /// Why the phone's state is not being kept now (its keep did not open, or storage refused it): what the bar's mark
    /// shows meanwhile. Empty while the state is kept.
    #[serde(default)]
    pub not_kept: String,
    /// The browser deleted the phone's files under it: nothing of it is kept any more, no snapshot brings it back, and
    /// it is gone once it stops.
    #[serde(default)]
    pub files_gone: bool,
    /// The phone's memory card as it was at this start could not be kept beside its replay: a snapshot saved in this run
    /// won't open later. The Snapshots section says so over its list.
    #[serde(default)]
    pub card_not_kept: bool,
    /// Why the phone's sound is heard nowhere now: this computer has no sound output, or none that opens. Empty while
    /// it has one, and in a browser, which has its own say.
    #[serde(default)]
    pub no_sound: String,
    /// Why the system the core runs on refused the code translator, so the phone's code is interpreted and may be slow;
    /// left out where the translator runs, or none was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub xlat_refused: Option<String>,
    /// The PC tools' links: what each is doing.
    #[serde(default)]
    pub links: crate::links::LinksView,
    /// The phone's compass, where it has one: whether it is calibrating (the page asks the person to turn the phone).
    #[serde(default)]
    pub compass: CompassView,
    /// How long the phone's processors have run on other cores of the host's, machine time in milliseconds, all of them
    /// together; omitted where none has. It sends no status by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub second_core_ms: Option<u64>,
    /// How often a DSP of the phone has left out an instruction whose effect ngfxe does not know: a sound or a film may
    /// be wrong then. It counts since the phone's start, and a snapshot keeps the count. Omitted while it has left out
    /// none. It sends no status by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub dsp_left_out: Option<u64>,
}

/// What the host has done for the phone's internet: the launchers' status.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct InternetView {
    /// Where the pages come from, for people: this computer, ngfxe's relay, a canned internet.
    pub through: String,
    /// The operator's gateway passes pages on as their sites served them (`--net content=served`); false: adapted for
    /// the phone. The session's setting, reported with what the host fetched.
    #[serde(default)]
    pub as_served: bool,
    /// Requests the phone's gateway made.
    pub requests: u64,
    /// Requests answered.
    pub answered: u64,
    /// Octets of the pages fetched.
    pub octets: u64,
    /// The last failure, until a page comes again.
    pub last_error: Option<String>,
}

/// The screen as its light leaves it: an unlit transflective panel is still readable, only darker (40 % at no light to
/// 100 % at full); a switched-off phone is unlit. A rendering choice, not a measurement; screenshots are never dimmed.
#[must_use]
pub fn dim_factor(powered: bool, display_light: u8) -> u32 {
    let light = if powered { u32::from(display_light.min(100)) } else { 0 };
    40 + 60 * light / 100
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What few phones have is in no other phone's status: a page finds the field only where there is something to say.
    #[test]
    fn a_status_leaves_out_what_the_phone_has_not() {
        let fields = |s: &PhoneStatus| serde_json::to_value(s).expect("JSON");
        let plain = fields(&PhoneStatus::default());
        for name in ["dsp_left_out", "second_core_ms", "switched_off"] {
            assert!(plain.get(name).is_none(), "{name}");
        }
        let s = PhoneStatus {
            dsp_left_out: Some(3),
            switched_off: Some(false),
            ..PhoneStatus::default()
        };
        assert_eq!(fields(&s)["dsp_left_out"], 3);
        assert_eq!(fields(&s)["switched_off"], false);
    }

    #[test]
    fn the_screen_dims_with_its_light() {
        assert_eq!(dim_factor(true, 100), 100);
        assert_eq!(dim_factor(true, 0), 40);
        assert_eq!(dim_factor(false, 100), 40);
        assert_eq!(dim_factor(true, 50), 70);
    }
}
