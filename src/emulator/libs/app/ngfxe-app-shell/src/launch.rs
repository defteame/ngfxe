// SPDX-License-Identifier: MPL-2.0

//! A launch planned once for both hosts from the facts each read (the image identified, the person's options, the phone
//! folder's places and whether it holds a die, the folder's snapshots and replays by name): what a phone's session
//! opens with. No file is read and no machine built here: a host reads the bytes this names, and the session driver
//! opens the session.
//!
//! - [`plan`]: the session's options for an image run with the person's options as a phone. The image is only ever
//!   read; with the state kept, the session starts from the phone's own die once there is one, its backup domain in its
//!   `rtc.txt`, and the phone folder keeps what it leaves. Every option becomes the field its flag fills; an option the
//!   board cannot honour is left out and reported, never refused. The plugs the phone was left with (the charger, a
//!   headset, the SIM card taken out, an identified accessory on the Pop-Port's line) are restored at its first step
//!   ([`Plan::plugs`]), and the world settings it was left with given to it there ([`Plan::sensors`]).
//! - [`newest_snapshot`] and [`snapshot_from`]: a restart from a snapshot, which one "the newest" is, and the die its
//!   session starts from.
//! - [`replays`]: the next replay folder's number and the old ones to prune.
//! - [`copies_start`]: whether the session opens from a copy of its start die in its replay folder.

use ngfxe_app_model::folder::REPLAYS_KEPT;
use ngfxe_app_model::options::PhoneOptions;
use ngfxe_app_proto::face::Face;
use ngfxe_emu_proto::common::{HostPath, PlugAction, PlugAt};
use ngfxe_emu_proto::options::{ImageSource, PhoneFolderRef, SessionOptions};

use crate::image::PhoneImage;

/// A phone folder's places as its host names them (the desktop's paths, the browser's storage's) and what the host read
/// of it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Place<'a> {
    /// The image's file.
    pub image: &'a str,
    /// The phone folder's name.
    pub slug: &'a str,
    /// Its die.
    pub die: &'a str,
    /// Its backup domain's file.
    pub rtc: &'a str,
    /// The folder holds a die: a file with something in it.
    pub has_die: bool,
    /// The folder's die is an empty file (from a start or save cut short): no memory, so the phone starts from its
    /// image again, as a phone that never ran, and says so ([`plan`]'s notes).
    pub empty_die: bool,
    /// The phone was switched off or closed before the operator's settings reached it, as its folder says
    /// ([`crate::kept::settings_due`]).
    pub settings_due: bool,
}

/// What a phone whose kept die was an empty file is told when it starts ([`Place::empty_die`]).
const EMPTY_DIE: &str = "Its saved memory was empty, so it starts from its flash image";

/// What a launch starts from ([`plan`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The session's options.
    pub options: SessionOptions,
    /// The file the session starts from: the image, or the phone's kept die.
    pub from: String,
    /// It is a whole die (`--flash`), else an MCU image (`--firmware`).
    pub whole: bool,
    /// The phone's state is kept: its die (written incrementally and at the end) and its backup domain.
    pub keep: bool,
    /// It starts from the kept die.
    pub from_kept_die: bool,
    /// What the host reports as notices: what the options asked for that the board cannot honour
    /// (`PhoneOptions::fitted`), and a kept memory found empty (`EMPTY_DIE`).
    pub notes: Vec<String>,
    /// The plugs the phone was left with, restored at its first step (`kept_plugs`): the session driver gives them as
    /// logged plug commands unless the session restores a snapshot, which holds its own.
    pub plugs: Vec<(PlugAt, PlugAction)>,
    /// The world settings the phone was left with (`kept_sensors`), like the plugs: sensor commands at its first step,
    /// by id, unless the session restores a snapshot.
    pub sensors: Vec<(u16, i32)>,
}

/// The world settings `o` keeps, as a start gives them (`PhoneOptions::sensors`): each by its id on `face`, in the
/// face's order; a name the face lacks, a value out of its range, and a turn (the compass's calibration, a control's)
/// are left out: a phone starts still.
#[must_use]
fn kept_sensors(o: &PhoneOptions, face: &Face) -> Vec<(u16, i32)> {
    face.sensors
        .iter()
        .filter(|s| s.name != "turn")
        .filter_map(|s| {
            let v = *o.sensors.get(&s.name)?;
            (s.min..=s.max).contains(&v).then_some((s.id, v))
        })
        .collect()
}

