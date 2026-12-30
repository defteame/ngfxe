// SPDX-License-Identifier: MPL-2.0

//! The phone's [`Face`], which the core sends the page with the phone: the catalogue's face of the board
//! ([`board_face`]), its keys in the key set's order (the session's `KeyId` order), each a press or, for the charger, a
//! headset and the SIM out of its holder, a plug (the descriptors' `Key::is_plug`), each with what it is for (the
//! descriptors' `KeyFunction`s, by which the power button and plugs find their key), the user guide's own words for it
//! where they differ from the apps' (`Keypad::titles`) and its place on the phone where it is not the usual one
//! (`Keypad::places`); how its navigation key moves (`Keypad::nav`); what its keyboard types (`Keypad::typing`); its
//! main display's visible size; the title and the about text.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::card::BoardCard;
use ngfxe_catalogue::face::{BoardFace, board_face};

use ngfxe_app_model::input::KeyKind;
use ngfxe_app_model::stroke::Stroke;
use ngfxe_app_model::typing::{KeySigns, Typing};
use ngfxe_app_proto::face::{
    CableLists, DrawnLight, Face, FaceAbilities, FaceAccessory, FaceConnector, FaceEdge, FaceForm, FaceHold, FaceLight,
    FaceLightKind, FacePose, FaceProgram, KeyEdge, KeyFunction, KeyHalf, KeyMark, KeyPlace, KeySide, NavKey, NavPart,
    PowerKey,
};

/// A key function of the descriptors as the protocol carries it: the protocol has a word for each.
const fn function_of(f: ngfxe_catalogue::face::KeyFunction) -> KeyFunction {
    match f {
        ngfxe_catalogue::face::KeyFunction::Power => KeyFunction::Power,
        ngfxe_catalogue::face::KeyFunction::Hook => KeyFunction::Hook,
        ngfxe_catalogue::face::KeyFunction::Charger => KeyFunction::Charger,
        ngfxe_catalogue::face::KeyFunction::Headset => KeyFunction::Headset,
        ngfxe_catalogue::face::KeyFunction::UsbCable => KeyFunction::UsbCable,
        ngfxe_catalogue::face::KeyFunction::SimOut => KeyFunction::SimOut,
    }
}

/// A part of the navigation key as the protocol carries it.
const fn part_of(p: ngfxe_catalogue::face::NavPart) -> NavPart {
    use ngfxe_catalogue::face;
    match p {
        face::NavPart::Up => NavPart::Up,
        face::NavPart::Right => NavPart::Right,
        face::NavPart::Down => NavPart::Down,
        face::NavPart::Left => NavPart::Left,
        face::NavPart::Centre => NavPart::Centre,
    }
}

/// A side of the navigation key or of the display as the protocol carries it.
const fn side_of(s: ngfxe_catalogue::face::KeySide) -> KeySide {
    use ngfxe_catalogue::face;
    match s {
        face::KeySide::Left => KeySide::Left,
        face::KeySide::Right => KeySide::Right,
    }
}

/// A key's place in the descriptors as the protocol carries it: the protocol has a word for each.
const fn place_of(p: ngfxe_catalogue::face::KeyPlace) -> KeyPlace {
    use ngfxe_catalogue::face;
    match p {
        face::KeyPlace::Nav { at } => KeyPlace::Nav { at: part_of(at) },
        face::KeyPlace::Beside { side, half } => KeyPlace::Beside {
            side: side_of(side),
            half: match half {
                face::KeyHalf::Upper => KeyHalf::Upper,
                face::KeyHalf::Lower => KeyHalf::Lower,
            },
        },
        face::KeyPlace::Pad { row, col } => KeyPlace::Pad {
            row: row.number(),
            col: col.number(),
        },
        face::KeyPlace::Edge { side, slot } => KeyPlace::Edge {
            side: match side {
                face::KeyEdge::Left => KeyEdge::Left,
                face::KeyEdge::Right => KeyEdge::Right,
                face::KeyEdge::Top => KeyEdge::Top,
            },
            slot: slot.number(),
        },
        face::KeyPlace::Display { side, slot } => KeyPlace::Display {
            side: side_of(side),
            slot: slot.number(),
        },
        face::KeyPlace::Keyboard {
            row,
            start,
            width,
            rows,
            part,
        } => KeyPlace::Keyboard {
            row,
            start,
            width,
            rows,
            part: match part {
                Some(p) => Some(part_of(p)),
                None => None,
            },
        },
    }
}

