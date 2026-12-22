// SPDX-License-Identifier: MPL-2.0

//! What of a phone's folder travels with it, both hosts' rule: what *Export phone instance* gives out of each file
//! ([`goes`], [`given_out`]), and what an import takes in ([`taken_in`] file by file, then [`CHECKED`] and [`settled`] over
//! the folder it made).
//!
//! - An export holds no path and no address of the computer it was made on: the flash image's record (`image.stamp`), the
//!   phone's (`phone.toml`), its options and the replay logs are given without theirs (the image is found again by its
//!   SHA-256), and the log of its last session stays. It may leave out the history: the snapshots and the replay logs,
//!   which keep files the person deleted since, and the screenshots, the captured sounds, the messages sent and a SIM card
//!   moved aside, which the phone itself may have long forgotten.
//! - An import brings no answer the importer has not given, and names nothing this computer would reach for: the PC tools'
//!   ports and their log are off, the camera and the microphone are asked for again, and no option or record holds a path.
//!   These are written, never left out, since an option a file lacks is read from the phone started last. The list of the
//!   files that came with the phone is made again from its flash image, never taken on trust, and its record says it was
//!   imported.
//! - What a host left half done in the folder (a temporary, the desktop's `kept.commit`, the browser's journal) is no file of
//!   the phone's and travels neither way: the desktop puts a temporary in the place of each file `kept.commit` names when it
//!   next opens the folder, the options too if they are named. It finishes that in a folder it copied before it looks at the
//!   files. Nor does the moment a running phone was left in (`resume/`): it is this computer's, for the phone as it is here.
//! - A file is the folder's own by any name a computer opens it by (Windows ignores the case of a name, and the dots and
//!   spaces at its end), so an import ends with a look at what the folder opens by each name.

use std::borrow::Cow;

use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_proto::{encode_replay_header, split_replay};

use crate::folder::{
    COMMIT_FILE, OPTIONS_FILE, PREBUILT_FILE, RECORD_FILE, REPLAY_LOG, REPLAYS_DIR, RESUME_DIR, SCREENSHOTS_DIR,
    SESSION_LOG, SNAPSHOTS_DIR, SOUNDS_DIR, STAMP_FILE, card_aside,
};
use crate::options::{CameraChoice, MicSource, PhoneOptions};
use crate::store::layout::JOURNAL;
use crate::{mail, mms};

/// The folders an export may leave out (module docs).
const HISTORY: [&str; 6] = [
    SNAPSHOTS_DIR,
    REPLAYS_DIR,
    SCREENSHOTS_DIR,
    SOUNDS_DIR,
    mms::SENT_DIR,
    mail::SENT_DIR,
];

/// The files of an imported phone's folder that are looked at once it is all there ([`settled`]).
pub const CHECKED: [&str; 4] = [OPTIONS_FILE, RECORD_FILE, STAMP_FILE, PREBUILT_FILE];

/// `rel` as a computer may open it (module docs): the dots and spaces at its end are no part of it.
fn opened(rel: &str) -> &str {
    rel.trim_end_matches(['.', ' '])
}

/// Whether the file `rel` (`/`-separated, in the phone's folder) is the phone's, and not a host's own of a write that was cut
/// short (module docs): an import takes no other.
#[must_use]
pub fn travels(rel: &str) -> bool {
    let name = opened(rel).to_ascii_lowercase();
    let top = opened(rel.split('/').next().unwrap_or_default());
    !name.ends_with(".tmp")
        && name != COMMIT_FILE
        && !JOURNAL.contains(&name.as_str())
        && !top.eq_ignore_ascii_case(RESUME_DIR)
}

/// The folder's own file that a computer may open as `rel` (module docs); `None` for any other.
fn own(rel: &str) -> Option<&'static str> {
    let name = opened(rel);
    [OPTIONS_FILE, RECORD_FILE, STAMP_FILE, PREBUILT_FILE, SESSION_LOG]
        .into_iter()
        .find(|o| o.eq_ignore_ascii_case(name))
}

/// `bytes` as a table, where they are one.
fn table(bytes: Option<&[u8]>) -> Option<toml::Table> {
    std::str::from_utf8(bytes?).ok()?.parse().ok()
}

/// `t` as a file's bytes.
fn written(t: &toml::Table) -> Vec<u8> {
    toml::to_string(t).unwrap_or_default().into_bytes()
}