/// The plugs `o` keeps, as a start from the phone's memory or image restores them, at the connectors of `face` in order
/// (`PhoneOptions::kept_plug`): each accessory a plug key carries, or that names itself on the Pop-Port's line, that a
/// start plugs in or pulls out; nothing for one a phone starts with as it is.
#[must_use]
fn kept_plugs(o: &PhoneOptions, face: &Face) -> Vec<(PlugAt, PlugAction)> {
    face.connectors
        .iter()
        .flat_map(|c| {
            c.options
                .iter()
                .filter(|a| a.identified || a.key.is_some())
                .filter_map(|a| {
                    o.kept_plug(&c.kind, &a.id, a.identified).map(|on| {
                        (
                            PlugAt::new(&c.id, &a.id),
                            if on { PlugAction::In } else { PlugAction::Out },
                        )
                    })
                })
        })
        .collect()
}

/// A die or an MCU image as the session's options name it.
#[must_use]
pub fn source(path: &str, whole: bool) -> ImageSource {
    let path = HostPath(path.to_owned());
    if whole {
        ImageSource::Flash(path)
    } else {
        ImageSource::Firmware(path)
    }
}

/// The session options for `img` run with `o` as the phone at `place`; `is_file` says whether a file the options name
/// exists (the camera's picture, the microphone's sound).
///
/// # Errors
/// In the launcher's words, in this order: the options do not check, or the image cannot run.
pub fn plan(
    img: &PhoneImage,
    o: &PhoneOptions,
    place: &Place<'_>,
    is_file: impl Fn(&str) -> bool,
) -> Result<Plan, String> {
    // the options as the image's board can honour them (an image that resolves to no board is refused below: its
    // options are checked as they are, the refusals in the same order)
    let (o, mut notes) = match img.machine.as_ref() {
        Some(m) => o.fitted(m.traits),
        None => (o.clone(), Vec::new()),
    };
    if o.keep_state && place.empty_die && !place.has_die {
        notes.push(EMPTY_DIE.to_owned());
    }
    if let Some(why) = o.check(is_file) {
        return Err(why);
    }
    if !img.ok {
        return Err(format!("This flash image cannot run: {}.", img.why));
    }
    let traits = img.machine.as_ref().map(|m| m.traits).unwrap_or_default();
    let mut options = SessionOptions::default();
    let from_kept_die = o.keep_state && place.has_die;
    let from = if from_kept_die { place.die } else { place.image };
    let whole = from_kept_die || img.whole_die;
    options.media.image = Some(source(from, whole));
    if o.keep_state {
        options.rtc.file = Some(HostPath(place.rtc.to_owned()));
        options.keep = Some(PhoneFolderRef {
            folder: place.slug.to_owned(),
        });
    }
    o.apply(&mut options, traits);
    // the operator's settings come by themselves once, to a new phone: one that has run before is sent them only while
    // they have yet to reach it, and when asked for (Send all settings). A snapshot restored over it says for itself
    // whether they have (the network's section `net.ota`)
    options.net.cell.settings = !from_kept_die || place.settings_due;
    let plugs = img
        .machine
        .as_ref()
        .map(|m| kept_plugs(&o, &m.face))
        .unwrap_or_default();
    let sensors = img
        .machine
        .as_ref()
        .map(|m| kept_sensors(&o, &m.face))
        .unwrap_or_default();
    Ok(Plan {
        options,
        from: from.to_owned(),
        whole,
        keep: o.keep_state,
        from_kept_die,
        notes,
        plugs,
        sensors,
    })
}

/// The snapshot a restart from "the newest" takes, from the folder's snapshot file names: the newest of the phone's own
/// DSP mode where there is one (`own`: an LLE phone's `snap-lle-…`), else the newest (names are time-stamped, so name
/// order is time order). `None`: the folder has none.
#[must_use]
pub fn newest_snapshot(mut names: Vec<String>, own: impl Fn(&str) -> bool) -> Option<String> {
    names.sort();
    match names.iter().rposition(|n| own(n)) {
        Some(i) => Some(names.remove(i)),
        None => names.pop(),
    }
}

