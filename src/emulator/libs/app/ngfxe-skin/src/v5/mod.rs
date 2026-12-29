// SPDX-License-Identifier: MPL-2.0

//! `ngfxe.skin/5`, the format (`docs/formats/skin.md`): a package's manifest, `skin.json`, as types ([`Package`]), read
//! from its JSON ([`Package::parse`]: a field the format does not name refused, the numbers of outlines
//! rounded to hundredths as they are read), written as its canonical text ([`Package::to_json`]), and checked
//! ([`Package::check`], the format's rules; [`Package::fit`] and [`Package::check_faces`], a phone's face); the folder
//! or zip that holds it and its files ([`Folder`]: its files checked, an SVG picture held to the profile by [`svg`]).
//!
//! The levels. A package holds 1 to 16 [`Look`]s, all of the phones it [fits](Package::fits): a look is a picture of
//! the phone from each side ([`Kind::Picture`]: its [`View`]s), the drawn phone in its colours ([`Kind::Generic`]), or
//! a 3D model ([`Kind::Model`], named but not drawn by this version). A view is one picture of one [`Side`] in the
//! poses it names, and five lists of what it places of the phone's face, by the face's names: [`Screen`]s, [`Key`]s,
//! [`Cap`]s, [`Light`]s and [`Move`]s. Every key, cap, light, move and cutout hole has one outline, a ring of points
//! with handles ([`Outline`], the crate's [`ring`](crate::ring)); screens and the frame are boxes.
//!
//! Each picture carries its own rights ([`Rights`]: its credit, its publisher's terms or its licence, its sources),
//! since the licence rule needs them to travel with it ([`Package::check_to_ship`], [`Folder::check_to_export`]).
//!
//! The package has one free-text [`Package::description`]; no item carries a note or a mark.
//!
//! Host-free and hand-read, as the crate is: the JSON is read into a `serde_json::Value` and its fields read by hand
//! (the private `read`), not through serde's derive, whose readers would weigh some 60 KB in the web core's module.

mod check;
#[cfg(feature = "make")]
pub mod cutout;
mod fit;
mod folder;
mod read;
pub mod svg;
mod write;

pub use check::{
    ASPECT_TOLERANCE, CAP_SLACK, MAX_DESIGNATOR, SHIP_LICENCES, aspect_off, designator_ok, file_name_ok, format_of,
    licence_page, name_ok,
};
pub use fit::LookFit;
pub use folder::Folder;

pub use crate::check::{About, Line, Place, Report, ShapeKind};
pub use crate::ring::{Point, Ring};

/// The format's schema string: what a manifest's `schema` says.
pub const SCHEMA: &str = "ngfxe.skin/5";

/// The manifest's file name.
pub const MANIFEST: &str = "skin.json";

/// The first schema's manifest file (`ngfxe.skin/1`, TOML): a package holding it alone is refused as one made for an
/// older ngfxe.
pub const OLD_MANIFEST: &str = "skin.toml";

/// The repository's note beside a package's files: never part of a package, left out of a folder read and of a pack.
pub const README: &str = "README.md";

/// A zipped package's extension (without its dot).
pub const EXTENSION: &str = "ngfxe-skin";

/// The built-in Generic look's id, and the package id of the drawn phone: reserved.
pub const GENERIC: &str = "generic";

/// The folder of a built-in package's small copies in a web build, beside its pictures: `card/<file>`
/// ([`Package::cards`]).
pub const CARDS: &str = "card";

/// How tall the phone stands in a small copy, pixels: the tallest card's picture, 148 CSS pixels, on a screen of three
/// pixels to one. The page's `CARD_HEIGHT` (`ngfxe-core`'s `skins.ts`) is the same.
pub const CARD_HEIGHT: u16 = 444;

/// The largest manifest, bytes.
pub const MAX_MANIFEST_BYTES: usize = 1 << 20;

/// The most a package may hold, bytes, its originals included.
pub const MAX_PACKAGE_BYTES: usize = 256 << 20;