/// A phone's options, `had` as the folder had them, as they go to another computer and are taken in from one: the plain
/// choices as they are; the PC tools' links off, the camera and the microphone to be asked for, no path. Options that do
/// not read are a new phone's.
fn options(had: Option<&[u8]>) -> Vec<u8> {
    let settle = |mut t: toml::Table| {
        for k in ["fbus_tcp", "ir_tcp", "camera_access", "mic_access", "camera_file"] {
            t.insert(k.to_owned(), toml::Value::from(""));
        }
        t.insert("link_log".to_owned(), toml::Value::from(false));
        // this computer's own, or a file of it, is asked for again; no choice at all is the one from before there was one
        let camera = match t.get("camera").map(toml::Value::as_str) {
            None => "pattern",
            Some(Some("pattern")) => "pattern",
            Some(Some("none")) => "none",
            Some(_) => "ask",
        };
        let mic = match t.get("mic_file").map(toml::Value::as_str) {
            None | Some(Some("")) => "",
            Some(Some("none")) => "none",
            Some(_) => "ask",
        };
        t.insert("camera".to_owned(), toml::Value::from(camera));
        t.insert("mic_file".to_owned(), toml::Value::from(mic));
        t
    };
    let reads = |t: &toml::Table| {
        let text = toml::to_string(t).unwrap_or_default();
        PhoneOptions::from_toml(&text, &PhoneOptions::default()).is_ok_and(|o| {
            let camera = matches!(o.camera, CameraChoice::Ask | CameraChoice::Pattern | CameraChoice::None);
            camera && !matches!(o.mic_file, MicSource::Live | MicSource::Wav(_)) && o.fbus_tcp.is_empty()
        })
    };
    let t = table(had).map(settle).filter(reads).unwrap_or_else(|| {
        let new = toml::Table::try_from(PhoneOptions::default()).unwrap_or_default();
        settle(new)
    });
    written(&t)
}

/// The flash image's record without its paths.
fn stamp(had: &[u8]) -> Vec<u8> {
    let mut t = table(Some(had)).unwrap_or_default();
    t.remove("source");
    t.remove("imported_from");
    written(&t)
}

/// The phone's record without its image's path: the image is found again by its SHA-256.
fn record(had: Option<&[u8]>) -> toml::Table {
    let mut t = table(had).unwrap_or_default();
    t.insert("image".to_owned(), toml::Value::from(""));
    t
}

/// The phone's record as an import keeps it.
fn imported(had: Option<&[u8]>) -> Vec<u8> {
    let mut t = record(had);
    t.insert("imported".to_owned(), toml::Value::from(true));
    written(&t)
}

/// The last name of a path, whichever way it is written.
fn name_alone(p: &mut String) {
    if let Some(i) = p.rfind(['/', '\\']) {
        p.drain(..=i);
    }
}

/// `o`'s paths of the computer its session ran on, each its file's name alone.
fn without_folders(o: &mut SessionOptions) {
    match &mut o.media.image {
        Some(ImageSource::Firmware(HostPath(p)) | ImageSource::Flash(HostPath(p))) => name_alone(p),
        None => {}
    }
    for HostPath(p) in [
        &mut o.media.ppm,
        &mut o.media.pmm,
        &mut o.media.nor_out,
        &mut o.rtc.file,
        &mut o.snapshots.out,
        &mut o.snapshots.restore,
    ]
    .into_iter()
    .flatten()
    .chain([&mut o.snapshots.rewind_out])
    {
        name_alone(p);
    }
    if let Some(m) = &mut o.mic {
        name_alone(&mut m.wav.0);
    }
    if let Some(s) = &mut o.camera.scene {
        name_alone(s);
    }
}

/// A session's replay log without the folders of the computer it ran on: the replay is given its files anyway. `None` for
/// one that does not read here, whose paths cannot be taken away.
fn replay(bytes: &[u8]) -> Option<Vec<u8>> {
    let (mut h, records) = split_replay(bytes).ok()?;
    without_folders(&mut h.options);
    let mut out = encode_replay_header(&h).ok()?;
    out.extend_from_slice(records);
    Some(out)
}

/// Whether `rel` is a session's replay log (`replays/<n>/session.ngrl`).
fn is_replay(rel: &str) -> bool {
    let mut p = rel.split('/');
    p.next() == Some(REPLAYS_DIR) && p.next().is_some() && p.next() == Some(REPLAY_LOG) && p.next().is_none()
}

/// Whether the file `rel` (`/`-separated, in the phone's folder) is of the phone's history, which an export may leave out
/// (module docs).
#[must_use]
pub fn past(rel: &str) -> bool {
    let top = rel.split('/').next().unwrap_or_default();
    HISTORY.contains(&top) || card_aside(rel)
}

