// SPDX-License-Identifier: MPL-2.0

//! A board's face (`docs/architecture/apps.md#phone-skins`): its id, type designator, keys ([`Board::keys`] in
//! order, with what each is for and which are plugs), screen size, displays, the positions a person brings it in,
//! connectors, lights and sensor settings, and what the phone can do that not every phone can ([`FaceAbilities`]).
//! `ngfxe skin check` and `cargo xtask skins check` fit a package to it, and every app shows it (`ngfxe-app-shell`'s
//! `face`).
//!
//! The screen is read from the board's [`Board::ui_node`] by its roles ([`Role`]), never a family's types, so every
//! family reads alike. A board whose UI node gives no screen, or whose key set is empty, has no face, and the refusal
//! says why. The lights come in the order of the nodes' lists (`ngfxe_desc::light::board_lights`), as the machine's
//! surface lists them.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{
    Abilities, Board, CableLists, ConnectorKind, Fact, GlassColours, GlassGrain, GlassShadow, Key, KeySigns, Keypad,
    LcdView, NetProgram, Node, Part, PartRef, Pose, Product, RadioSystem, Role, SecondKey, Stroke, Typing,
};

use crate::catalogue::Catalogue;
use crate::modelled::Union;

/// How a person holds the phone in a position ([`FacePose::hold`]), re-exported likewise.
pub use ngfxe_desc::Hold;
/// What a key is for ([`BoardFace::functions`]), re-exported so a face's readers need no other crate.
pub use ngfxe_desc::KeyFunction;
/// A sign printed on a key ([`BoardFace::marks`]), re-exported likewise.
pub use ngfxe_desc::Mark;
/// How the navigation key moves ([`BoardFace::nav`]), re-exported likewise.
pub use ngfxe_desc::NavKey;
/// What the power key switches ([`BoardFace::power`]), re-exported likewise.
pub use ngfxe_desc::PowerKey;
pub use ngfxe_desc::SensorSetting;
/// A board light ([`BoardFace::lights`]): what it is for and where it shines; re-exported likewise.
pub use ngfxe_desc::light::{DrawnLight, Edge, Light, LightKind};
/// Where a key is on the phone ([`BoardFace::places`]), re-exported likewise.
pub use ngfxe_desc::{EdgeSlot, KeyEdge, KeyHalf, KeyPlace, KeySide, NavPart, PadColumn, PadRow};

/// A board's face: what a skin is fitted to and the apps show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardFace {
    /// The board's id.
    pub id: &'static str,
    /// Its product's designator in the catalogue it was read from; empty when no product lists the board.
    pub product: &'static str,
    /// Its keys' names, in key-set order: the order of the session's key ids.
    pub keys: Vec<&'static str>,
    /// What each key is for besides its name ([`Key::functions`]: the power key, the headset's button, the plugs; none
    /// for most), in the same order. An app's power button and plugs find their key by it.
    pub functions: Vec<&'static [KeyFunction]>,
    /// The words its phone's user guide has for each key where they are the guide's own ([`Keypad::titles`]: a Navi
    /// key), in the same order; `None` for a key the guide names as the apps do.
    pub titles: Vec<Option<&'static str>>,
    /// The sign printed on each key where it is its phone's own ([`Keypad::marks`]), in the same order; `None` for a key
    /// with the usual one of its name.
    pub marks: Vec<Option<Mark>>,
    /// Each key's place on the phone where it is not the usual one of its name ([`Keypad::places`]: a power key on the
    /// front), in the same order; `None` for a key in its usual place.
    pub places: Vec<Option<KeyPlace>>,
    /// How its navigation key moves ([`Keypad::nav`]): one pad or stick for the four directions, or neither.
    pub nav: NavKey,
    /// What its power key switches ([`Keypad::power`]).
    pub power: PowerKey,
    /// How long its software takes a press for a short one, milliseconds, where it reads one key at a time
    /// ([`Keypad::second`]); `None` where it reads a key pressed while another is down, or nobody has looked.
    pub one_at_a_time: Option<u32>,
    /// What its keyboard types ([`Keypad::typing`]); `None` for a phone without a key for each letter.
    pub typing: Option<FaceTyping>,
    /// What it does with several of its keys, by name ([`Keypad::strokes`]), and its keyboard's keys that open a program
    /// each, by their order (`kb-program-1`).
    pub strokes: Vec<FaceStroke>,
    /// Whether each key is a plug ([`Key::is_plug`]: the charger, a headset, the SIM out of its holder), in the same
    /// order.
    pub plugs: Vec<bool>,
    /// Its screen's visible size, `[columns, rows]`: the main display's.
    pub lcd: [u16; 2],
    /// Its displays, the main one first.
    pub displays: Vec<FaceDisplay>,
    /// What kind of body it has.
    pub form: FaceForm,
    /// The positions a person brings it in ([`Board::poses`]), in the board's order; none for a phone of one shape,
    /// held upright.
    pub poses: Vec<FacePose>,
    /// How its screen's glass looks, on a monochrome module; `None` on a colour panel.
    pub glass: Option<FaceGlass>,
    /// Its connectors, in board order ([`Board::connectors`]): what a person may attach where, which the app's menu
    /// items and configuration rows show.
    pub connectors: Vec<FaceConnector>,
    /// Its lights, in node order (`ngfxe_desc::light::board_lights`); the display and keypad lights where the nodes
    /// list none.
    pub lights: Vec<Light>,
    /// The lights that the modelled accessories at its connectors ([`ngfxe_desc::AccessoryKind::Model`]) show and the
    /// machine never drives ([`DrawnLight`]), each with its part: the app alone draws them, on a skin's view that wears
    /// the part (the 3220's Fun Shell's twelve LEDs). [`crate::lights::check_drawn`] holds them to their rules.
    pub drawn_lights: Vec<DrawnLight>,
    /// What a person may set of the phone's world while it runs ([`SensorSetting`]): the 5140's compass heading and
    /// field, its thermometer's temperature; empty without such parts.
    pub sensors: Vec<SensorSetting>,
    /// It has a buzzer ([`Board::buzzer`]), whose sound a person may choose.
    pub buzzer: bool,
    /// It has a Bluetooth chip ([`Board::bluetooth`]): a headset can be near it.
    pub bluetooth: bool,
    /// What the phone can do that not every phone can.
    pub abilities: FaceAbilities,
}

