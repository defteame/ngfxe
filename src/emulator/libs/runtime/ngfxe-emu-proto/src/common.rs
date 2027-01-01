// SPDX-License-Identifier: MPL-2.0

//! Small value types carried by the session's commands and events ([`crate::api`]): ids, accessories, output streams,
//! host paths, media slots, the RTC's backup domain, the lights. Plain data with a stable wire form.

use alloc::string::String;

use serde::{Deserialize, Serialize};

/// A phone key: its index in the board's keypad, in the order scripts list them (`ngfxe-desc`'s `Keypad::keys`). The
/// apps' key map resolves a PC key (a W3C `code`) to one of these; the session never sees PC keys. A replay log's key
/// record converts back to the key's name, so an interactive session replays as `--keys STEP:KEY:HOLD`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct KeyId(pub u16);

/// A display of the phone: 0 is the main LCD (the only one on the UPP boards).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct DisplayId(pub u8);

/// A host link: the phone's cable or air to a host tool.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LinkId(pub u8);

impl LinkId {
    /// The FBUS cable (`--fbus-tcp`, the FBUS script).
    pub const FBUS: LinkId = LinkId(0);
    /// The IrDA air in front of the phone's transceiver (`--ir-tcp`).
    pub const IR: LinkId = LinkId(1);
    /// The air around the phone's Bluetooth controller.
    pub const BT: LinkId = LinkId(2);
    /// The USB cable.
    pub const USB: LinkId = LinkId(3);

    /// How many there are.
    pub const COUNT: usize = 4;
    /// Every link, by its number.
    pub const ALL: [LinkId; LinkId::COUNT] = [LinkId::FBUS, LinkId::IR, LinkId::BT, LinkId::USB];

    /// Its place in [`LinkId::ALL`]; `None` for a number that names none.
    #[must_use]
    pub fn index(self) -> Option<usize> {
        Some(usize::from(self.0)).filter(|&i| i < LinkId::COUNT)
    }

    /// The name of the port a phone's node has for it; a phone without one has no such link.
    #[must_use]
    pub fn port(self) -> Option<&'static str> {
        self.index().map(|i| ["fbus", "ir", "bt", "usb"][i])
    }
}

/// A sensor a frontend can set while the machine runs: on the DCT-4 boards, a UEM ADC channel (the `--adc` channels).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SensorId(pub u16);

/// An accessory, by its id in a family's `shared::accessories` (`charger`, `headset`, `sim-card`). An id is final once
/// given.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AccessoryId(pub String);

/// A position a person brings the phone in, by its id in `Board::poses` (`open`, `closed`). An id is final once given.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PoseId(pub String);

/// A connector of the board, by its id in `Board::connectors`. An id is final once given.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ConnectorId(pub String);

/// An accessory at a connector, both by id: what a plug puts in or pulls out (the charger at its jack, a headset at
/// the Pop-Port, the SIM card in its holder).
///
/// On disk (a replay log's plug record, [`crate::api::Command::Plug`]) a plug is its number in [`PlugAt::RECORDED`].
/// Any other plug fails to encode. The catalogue's rules keep each of these accessories at one connector.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlugAt {
    /// The connector.
    pub connector: ConnectorId,
    /// The accessory.
    pub accessory: AccessoryId,
}

impl PlugAt {
    /// The plugs a replay log records, as (connector, accessory), each by its index: format 10's three, then format
    /// 16's five identified accessories at the Pop-Port, then format 19's dedicated headset jack, then the USB cable
    /// and a stereo headset, each of a log that names its option (`saved::named`).
    pub const RECORDED: [(&'static str, &'static str); 11] = [
        ("charger-jack", "charger"),
        ("pop-port", "headset"),
        ("sim", "sim-card"),
        ("pop-port", "identified-headset"),
        ("pop-port", "loopset"),
        ("pop-port", "handsfree"),
        ("pop-port", "car-kit"),
        ("pop-port", "music-stand"),
        ("headset-jack", "headset"),
        ("pop-port", "usb-cable"),
        ("pop-port", "stereo-headset"),
    ];

    /// The accessory `accessory` at the connector `connector`.
    #[must_use]
    pub fn new(connector: &str, accessory: &str) -> PlugAt {
        PlugAt {
            connector: ConnectorId(String::from(connector)),
            accessory: AccessoryId(String::from(accessory)),
        }
    }