/// Whether the file `rel` (`/`-separated, in the phone's folder) goes into an export, before it is read; `history`: the
/// snapshots, the replay logs, the screenshots, the captured sounds, the sent messages and a SIM card moved aside too.
#[must_use]
pub fn goes(rel: &str, history: bool) -> bool {
    // the last session's log names this computer's folders and, with the PC tools' traffic in it, what they read
    travels(rel) && own(rel) != Some(SESSION_LOG) && (history || !past(rel))
}

/// The file `rel` as an export holds it; `None`: left out.
#[must_use]
pub fn given_out<'b>(rel: &str, bytes: &'b [u8], history: bool) -> Option<Cow<'b, [u8]>> {
    if !goes(rel, history) {
        return None;
    }
    match own(rel) {
        Some(STAMP_FILE) => Some(Cow::Owned(stamp(bytes))),
        Some(RECORD_FILE) => Some(Cow::Owned(written(&record(Some(bytes))))),
        Some(OPTIONS_FILE) => Some(Cow::Owned(options(Some(bytes)))),
        _ if is_replay(rel) => replay(bytes).map(Cow::Owned),
        _ => Some(Cow::Borrowed(bytes)),
    }
}

/// The file `rel` (`/`-separated, in the phone's folder) of an imported phone as it is kept; `None`: left out. Once the
/// folder is all there, it is looked at again ([`CHECKED`]).
#[must_use]
pub fn taken_in<'b>(rel: &str, bytes: &'b [u8]) -> Option<Cow<'b, [u8]>> {
    if !travels(rel) {
        return None;
    }
    match own(rel) {
        Some(SESSION_LOG) | None => Some(Cow::Borrowed(bytes)),
        Some(name) => settled(name, Some(bytes)).map(Cow::Owned),
    }
}