/// What a phone's keyboard types ([`Keypad::typing`]), each key by its index in [`BoardFace::keys`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceTyping {
    /// Its Shift keys.
    pub shift: Vec<usize>,
    /// The key held for a key's third signs.
    pub third: usize,
    /// The least from another key's press to a move of that key, milliseconds of the phone's time.
    pub third_apart_ms: u16,
    /// The key held for a program's command.
    pub ctrl: Option<usize>,
    /// The keys that open a program each, from the left.
    pub programs: Vec<usize>,
    /// The keys that type a sign, each with its signs.
    pub keys: Vec<(usize, KeySigns)>,
}

/// What a phone does with several of its keys ([`ngfxe_desc::Stroke`]), each key by its index in [`BoardFace::keys`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceStroke {
    /// Its name.
    pub name: &'static str,
    /// The keys held for it, in the order they go down.
    pub held: Vec<usize>,
    /// The key pressed.
    pub key: usize,
    /// How often.
    pub times: u8,
    /// How long the held keys are down before the key counts, milliseconds of the phone's own time.
    pub lead_ms: u32,
}

/// One display of a phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceDisplay {
    /// Its id, final once given: what a skin's screen names ([`DISPLAY_IDS`]).
    pub id: &'static str,
    /// Its visible size, `[columns, rows]`.
    pub size: [u16; 2],
    /// A person touches it ([`Board::touch_display`]).
    pub touch: bool,
    /// Its columns at the right edge where the phone's software writes what the keys beside it do ([`Pose::commands`]).
    pub commands: Option<u16>,
}

/// The displays' ids by their place among the UI node's: the main one, and the one on a clamshell's outside.
pub const DISPLAY_IDS: [&str; 2] = ["main", "cover"];

/// What kind of body a phone has, read from the positions a person brings it in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FaceForm {
    /// One shape.
    #[default]
    Bar,
    /// It opens and closes, held the same way in both.
    Fold,
    /// It opens and closes, and a person holds it another way open: a phone closed, another machine open.
    Communicator,
}

impl FaceForm {
    /// The form of a phone of the positions `poses`.
    fn of(poses: &[Pose]) -> FaceForm {
        match poses {
            [] | [_] => FaceForm::Bar,
            [first, rest @ ..] if rest.iter().any(|p| p.hold != first.hold) => FaceForm::Communicator,
            _ => FaceForm::Fold,
        }
    }
}