/// What kind of body the phone has, as the protocol carries it.
const fn form_of(f: ngfxe_catalogue::face::FaceForm) -> FaceForm {
    match f {
        ngfxe_catalogue::face::FaceForm::Bar => FaceForm::Bar,
        ngfxe_catalogue::face::FaceForm::Fold => FaceForm::Fold,
        ngfxe_catalogue::face::FaceForm::Communicator => FaceForm::Communicator,
    }
}

/// A position a person brings the phone in, as the protocol carries it.
fn pose_of(p: &ngfxe_catalogue::face::FacePose) -> FacePose {
    FacePose {
        id: p.id.to_owned(),
        title: p.title.to_owned(),
        sensed: p.sensed,
        displays: p.displays.clone(),
        keys: p.keys.clone(),
        unanswered: p.unanswered.clone(),
        next: p.next.clone(),
        hold: match p.hold {
            ngfxe_catalogue::face::Hold::Upright => FaceHold::Upright,
            ngfxe_catalogue::face::Hold::Right => FaceHold::Right,
        },
    }
}

/// What the power key switches in the descriptors as the protocol carries it.
const fn power_of(p: ngfxe_catalogue::face::PowerKey) -> PowerKey {
    match p {
        ngfxe_catalogue::face::PowerKey::Phone => PowerKey::Phone,
        ngfxe_catalogue::face::PowerKey::Telephone => PowerKey::Telephone,
        ngfxe_catalogue::face::PowerKey::List => PowerKey::List,
    }
}

/// How a navigation key moves in the descriptors as the protocol carries it: the protocol has a word for each.
const fn nav_of(n: ngfxe_catalogue::face::NavKey) -> NavKey {
    match n {
        ngfxe_catalogue::face::NavKey::Apart => NavKey::Apart,
        ngfxe_catalogue::face::NavKey::Pad => NavKey::Pad,
        ngfxe_catalogue::face::NavKey::Stick => NavKey::Stick,
    }
}

/// The catalogue's face of the registered board `board_id` ([`board_face`]), or why it has none.
///
/// # Errors
/// The board is not registered, or the catalogue gives it no face.
pub fn catalogue_face(board_id: &str) -> Result<BoardFace, String> {
    let board = CATALOGUE
        .board(board_id)
        .ok_or_else(|| format!("board {board_id} is not registered"))?;
    board_face(&CATALOGUE, board)
}

/// The machine's words: the title, and the about text's lines.
#[must_use]
pub fn describe(facts: &BoardCard, ident: Option<(&str, &str, &str)>, image: &str) -> (String, String) {
    let title = match ident {
        Some((product, version, _)) => format!("ngfxe -- {} -- {product} V {version}", facts.board_title),
        None => format!("ngfxe -- {}", facts.board_title),
    };
    let firmware = match ident {
        Some((product, version, date)) => format!("{product}  V {version}  {date}"),
        None => "(no identity block)".to_owned(),
    };
    let about = format!(
        "The phone\n  board       {} -- {}\n  silicon     {} -- {}\n  companion   {} -- {}\n  firmware    {firmware}\n  \
         image       {image}\n",
        facts.board_id,
        facts.board_title,
        facts.silicon_id,
        facts.silicon_title,
        facts.companion_id,
        facts.companion_title,
    );
    (title, about)
}