/// The most a page loads of one package, bytes: its pictures and models.
pub const MAX_SHIPPED_BYTES: usize = 32 << 20;

/// The largest file a page loads (a raster picture), bytes.
pub const MAX_FILE_BYTES: usize = 8 << 20;

/// The largest SVG picture, bytes, its embedded images included.
pub const MAX_SVG_BYTES: usize = 4 << 20;

/// The largest model (GLB), bytes.
pub const MAX_MODEL_BYTES: usize = 16 << 20;

/// The longest package id.
pub const MAX_ID: usize = 64;
/// The longest look id.
pub const MAX_LOOK_ID: usize = 32;
/// The longest package title.
pub const MAX_TITLE: usize = 120;
/// The longest look title (a chooser's word).
pub const MAX_LOOK_TITLE: usize = 40;
/// The longest file name.
pub const MAX_FILE_NAME: usize = 64;
/// The most type designators `fits` lists.
pub const MAX_FITS: usize = 16;
/// The most looks a package.
pub const MAX_LOOKS: usize = 16;
/// The most views a picture look.
pub const MAX_VIEWS: usize = 32;
/// The most entries of any other list (a view's keys, a cap's keys, a picture's sources).
pub const MAX_LIST: usize = 256;
/// The largest raster picture either way, and an SVG's `viewBox`, in pixels.
pub const MAX_SIDE_PIXELS: u16 = 16_384;
/// The least a key spans either way, picture pixels.
pub const MIN_KEY: u16 = 4;
/// The widest glow, picture pixels.
pub const MAX_GLOW: u8 = 64;
/// A light's glow where it gives none, picture pixels.
pub const DEFAULT_GLOW: u8 = 8;
/// A cutout's tolerance where it gives none.
pub const DEFAULT_TOLERANCE: u8 = 8;
/// A cutout's band where it gives none, pixels.
pub const DEFAULT_BAND: u8 = 3;
/// The widest band, pixels.
pub const MAX_BAND: u8 = 16;
/// The most pairs a side of a cutout's shade lists (two at least).
pub const MAX_SHADE_POINTS: usize = 16;

/// An outline: a ring of 3 to 256 points in a view's picture pixels (`docs/formats/skin.md#outlines`).
pub type Outline = Ring;

/// A box of a view's picture, whole pixels: `[x, y, width, height]`.
pub type Box4 = [u16; 4];

/// A colour, `#rrggbb` (read in either case, written in lower case).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    /// White, a cutout's ground where it gives none.
    pub const WHITE: Rgb = Rgb([0xff; 3]);

    /// As the canonical text writes it, in lower case.
    #[must_use]
    pub fn text(self) -> String {
        let [r, g, b] = self.0;
        format!("#{r:02x}{g:02x}{b:02x}")
    }
}

/// Which side of the phone a view shows, each upright but the top and the bottom; "left" and "right" the phone's own as
/// its front shows them.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// From its front.
    Front,
    /// From behind: left and right mirrored against the front.
    Back,
    /// From its left: its front at the picture's right.
    Left,
    /// From its right: its front at the picture's left.
    Right,
    /// From above: its front at the picture's bottom.
    Top,
    /// From below: its front at the picture's top.
    Bottom,
    /// Any oblique picture: its keys and lights, no screen.
    Angle,
    /// Its keyboard by itself, laid flat: its keys, no screen. No part of the whole phone, so the stage leaves it out; a
    /// window that shows the phone's display close up lays it under that.
    Keyboard,
}

impl Side {
    /// Every side, in the order a scene lays views out.
    pub const ALL: [Side; 8] = [
        Side::Front,
        Side::Back,
        Side::Left,
        Side::Right,
        Side::Top,
        Side::Bottom,
        Side::Angle,
        Side::Keyboard,
    ];