/// The die a session that restores a snapshot starts from, and whether it is a whole die. A snapshot restores only onto
/// the die its session started from: `named`, the start die whose hash the snapshot names when the host found one
/// (among the folder's replays' start dies, newest first, then the image: [`crate::startdie`]); else `last_start`, the
/// newest replay's copy of the kept die; else the image itself (the session then says why it refuses).
#[must_use]
pub fn snapshot_from(named: Option<&str>, last_start: Option<&str>, image: &str, whole_die: bool) -> (String, bool) {
    let from = named.or(last_start).unwrap_or(image);
    (from.to_owned(), from != image || whole_die)
}

/// Whether the session opens from a copy of its start die in its replay folder (`start.nor`): one from the kept die
/// does, so its log names a file that stays; so does one that restores a snapshot onto a whole die, so the snapshots
/// taken in it find their die ([`crate::startdie`]). `card`: the phone's slot has a memory card in and its image is a whole die;
/// one that starts from its image is copied too then, since the card lies beside the die the session opens.
#[must_use]
pub const fn copies_start(from_kept_die: bool, snapshot: bool, whole: bool, card: bool) -> bool {
    ((from_kept_die || card) && !snapshot) || (snapshot && whole)
}

/// A phone folder's replay folders, by number ([`replays`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replays {
    /// The newest there is (its `start.nor`, when it keeps one, is the last session's copy of the kept die).
    pub last: Option<u64>,
    /// The next session's.
    pub next: u64,
    /// The oldest, to remove: the folder keeps `REPLAYS_KEPT` (`ngfxe_app_model::folder`), counting the new one, and
    /// those a kept snapshot needs.
    pub pruned: Vec<u64>,
}