    /// The number a replay log records it by ([`PlugAt::RECORDED`]); `None` if it has none.
    #[must_use]
    pub fn recorded(&self) -> Option<u32> {
        PlugAt::RECORDED
            .iter()
            .position(|(c, a)| *c == self.connector.0 && *a == self.accessory.0)
            .and_then(|i| u32::try_from(i).ok())
    }
}

/// A replay log's plug as written: a unit variant's number, in [`PlugAt::RECORDED`]'s order.
#[derive(Copy, Clone, Serialize, Deserialize)]
#[serde(rename = "Accessory")]
enum Recorded {
    Charger,
    Headset,
    SimCard,
    IdentifiedHeadset,
    Loopset,
    Handsfree,
    CarKit,
    MusicStand,
    HeadsetJack,
    UsbCable,
    StereoHeadset,
}

impl Recorded {
    /// In [`PlugAt::RECORDED`]'s order.
    const ALL: [Recorded; 11] = [
        Recorded::Charger,
        Recorded::Headset,
        Recorded::SimCard,
        Recorded::IdentifiedHeadset,
        Recorded::Loopset,
        Recorded::Handsfree,
        Recorded::CarKit,
        Recorded::MusicStand,
        Recorded::HeadsetJack,
        Recorded::UsbCable,
        Recorded::StereoHeadset,
    ];
}

impl Serialize for PlugAt {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Some(r) = self.recorded().and_then(|i| Recorded::ALL.get(i as usize).copied()) else {
            return Err(serde::ser::Error::custom(alloc::format!(
                "the {} at the {} has no record in a replay log",
                self.accessory.0,
                self.connector.0
            )));
        };
        r.serialize(s)
    }
}

impl<'de> Deserialize<'de> for PlugAt {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<PlugAt, D::Error> {
        let (c, a) = PlugAt::RECORDED[Recorded::deserialize(d)? as usize];
        Ok(PlugAt::new(c, a))
    }
}

/// What a plug does. `Toggle` is resolved against the machine's state at the step it is applied, so the display and
/// the machine cannot disagree.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PlugAction {
    /// In if it is out, out if it is in.
    Toggle,
    /// Plug it in (a no-op when it is in).
    In,
    /// Pull it out (a no-op when it is out).
    Out,
}

/// The process stream a line is printed to.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Stream {
    /// `stdout`.
    Stdout,
    /// `stderr`.
    Stderr,
}

/// A path on the host as the user wrote it: data only, never opened by a library. The frontend reads what it names and
/// hands the bytes over as a session input.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct HostPath(pub String);

impl HostPath {
    /// The path as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for HostPath {
    fn from(s: &str) -> Self {
        HostPath(String::from(s))
    }
}

/// The key a media set supplies a slot under, `<node>.<slot>`: `upp.nor` for the UPP boards' only medium
/// (`ngfxe-desc`'s `MediaSlot`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MediaSlot(pub String);

/// The RTC's backup domain, kept between runs in the file `--rtc` names
/// (`docs/reference/known-limitations.md#the-table`, `uem`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct RtcState {
    /// The RTC counter: days × 86,400 + the time of day.
    pub seconds: u64,
    /// `RTCMAR`, the alarm's minutes.
    pub mar: u8,
    /// `RTCHAR`, the alarm's hours.
    pub har: u8,
    /// `RTCCALR`, the calibration.
    pub cal: u8,
}

/// One change of a light's level (the machine's `LightEdge`), at the exact step it happened.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct LightChange {
    /// The step count when it changed.
    pub step: u64,
    /// The light, by its name on the board (`display`, `keypad`, `grip.upper-left.red`).
    pub light: String,
    /// Its level from that step on, percent of its full level.
    pub level: u8,
}

/// The phone's lights, as its outputs drive them.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Lights {
    /// The display's light.
    pub display: bool,
    /// The keypad's light.
    pub keypad: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_found_by_its_number_and_named_by_its_port() {
        let ports = LinkId::ALL.map(LinkId::port);
        assert_eq!(ports, ["fbus", "ir", "bt", "usb"].map(Some));
        assert!((0..).zip(LinkId::ALL).all(|(i, l)| l.index() == Some(i)));
        assert_eq!((LinkId(4).index(), LinkId(4).port()), (None, None));
    }
}