    /// Its name in a manifest.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Side::Front => "front",
            Side::Back => "back",
            Side::Left => "left",
            Side::Right => "right",
            Side::Top => "top",
            Side::Bottom => "bottom",
            Side::Angle => "angle",
            Side::Keyboard => "keyboard",
        }
    }

    /// The side of a name in a manifest.
    #[must_use]
    pub fn of(name: &str) -> Option<Side> {
        Side::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Its word on a view's button.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Side::Front => "Front",
            Side::Back => "Back",
            Side::Left => "Left",
            Side::Right => "Right",
            Side::Top => "Top",
            Side::Bottom => "Bottom",
            Side::Angle => "Angle",
            Side::Keyboard => "Keyboard",
        }
    }
}

/// Where a file was published, best first in its list, and a saved copy of that address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    /// The address it was published at (`http://` or `https://`).
    pub url: String,
    /// A saved copy of `url` (a web archive's address of it).
    pub archive: Option<String>,
}

/// Whose a picture or a model is and on what terms: what the licence rule reads (`docs/formats/skin.md#pictures`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    /// Whose it is, as a credit line names it, with its year where known (`Nokia press image, 2003`).
    pub credit: String,
    /// Its publisher's terms, word for word: given with no licence, the picture is a press picture.
    pub terms: Option<String>,
    /// Its licence, an SPDX identifier (`CC-BY-4.0`).
    pub licence: Option<String>,
    /// Where it was published, best first.
    pub sources: Vec<Source>,
}

impl Rights {
    /// Whether it is a press picture: its terms given and no licence. It ships in a built-in package alone, and leaves
    /// the app only as a built-in picture's bytes.
    #[must_use]
    pub fn is_press(&self) -> bool {
        self.licence.is_none() && self.terms.as_deref().is_some_and(|t| !t.trim().is_empty())
    }
}

/// A file with its rights: a model look's model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Credited {
    /// Its file in the package.
    pub file: String,
    /// Whose it is and on what terms.
    pub rights: Rights,
}

/// A raster picture as it was published or taken, before its cutout. One not in the package (the built-ins' are kept in
/// the originals' repository) gives its SHA-256 and size; one in the package has them computed from its file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Original {
    /// Its file: in the package, or its name where it is kept.
    pub file: String,
    /// Its SHA-256, 64 lower-case hex digits.
    pub sha256: Option<String>,
    /// Its pixel size, `[width, height]`.
    pub size: Option<[u16; 2]>,
}

/// The frame's shade on a glass that lies below it: black over each screen's window (the screen's box and the hole round
/// it), by the distance from the window's edges. Each side lists `[distance, cover]` pairs: whole pixels from that edge,
/// rising from 0, and percent, even between two pairs, the last 0. A side of no pairs throws none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shade {
    /// From the window's top edge down.
    pub top: Vec<[u16; 2]>,
    /// From its right edge in.
    pub right: Vec<[u16; 2]>,
    /// From its bottom edge up.
    pub bottom: Vec<[u16; 2]>,
    /// From its left edge in.
    pub left: Vec<[u16; 2]>,
}

impl Shade {
    /// Its sides by their names, in the canonical text's order.
    #[must_use]
    pub fn sides(&self) -> [(&'static str, &[[u16; 2]]); 4] {
        [
            ("top", &self.top),
            ("right", &self.right),
            ("bottom", &self.bottom),
            ("left", &self.left),
        ]
    }

    /// Whether no side throws any.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sides().iter().all(|(_, points)| points.is_empty())
    }
}

/// How `ngfxe skin cutout` makes a raster picture from its original: reduced first, its plain ground found and made
/// transparent, its edge given its opacity, the view's screens and the holes cut through, the frame's shade laid on the
/// screens' glass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cutout {
    /// The original reduced to this size, `[width, height]`, first: smaller either way and in its proportions.
    pub reduce: Option<[u16; 2]>,
    /// The ground's colour (white).
    pub ground: Rgb,
    /// How far a pixel of the ground may be from it: its largest channel's difference, 0 to 255 (8).
    pub tolerance: u8,
    /// The edge's width in pixels, 1 to 16 (3).
    pub band: u8,
    /// Outlines cut through besides the view's screens.
    pub holes: Vec<Outline>,
    /// The frame's shade on the screens' glass (none).
    pub shade: Shade,
}