/// The replay folders' numbers among the names a host listed in a phone folder's replays (each name that is a number,
/// in listed order): what [`replays`] and [`crate::startdie::candidates`] take.
#[must_use]
pub fn replay_numbers(names: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<u64> {
    names.into_iter().filter_map(|n| n.as_ref().parse().ok()).collect()
}

/// The next replay folder and the ones to prune, from the folder's numbered entries in any order ([`replay_numbers`]):
/// all but the newest `REPLAYS_KEPT` (counting the new one) go, but for those of `needed`, the folders whose start die
/// a kept snapshot restores onto ([`crate::startdie`]).
#[must_use]
pub fn replays(mut numbers: Vec<u64>, needed: &[u64]) -> Replays {
    numbers.sort_unstable();
    let last = numbers.last().copied();
    let keep_from = (numbers.len() + 1).saturating_sub(REPLAYS_KEPT);
    numbers.truncate(keep_from);
    numbers.retain(|n| !needed.contains(n));
    Replays {
        last,
        next: last.map_or(1, |n| n + 1),
        pruned: numbers,
    }
}

/// The replay folders [`replays`] would prune but for a snapshot, oldest first, from the folder's numbered entries in
/// any order: those a host looks into for [`needed`].
#[must_use]
pub fn prunable(numbers: &[u64]) -> Vec<u64> {
    replays(numbers.to_vec(), &[]).pruned
}

/// The replay folders a kept snapshot needs among those [`replays`] would prune ([`replays`]' `needed`): for each start
/// a snapshot names (`wanted`, read from the snapshots: the die's hash, and wherever a host keeps more media, what else
/// the snapshot checks as it restores) that no folder kept anyway holds, the newest folder that holds it. `keys`: each
/// folder's start, by the same key, where it keeps a copy ([`crate::startdie::die_hash`]). So the folder keeps at most
/// one start per start its snapshots were taken on, besides the newest.
#[must_use]
pub fn needed<K: PartialEq + Copy>(numbers: &[u64], keys: &[(u64, K)], wanted: &[K]) -> Vec<u64> {
    let prunable = prunable(numbers);
    let held = |n: &u64| keys.iter().find(|(m, _)| m == n).map(|&(_, k)| k);
    let kept: Vec<K> = numbers
        .iter()
        .filter(|n| !prunable.contains(n))
        .filter_map(held)
        .collect();
    let mut out: Vec<u64> = Vec::new();
    for want in wanted.iter().filter(|w| !kept.contains(w)) {
        if let Some(n) = prunable.iter().rev().copied().find(|n| held(n) == Some(*want))
            && !out.contains(&n)
        {
            out.push(n);
        }
    }
    out.sort_unstable();
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;

    use ngfxe_app_model::options::{BoardTraits, CameraChoice};
    use ngfxe_emu_proto::options::{PdchCoding, PdchSlots};

    use super::*;
    use crate::image::MachineInfo;

    fn image(whole_die: bool) -> PhoneImage {
        PhoneImage {
            path: PathBuf::from("images/a.fls"),
            ok: true,
            whole_die,
            machine: Some(MachineInfo {
                traits: BoardTraits {
                    battery_pack: true,
                    camera: true,
                    ir: true,
                    cover: true,
                    pop_port: true,
                    cover_shell: "fun-shell",
                    packet_coding: PdchCoding::Cs4,
                    mail: true,
                    packet_slots: PdchSlots::Three,
                    stream: true,
                },
                ..MachineInfo::default()
            }),
            ..PhoneImage::default()
        }
    }

    /// The reference boards' three connectors as a face carries them, the Pop-Port taking a basic headset by its key
    /// and two identified accessories.
    pub(crate) fn three_connectors() -> Face {
        use ngfxe_app_proto::face::{FaceAccessory, FaceConnector};
        let acc = |id: &str, key: Option<u16>, identified: bool| FaceAccessory {
            id: id.into(),
            title: id.into(),
            key,
            inside: String::new(),
            identified,
        };
        let con = |id: &str, kind: &str, options: Vec<FaceAccessory>| FaceConnector {
            id: id.into(),
            kind: kind.into(),
            options,
            default: None,
        };
        Face {
            connectors: vec![
                con("charger-jack", "dc-jack", vec![acc("charger", Some(1), false)]),
                con(
                    "pop-port",
                    "pop-port",
                    vec![
                        acc("headset", Some(2), false),
                        acc("loopset", None, true),
                        acc("car-kit", None, true),
                    ],
                ),
                con("sim", "sim-holder", vec![acc("sim-card", Some(3), false)]),
            ],
            ..Face::default()
        }
    }

    /// The plugs a phone was left with are restored as it starts (the charger and the headset in, the car kit on the
    /// line, the SIM card out), at the face's connectors in order; a phone left as a phone starts gets none, and the
    /// session's options are the same whatever is kept.
    #[test]
    fn the_plugs_a_phone_was_left_with_are_put_back_as_it_starts() {
        let face = three_connectors();
        assert!(kept_plugs(&PhoneOptions::default(), &face).is_empty());
        let left = PhoneOptions {
            charger: true,
            headset: true,
            sim_holder: false,
            pop_port: "car-kit".into(),
            ..PhoneOptions::default()
        };
        assert_eq!(
            kept_plugs(&left, &face),
            [
                (PlugAt::new("charger-jack", "charger"), PlugAction::In),
                (PlugAt::new("pop-port", "headset"), PlugAction::In),
                (PlugAt::new("pop-port", "car-kit"), PlugAction::In),
                (PlugAt::new("sim", "sim-card"), PlugAction::Out),
            ]
        );
        let mut img = image(true);
        if let Some(m) = img.machine.as_mut() {
            m.face = face;
        }
        let planned = plan(&img, &left, &PLACE, |_| true).unwrap();
        assert_eq!(planned.plugs.len(), 4);
        let as_new = plan(&img, &PhoneOptions::default(), &PLACE, |_| true).unwrap();
        assert!(as_new.plugs.is_empty());
        assert_eq!(
            planned.options, as_new.options,
            "the plugs are inputs of the run, never its options"
        );
    }

    /// The world settings a phone was left with are given as it starts, by id in the face's order (a name the face
    /// lacks, and a value out of range, left out); a phone left as it starts gets none, and the session's options are
    /// the same whatever is kept.
    #[test]
    fn the_settings_of_its_world_a_phone_was_left_with_are_given_as_it_starts() {
        use ngfxe_app_proto::face::FaceSensor;
        let setting = |name: &str, id: u16, min: i32, max: i32| FaceSensor {
            name: name.into(),
            id,
            unit: String::new(),
            min,
            max,
            step: 1,
            default: 0,
        };
        let face = Face {
            sensors: vec![
                setting("heading", 256, 0, 3599),
                setting("turn", 258, -3600, 3600),
                setting("temperature", 259, -400, 1250),
            ],
            ..three_connectors()
        };
        assert!(kept_sensors(&PhoneOptions::default(), &face).is_empty());
        let mut left = PhoneOptions::default();
        for (name, v) in [
            ("temperature", 370),
            ("heading", 900),
            ("field", 300),
            ("smell", 1),
            ("turn", 490),
        ] {
            left.sensors.insert(name.into(), v);
        }
        assert_eq!(kept_sensors(&left, &face), [(256, 900), (259, 370)]);
        left.sensors.insert("heading".into(), 3600);
        assert_eq!(
            kept_sensors(&left, &face),
            [(259, 370)],
            "a value out of its range left out"
        );
        let mut img = image(true);
        if let Some(m) = img.machine.as_mut() {
            m.face = face;
        }
        let planned = plan(&img, &left, &PLACE, |_| true).unwrap();
        assert_eq!(planned.sensors, [(259, 370)]);
        let as_new = plan(&img, &PhoneOptions::default(), &PLACE, |_| true).unwrap();
        assert!(as_new.sensors.is_empty());
        assert_eq!(
            planned.options, as_new.options,
            "the world's settings are inputs of the run, never its options"
        );
    }

    const PLACE: Place<'static> = Place {
        image: "images/a.fls",
        slug: "ab-12-0100-ff",
        die: "phones/ab-12-0100-ff/media/kept.nor",
        rtc: "phones/ab-12-0100-ff/rtc.txt",
        has_die: false,
        empty_die: false,
        settings_due: false,
    };

    #[test]
    fn a_new_phone_starts_from_its_image_and_a_kept_one_from_its_die() {
        let o = PhoneOptions {
            keep_state: true,
            ..PhoneOptions::default()
        };
        // nothing kept yet: the image, as what it is
        let p = plan(&image(false), &o, &PLACE, |_| false).unwrap();
        assert_eq!(
            (p.from.as_str(), p.whole, p.from_kept_die, p.keep),
            ("images/a.fls", false, false, true)
        );
        assert_eq!(p.options.media.image, Some(source("images/a.fls", false)));
        assert_eq!(p.options.rtc.file, Some(HostPath(PLACE.rtc.to_owned())));
        assert_eq!(p.options.keep.as_ref().map(|k| k.folder.as_str()), Some(PLACE.slug));
        assert!(p.notes.is_empty());
        // a die kept: the session starts from it, a whole die
        let kept = Place { has_die: true, ..PLACE };
        let p = plan(&image(false), &o, &kept, |_| false).unwrap();
        assert_eq!((p.from.as_str(), p.whole, p.from_kept_die), (PLACE.die, true, true));
        // the state not kept: the image whatever the folder holds, no file of the folder named
        let fresh = PhoneOptions {
            keep_state: false,
            ..PhoneOptions::default()
        };
        let p = plan(&image(true), &fresh, &kept, |_| false).unwrap();
        assert_eq!(
            (p.from.as_str(), p.whole, p.from_kept_die, p.keep),
            ("images/a.fls", true, false, false)
        );
        assert!(p.options.rtc.file.is_none() && p.options.keep.is_none());
    }

    /// The operator's settings come by themselves to a new phone, and to one closed before they reached it; not to one that
    /// has had them, whatever its image and with the network off too.
    #[test]
    fn the_operator_s_settings_come_by_themselves_until_a_phone_has_had_them() {
        let kept = Place { has_die: true, ..PLACE };
        let sent = |place: &Place<'_>, keep_state: bool, network: bool| {
            let o = PhoneOptions {
                keep_state,
                network,
                ..PhoneOptions::default()
            };
            let p = plan(&image(true), &o, place, |_| false).unwrap();
            p.options.net.cell.settings
        };
        for network in [true, false] {
            assert!(sent(&PLACE, true, network), "a new phone, and one reset");
            assert!(
                !sent(&kept, true, network),
                "one that has had them, or was kept by an older ngfxe"
            );
            let due = Place {
                settings_due: true,
                ..kept
            };
            assert!(sent(&due, true, network), "closed before they reached it");
            assert!(sent(&kept, false, network), "nothing kept: new at each start");
        }
        let empty = Place {
            empty_die: true,
            ..PLACE
        };
        assert!(sent(&empty, true, true), "its memory lost: new again");
    }

    #[test]
    fn a_phone_whose_kept_die_is_an_empty_file_starts_from_its_image_and_is_told() {
        let o = PhoneOptions {
            keep_state: true,
            ..PhoneOptions::default()
        };
        // an empty file is no memory: the image, as for a phone that never ran — and the person is told
        let empty = Place {
            empty_die: true,
            ..PLACE
        };
        let p = plan(&image(false), &o, &empty, |_| false).unwrap();
        assert_eq!(
            (p.from.as_str(), p.from_kept_die, p.keep),
            ("images/a.fls", false, true)
        );
        assert_eq!(p.notes, [EMPTY_DIE]);
        // its state not kept: its folder is not read, nothing said
        let fresh = PhoneOptions {
            keep_state: false,
            ..PhoneOptions::default()
        };
        assert!(plan(&image(false), &fresh, &empty, |_| false).unwrap().notes.is_empty());
    }

    #[test]
    fn the_options_are_checked_before_the_image_and_a_file_is_asked_for_by_its_name() {
        let o = PhoneOptions {
            camera: CameraChoice::File,
            camera_file: "pictures/cat.png".to_owned(),
            ..PhoneOptions::default()
        };
        let why = plan(&image(true), &o, &PLACE, |_| false).unwrap_err();
        assert!(why.contains("pictures/cat.png"), "{why}");
        assert!(plan(&image(true), &o, &PLACE, |p| p == "pictures/cat.png").is_ok());
        // an image that cannot run: its reason, after the options'
        let broken = PhoneImage {
            why: "no board pairs with it".to_owned(),
            ..PhoneImage::default()
        };
        assert!(plan(&broken, &o, &PLACE, |_| false).unwrap_err().contains("cat.png"));
        assert_eq!(
            plan(&broken, &PhoneOptions::default(), &PLACE, |_| false).unwrap_err(),
            "This flash image cannot run: no board pairs with it."
        );
        // a board with no camera: the picture is left out and said, never refused
        let mut bare = image(true);
        bare.machine = Some(MachineInfo::default());
        let p = plan(&bare, &o, &PLACE, |_| false).unwrap();
        assert_eq!(p.notes.len(), 1, "{:?}", p.notes);
        assert!(p.options.camera.scene.is_none());
    }

    #[test]
    fn the_newest_snapshot_is_the_phones_own_modes_where_there_is_one() {
        let names = || {
            vec![
                "snap-20261001-101500.snap".to_owned(),
                "snap-lle-20261001-090000.snap".to_owned(),
                "snap-20261002-080000.snap".to_owned(),
                "snap-lle-20260930-120000.snap".to_owned(),
            ]
        };
        let lle = |n: &str| n.contains("-lle-");
        assert_eq!(
            newest_snapshot(names(), lle).as_deref(),
            Some("snap-lle-20261001-090000.snap")
        );
        assert_eq!(
            newest_snapshot(names(), |n| !lle(n)).as_deref(),
            Some("snap-20261002-080000.snap")
        );
        // none of its own mode: the newest by name
        assert_eq!(
            newest_snapshot(names(), |_| false).as_deref(),
            Some("snap-lle-20261001-090000.snap")
        );
        assert_eq!(newest_snapshot(Vec::new(), |_| true), None);
    }

    #[test]
    fn a_snapshot_restores_onto_the_die_it_names_else_the_last_sessions_copy_else_the_image() {
        let (image, start, last) = (
            "images/a.fls",
            "phones/x/replays/3/start.nor",
            "phones/x/replays/5/start.nor",
        );
        assert_eq!(
            snapshot_from(Some(start), Some(last), image, false),
            (start.to_owned(), true)
        );
        assert_eq!(snapshot_from(None, Some(last), image, false), (last.to_owned(), true));
        // the image itself: a whole die only if it is one
        assert_eq!(
            snapshot_from(Some(image), Some(last), image, false),
            (image.to_owned(), false)
        );
        assert_eq!(snapshot_from(None, None, image, false), (image.to_owned(), false));
        assert_eq!(snapshot_from(None, None, image, true), (image.to_owned(), true));
        // the replay folder's copy of the start die
        assert!(copies_start(true, false, true, false) && copies_start(false, true, true, false));
        assert!(!copies_start(false, false, true, false) && !copies_start(false, true, false, false));
        assert!(
            !copies_start(true, true, false, false),
            "a snapshot onto an MCU image starts from the image"
        );
        assert!(
            copies_start(false, false, true, true),
            "a memory card lies beside the die"
        );
        assert!(!copies_start(false, true, false, true), "a snapshot's own card does");
    }

    #[test]
    fn the_folder_keeps_the_newest_replays_counting_the_new_one() {
        assert_eq!(
            replays(Vec::new(), &[]),
            Replays {
                last: None,
                next: 1,
                pruned: Vec::new()
            }
        );
        assert_eq!(
            replay_numbers(["3", "notes", "1", "2"]),
            [3, 1, 2],
            "the names that are numbers"
        );
        let some = replays(vec![2, 1], &[]);
        assert_eq!((some.last, some.next, some.pruned.len()), (Some(2), 3, 0));
        // one short of the bound: nothing goes; at the bound the oldest goes; over it, every one beyond
        let n = REPLAYS_KEPT as u64;
        assert!(replays((1..n).collect(), &[]).pruned.is_empty());
        assert_eq!(replays((1..=n).rev().collect(), &[]).pruned, [1]);
        let over = replays((10..10 + n + 2).collect(), &[]);
        assert_eq!((over.pruned.as_slice(), over.next), (&[10, 11, 12][..], 10 + n + 2));
    }

    /// The newest three stay, counting the new one, and every older one a kept snapshot needs; an older one nothing
    /// needs any more (its snapshot deleted) goes at the next start.
    #[test]
    fn the_newest_three_stay_and_those_a_snapshot_needs() {
        assert_eq!(REPLAYS_KEPT, 3);
        let eight: Vec<u64> = (1..=8).collect();
        assert_eq!(prunable(&eight), [1, 2, 3, 4, 5, 6]);
        let r = replays(eight.clone(), &[2, 5]);
        assert_eq!((r.pruned.as_slice(), r.last, r.next), (&[1, 3, 4, 6][..], Some(8), 9));
        // the snapshot of 5 deleted: it goes at the next start, with 7 (no longer among the newest); 2 stays while its
        // snapshot does
        let after: Vec<u64> = [2, 5, 7, 8, 9].into();
        assert_eq!(replays(after, &[2]).pruned, [5, 7]);
        // a needed folder among the newest is no matter
        assert_eq!(replays(vec![1, 2, 3], &[3]).pruned, [1]);
        assert!(prunable(&[1, 2]).is_empty());
    }

    /// A snapshot keeps the newest folder its die is in, and none where a folder kept anyway holds it.
    #[test]
    fn a_snapshot_needs_the_newest_folder_its_die_is_in() {
        let numbers: Vec<u64> = (1..=8).rev().collect();
        // 1 to 6 would go, 7 and 8 stay: die A is in 1 and 3, B in 2, C in 5 and 7 (kept), D in 8 (kept), E in none
        let hashes = [(1, 0xA), (2, 0xB), (3, 0xA), (5, 0xC), (7, 0xC), (8, 0xD)];
        assert_eq!(needed(&numbers, &hashes, &[0xA, 0xB, 0xC, 0xD, 0xE, 0xA]), [2, 3]);
        assert_eq!(replays(numbers.clone(), &[2, 3]).pruned, [1, 4, 5, 6]);
        // no snapshot: none; nothing to prune: none
        assert!(needed(&numbers, &hashes, &[]).is_empty());
        assert!(needed(&[1, 2], &[(1, 0xA)], &[0xA]).is_empty());
        // a folder that keeps no copy (no hash) is needed by none
        assert!(needed(&numbers, &[(4, 0xF)], &[0xA]).is_empty());
    }
}