/// A position a person brings the phone in, as the face shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FacePose {
    /// Its id ([`Pose::id`]).
    pub id: &'static str,
    /// Its name for people.
    pub title: &'static str,
    /// Whether a switch tells the phone's software of it.
    pub sensed: bool,
    /// How a person holds the phone in it.
    pub hold: Hold,
    /// The displays seen in it, by their index in [`BoardFace::displays`].
    pub displays: Vec<usize>,
    /// The keys a finger reaches in it, by their index in [`BoardFace::keys`].
    pub keys: Vec<usize>,
    /// The keys the phone's software leaves unanswered in it, by their index in [`BoardFace::keys`].
    pub unanswered: Vec<usize>,
    /// The positions its switch alone leads to, by their index in [`BoardFace::poses`].
    pub next: Vec<usize>,
}

/// The positions `poses` of a phone with the keys `keys`.
fn poses_of(poses: &[Pose], keys: &[Key]) -> Vec<FacePose> {
    let switch = |p: &Pose| p.at.map(|s| (s.node, s.switch));
    let at = |names: &[&str]| -> Vec<usize> {
        names
            .iter()
            .filter_map(|name| keys.iter().position(|k| k.name == *name))
            .collect()
    };
    poses
        .iter()
        .enumerate()
        .map(|(i, p)| FacePose {
            id: p.id,
            title: p.title,
            sensed: p.at.is_some(),
            hold: p.hold,
            displays: p.displays.iter().map(|&d| usize::from(d)).collect(),
            keys: at(p.keys),
            unanswered: at(p.unanswered),
            next: poses
                .iter()
                .enumerate()
                .filter(|(j, q)| *j != i && p.at.is_some() && switch(q) == switch(p))
                .map(|(j, _)| j)
                .collect(),
        })
        .collect()
}

/// What a phone can do that not every phone can: an app leaves out the actions its phone can never use. What is not
/// known counts as able, so an app offers it and the phone answers for itself, but for e-mail and streams.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceAbilities {
    /// Multimedia messages ([`Abilities::multimedia`]).
    pub multimedia: bool,
    /// Java apps ([`Abilities::java`]).
    pub java: bool,
    /// A browser, which opens WAP pages at least ([`Abilities::browser`]).
    pub browser: bool,
    /// HTML pages in its browser ([`Abilities::html`]).
    pub html: bool,
    /// Some HTML pages end its browser ([`Abilities::pages_end_browser`]); none where nobody has seen one.
    pub pages_end_browser: bool,
    /// An article as served shows no text for a minute ([`Abilities::pages_slow`]); not where nobody has measured it.
    pub pages_slow: bool,
    /// How long it takes to start, seconds of its own time, where that is a minute and longer
    /// ([`Abilities::long_start_s`]); `None` where nobody has seen it.
    pub long_start_s: Option<u8>,
    /// Files ([`Abilities::files`]).
    pub files: bool,
    /// The lists it gives a computer over its cable ([`Abilities::lists`]).
    pub lists: CableLists,
    /// Content a person puts on it from a computer ([`Product::takes_content`]).
    pub content: bool,
    /// Its folders, reached by a computer while it runs ([`Product::opens_folders`]).
    pub folders: bool,
    /// Its drives, reached by a computer while it runs ([`Product::opens_drives`]).
    pub drives: bool,
    /// A camera is fitted.
    pub camera: bool,
    /// An infrared transceiver is fitted.
    pub infrared: bool,
    /// Packet data: its radio systems name GPRS ([`Product::radio`]; EGPRS counts, as the network serves it as GPRS).
    pub packet_data: bool,
    /// Its battery can start at a given charge and drain: its board names a pack, and the node that owns its power runs
    /// one. Any other battery stays full, whatever charge a phone keeps in its options.
    pub battery_charge: bool,
    /// Its e-mail program ([`Abilities::mail`]); none where nobody has looked.
    pub mail: NetProgram,
    /// Its streaming player ([`Abilities::stream`]); none where nobody has looked.
    pub stream: NetProgram,
    /// Its own Sync program, for which the operator has a service. Not known counts as none.
    pub sync: NetProgram,
}