impl Default for Cutout {
    fn default() -> Cutout {
        Cutout {
            reduce: None,
            ground: Rgb::WHITE,
            tolerance: DEFAULT_TOLERANCE,
            band: DEFAULT_BAND,
            holes: Vec::new(),
            shade: Shade::default(),
        }
    }
}

/// The picture a view draws: a raster picture (WebP, PNG, JPEG) or a drawing (SVG), its rights, and for a raster
/// picture the original it was cut from and how.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    /// Its file in the package.
    pub file: String,
    /// Whose it is and on what terms.
    pub rights: Rights,
    /// The picture as published or taken (raster pictures only).
    pub original: Option<Original>,
    /// How it was made from `original` (raster pictures only).
    pub cutout: Option<Cutout>,
}

impl Picture {
    /// Whether it is an SVG drawing: its file's name ends `.svg` (in either case). The SVG profile checks it, and it
    /// takes no original and no cutout.
    #[must_use]
    pub fn is_svg(&self) -> bool {
        is_svg_name(&self.file)
    }
}

/// Where a view draws a display of the face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    /// The display's name in the face (`main`, `sub`).
    pub display: String,
    /// Its box, in the display's proportions within 2 % (turned by `rotate`).
    pub rect: Box4,
    /// How far the display's picture is turned clockwise in this view: 0, 90, 180 or 270.
    pub rotate: u16,
}

/// Where a key is tapped, lit and shaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// The face's name of the key (`5`, `lsk`).
    pub key: String,
    /// Set by hand: the fit never moves it and ties no partner to it, and the mirror frame finder leaves it
    /// out (false where left out).
    pub pinned: bool,
    /// Its outline.
    pub outline: Outline,
}

/// One piece carrying two or more keys: a held key of it is shaded along the cap's outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cap {
    /// Its keys, by the face's names, in order: each has its own entry in the view's keys.
    pub keys: Vec<String>,
    /// Set by hand: the fit never moves it, ties no partner to it and cuts its keys from it; the mirror frame
    /// finder still counts it, as one symmetric shape (false where left out).
    pub pinned: bool,
    /// Its outline.
    pub outline: Outline,
    /// Where another key sits inside it.
    pub hole: Option<Outline>,
}

/// A light of the face on the picture: one light may be placed more than once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Light {
    /// The face's id of the light or of its group (`keypad`).
    pub light: String,
    /// How far it spreads, 0 to 64 picture pixels (8).
    pub glow: u8,
    /// What it lights, lit (the view's picture shows the phone with its lights off): a picture of the view's picture's
    /// size, transparent where this light changes nothing, laid over the view's picture and fading in with the light.
    /// Its file and its rights alone (no original, no cutout). A light with one is drawn by it, with no glow.
    pub lit: Option<Picture>,
    /// Its outline.
    pub outline: Outline,
}

/// A place on the picture that, grabbed, changes the phone's pose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    /// The pose it leads to, one the view does not show.
    pub to: String,
    /// Its outline.
    pub outline: Outline,
}

/// One picture of one side of the phone, in the poses it names, and what it places of the phone's face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// The side it shows; with its poses, its name.
    pub side: Side,
    /// The poses it shows the phone in, by the face's names: none on a phone of one pose, one or more on a phone of
    /// several.
    pub poses: Vec<String>,
    /// Its picture: its pixels are the view's coordinates.
    pub picture: Picture,
    /// The part of the picture a window shows.
    pub frame: Box4,
    /// Picture pixels per millimetre of the phone, in hundredths (`873`: 8.73); required on a phone of several poses.
    pub scale: Option<u32>,
    /// Where it draws the face's displays.
    pub screens: Vec<Screen>,
    /// Where its keys are.
    pub keys: Vec<Key>,
    /// The caps of several keys.
    pub caps: Vec<Cap>,
    /// Where it shows the face's lights.
    pub lights: Vec<Light>,
    /// Where it is grabbed to change the pose.
    pub moves: Vec<Move>,
}