/// What the file `name` of an imported phone's folder is to be, one of [`CHECKED`], `had` what the folder opens by that name
/// (none: nothing, or nothing that reads); `None`: there is to be no such file.
#[must_use]
pub fn settled(name: &str, had: Option<&[u8]>) -> Option<Vec<u8>> {
    match name {
        OPTIONS_FILE => Some(options(had)),
        RECORD_FILE => Some(imported(had)),
        STAMP_FILE => had.map(stamp),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::{CARD_FILE, CARD_OUT_FILE, ImageStamp, MEDIA_DIR, NOR_FILE, PhoneRecord};
    use ngfxe_emu_proto::api::ReplayHeader;
    use ngfxe_emu_proto::options::MicOptions;

    const HOME: &str = "C:\\Users\\Anna\\phones";

    fn text(b: Option<Cow<'_, [u8]>>) -> String {
        String::from_utf8(b.expect("the file goes").into_owned()).expect("text")
    }

    /// A phone with everything on, as its folder keeps it and as the app's defaults may be after it ran.
    fn open_to_all() -> PhoneOptions {
        PhoneOptions {
            fbus_tcp: "*:6000".into(),
            ir_tcp: "192.168.1.5:6001".into(),
            link_log: true,
            camera: CameraChoice::File,
            camera_file: format!("{HOME}\\cat.jpg"),
            camera_access: "allow".into(),
            mic_file: MicSource::Wav("\\\\host\\share\\a.wav".into()),
            mic_access: "allow".into(),
            network_name: "Mine".into(),
            ..PhoneOptions::default()
        }
    }

    /// The options `b` reads as over the defaults a phone open to all has left.
    fn read(b: &[u8]) -> PhoneOptions {
        let t = std::str::from_utf8(b).expect("text");
        PhoneOptions::from_toml(t, &open_to_all()).expect("options that read")
    }

    fn closed(o: &PhoneOptions, what: &str) {
        assert_eq!(
            (o.fbus_tcp.as_str(), o.ir_tcp.as_str(), o.link_log),
            ("", "", false),
            "{what}"
        );
        assert_eq!(
            (o.camera_access.as_str(), o.mic_access.as_str()),
            ("", ""),
            "{what}: asked again"
        );
        assert_eq!(o.camera_file, "", "{what}");
        assert!(
            !matches!(o.camera, CameraChoice::File | CameraChoice::Live),
            "{what}: {:?}",
            o.camera
        );
        assert!(
            !matches!(o.mic_file, MicSource::Wav(_) | MicSource::Live),
            "{what}: {:?}",
            o.mic_file
        );
    }

    /// Over defaults with the links open and this computer's camera allowed, whatever the file says or does not.
    #[test]
    fn an_imported_phone_opens_no_port_and_asks_for_the_camera_and_the_microphone_again() {
        let theirs = open_to_all().to_toml();
        let b = taken_in(OPTIONS_FILE, theirs.as_bytes()).expect("kept");
        let o = read(&b);
        closed(&o, "its own");
        assert_eq!((o.camera, &o.mic_file), (CameraChoice::Ask, &MicSource::Ask));
        assert_eq!(
            (o.network_name.as_str(), o.internet_host, o.relay),
            ("Mine", true, true),
            "the rest as it was"
        );
        for (had, what) in [
            (None, "no options"),
            (Some(&b"fbus_tcp = ["[..]), "options that are no table"),
            (Some(b"\xFF\xFE"), "no text"),
            (Some(b""), "empty options"),
            (Some(b"fbus_tcp = 7\ncamera = \"live\""), "a port that is no text"),
            (
                Some(b"keep_state = \"yes\"\nfbus_tcp = \"*:6000\""),
                "options that do not read",
            ),
            (Some(b"camera = \"live\"\nmic_file = \"live\""), "live ones"),
        ] {
            closed(&read(&settled(OPTIONS_FILE, had).expect("written")), what);
        }
    }

    #[test]
    fn a_file_spelled_another_way_is_the_same_file() {
        let b = open_to_all().to_toml();
        for name in ["OPTIONS.TOML", "options.toml.", "Options.toml ", "options.toml. ."] {
            closed(&read(&taken_in(name, b.as_bytes()).expect("kept")), name);
        }
        for name in ["prebuilt.tsv", "PREBUILT.TSV", "prebuilt.tsv."] {
            assert!(
                taken_in(name, b"x").is_none(),
                "{name}: made again from the flash image"
            );
        }
        assert!(settled(PREBUILT_FILE, Some(b"x")).is_none());
        // a file that is not the folder's own
        for name in ["ota/options.toml", "options.toml.jar", "my options.toml"] {
            assert_eq!(taken_in(name, b.as_bytes()).as_deref(), Some(b.as_bytes()), "{name}");
        }
    }

    #[test]
    fn an_imported_phone_names_no_path_and_says_it_was_imported() {
        let record = PhoneRecord {
            name: "Theirs".into(),
            image: "\\\\host\\share\\final.nor".into(),
            image_sha256: "ab".into(),
            ..PhoneRecord::default()
        };
        for (had, name) in [
            (Some(record.to_toml().into_bytes()), "Theirs"),
            (None, ""),
            (Some(b"name = [".to_vec()), ""),
        ] {
            let t = String::from_utf8(settled(RECORD_FILE, had.as_deref()).expect("written")).expect("text");
            let r = PhoneRecord::from_toml(&t).expect("a record");
            assert_eq!((r.name.as_str(), r.image.as_str(), r.imported), (name, "", true));
        }
        let stamp = ImageStamp {
            source: "\\\\host\\share\\final.nor".into(),
            sha256: "ab".into(),
            ..ImageStamp::default()
        };
        let t = text(taken_in(STAMP_FILE, stamp.to_toml().as_bytes()));
        assert!(!t.contains("host"), "{t}");
        assert!(settled(STAMP_FILE, None).is_none(), "none is made");
    }

    /// Every file of a folder that can name a path, and the log of its last session.
    #[test]
    fn an_export_names_no_path_of_this_computer() {
        let path = format!("{HOME}\\mine\\final.nor");
        let stamp = ImageStamp {
            source: path.clone(),
            sha256: "ab".into(),
            imported_from: HOME.into(),
            ..ImageStamp::default()
        };
        let record = PhoneRecord {
            name: "Mine".into(),
            image: path.clone(),
            ..PhoneRecord::default()
        };
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(path.clone())));
        o.rtc.file = Some(HostPath(format!("{HOME}/mine/rtc.txt")));
        o.snapshots.restore = Some(HostPath(format!("{HOME}/mine/snapshots/a.snap")));
        o.snapshots.rewind_out = HostPath(format!("{HOME}/mine/rewind.snap"));
        o.mic = Some(MicOptions {
            wav: HostPath(format!("{HOME}\\a.wav")),
        });
        o.camera.scene = Some(format!("{HOME}\\cat.jpg"));
        let header = ReplayHeader {
            headset_jack: false,
            options: o,
            start_media: Vec::new(),
            rtc: None,
            blobs: Vec::new(),
            machine_behaviour: Some(3),
        };
        let log = encode_replay_header(&header).expect("a log");
        let names = |b: &[u8]| String::from_utf8_lossy(b).contains("Anna");
        for (rel, b) in [
            (STAMP_FILE, stamp.to_toml().into_bytes()),
            (RECORD_FILE, record.to_toml().into_bytes()),
            (OPTIONS_FILE, open_to_all().to_toml().into_bytes()),
            ("replays/3/session.ngrl", log.clone()),
        ] {
            assert!(names(&b), "{rel} has one");
            let out = given_out(rel, &b, true).unwrap_or_else(|| panic!("{rel} goes"));
            assert!(!names(&out), "{rel}: {}", String::from_utf8_lossy(&out));
        }
        assert!(given_out(SESSION_LOG, b"image  C:\\Users\\Anna", true).is_none());
        assert!(!goes("Session.log", true));
        // the log still replays: its records follow the same header, its paths the files' names
        let out = given_out("replays/3/session.ngrl", &log, true).expect("it goes");
        let (h, rest) = split_replay(&out).expect("a log");
        assert_eq!(
            h.options.media.image.map(|i| i.path().0.clone()),
            Some("final.nor".to_owned())
        );
        assert!(rest.is_empty());
        assert!(given_out("replays/3/session.ngrl", b"NGRL of another day", true).is_none());
        // no address of this computer either, and what else it holds is as it was
        let o = given_out(OPTIONS_FILE, open_to_all().to_toml().as_bytes(), true)
            .expect("it goes")
            .into_owned();
        assert!(!String::from_utf8_lossy(&o).contains("192.168"));
        let r = text(given_out(RECORD_FILE, record.to_toml().as_bytes(), true));
        assert_eq!(
            PhoneRecord::from_toml(&r).map(|r| (r.name, r.imported)),
            Some(("Mine".to_owned(), false))
        );
        assert_eq!(
            given_out(&format!("{MEDIA_DIR}/{NOR_FILE}"), b"x", false).as_deref(),
            Some(&b"x"[..])
        );
        // the card goes with it, and one moved aside only with the history
        assert!(goes("media/card.sim", false) && goes("media/card.sim.bad2", true));
        assert!(!goes("media/card.sim.bad", false) && !goes("media/card.sim.bad2", false));
        // the memory card in the slot goes with it whole, and comes in as it went; the one taken out, as one moved aside
        let card = format!("{MEDIA_DIR}/{CARD_FILE}");
        let out = format!("{MEDIA_DIR}/{CARD_OUT_FILE}");
        assert_eq!(given_out(&card, b"card", false).as_deref(), Some(&b"card"[..]));
        assert_eq!(taken_in(&card, b"card").as_deref(), Some(&b"card"[..]));
        assert!(goes(&out, true) && !goes(&out, false));
        assert_eq!(taken_in(&out, b"out").as_deref(), Some(&b"out"[..]));
    }

    /// The desktop would put the temporaries in the place of the files `kept.commit` names.
    #[test]
    fn what_a_host_left_half_done_travels_neither_way() {
        for rel in [
            "kept.commit",
            "KEPT.COMMIT. ",
            "die.j0",
            "Die.J1",
            "options.toml.next.tmp",
            "options.toml.next.TMP.",
            "media/card.sim.next.tmp",
            "resume/resume.d4r",
            "Resume./resume.try",
        ] {
            assert!(taken_in(rel, b"x").is_none() && !travels(rel), "{rel}");
            assert!(given_out(rel, b"x", true).is_none(), "{rel}");
        }
        for rel in ["media/die.j0", "ota/kept.commit", "ota/resume/x", "ota/tmp", "rtc.txt"] {
            assert!(taken_in(rel, b"x").is_some() && goes(rel, false), "{rel}");
        }
    }

    #[test]
    fn an_export_may_leave_the_history_out() {
        for (rel, history, goes_out) in [
            ("snapshots/snap-1.snap", true, true),
            ("snapshots/snap-1.snap", false, false),
            ("replays/3/start.nor", false, false),
            ("screenshots/a.png", true, true),
            ("screenshots/a.png", false, false),
            ("sounds/sound-lle-1.wav", false, false),
            ("mms/20261207-1/text.txt", true, true),
            ("mms/20261207-1/text.txt", false, false),
            ("mail/20261226-1/text.txt", true, true),
            ("mail/20261226-1/text.txt", false, false),
            ("ota/Hello.jar", false, true),
            ("mailbox/list.toml", false, true),
            ("mailbox/851526732.eml", false, true),
            ("prebuilt.tsv", false, true),
            ("media/die.nor.tmp", true, false),
        ] {
            assert_eq!(given_out(rel, b"", history).is_some(), goes_out, "{rel}, {history}");
        }
    }
}