/// What a phone of `product` on `board` can do, in a build that models `caps`; a board no product lists (a test's) is
/// asked for its parts alone.
fn abilities_of(caps: Union<'_>, product: Option<&Product>, board: &Board) -> FaceAbilities {
    let able = |of: fn(&Abilities) -> Fact<bool>| product.and_then(|p| of(&p.abilities).value()).unwrap_or(true);
    FaceAbilities {
        multimedia: able(|a| a.multimedia),
        java: able(|a| a.java),
        browser: able(|a| a.browser),
        html: able(|a| a.html),
        pages_end_browser: product
            .and_then(|p| p.abilities.pages_end_browser.value())
            .unwrap_or(false),
        pages_slow: product.and_then(|p| p.abilities.pages_slow.value()).unwrap_or(false),
        long_start_s: product.and_then(|p| p.abilities.long_start_s.value()),
        files: able(|a| a.files),
        lists: product
            .and_then(|p| p.abilities.lists.value())
            .unwrap_or(CableLists::ALL),
        content: product.is_none_or(Product::takes_content),
        folders: product.is_none_or(Product::opens_folders),
        drives: product.is_some_and(Product::opens_drives),
        camera: crate::card::has_camera(board),
        infrared: crate::card::has_infrared(board),
        packet_data: product.is_none_or(packet_data),
        battery_charge: crate::card::has_battery_charge(caps, board),
        mail: product.and_then(|p| p.abilities.mail.value()).unwrap_or_default(),
        stream: product.and_then(|p| p.abilities.stream.value()).unwrap_or_default(),
        sync: product.and_then(|p| p.abilities.sync.value()).unwrap_or_default(),
    }
}

/// Whether `product` has packet data; systems nobody has read count as having it.
fn packet_data(product: &Product) -> bool {
    product.radio.value().is_none_or(|systems| {
        systems
            .iter()
            .any(|s| crate::modelled::world_serves(*s) == Some(RadioSystem::Gprs))
    })
}

/// How a monochrome screen's glass looks: its module's record ([`ngfxe_desc::GlassLook`]), the values alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceGlass {
    /// From one cell to the next, `[across, down]`, in micrometres.
    pub pitch_um: [u16; 2],
    /// The glass round the cells that the phone's window shows, `[left, top, right, bottom]`, in micrometres.
    pub round_um: [u16; 4],
    /// Its colours by the room's light, the phone's own off.
    pub unlit: GlassColours,
    /// Its colours with the phone's own light at full.
    pub lit: GlassColours,
    /// The clear line between one cell and the next, `[across, down]`, in micrometres.
    pub line_um: [u16; 2],
    /// The dark cells' shadow on its reflector.
    pub shadow: GlassShadow,
    /// Its reflector's grain.
    pub grain: GlassGrain,
    /// How much of the phone's own light falls through the cells as the room's does, percent.
    pub own_light_pct: u8,
    /// How much darker a clear cell is than the glass round the cells, per mille.
    pub clear_permille: u16,
}

/// The glass of the display module fitted at `part` by default, where its look is recorded whole.
fn glass_of(part: &Part) -> Option<FaceGlass> {
    let Some(PartRef::Panel(panel)) = part.fit.default_part() else {
        return None;
    };
    let look = panel.glass?;
    Some(FaceGlass {
        pitch_um: look.pitch_um.value()?,
        round_um: look.round_um.value()?,
        unlit: look.unlit.value()?,
        lit: look.lit.value()?,
        line_um: look.detail.line_um.value()?,
        shadow: look.detail.shadow.value()?,
        grain: look.detail.grain.value()?,
        own_light_pct: look.detail.own_light_pct.value()?,
        clear_permille: look.detail.clear_permille.value()?,
    })
}

/// The settings of `board`'s world ([`BoardFace::sensors`]): the compass's where a node fits a compass, the temperature
/// where a node's power chip has a thermometer.
fn sensors_of(board: &Board) -> Vec<SensorSetting> {
    let compass = board.nodes.iter().any(|n| {
        n.parts
            .iter()
            .any(|p| matches!(p.fit.default_part(), Some(PartRef::Compass(_))))
    });
    let thermometer = board
        .nodes
        .iter()
        .flat_map(|n| n.companions.iter())
        .any(|c| c.setup.has_thermometer());
    let mut out = Vec::new();
    if compass {
        out.extend([SensorSetting::HEADING, SensorSetting::FIELD, SensorSetting::TURN]);
    }
    if thermometer {
        out.push(SensorSetting::TEMPERATURE);
    }
    out
}

impl BoardFace {
    /// The parts a phone of the board can wear, by id: the modelled accessories its functional-cover contacts take (the
    /// 3220's `fun-shell`), which a skin's `wears` names.
    pub fn parts(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.connectors
            .iter()
            .filter(|c| c.kind == ConnectorKind::FunctionalCover)
            .flat_map(|c| c.options.iter().map(|a| a.id))
    }
}

/// A connector as the face shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceConnector {
    /// Its id, final once given (`pop-port`, `charger-jack`, `sim`).
    pub id: &'static str,
    /// What kind of socket it is.
    pub kind: ConnectorKind,
    /// The accessories it takes, in order.
    pub options: Vec<FaceAccessory>,
    /// The accessory in it when the phone is made, by id.
    pub default: Option<&'static str>,
}