impl View {
    /// A view of `side` drawing `picture` framed by `frame`, nothing placed.
    #[must_use]
    pub fn new(side: Side, picture: Picture, frame: Box4) -> View {
        View {
            side,
            poses: Vec::new(),
            picture,
            frame,
            scale: None,
            screens: Vec::new(),
            keys: Vec::new(),
            caps: Vec::new(),
            lights: Vec::new(),
            moves: Vec::new(),
        }
    }

    /// Its name in the fit list's form: its side, then `@` and its poses joined by `+` where it names any
    /// (`front`, `front@open`, `back@closed+open`).
    #[must_use]
    pub fn name(&self) -> String {
        if self.poses.is_empty() {
            self.side.name().to_owned()
        } else {
            format!("{}@{}", self.side.name(), self.poses.join("+"))
        }
    }

    /// Whether it is shown in `pose` (a view naming none is shown in every pose).
    #[must_use]
    pub fn in_pose(&self, pose: &str) -> bool {
        self.poses.is_empty() || self.poses.iter().any(|p| p == pose)
    }

    /// The key placed by the name `key`, if any.
    #[must_use]
    pub fn key(&self, key: &str) -> Option<&Key> {
        self.keys.iter().find(|k| k.key == key)
    }

    /// The pictures it paints: its own, then its lights' [`lit`](Light::lit) ones, in their order.
    pub fn pictures(&self) -> impl Iterator<Item = &Picture> {
        core::iter::once(&self.picture).chain(self.lights.iter().filter_map(|l| l.lit.as_ref()))
    }
}

/// Declares the drawn phone's colours once: the table's fields and their names in order.
macro_rules! colours {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        /// The drawn phone's colours: each left out is the app's own.
        #[derive(Clone, Debug, Default, PartialEq, Eq)]
        pub struct Colours {
            $($(#[$doc])* pub $name: Option<Rgb>,)*
        }

        impl Colours {
            /// Every colour's name, in the canonical text's order.
            pub const NAMES: &'static [&'static str] = &[$(stringify!($name)),*];

            /// The colours given, by name, in [`Colours::NAMES`]' order.
            #[must_use]
            pub fn given(&self) -> Vec<(&'static str, Rgb)> {
                let mut v = Vec::new();
                $(if let Some(c) = self.$name { v.push((stringify!($name), c)); })*
                v
            }

            /// Sets a colour by name; false for a name not in [`Colours::NAMES`].
            pub fn set(&mut self, name: &str, c: Rgb) -> bool {
                match name {
                    $(stringify!($name) => { self.$name = Some(c); true })*
                    _ => false,
                }
            }
        }
    };
}

colours! {
    /// The body, its top.
    body_top,
    /// The body's edge.
    body_edge,
    /// Around the screen.
    bezel,
    /// A key.
    key,
    /// A key held.
    key_down,
    /// A key's edge.
    key_edge,
    /// A key's label.
    label,
    /// A label under the keypad's light.
    label_lit,
    /// A digit key's letters.
    sub,
    /// The call key.
    send,
    /// The call key held.
    send_down,
    /// The end key.
    end,
    /// The end key held.
    end_down,
}

/// What a look is, and what that kind of look holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A picture of the phone from each side: 1 to 32 views, a `front` among them.
    Picture {
        /// The face's parts it shows worn.
        wears: Vec<String>,
        /// Its views, in the author's order.
        views: Vec<View>,
    },
    /// The phone drawn from its face in these colours.
    Generic {
        /// Its colours.
        colours: Colours,
    },
    /// A 3D model: named now, drawn by a later renderer (an app without one skips the look and names it).
    Model {
        /// The face's parts it shows worn.
        wears: Vec<String>,
        /// The model, a GLB file whose nodes carry the face's names, with its rights.
        model: Credited,
    },
}