/// The face of the board `facts` describe: the catalogue's ([`catalogue_face`]), with the title and about text from the
/// facts, its displays and the built-in looks that fit it (`crate::skin`; a host adds the imported ones,
/// `skin::with_installed`). A board the catalogue gives no face (never one the node resolved, whose face the
/// catalogue's tests check) has no key and no screen, and its about text says why.
#[must_use]
pub fn face_of(facts: &BoardCard, ident: Option<(&str, &str, &str)>, image: &str) -> Face {
    let (title, about) = describe(facts, ident, image);
    let f = match catalogue_face(facts.board_id) {
        Ok(f) => f,
        Err(why) => {
            return Face {
                title,
                about: format!("{about}  face        {why}\n"),
                ..Face::default()
            };
        }
    };
    let names: Vec<String> = f.keys.iter().map(|k| (*k).to_owned()).collect();
    // what a skin may name of it: the device the skins are fitted to, its displays here
    let device = crate::skin::device_of(&f);
    let mut displays = crate::skin::displays_of(&device, f.glass.as_ref().map(glass_of));
    for (display, of) in displays.iter_mut().zip(&f.displays) {
        display.touch = of.touch;
        display.commands = of.commands;
    }
    let skins = crate::skin::fitting(&device, &crate::skin::builtin(), &[]);
    Face {
        kinds: f
            .plugs
            .iter()
            .map(|&plug| if plug { KeyKind::Plug } else { KeyKind::Press })
            .collect(),
        functions: f
            .functions
            .iter()
            .map(|fs| fs.iter().copied().map(function_of).collect())
            .collect(),
        titles: titles_of(&f.titles),
        marks: marks_of(&f.marks),
        places: places_of(&f.places),
        nav: nav_of(f.nav),
        power_key: power_of(f.power),
        one_at_a_time: f.one_at_a_time,
        typing: f.typing.as_ref().map(|t| Box::new(typing_of(t))),
        strokes: f.strokes.iter().map(stroke_of).collect(),
        names,
        lcd_w: f.lcd[0],
        lcd_h: f.lcd[1],
        title,
        about,
        displays,
        form: form_of(f.form),
        poses: f.poses.iter().map(pose_of).collect(),
        skins,
        connectors: f.connectors.iter().map(connector_of).collect(),
        lights: f.lights.iter().map(light_of).collect(),
        drawn_lights: f.drawn_lights.iter().map(drawn_light_of).collect(),
        sensors: f.sensors.iter().map(sensor_of).collect(),
        buzzer: f.buzzer,
        bluetooth: f.bluetooth,
        abilities: abilities_of(f.abilities),
        stream_menu: f.abilities.stream.menu().map(str::to_owned),
        ..Face::default()
    }
}