/// An accessory a connector takes, as the face shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceAccessory {
    /// Its id (`charger`, `headset`, `sim-card`).
    pub id: &'static str,
    /// Its name for people (`Charger`).
    pub title: &'static str,
    /// The index, in the face's keys, of the plug key that carries it ([`crate::connectors::plug_key`]): the key a
    /// person presses for it (`--keys charger`). `None`: none does.
    pub key: Option<usize>,
    /// It identifies itself on the Pop-Port's accessory line, not by a key: plugged in while the phone runs where the
    /// phone has that line (every app phone does; `--fit pop-port=empty` on the command line).
    pub identified: bool,
}

/// The board's connectors as the face shows them.
fn connectors_of(board: &Board) -> Vec<FaceConnector> {
    board
        .connectors
        .iter()
        .map(|c| FaceConnector {
            id: c.id,
            kind: c.kind,
            options: c
                .options
                .iter()
                .map(|a| FaceAccessory {
                    id: a.id,
                    title: a.title,
                    key: crate::connectors::plug_key(board, a).map(|(i, _)| i),
                    identified: a.kind.identity().is_some(),
                })
                .collect(),
            default: c.default.map(|a| a.id),
        })
        .collect()
}

/// A board's keypad: its key set ([`Board::keys`]), `None` when it has no key.
#[must_use]
pub fn keypad(board: &Board) -> Option<&'static Keypad> {
    (!board.keys.keys.is_empty()).then_some(board.keys)
}