impl Kind {
    /// Its name in a manifest: `picture`, `generic` or `model`.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Picture { .. } => "picture",
            Kind::Generic { .. } => "generic",
            Kind::Model { .. } => "model",
        }
    }
}

/// One way to show the phone, as a chooser lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    /// Its id, unique in the package.
    pub id: String,
    /// Its name in a chooser (`Dark grey`).
    pub title: String,
    /// The chooser's dot.
    pub swatch: Option<Rgb>,
    /// What it is, and what it holds.
    pub kind: Kind,
}

impl Look {
    /// Its views: a picture look's, none for the others.
    #[must_use]
    pub fn views(&self) -> &[View] {
        match &self.kind {
            Kind::Picture { views, .. } => views,
            _ => &[],
        }
    }

    /// Its front view, whose picture stands for the phone: its first of side front, on a phone of several poses that of
    /// the pose a person starts the phone in, as a built-in package lists them; none for a look without pictures.
    #[must_use]
    pub fn front(&self) -> Option<&View> {
        self.views().iter().find(|v| v.side == Side::Front)
    }

    /// Its views to change: a picture look's, `None` for the others.
    pub fn views_mut(&mut self) -> Option<&mut Vec<View>> {
        match &mut self.kind {
            Kind::Picture { views, .. } => Some(views),
            _ => None,
        }
    }

    /// The face's parts it shows worn.
    #[must_use]
    pub fn wears(&self) -> &[String] {
        match &self.kind {
            Kind::Picture { wears, .. } | Kind::Model { wears, .. } => wears,
            Kind::Generic { .. } => &[],
        }
    }

    /// Whether it is a generic look.
    #[must_use]
    pub fn is_generic(&self) -> bool {
        matches!(self.kind, Kind::Generic { .. })
    }
}

/// A skin package's manifest, `skin.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// Its id: its folder's name and its zip's stem.
    pub id: String,
    /// What it holds, one line (`Nokia 6220`).
    pub title: String,
    /// Its revision, from 1.
    pub version: u32,
    /// Who made it.
    pub author: String,
    /// Its one free-text note: what it is, and anything people should know about it and its pictures.
    pub description: Option<String>,
    /// The phones it fits, by type designator (`RH-20`); or `*`, alone, every phone, when every look is generic.
    pub fits: Vec<String>,
    /// Its looks, in the order a chooser lists them.
    pub looks: Vec<Look>,
}

/// Whether a file's name is an SVG drawing's (`.svg`, in either case).
#[must_use]
pub fn is_svg_name(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, x)| x.eq_ignore_ascii_case("svg"))
}

/// The words a manifest of another schema is refused with: made for an older ngfxe (`ngfxe.skin/1` to `/4`), by a
/// newer one (`/6` on), or not a skin's.
#[must_use]
pub fn not_read(schema: &str) -> String {
    match schema.strip_prefix("ngfxe.skin/").map(str::parse::<u32>) {
        Some(Ok(n)) if n < 5 => format!("made for an older ngfxe (`{schema}`). This version reads `{SCHEMA}` only."),
        Some(Ok(_)) => format!("made by a newer ngfxe (`{schema}`). This version reads `{SCHEMA}` only."),
        _ => format!("its schema is `{schema}`. This version reads `{SCHEMA}` only."),
    }
}