/// The words a phone's user guide has for its keys where they are the guide's own, as the app's face carries them: a
/// key's or `None`, in key order; nothing at all where the guide names every key as the apps do.
fn titles_of(titles: &[Option<&'static str>]) -> Vec<Option<String>> {
    if titles.iter().all(Option::is_none) {
        return Vec::new();
    }
    titles.iter().map(|t| t.map(str::to_owned)).collect()
}

/// What a phone's keyboard types, as the app's face carries it.
fn typing_of(t: &ngfxe_catalogue::face::FaceTyping) -> Typing {
    let signs = t.keys.iter().map(|&(key, signs)| KeySigns {
        key,
        alone: signs.alone,
        shift: signs.shift,
        third: signs.third.to_owned(),
        both: signs.both.to_owned(),
    });
    Typing {
        shift: t.shift.clone(),
        third: t.third,
        third_apart_ms: t.third_apart_ms,
        ctrl: t.ctrl,
        programs: t.programs.clone(),
        keys: signs.collect(),
    }
}

/// What a phone does with several of its keys, as the app's face carries it.
fn stroke_of(s: &ngfxe_catalogue::face::FaceStroke) -> Stroke {
    Stroke {
        name: s.name.to_owned(),
        held: s.held.clone(),
        key: s.key,
        times: s.times,
        lead_ms: s.lead_ms,
    }
}

/// A sign of the descriptors as the protocol carries it: the protocol has a word for each.
const fn mark_of(m: ngfxe_catalogue::face::Mark) -> KeyMark {
    use ngfxe_catalogue::face::Mark;
    match m {
        Mark::Bars => KeyMark::Bars,
        Mark::Programs => KeyMark::Programs,
        Mark::Dot => KeyMark::Dot,
        Mark::DotHigh => KeyMark::DotHigh,
        Mark::DotLow => KeyMark::DotLow,
        Mark::Triangle => KeyMark::Triangle,
    }
}

/// The signs of a phone's own on its keys, as the app's face carries them: a key's or `None`, in key order; nothing at
/// all where every key has the usual one.
fn marks_of(marks: &[Option<ngfxe_catalogue::face::Mark>]) -> Vec<Option<KeyMark>> {
    if marks.iter().all(Option::is_none) {
        return Vec::new();
    }
    marks.iter().map(|m| m.map(mark_of)).collect()
}

/// The places of a phone's keys where they are not the usual ones, as the app's face carries them: a key's or `None`,
/// in key order; nothing at all where every key is in its usual place.
fn places_of(places: &[Option<ngfxe_catalogue::face::KeyPlace>]) -> Vec<Option<KeyPlace>> {
    if places.iter().all(Option::is_none) {
        return Vec::new();
    }
    places.iter().map(|p| p.map(place_of)).collect()
}

/// The main display's glass, as the app's face carries it.
#[must_use]
pub fn glass_of(g: &ngfxe_catalogue::face::FaceGlass) -> ngfxe_app_proto::face::FaceGlass {
    ngfxe_app_proto::face::FaceGlass {
        pitch: g.pitch_um,
        round: g.round_um,
        ground: g.unlit.ground,
        ink: g.unlit.ink,
        ground_lit: g.lit.ground,
        ink_lit: g.lit.ink,
        detail: ngfxe_app_proto::face::GlassDetail {
            line: g.line_um,
            shadow: g.shadow.offset_um,
            blur: g.shadow.blur_um,
            dark: g.shadow.dark_pct,
            own_light: g.own_light_pct,
            clear: g.clear_permille,
            grain: g.grain.size_um,
            grain_light: g.grain.permille,
        },
    }
}

/// A setting of the phone's world, as the app's face carries it.
fn sensor_of(s: &ngfxe_catalogue::face::SensorSetting) -> ngfxe_app_proto::face::FaceSensor {
    ngfxe_app_proto::face::FaceSensor {
        name: s.name.to_owned(),
        id: s.id,
        unit: s.unit.to_owned(),
        min: s.min,
        max: s.max,
        step: s.step,
        default: s.default,
    }
}

/// The lists the phone gives a computer, as the app's face carries them.
const fn lists_of(l: ngfxe_desc::CableLists) -> CableLists {
    CableLists {
        contacts: l.contacts,
        messages: l.messages,
        calendar: l.calendar,
        calls: l.calls,
    }
}

/// What the phone can do, as the app's face carries it.
fn abilities_of(a: ngfxe_catalogue::face::FaceAbilities) -> FaceAbilities {
    FaceAbilities {
        multimedia: a.multimedia,
        java: a.java,
        browser: a.browser,
        html: a.html,
        pages_end_browser: a.pages_end_browser,
        pages_slow: a.pages_slow,
        long_start_s: a.long_start_s,
        files: a.files,
        lists: lists_of(a.lists),
        content: a.content,
        folders: a.folders,
        drives: a.drives,
        camera: a.camera,
        infrared: a.infrared,
        packet_data: a.packet_data,
        battery_charge: a.battery_charge,
        mail: program_of(a.mail),
        stream: program_of(a.stream),
        sync: program_of(a.sync),
    }
}

/// A program of the phone's own that uses a service on the network, as the app's face carries it.
fn program_of(p: ngfxe_desc::NetProgram) -> FaceProgram {
    match p {
        ngfxe_desc::NetProgram::No => FaceProgram::No,
        ngfxe_desc::NetProgram::Typed | ngfxe_desc::NetProgram::Chosen(_) => FaceProgram::Typed,
        ngfxe_desc::NetProgram::Sent | ngfxe_desc::NetProgram::SentWith(_) => FaceProgram::Sent,
        ngfxe_desc::NetProgram::SentAlone | ngfxe_desc::NetProgram::SentAloneWith(_) => FaceProgram::SentAlone,
    }
}

/// What a light is for, by its word: a signal, and any kind a later board adds, is a light that is none of the others'.
fn kind_of(k: ngfxe_catalogue::face::LightKind) -> FaceLightKind {
    use ngfxe_catalogue::face::LightKind;
    match k {
        LightKind::Display => FaceLightKind::Display,
        LightKind::Keypad => FaceLightKind::Keypad,
        LightKind::Torch => FaceLightKind::Torch,
        LightKind::Cover => FaceLightKind::Cover,
        _ => FaceLightKind::Signal,
    }
}

/// A light a fitted accessory shows that the machine never drives, as the protocol carries it.
fn drawn_light_of(l: &ngfxe_catalogue::face::DrawnLight) -> DrawnLight {
    DrawnLight {
        id: l.id.to_owned(),
        kind: kind_of(l.kind),
        group: l.group.to_owned(),
        rgb: l.rgb,
        part: l.part.to_owned(),
    }
}

/// A light of the board's as the protocol carries it: its kind and its edge by their words.
fn light_of(l: &ngfxe_catalogue::face::Light) -> FaceLight {
    use ngfxe_catalogue::face::Edge;
    FaceLight {
        id: l.id.to_owned(),
        kind: kind_of(l.kind),
        group: l.group.to_owned(),
        leds: l.leds,
        rgb: l.rgb,
        edge: match l.place.edge {
            Edge::Front => FaceEdge::Front,
            Edge::Left => FaceEdge::Left,
            Edge::Right => FaceEdge::Right,
            Edge::Top => FaceEdge::Top,
            Edge::Bottom => FaceEdge::Bottom,
            Edge::Back => FaceEdge::Back,
        },
        from: l.place.from,
        to: l.place.to,
        signals: l.signals,
    }
}

/// A connector of the catalogue's face as the protocol carries it: its id and kind by their words, each accessory with
/// the key that carries it and its words while in.
fn connector_of(c: &ngfxe_catalogue::face::FaceConnector) -> FaceConnector {
    FaceConnector {
        id: c.id.to_owned(),
        kind: c.kind.word().to_owned(),
        options: c
            .options
            .iter()
            .map(|a| FaceAccessory {
                id: a.id.to_owned(),
                title: a.title.to_owned(),
                key: a.key.and_then(|k| u16::try_from(k).ok()),
                inside: c.kind.inside().to_owned(),
                identified: a.identified,
            })
            .collect(),
        default: c.default.map(str::to_owned),
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_catalogue::face::{
        EdgeSlot, KeyEdge, KeyFunction, KeyHalf, KeyPlace, KeySide, NavPart, PadColumn, PadRow,
    };

    /// The protocol carries each key function the descriptors name by the descriptors' own word (`KeyFunction::word`):
    /// the two spellings are one.
    #[test]
    fn a_key_function_is_carried_by_its_word() {
        for f in [
            KeyFunction::Power,
            KeyFunction::Hook,
            KeyFunction::Charger,
            KeyFunction::Headset,
            KeyFunction::UsbCable,
            KeyFunction::SimOut,
        ] {
            let carried = super::function_of(f);
            assert_eq!(serde_json::to_value(carried).expect("a word"), f.word(), "{f:?}");
        }
    }

    /// A key the guide names in words of its own carries them, in key order beside the others' `None`; a phone whose
    /// guide names every key as the apps do carries none.
    #[test]
    fn a_guides_own_words_for_a_key_are_carried() {
        assert_eq!(
            super::titles_of(&[None, Some("Navi key"), None]),
            [None, Some(String::from("Navi key")), None]
        );
        assert!(super::titles_of(&[None, None]).is_empty());
        assert!(super::titles_of(&[]).is_empty());
    }

    /// A sign of the phone's own is carried by its word, in key order beside the others' `None`; a phone with none
    /// carries nothing.
    #[test]
    fn a_phones_own_signs_are_carried() {
        use ngfxe_catalogue::face::Mark;
        for (mark, word) in [
            (Mark::Bars, "bars"),
            (Mark::Programs, "programs"),
            (Mark::Dot, "dot"),
            (Mark::DotHigh, "dot_high"),
            (Mark::DotLow, "dot_low"),
            (Mark::Triangle, "triangle"),
        ] {
            let carried = super::marks_of(&[None, Some(mark)]);
            assert_eq!(
                serde_json::to_value(carried).expect("words"),
                serde_json::json!([null, word])
            );
        }
        assert!(super::marks_of(&[None, None]).is_empty());
        assert!(super::marks_of(&[]).is_empty());
    }

    /// A key with a place of its own carries it, in key order beside the others' `None`, each kind in the protocol's
    /// words; a phone whose keys are all in their usual places carries none.
    #[test]
    fn a_keys_own_place_is_carried() {
        let words = [
            (KeyPlace::Nav { at: NavPart::Centre }, r#"{"on":"nav","at":"centre"}"#),
            (
                KeyPlace::Beside {
                    side: KeySide::Left,
                    half: KeyHalf::Lower,
                },
                r#"{"on":"beside","side":"left","half":"lower"}"#,
            ),
            (
                KeyPlace::Pad {
                    row: PadRow::Over,
                    col: PadColumn::Right,
                },
                r#"{"on":"pad","row":0,"col":2}"#,
            ),
            (
                KeyPlace::Edge {
                    side: KeyEdge::Top,
                    slot: EdgeSlot::Second,
                },
                r#"{"on":"edge","side":"top","slot":1}"#,
            ),
            (
                KeyPlace::Display {
                    side: KeySide::Right,
                    slot: EdgeSlot::Fourth,
                },
                r#"{"on":"display","side":"right","slot":3}"#,
            ),
            (
                KeyPlace::Keyboard {
                    row: 0,
                    start: 13,
                    width: 13,
                    rows: 1,
                    part: None,
                },
                r#"{"on":"keyboard","row":0,"start":13,"width":13,"rows":1}"#,
            ),
            (
                KeyPlace::Keyboard {
                    row: 4,
                    start: 80,
                    width: 16,
                    rows: 2,
                    part: Some(NavPart::Centre),
                },
                r#"{"on":"keyboard","row":4,"start":80,"width":16,"rows":2,"part":"centre"}"#,
            ),
        ];
        for (place, text) in words {
            let carried = super::places_of(&[None, Some(place)]);
            assert_eq!(carried[0], None);
            assert_eq!(serde_json::to_string(&carried[1]).expect("a place"), text, "{place:?}");
        }
        assert!(super::places_of(&[None, None]).is_empty());
        assert!(super::places_of(&[]).is_empty());
    }

    /// What the power key switches is carried in the protocol's word for it, and a face leaves the usual out.
    #[test]
    fn what_the_power_key_switches_is_carried() {
        use ngfxe_catalogue::face::PowerKey;
        for (power, word, left_out) in [
            (PowerKey::Phone, r#""phone""#, true),
            (PowerKey::Telephone, r#""telephone""#, false),
            (PowerKey::List, r#""list""#, false),
        ] {
            let carried = super::power_of(power);
            assert_eq!(serde_json::to_string(&carried).expect("a word"), word);
            assert_eq!(carried.is_phone(), left_out);
        }
    }

    /// Every way a navigation key moves is carried in the protocol's word for it.
    #[test]
    fn how_a_navigation_key_moves_is_carried() {
        use ngfxe_catalogue::face::NavKey;
        for (nav, word) in [
            (NavKey::Apart, r#""apart""#),
            (NavKey::Pad, r#""pad""#),
            (NavKey::Stick, r#""stick""#),
        ] {
            assert_eq!(serde_json::to_string(&super::nav_of(nav)).expect("a word"), word);
        }
    }
}
