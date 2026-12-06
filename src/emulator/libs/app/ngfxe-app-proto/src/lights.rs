// SPDX-License-Identifier: MPL-2.0

//! The phone's lights as the page sees them: which lights the phone has, sent once with its face ([`FaceLight`],
//! [`Face::lights`](crate::face::Face::lights)), and what they do, in a small event of its own ([`LightsReport`], the
//! protocol's `lights` event): each light's level at the end of a window, its highest in the window and its mean over
//! it, three bytes a light, at most every 20 ms of host time and only after a change (`ngfxe_app_driver::driver`). A
//! phone without lights of its own lists its display's and keypad's; the stage's Phone lights (stored `lights`) is
//! offered where a face lists a light that signals ([`FaceLight::signals`]).

use serde::{Deserialize, Serialize};

/// What a light is for (the machine's `LightKind`, as data).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FaceLightKind {
    /// Behind a display.
    #[default]
    Display,
    /// Behind the keys.
    Keypad,
    /// A light that signals: an indicator, the lights along a phone's sides that flash to a ringing tone.
    Signal,
    /// A light to see by: a torch, a camera's flash.
    Torch,
    /// A light of a cover put on the phone.
    Cover,
}

/// Which face or edge of the phone a light shines from, as a person holding it upright sees it from the front.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FaceEdge {
    /// The front.
    #[default]
    Front,
    /// The left edge.
    Left,
    /// The right edge.
    Right,
    /// The top edge.
    Top,
    /// The bottom edge.
    Bottom,
    /// The back.
    Back,
}

/// One of the phone's lights as its face lists it (the board's list, `ngfxe_desc::light`): its name, what it is for,
/// the group it glows with on the phone's picture, its LEDs, its colour, where it shines and whether it signals.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FaceLight {
    /// Its name on the board (`display`, `keypad`, `grip.upper-left.red`).
    pub id: String,
    /// What it is for.
    pub kind: FaceLightKind,
    /// The group it glows with (`grip.upper-left`): a place on the phone's picture, which a skin's light shape names.
    pub group: String,
    /// How many LEDs light together; 0: the board does not say.
    pub leds: u8,
    /// Its colour at full level, sRGB; null: white.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub rgb: Option<[u8; 3]>,
    /// Where it shines: a face or an edge of the phone.
    pub edge: FaceEdge,
    /// The span along it, percent of its length: from the top for the left and right edges, the front and the back,
    /// from the left for the top and the bottom.
    pub from: u8,
    /// Where the span ends, percent.
    pub to: u8,
    /// Whether it signals (lights the stage's Phone lights, stored `lights`).
    pub signals: bool,
}

/// A light an accessory fitted to the phone shows that the machine never drives (a clip-on cover's LEDs, illustrating
/// what the cover does; [`Face::drawn_lights`](crate::face::Face::drawn_lights)). The app alone draws it (no level in
/// the lights' reports, nothing in the machine), and only on a view whose skin wears its part.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DrawnLight {
    /// Its name (`fun-shell.led-1`), distinct from every name of the face's lights and their groups.
    pub id: String,
    /// What it is for (a cover's: `cover`).
    pub kind: FaceLightKind,
    /// The group it glows with on the picture (`fun-shell`), which a skin's light shape names.
    pub group: String,
    /// Its colour at full level, sRGB; null: white.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub rgb: Option<[u8; 3]>,
    /// The part it belongs to (`fun-shell`), by the id a skin's `wears` names it by.
    pub part: String,
}

/// One light over a window, percent of its full level.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LightLevel {
    /// Its level at the window's end.
    pub now: u8,
    /// Its highest in the window: a flash shorter than the window is here.
    pub peak: u8,
    /// Its mean over the window's guest time.
    pub mean: u8,
}

/// What the phone's lights did over a window: a level each, in the face's order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LightsReport {
    /// Each of the face's lights ([`Face::lights`](crate::face::Face::lights)), in its order.
    pub levels: Vec<LightLevel>,
}