/// What a UI node's roles give in place of a main display with a known view ([`ui_display`]); each reader words it
/// ([`DisplayGap::words`]).
#[derive(Clone, Copy, Debug)]
pub(crate) enum DisplayGap {
    /// No point of the node has a display role.
    NoDisplay,
    /// The display's role records no view.
    NoView(&'static Part),
    /// The display's view is unknown, and why.
    ViewUnknown(&'static Part, &'static str),
    /// The view's chosen candidate is out of range.
    OutOfRange(&'static Part),
}

impl DisplayGap {
    /// The display the gap is about, where the node fits one.
    pub(crate) const fn part(self) -> Option<&'static Part> {
        match self {
            DisplayGap::NoDisplay => None,
            DisplayGap::NoView(p) | DisplayGap::ViewUnknown(p, _) | DisplayGap::OutOfRange(p) => Some(p),
        }
    }

    /// The gap as a clause after "board B's UI node 'n'", naming the display `display`.
    pub(crate) fn words(self, display: &str) -> String {
        match self {
            DisplayGap::NoDisplay => String::from("fits no display"),
            DisplayGap::NoView(_) => format!("shows {display} with no view recorded"),
            DisplayGap::ViewUnknown(_, why) => format!("shows {display} with its view unknown ({why})"),
            DisplayGap::OutOfRange(_) => format!("shows {display} with its view's chosen candidate out of range"),
        }
    }
}

/// The UI node's displays (its display roles, in part order, the main one first), each with its role's view.
fn ui_displays(node: &Node) -> impl Iterator<Item = Result<(&'static Part, LcdView), DisplayGap>> {
    node.roles()
        .filter_map(|(part, role)| match role {
            Role::Display { view } => Some((part, view)),
            _ => None,
        })
        .map(|(part, view)| match view {
            None => Err(DisplayGap::NoView(part)),
            Some(Fact::Unknown(why)) => Err(DisplayGap::ViewUnknown(part, why)),
            Some(view) => view.value().map(|v| (part, v)).ok_or(DisplayGap::OutOfRange(part)),
        })
}

/// The UI node's main display (its first display role) with that role's view. The face's screen and the launcher
/// card's display modules (`crate::card`) are read from it.
pub(crate) fn ui_display(node: &Node) -> Result<(&'static Part, LcdView), DisplayGap> {
    ui_displays(node).next().unwrap_or(Err(DisplayGap::NoDisplay))
}

/// The displays with the main one's glass, or the gap as a clause after "board B's UI node 'n'", naming the display by
/// its reference designator.
fn screens(board: &Board) -> Result<(FaceDisplay, Vec<FaceDisplay>, Option<FaceGlass>), String> {
    let (node, touch) = (board.ui_node, board.touch_display());
    let worded = |gap: DisplayGap| {
        let at = gap.part().and_then(|p| p.refdes.value()).unwrap_or("its display");
        gap.words(at)
    };
    let (part, _) = ui_display(node).map_err(worded)?;
    let displays: Vec<FaceDisplay> = ui_displays(node)
        .zip((0..).zip(DISPLAY_IDS))
        .map(|(d, (at, id))| {
            d.map(|(_, v)| FaceDisplay {
                id,
                size: [v.cols, v.rows],
                touch: touch == Some(at),
                commands: board
                    .poses
                    .iter()
                    .filter(|p| p.displays.first() == Some(&at))
                    .find_map(|p| p.commands?.value()),
            })
        })
        .collect::<Result<_, _>>()
        .map_err(worded)?;
    Ok((displays[0], displays, glass_of(part)))
}

/// A board's face, its product named by `catalogue` (a test's catalogue names its own boards' products).
///
/// # Errors
///
/// Why the board has no face: its UI node fits no display, or one whose view is not recorded or not known, or the
/// board has no key (the refusal says the node "fits no keypad").
pub fn board_face(catalogue: &Catalogue, board: &'static Board) -> Result<BoardFace, String> {
    let node = board.ui_node;
    let ((main, displays, glass), pad) = match (screens(board), keypad(board)) {
        (Ok(screens), Some(pad)) => (screens, pad),
        (screens, pad) => {
            let why = match (screens, pad) {
                (Err(s), None) if s == "fits no display" => String::from("fits no display and no keypad"),
                (Err(s), None) => format!("{s}, and fits no keypad"),
                (Err(s), Some(_)) => s,
                (Ok(_), _) => String::from("fits no keypad"),
            };
            return Err(format!("no face: board {}'s UI node '{}' {why}", board.id, node.id));
        }
    };
    let keys: &[Key] = pad.keys;
    let product = catalogue
        .products()
        .find(|p| p.boards.iter().any(|b| core::ptr::eq(*b, board)));
    Ok(BoardFace {
        id: board.id,
        product: product.map_or("", |p| p.designator),
        keys: keys.iter().map(|k| k.name).collect(),
        functions: keys.iter().map(|k| k.functions).collect(),
        titles: keys.iter().map(|k| pad.title(k.name)).collect(),
        marks: keys.iter().map(|k| pad.mark(k.name)).collect(),
        places: keys.iter().map(|k| pad.place(k.name)).collect(),
        nav: pad.nav.value().unwrap_or(NavKey::Apart),
        power: pad.power.value().unwrap_or(PowerKey::Phone),
        one_at_a_time: match pad.second.value() {
            Some(SecondKey::Missed { short_ms }) => Some(short_ms),
            Some(SecondKey::Read) | None => None,
        },
        typing: pad.typing.as_ref().and_then(|t| typing_of(t, keys)),
        strokes: strokes_of(pad),
        plugs: keys.iter().map(Key::is_plug).collect(),
        lcd: main.size,
        displays,
        form: FaceForm::of(board.poses),
        poses: poses_of(board.poses, keys),
        glass,
        connectors: connectors_of(board),
        lights: ngfxe_desc::light::board_lights(board).collect(),
        drawn_lights: drawn_lights_of(board),
        sensors: sensors_of(board),
        buzzer: board.buzzer().is_some(),
        bluetooth: board.bluetooth().is_some(),
        abilities: abilities_of(catalogue.capabilities(), product, board),
    })
}

/// What a keyboard of the set `keys` types, its keys by their index; `None` where the set lacks the key for the third
/// signs, or nobody has told how long it stays as it is after another.
fn typing_of(t: &Typing, keys: &[Key]) -> Option<FaceTyping> {
    let at = |name: &str| keys.iter().position(|k| k.name == name);
    Some(FaceTyping {
        shift: t.shift.iter().filter_map(|name| at(name)).collect(),
        third: at(t.third)?,
        third_apart_ms: t.third_apart_ms.value()?,
        ctrl: t.ctrl.and_then(at),
        programs: t.programs.iter().filter_map(|name| at(name)).collect(),
        keys: t.keys.iter().filter_map(|k| Some((at(k.name)?, *k))).collect(),
    })
}

/// The names of a keyboard's keys that open a program each ([`Typing::programs`]), by their order: the key map's, which
/// serves every phone, whatever the programs are.
const PROGRAMS: [&str; 8] = [
    "kb-program-1",
    "kb-program-2",
    "kb-program-3",
    "kb-program-4",
    "kb-program-5",
    "kb-program-6",
    "kb-program-7",
    "kb-program-8",
];

/// What a phone does with several of its keys, and the names of those that open a program.
fn strokes_of(pad: &Keypad) -> Vec<FaceStroke> {
    let programs = pad.typing.iter().flat_map(|t| PROGRAMS.iter().zip(t.programs));
    let named = programs.filter_map(|(name, program)| {
        Some(FaceStroke {
            name,
            held: Vec::new(),
            key: pad.keys.iter().position(|k| k.name == *program)?,
            times: 1,
            lead_ms: 0,
        })
    });
    let strokes = pad.strokes.iter().filter_map(|s| stroke_of(s, pad.keys));
    strokes.chain(named).collect()
}

/// A stroke on the set `keys`, its keys by their index; `None` where the set lacks one of them.
fn stroke_of(s: &Stroke, keys: &[Key]) -> Option<FaceStroke> {
    let at = |name: &&str| keys.iter().position(|k| k.name == *name);
    Some(FaceStroke {
        name: s.name,
        held: s.held.iter().map(at).collect::<Option<_>>()?,
        key: at(&s.key)?,
        times: s.times,
        lead_ms: s.lead_ms,
    })
}

/// The drawn lights of the modelled accessories `board`'s connectors take, in connector order.
fn drawn_lights_of(board: &Board) -> Vec<DrawnLight> {
    board
        .connectors
        .iter()
        .flat_map(|c| c.options.iter())
        .filter(|a| a.kind.is_model())
        .flat_map(|a| a.drawn_lights.iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CATALOGUE;

    /// The registered boards whose UI node runs: every one but a two-node phone's that its pairings declare absent.
    fn faced() -> impl Iterator<Item = &'static Board> {
        let absent = crate::dsp::absent_nodes(&CATALOGUE);
        CATALOGUE
            .boards()
            .filter(move |b| !absent.contains(&(b.id, b.ui_node.id)))
    }

    /// Every registered board whose UI node runs, of any family, has a face: its catalogue product, its key set in order
    /// with each key's functions and plug, and its UI node's main display's view as its screen.
    #[test]
    fn every_registered_board_has_a_face() {
        for b in faced() {
            let f = board_face(&CATALOGUE, b).expect("a face");
            assert_eq!(f.id, b.id);
            assert_eq!(
                Some(f.product),
                CATALOGUE.product_of(b.id).map(|p| p.designator),
                "{}",
                b.id
            );
            let pad = keypad(b).expect("a keypad");
            assert_eq!(f.keys, pad.keys.iter().map(|k| k.name).collect::<Vec<_>>(), "{}", b.id);
            assert_eq!(
                f.plugs,
                pad.keys.iter().map(Key::is_plug).collect::<Vec<_>>(),
                "{}",
                b.id
            );
            assert_eq!(
                f.functions,
                pad.keys.iter().map(|k| k.functions).collect::<Vec<_>>(),
                "{}",
                b.id
            );
            assert_eq!(
                f.titles,
                pad.keys.iter().map(|k| pad.title(k.name)).collect::<Vec<_>>(),
                "{}",
                b.id
            );
            assert_eq!(
                f.marks,
                pad.keys.iter().map(|k| pad.mark(k.name)).collect::<Vec<_>>(),
                "{}",
                b.id
            );
            assert_eq!(
                f.places,
                pad.keys.iter().map(|k| pad.place(k.name)).collect::<Vec<_>>(),
                "{}",
                b.id
            );
            let (_, view) = ui_display(b.ui_node).expect("a view");
            assert_eq!(f.lcd, [view.cols, view.rows], "{}", b.id);
            assert!(!f.keys.is_empty() && f.lcd[0] > 0 && f.lcd[1] > 0, "{f:?}");
            // each display of the node has an id, the main one first; each position of the board its place
            assert_eq!((f.displays[0].id, f.displays[0].size), ("main", f.lcd), "{}", b.id);
            assert_eq!(f.displays.len(), ui_displays(b.ui_node).count(), "{}", b.id);
            assert_eq!(
                f.poses.iter().map(|p| p.id).collect::<Vec<_>>(),
                b.poses.iter().map(|p| p.id).collect::<Vec<_>>(),
                "{}",
                b.id
            );
        }
    }

    /// A board with a monochrome display has its glass, its cells' shape and its colours readable: the cells clear of
    /// the window's edge on every side, the ink well darker than the ground, both brighter with the light on or as
    /// dark. What shows in it from near is small beside a cell: the lines, a shadow that ends within the next two, a
    /// grain that leaves the ground its colour. A colour display has none.
    #[test]
    fn a_monochrome_display_has_its_glass_and_a_colour_one_none() {
        let mut seen = [0, 0];
        for b in faced() {
            let f = board_face(&CATALOGUE, b).expect("a face");
            let (part, _) = ui_display(b.ui_node).expect("a view");
            let Some(PartRef::Panel(panel)) = part.fit.default_part() else {
                panic!("{}: its display is no panel", b.id);
            };
            assert_eq!(f.glass.is_some(), panel.glass.is_some(), "{}", b.id);
            seen[usize::from(f.glass.is_some())] += 1;
            let Some(glass) = f.glass else { continue };
            let light = |[r, g, b]: [u8; 3]| 2 * u32::from(r) + 7 * u32::from(g) + u32::from(b);
            assert!(glass.pitch_um.iter().all(|&um| um > 0), "{}: {glass:?}", b.id);
            // more than a cell on every side, less than a tenth of the cells' width, which is what the apps draw of it
            let widest = u32::from(glass.pitch_um[0]) * u32::from(f.lcd[0]) / 10;
            let past = |&um: &u16| um > glass.pitch_um[0] && u32::from(um) < widest;
            assert!(glass.round_um.iter().all(past), "{}: {glass:?}", b.id);
            for colours in [glass.unlit, glass.lit] {
                assert!(light(colours.ground) > 2 * light(colours.ink), "{}: {glass:?}", b.id);
            }
            assert!(
                light(glass.lit.ground) > light(glass.unlit.ground),
                "{}: {glass:?}",
                b.id
            );
            for (at, &pitch) in glass.pitch_um.iter().enumerate() {
                assert!(glass.line_um[at] * 10 <= pitch, "{}: {glass:?}", b.id);
                let reach = glass.shadow.offset_um[at] + 3 * glass.shadow.blur_um;
                assert!(reach <= 2 * pitch, "{}: {glass:?}", b.id);
            }
            assert!(
                glass.shadow.dark_pct <= 100 && glass.own_light_pct <= 100,
                "{}: {glass:?}",
                b.id
            );
            assert!(
                glass.grain.permille <= 100 && glass.clear_permille <= 100,
                "{}: {glass:?}",
                b.id
            );
        }
        assert!(seen.iter().all(|&n| n > 0), "both kinds are registered: {seen:?}");
    }

    /// The reference boards' faces: the plugs, the five keys that hold a function, the 130 × 130 glass, the connectors.
    #[test]
    fn the_reference_faces_are_the_records() {
        let mut n = 0;
        for b in CATALOGUE.reference().boards() {
            n += 1;
            let f = board_face(&CATALOGUE, b).expect("a face");
            let plugs: Vec<&str> = f
                .keys
                .iter()
                .zip(&f.plugs)
                .filter_map(|(k, p)| p.then_some(*k))
                .collect();
            assert_eq!(plugs, ["charger", "headset", "simout"], "{}", b.id);
            // five keys hold a function; the rest hold none
            let held: Vec<(&str, &[KeyFunction])> = f
                .keys
                .iter()
                .zip(&f.functions)
                .filter(|(_, fs)| !fs.is_empty())
                .map(|(k, fs)| (*k, *fs))
                .collect();
            assert_eq!(
                held,
                [
                    ("power", &[KeyFunction::Power][..]),
                    ("charger", &[KeyFunction::Charger][..]),
                    ("headset", &[KeyFunction::Headset][..]),
                    ("hook", &[KeyFunction::Hook][..]),
                    ("simout", &[KeyFunction::SimOut][..]),
                ],
                "{}",
                b.id
            );
            assert_eq!((f.lcd, f.glass), ([130, 130], None), "{}", b.id);
            // the charger jack, the Pop-Port and the SIM holder, each taking the accessory its plug key carries; the
            // Pop-Port also takes the five identified accessories, which no key carries
            type Row<'a> = (&'a str, ConnectorKind, Vec<(&'a str, Option<&'a str>)>, Option<&'a str>);
            let connectors: Vec<Row> = f
                .connectors
                .iter()
                .map(|c| {
                    (
                        c.id,
                        c.kind,
                        c.options.iter().map(|o| (o.id, o.key.map(|k| f.keys[k]))).collect(),
                        c.default,
                    )
                })
                .collect();
            assert_eq!(
                connectors,
                [
                    (
                        "charger-jack",
                        ConnectorKind::DcJack,
                        alloc::vec![("charger", Some("charger"))],
                        None
                    ),
                    (
                        "pop-port",
                        ConnectorKind::PopPort,
                        alloc::vec![
                            ("headset", Some("headset")),
                            ("identified-headset", None),
                            ("loopset", None),
                            ("handsfree", None),
                            ("car-kit", None),
                            ("music-stand", None)
                        ],
                        None
                    ),
                    (
                        "sim",
                        ConnectorKind::SimHolder,
                        alloc::vec![("sim-card", Some("simout"))],
                        Some("sim-card")
                    ),
                ],
                "{}",
                b.id
            );
        }
        assert_eq!(n, crate::REFERENCE_BOARDS.len());
    }
}