impl Package {
    /// A manifest's text read: its JSON, its schema, its fields.
    ///
    /// # Errors
    /// What is wrong: more than [`MAX_MANIFEST_BYTES`], not JSON (its line and column), another schema ([`not_read`]),
    /// a field the format does not name ("made by a newer ngfxe: the field `art` is unknown"), a value of the wrong
    /// kind, a field missing.
    #[inline(never)]
    pub fn parse(text: &str) -> Result<Package, String> {
        if text.len() > MAX_MANIFEST_BYTES {
            return Err(format!(
                "{MANIFEST} is {} bytes: a manifest is {} MiB at most",
                text.len(),
                MAX_MANIFEST_BYTES >> 20
            ));
        }
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("{MANIFEST} is not JSON: {e}"))?;
        let serde_json::Value::Object(object) = value else {
            return Err(format!("{MANIFEST} is not a JSON object `{{ … }}`"));
        };
        match object.get("schema") {
            Some(serde_json::Value::String(s)) if s == SCHEMA => {}
            Some(serde_json::Value::String(s)) => return Err(not_read(s)),
            _ => {
                return Err(format!(
                    "{MANIFEST} names no schema: it starts `\"schema\": \"{SCHEMA}\"`"
                ));
            }
        }
        read::package(&object)
    }

    /// The canonical text (`docs/formats/skin.md`, Reading and writing): two spaces an indent; each object's fields a
    /// line each, in the format's order (an item's name, then its short fields, then its outline and hole); an outline's
    /// points one a line; every other list of numbers or words on one line; defaults left out (`rotate` 0, `glow` 8,
    /// `pinned` false, a cutout's white ground, tolerance 8 and band 3, an empty list); colours in lower case; a newline
    /// at the end. A built-in package's manifest is its canonical text.
    #[must_use]
    pub fn to_json(&self) -> String {
        write::package(self)
    }

    /// A look by its id.
    #[must_use]
    pub fn look(&self, id: &str) -> Option<&Look> {
        self.looks.iter().find(|l| l.id == id)
    }

    /// Whether it fits every phone (`["*"]`).
    #[must_use]
    pub fn fits_any(&self) -> bool {
        self.fits.iter().any(|f| f == "*")
    }

    /// Every picture of the package with where it is: each picture look's index, each view's index, the picture (a
    /// view's own, then its lights': [`View::pictures`]).
    pub fn pictures(&self) -> impl Iterator<Item = (usize, usize, &Picture)> {
        self.looks.iter().enumerate().flat_map(|(li, l)| {
            let views = l.views().iter().enumerate();
            views.flat_map(move |(vi, v)| v.pictures().map(move |p| (li, vi, p)))
        })
    }

    /// The files the manifest names, in its order: each view's pictures, the first's original after it, each model;
    /// each once.
    #[must_use]
    pub fn files(&self) -> Vec<&str> {
        fn add<'a>(v: &mut Vec<&'a str>, f: &'a str) {
            if !v.contains(&f) {
                v.push(f);
            }
        }
        let mut v: Vec<&str> = Vec::new();
        for l in &self.looks {
            match &l.kind {
                Kind::Picture { views, .. } => {
                    for pic in views.iter().flat_map(View::pictures) {
                        add(&mut v, &pic.file);
                        if let Some(o) = &pic.original {
                            add(&mut v, &o.file);
                        }
                    }
                }
                Kind::Model { model, .. } => add(&mut v, &model.file),
                Kind::Generic { .. } => {}
            }
        }
        v
    }

    /// The originals the manifest names: what a page never loads and a pack may leave out.
    #[must_use]
    pub fn originals(&self) -> Vec<&Original> {
        self.pictures().filter_map(|(_, _, p)| p.original.as_ref()).collect()
    }

    /// The views a card shows by a small copy of their picture ([`CARDS`]), each picture once: a look's front, where it
    /// is a raster picture whose phone stands taller than [`CARD_HEIGHT`]. Any other card's picture is the file itself.
    #[must_use]
    pub fn cards(&self) -> Vec<&View> {
        let mut v: Vec<&View> = Vec::new();
        for f in self.looks.iter().filter_map(Look::front) {
            let small = f.frame[3] > CARD_HEIGHT && format_of(&f.picture.file).is_some();
            if small && v.iter().all(|o| o.picture.file != f.picture.file) {
                v.push(f);
            }
        }
        v
    }

    /// The files a page loads: the pictures and models, never an original.
    #[must_use]
    pub fn shipped(&self) -> Vec<&str> {
        let originals: Vec<&str> = self.originals().iter().map(|o| o.file.as_str()).collect();
        self.files().into_iter().filter(|f| !originals.contains(f)).collect()
    }
}

#[cfg(test)]
mod tests;
