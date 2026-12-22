// SPDX-License-Identifier: MPL-2.0

//! A kept phone's folder: `<data>/ngfxe/phones/<product>-<version>-<hash>/`, where `<hash>` is the first eight hex
//! digits of the SHA-256 of the source image's content, not its path (a rebuilt image is another phone, and the
//! launcher says which kept phone its previous build left, [`ImageStamp`]):
//!
//! | Path | What |
//! |---|---|
//! | `phone.toml` | the phone's record: its name, when it was made and last started, its DSP, the image it was made from and what it was made as ([`RECORD_FILE`], [`PhoneRecord`]) |
//! | `media/upp.nor` | the phone's own die (one file per media slot; `upp.nor` for DCT-4; a 6230's NAND beside it, `upp.nand`: [`beside_die`]), persisted incrementally |
//! | `media/upp.sim` | what is on the phone's SIM card: its contacts and messages (`ngfxe_emu_session::open::media::SIM`), beside the die; `media/upp.sim.bad`, one that held no card this ngfxe knows, moved aside |
//! | `media/upp.mmc` | the memory card in the phone's slot, on a phone that has one (`docs/formats/memory-card.md`); `media/upp.mmc.out`, the one taken out last, which can be put back; `media/upp.mmc.bad`, one that held no card this ngfxe knows, moved aside |
//! | `rtc.txt` | the UEM's backup domain: the clock and its alarm survive (`--rtc`'s file, `ngfxe_host::rtc`) |
//! | `options.toml` | the options it runs with ([`crate::options`]) |
//! | `image.stamp` | the source image's path, size, SHA-256 and factory stamp ([`ImageStamp`]) |
//! | `prebuilt.tsv` | the files that came with the phone, made from its flash image as the phone is made ([`PREBUILT_FILE`]) |
//! | `machine.txt` | the machine behaviour its state was last written under, and whether the operator's settings have yet to reach it ([`MACHINE_FILE`], `ngfxe_app_shell::kept`) |
//! | `snapshots/` | `snap-YYYYMMDD-HHMMSS.snap`, the window's saves (`--snapshot-in` files); `rewind-YYYYMMDD-HHMMSS.snap`, the captures from before a failure, named for when it was, the newest [`CAPTURES_KEPT`] kept (an earlier version's, `rewind-<step>.snap`, stays until it is deleted); in LLE mode `snap-lle-…` and `rewind-lle-…` (each restores in its own mode) |
//! | `screenshots/` | `window-….png` (the whole window) and `screen-….png` (the screen alone, exact) |
//! | `resume/resume.d4r` | on a host that keeps it, the moment a running phone was last left in, to go on from where the system ended the program (`ngfxe_app_shell::resume`); `resume/resume.try`, that it was gone on from and has not run for long; in no export |
//! | `replays/<n>/` | each logged session's replay log (`session.ngrl`, [`REPLAY_LOG`]) and its start media (`start.nor`, [`START_DIE`]: the die it opened from, where it kept a copy, with `start.sim` beside it), each copy a gzip member beside its name (`start.nor.gz`: [`GZ`]) with the die's hash (`start.hash`, [`START_HASH`]); the newest [`REPLAYS_KEPT`] kept, and any older a kept snapshot restores onto |
//! | `replays/images/` | the library's flash images a kept snapshot was taken on, once the library's own gave way to another: `<die's hash>.nor.gz` and the media beside it; each gone with the last snapshot that names it (`ngfxe_app_shell::startdie::KEPT_IMAGES`) |
//! | `sounds/` | natively, in LLE mode: `sound-lle-….wav`, each sound the phone made, whole in machine time |
//! | `mms/` | the multimedia messages the phone sent, `mms/<time>-<number>/<part>` ([`crate::mms::SENT_DIR`]) |
//! | `mail/` | the e-mails the phone sent, `mail/<time>-<number>/<file>` ([`crate::mail::SENT_DIR`]) |
//! | `ota/` | the Java apps offered to it over the air (*Java app over the air…*), each `<name>.jad` and `<name>.jar` by the name the operator's server gave it: offered again at every start ([`OTA_DIR`]) |
//! | `mailbox/` | the phone's mailbox at the operator's mail service: `list.toml` and each mail as `<number>.eml` ([`MAILBOX_DIR`], [`crate::mailbox`]) |
//! | `session.log` | what the last session printed; in no export ([`crate::travel`]) |
//! | `dsp-xlat.xlp` | in LLE mode, the DSP translator's profile: the next session's warm start ([`XLAT_PROFILE`]) |
//!
//! This module is the folder's shape and its small text formats; the host writes the files (natively the phone's keeper
//! thread, on the web the machine worker), and `ngfxe-host`'s `rtc` writes `rtc.txt`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The media folder.
pub const MEDIA_DIR: &str = "media";
/// The NOR die's file in it: the media slot's name (`upp.nor`, the session's `MediaSlot`).
pub const NOR_FILE: &str = "upp.nor";
/// The backup domain.
pub const RTC_FILE: &str = "rtc.txt";
/// The options.
pub const OPTIONS_FILE: &str = "options.toml";
/// The source image's record.
pub const STAMP_FILE: &str = "image.stamp";
/// The snapshots.
pub const SNAPSHOTS_DIR: &str = "snapshots";
/// The screenshots.
pub const SCREENSHOTS_DIR: &str = "screenshots";
/// LLE mode's whole sounds.
pub const SOUNDS_DIR: &str = "sounds";
/// The replay logs.
pub const REPLAYS_DIR: &str = "replays";
/// A replay folder's replay log (`replays/<n>/session.ngrl`): the log a session keeps there.
pub const REPLAY_LOG: &str = "session.ngrl";
/// A replay folder's copy of the die its session started from (`replays/<n>/start.nor`), where one was made: a session
/// from the kept die or a snapshot opens from it, so its log names a file that stays (`ngfxe_app_shell::startdie`).
/// The copy is kept as a gzip member beside that name (`start.nor.gz`, [`GZ`]), as is each medium copied beside it
/// (`start.nand.gz`, `start.sim.gz`); `start.nor` itself, read as it is, lies in a folder an earlier version wrote, and
/// in the browser until the phone has stopped (`ngfxe_app_shell::startdie::kept_as_is`).
pub const START_DIE: &str = "start.nor";
/// The ending of a replay folder's copies kept compressed: one gzip member each, read back whole wherever the plain
/// name is asked for.
pub const GZ: &str = ".gz";
/// What the last session printed.
pub const SESSION_LOG: &str = "session.log";
/// On the desktop, the kept state's files named while they take their places (`ngfxe_host::files::write_together`): whoever
/// opens the folder next puts them there.
pub const COMMIT_FILE: &str = "kept.commit";
/// The moment a running phone was left in and what is kept beside it (`ngfxe_app_shell::resume`): the host's own, in no
/// export and in no duplicate.
pub const RESUME_DIR: &str = "resume";
/// The moment: whose it is, then the machine's snapshot.
pub const RESUME_FILE: &str = "resume/resume.d4r";
/// There while a phone that went on from it has not run for long.
pub const RESUME_TRIED: &str = "resume/resume.try";
/// The Java apps offered to the phone over the air: each suite's descriptor and archive (`<name>.jad`, `<name>.jar`),
/// written when the operator's server took it and offered again at each start, since the offer is the server's and in
/// no snapshot (as `ngfxe run --ota-offer` offers its files at each run). At most the server's 8 suites, each 16 KiB
/// and 300 KiB at most.
pub const OTA_DIR: &str = "ota";
/// The phone's mailbox at the operator's mail service: written as it changes and put back at each start, since the
/// service begins with none ([`crate::mailbox`]). (`mail/`, [`crate::mail::SENT_DIR`], has the mails the phone sent.)
pub const MAILBOX_DIR: &str = "mailbox";

/// The name a suite is kept by in [`OTA_DIR`]: the last part of the descriptor's address the operator's server gave it
/// (`http://apps.operator/Hello.jad` → `Hello`, the server's file name for its `MIDlet-Name`); `None` for another.
#[must_use]
pub fn ota_name(url: &str) -> Option<&str> {
    url.rsplit('/')
        .next()?
        .strip_suffix(".jad")
        .filter(|n| !n.is_empty() && !n.contains('\\'))
}

/// The suites kept in [`OTA_DIR`] among the file names `names`: each `<name>` with both its `.jad` and its `.jar`, in
/// name order (an archive or a descriptor alone is none).
#[must_use]
pub fn ota_suites<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let names: Vec<&str> = names.into_iter().collect();
    let mut out: Vec<String> = names
        .iter()
        .filter_map(|n| n.strip_suffix(".jad"))
        .filter(|b| !b.is_empty() && names.contains(&format!("{b}.jar").as_str()))
        .map(str::to_owned)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// A replay folder's start die's hash (`ngfxe_app_shell::startdie::die_hash`, 16 hex digits), written with its copy and
/// for an older copy at its first need: which folder a snapshot restores onto is known without reading every die.
pub const START_HASH: &str = "start.hash";

/// How many logged sessions a folder keeps, the newest (each holds its start die): the oldest go first, but for one
/// whose start die a snapshot the folder keeps restores onto (a snapshot restores only onto the die it was taken on),
/// which stays until that snapshot is deleted.
pub const REPLAYS_KEPT: usize = 3;
/// The DSP translator's profile: what the translator made in a phone's LLE sessions, handed to the next for its warm
/// start (blocks made at their first meeting). Kept in a phone's folder, and by the same name beside a factory die
/// where a stage ran the DSP's code translated (`ngfxe_emu_proto::factory::PROFILE`). `XLP3`, `ngfxe-xlat-c55x`'s
/// format, or `XLPD` with each translator's part for a TIKU or WD2 phone (its `phone_profile`): no firmware byte, never
/// state; a stale one costs time, never exactness (every block's bytes are checked as it runs).
pub const XLAT_PROFILE: &str = ngfxe_emu_proto::factory::PROFILE;

/// A phone folder's name (the hash of the content): `<product>-<version>-<hash>`, every character outside
/// `A–Z a–z 0–9 - . _` made `_`; `image` and `x` stand in for a missing product or version.
#[must_use]
pub fn slug(product: &str, version: &str, sha256: &[u8; 32]) -> String {
    let raw = format!(
        "{}-{}-{:02x}{:02x}{:02x}{:02x}",
        if product.is_empty() { "image" } else { product },
        if version.is_empty() { "x" } else { version },
        sha256[0],
        sha256[1],
        sha256[2],
        sha256[3]
    );
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// A snapshot's or a screenshot's file name at a wall-clock time: `<prefix>-YYYYMMDD-HHMMSS<ext>`, `-2`, `-3` … before
/// the extension when one second holds several (`taken` says which names exist).
#[must_use]
pub fn stamped(
    prefix: &str,
    ext: &str,
    ymdhms: (u32, u32, u32, u32, u32, u32),
    taken: impl Fn(&str) -> bool,
) -> String {
    let (y, mo, d, h, mi, s) = ymdhms;
    let base = format!("{prefix}-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}");
    let first = format!("{base}{ext}");
    if !taken(&first) {
        return first;
    }
    (2..)
        .map(|n| format!("{base}-{n}{ext}"))
        .find(|name| !taken(name))
        .unwrap_or(first)
}

/// The civil date and time (UTC) of a count of seconds since 1970: the host services' calendar
/// (`ngfxe_host::clock::civil`), re-exported for app libraries built without the host services (`ngfxe-app-shell`'s ZIP
/// times).
pub use ngfxe_host::clock::civil;
// its inverse, a snapshot's name read back to its time
use ngfxe_host::clock::unix_of;

/// A phone's record.
pub const RECORD_FILE: &str = "phone.toml";
/// The files that came with the phone, by path, length and checksum: which of its files are pre-built. Written as the
/// phone is made, from its flash image, so it lasts when the image goes.
pub const PREBUILT_FILE: &str = "prebuilt.tsv";
/// The machine behaviour its kept state was last written under, and whether the operator's settings have yet to reach it.
pub const MACHINE_FILE: &str = "machine.txt";
/// What follows a snapshot's file name in the name of the file that holds the name the person gave it
/// (`snapshots/snap-….snap.name`).
pub const SNAPSHOT_NAME_EXT: &str = ".name";
/// The longest name a phone or a snapshot is given, in characters.
pub const NAME_MAX: usize = 80;

/// A phone's record in its folder (`phone.toml`): its name, when it was made and last started, its DSP and the flash
/// image it was made from. A folder without one (imported) is a phone too, named from its firmware. The person's data.
///
/// What it was made as: the board, what each DSP slot runs and the part fitted at each interchangeable position, kept
/// so a launch uses them where a later ngfxe's defaults differ (`ngfxe_app_shell::pins`). Empty means nothing pinned,
/// and is omitted from the file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhoneRecord {
    /// The phone's name, as the person gave it.
    pub name: String,
    /// When it was made, seconds since 1970 (0: unknown).
    pub made: i64,
    /// When it was last started, seconds since 1970 (0: never).
    pub started: i64,
    /// What sits behind its DSP mailbox: `lle` (the phone's own DSP code, a new phone's unless the person chose the
    /// stand-in), else the stand-in (`hle`, or empty when there is no record or no such field).
    pub dsp: String,
    /// The firmware image it was made from: its key (the path the host lists it by).
    pub image: String,
    /// That image's SHA-256, hex (the image is found again by it when its path changed).
    pub image_sha256: String,
    /// The board it was made as (`rh20-0901`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub board: String,
    /// What each DSP slot runs, by the slot's path (`upp.dsp = "hle"`): [`PhoneRecord::dsp`] per slot.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub slots: BTreeMap<String, String>,
    /// The part fitted at each position with interchangeable parts, by the position's key (`upp.I004 = "lds172"`;
    /// `ngfxe_catalogue::fitted`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fitted: BTreeMap<String, String>,
    /// It was imported: what is in it came by a file, perhaps someone else's.
    #[serde(skip_serializing_if = "core::ops::Not::not")]
    pub imported: bool,
    /// The media its flash image came without as the phone was made, by slot (`nand`: a 6230 made from its NOR alone).
    /// The page said so, and each starts erased until the phone has a memory of its own; one missing that is not named
    /// here was lost.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<String>,
}

impl PhoneRecord {
    /// The record as `phone.toml` text.
    #[must_use]
    pub fn to_toml(&self) -> String {
        crate::toml_with_header("ngfxe: this phone's name and record (the app writes this file)", self)
    }

    /// The record from `phone.toml` text, or `None` when it does not read.
    #[must_use]
    pub fn from_toml(text: &str) -> Option<PhoneRecord> {
        toml::from_str(text).ok()
    }

    /// The phone runs the phone's own DSP code (LLE mode).
    #[must_use]
    pub fn lle(&self) -> bool {
        self.dsp == "lle"
    }

    /// The DSP `dsp` (`lle`, `hle`) for the whole phone: [`PhoneRecord::dsp`] and every pinned slot.
    pub fn set_dsp(&mut self, dsp: &str) {
        dsp.clone_into(&mut self.dsp);
        for v in self.slots.values_mut() {
            dsp.clone_into(v);
        }
    }
}

/// A name as a person typed it, made safe to keep and show: its control characters dropped, its spaces collapsed,
/// trimmed, at most [`NAME_MAX`] characters.
#[must_use]
pub fn clean_name(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    words
        .join(" ")
        .chars()
        .take(NAME_MAX)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// A name not among `names`: `base`, else `base 2`, `base 3` … (compared without regard to case).
#[must_use]
pub fn unique_name(base: &str, names: &[&str]) -> String {
    let taken = |n: &str| names.iter().any(|m| m.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| base.to_owned())
}

/// A new phone's folder name from its name: its ASCII letters and digits in lower case, a `-` between the runs, at
/// most 40 characters (`phone` when none is left); `-2`, `-3` … until `taken` says it is free.
#[must_use]
pub fn slug_of_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut s = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    let s: String = s.trim_end_matches('-').chars().take(40).collect();
    let base = if s.is_empty() {
        "phone".to_owned()
    } else {
        s.trim_end_matches('-').to_owned()
    };
    if !taken(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|n| !taken(n)).unwrap_or(base)
}

/// The file that holds the name of the snapshot `snap` (a path or a file name): `snap` and [`SNAPSHOT_NAME_EXT`].
#[must_use]
pub fn snapshot_name_file(snap: &str) -> String {
    format!("{snap}{SNAPSHOT_NAME_EXT}")
}

/// When a snapshot was taken, or a rewind capture's failure was, from its file's name (`snap-YYYYMMDD-HHMMSS.snap`,
/// `rewind-…`, `-N` before the extension when one second held several; `snap-lle-…`, `rewind-lle-…` in LLE mode):
/// seconds since 1970, `None` for another name (an earlier version's capture, named for its step).
#[must_use]
pub fn snapshot_time(file: &str) -> Option<i64> {
    snapshot_stamp(file).map(|(time, _)| time)
}

/// [`snapshot_time`], and the file's place among those of its second.
fn snapshot_stamp(file: &str) -> Option<(i64, u32)> {
    let stem = file.strip_suffix(".snap")?;
    let stem = stem.strip_prefix("snap-").or_else(|| stem.strip_prefix("rewind-"))?;
    let digits: Vec<char> = stem.strip_prefix("lle-").unwrap_or(stem).chars().collect();
    if digits.len() < 15 || digits.get(8) != Some(&'-') {
        return None;
    }
    let num = |a: usize, b: usize| -> Option<u32> { digits.get(a..b)?.iter().collect::<String>().parse().ok() };
    let time = unix_of((
        num(0, 4)?,
        num(4, 6)?,
        num(6, 8)?,
        num(9, 11)?,
        num(11, 13)?,
        num(13, 15)?,
    ))?;
    Some((time, num(16, digits.len()).unwrap_or(1)))
}

/// How many of the captures from before a failure a phone's folder keeps, the newest: a phone that fails again and
/// again fills no storage with them.
pub const CAPTURES_KEPT: usize = 2;

/// The captures from before a failure that go once `written` is kept, of the files `names` in the phone's
/// `snapshots/`: the oldest beyond [`CAPTURES_KEPT`], `written` being the newest whatever the clock says. Those a
/// person named are theirs, and those an earlier version left, named for a step and not a time, were never bounded:
/// neither counts, and neither goes.
#[must_use]
pub fn captures_let_go<'a>(names: &[&'a str], written: &str) -> Vec<&'a str> {
    let named = |n: &str| names.contains(&snapshot_name_file(n).as_str());
    let mut dated: Vec<(bool, (i64, u32), &str)> = names
        .iter()
        .filter(|n| n.starts_with("rewind-") && !named(n))
        .filter_map(|n| Some((*n == written, snapshot_stamp(n)?, *n)))
        .collect();
    dated.sort_unstable();
    let extra = dated.len().saturating_sub(CAPTURES_KEPT);
    dated.into_iter().take(extra).map(|(_, _, n)| n).collect()
}

/// The source image's record in a phone folder (`image.stamp`): what the phone was made from, so the launcher can tell
/// when the image was rebuilt.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageStamp {
    /// The image's path when the phone was made.
    pub source: String,
    /// Its size, bytes.
    pub size: u64,
    /// Its SHA-256, hex.
    pub sha256: String,
    /// The product its identity block names.
    pub product: String,
    /// The MCU SW version.
    pub version: String,
    /// The factory's build name (its `stamp.json`), when the image came from a die cache.
    pub build: String,
    /// The factory revision that built it (`stamp.json`'s `key.factory`), 0 when unknown.
    pub factory: u32,
    /// The SHA-256 of the factory's `stamp.json`, hex, when there was one.
    pub factory_stamp: String,
    /// Imported (the folder's path it was imported from): the source image is unknown, its record never kept.
    pub imported_from: String,
}

impl ImageStamp {
    /// The record as `image.stamp` text.
    #[must_use]
    pub fn to_toml(&self) -> String {
        crate::toml_with_header(
            "ngfxe: the image this phone was made from (the launcher writes this file)",
            self,
        )
    }

    /// The record from `image.stamp` text, or `None` when it does not read.
    #[must_use]
    pub fn from_toml(text: &str) -> Option<ImageStamp> {
        toml::from_str(text).ok()
    }

    /// The source is unknown (an imported phone).
    #[must_use]
    pub fn source_unknown(&self) -> bool {
        self.sha256.is_empty()
    }
}

/// Whether `name`, a file of the media folder, is kept beside the die: one that shares its stem, by the session's rule
/// for what lies beside a die (`upp.sim`, the SIM card's contents, and `upp.nand`, the 6230's NAND, beside `upp.nor`;
/// `ngfxe_emu_session::open::media::beside`). The die itself is not.
#[must_use]
pub fn beside_die(name: &str) -> bool {
    let stem = |n: &str| n.rsplit_once('.').map(|(s, _)| s.to_owned());
    name != NOR_FILE && stem(name).is_some() && stem(name) == stem(NOR_FILE)
}

/// A memory card's file name with this end.
macro_rules! card_file {
    ($end:literal) => {
        concat!("upp.mmc", $end)
    };
}

/// The memory card in the phone's slot (the session's rule for what lies beside a die, with the slot's name `mmc`).
pub const CARD_FILE: &str = card_file!("");
/// The memory card taken out last, kept to be put back.
pub const CARD_OUT_FILE: &str = card_file!(".out");
/// A memory card on its way between the two: left there by a move that was cut short ([`card_left`]).
pub const CARD_MOVING_FILE: &str = card_file!(".moving");

/// Where a card a move left on its way goes, with a card in the slot (`is_in`) and one taken out (`is_out`): the place that is
/// empty; `None` where both have one, and it is a new card that never went in.
#[must_use]
pub const fn card_left(is_in: bool, is_out: bool) -> Option<&'static str> {
    match (is_in, is_out) {
        (false, _) => Some(CARD_FILE),
        (true, false) => Some(CARD_OUT_FILE),
        (true, true) => None,
    }
}

/// Where a memory card comes from that goes into a phone's slot.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CardFrom {
    /// A new, empty one.
    Empty,
    /// A new one with the person's files on it.
    Files,
    /// A new one with a folder's files and folders on it.
    Folder,
    /// A card's image, as a card reader makes it, or a card's file.
    Image,
    /// The one taken out last.
    Out,
}

/// What a card goes into a slot over, and what is done with it ([`card_steps`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CardStep {
    /// The card taken out before is deleted.
    DropOut,
    /// The card in the slot becomes the one taken out.
    TakeOut,
    /// The new card goes in.
    PutNew,
    /// The card in the slot and the one taken out change places, the one taken out on its way first.
    Swap,
    /// The one taken out goes back in.
    PutBack,
}

/// What is said where a card would be lost that the person was not asked about.
pub const CARD_WOULD_BE_LOST: &str = "The memory card taken out before would be deleted.";
/// What is said where the card is asked for while the phone may be writing to it.
pub const CARD_BUSY: &str = "The phone is writing to its memory card. Try again in a moment.";
/// What is said where there is no card to do it with.
pub const NO_CARD: &str = "There is no memory card.";

/// The steps, in order, that put a card `from` somewhere in a slot (`None`: that only take the card out), where a card `is_in` it
/// and another `is_out`, taken out before. No step loses a card, but the one taken out before where the person agreed
/// (`replace`).
///
/// # Errors
/// [`CARD_WOULD_BE_LOST`], [`NO_CARD`].
pub fn card_steps(
    from: Option<CardFrom>,
    is_in: bool,
    is_out: bool,
    replace: bool,
) -> Result<&'static [CardStep], &'static str> {
    use CardStep::{DropOut, PutBack, PutNew, Swap, TakeOut};
    Ok(match (from, is_in, is_out) {
        (None, false, _) | (Some(CardFrom::Out), _, false) => return Err(NO_CARD),
        (Some(CardFrom::Out), true, true) => &[Swap],
        (Some(CardFrom::Out), false, true) => &[PutBack],
        (Some(_), false, _) => &[PutNew],
        (_, true, true) if !replace => return Err(CARD_WOULD_BE_LOST),
        (None, true, true) => &[DropOut, TakeOut],
        (None, true, false) => &[TakeOut],
        (Some(_), true, true) => &[DropOut, TakeOut, PutNew],
        (Some(_), true, false) => &[TakeOut, PutNew],
    })
}

/// Whether `name`, a file of the media folder, goes with the kept state at a Reset: what is kept beside the die, but the memory
/// card, which is a thing of the person's own and stays in.
#[must_use]
pub fn reset_beside(name: &str) -> bool {
    beside_die(name) && name != CARD_FILE
}

/// Whether the folder's file `rel` is a card's that is not in the phone: a SIM card's that was moved aside (`media/upp.sim.bad`,
/// `media/upp.sim.bad2`), with its contacts and messages, or a memory card's (`media/upp.mmc.out`, `media/upp.mmc.bad`), with its
/// files.
#[must_use]
pub fn card_aside(rel: &str) -> bool {
    let name = rel.strip_prefix(MEDIA_DIR).and_then(|n| n.strip_prefix('/'));
    name.is_some_and(|n| n.contains(".sim.bad") || n.strip_prefix(CARD_FILE).is_some_and(|r| r.starts_with('.')))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A card is lost only where the person agreed, and then only the one taken out before.
    #[test]
    fn no_card_is_lost_unasked() {
        use CardStep::{DropOut, PutBack, PutNew, Swap, TakeOut};
        let all = [CardFrom::Empty, CardFrom::Files, CardFrom::Folder, CardFrom::Image];
        for new in all.map(Some) {
            assert_eq!(card_steps(new, false, false, false), Ok(&[PutNew][..]));
            assert_eq!(
                card_steps(new, false, true, false),
                Ok(&[PutNew][..]),
                "the one out stays"
            );
            assert_eq!(card_steps(new, true, false, false), Ok(&[TakeOut, PutNew][..]));
            assert_eq!(card_steps(new, true, true, false), Err(CARD_WOULD_BE_LOST));
            assert_eq!(card_steps(new, true, true, true), Ok(&[DropOut, TakeOut, PutNew][..]));
        }
        let back = Some(CardFrom::Out);
        assert_eq!(card_steps(back, true, true, false), Ok(&[Swap][..]));
        assert_eq!(card_steps(back, false, true, false), Ok(&[PutBack][..]));
        assert_eq!(card_steps(back, true, false, true), Err(NO_CARD));
        assert_eq!(card_steps(None, true, false, false), Ok(&[TakeOut][..]));
        assert_eq!(card_steps(None, true, true, false), Err(CARD_WOULD_BE_LOST));
        assert_eq!(card_steps(None, true, true, true), Ok(&[DropOut, TakeOut][..]));
        assert_eq!(card_steps(None, false, true, true), Err(NO_CARD));
        let beside = |slot: &str| NOR_FILE.replace("nor", slot);
        let aside = |name: &str| card_aside(&format!("{MEDIA_DIR}/{name}"));
        assert!(reset_beside(&beside("nand")) && !reset_beside(CARD_FILE) && beside_die(CARD_FILE));
        assert_eq!(CARD_FILE, beside("mmc"));
        assert!(!beside_die(CARD_OUT_FILE) && aside(CARD_OUT_FILE) && aside(&beside("mmc.bad2")));
        assert!(!aside(CARD_FILE) && aside(&beside("sim.bad")));
    }

    /// A kept suite is a descriptor and its archive by one name, in name order; either alone is none.
    #[test]
    fn a_kept_suite_is_its_descriptor_and_archive() {
        let names = [
            "Hello.jar",
            "Hello.jad",
            "Game.jad",
            "Old.jar",
            "A b.jad",
            "A b.jar",
            ".jad",
            ".jar",
        ];
        assert_eq!(ota_suites(names), ["A b", "Hello"]);
        assert_eq!(ota_name("http://apps.operator/Hello.jad"), Some("Hello"));
        assert_eq!(ota_name("http://apps.operator/GPS-1.0.jad"), Some("GPS-1.0"));
        assert_eq!(ota_name("http://apps.operator/.jad"), None);
        assert_eq!(ota_name("http://apps.operator/hello.jar"), None);
    }

    #[test]
    fn slugs_name_the_build_and_its_content() {
        let mut h = [0u8; 32];
        h[..4].copy_from_slice(&[0xDE, 0xAD, 0x00, 0x7F]);
        assert_eq!(slug("AB-12", "v1.00", &h), "AB-12-v1.00-dead007f");
        assert_eq!(slug("AB-12", "v1.00", &h).len(), 20, "the name's length: 12 + 8");
        assert_eq!(slug("", "", &h), "image-x-dead007f");
        assert_eq!(slug("A B", "1/2", &h), "A_B-1_2-dead007f");
    }

    #[test]
    fn stamped_names_count_up_within_a_second() {
        let t = civil(1_790_000_000);
        assert_eq!(t, (2026, 9, 21, 14, 13, 20));
        assert_eq!(stamped("snap", ".snap", t, |_| false), "snap-20260921-141320.snap");
        let taken = ["snap-20260921-141320.snap", "snap-20260921-141320-2.snap"];
        assert_eq!(
            stamped("snap", ".snap", t, |n| taken.contains(&n)),
            "snap-20260921-141320-3.snap"
        );
        assert_eq!(civil(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(civil(951_782_400), (2000, 2, 29, 0, 0, 0));
    }

    /// A phone's record, its folder's name from its name, a name made unique, a snapshot's time.
    #[test]
    fn a_phone_s_record_and_its_names() {
        let r = PhoneRecord {
            name: "My phone 1".into(),
            made: 1_790_000_000,
            started: 0,
            dsp: "lle".into(),
            image: "dies/ab12-0100/r3/final.nor".into(),
            image_sha256: "ab".repeat(32),
            ..PhoneRecord::default()
        };
        assert_eq!(PhoneRecord::from_toml(&r.to_toml()), Some(r.clone()));
        assert!(r.lle() && !PhoneRecord::default().lle());
        // a record without pins writes no pins (as it did before them); one with them keeps them
        assert!(!r.to_toml().contains("board") && !r.to_toml().contains("slots") && !r.to_toml().contains("fitted"));
        // the media its image came without, where there are any
        let half = PhoneRecord {
            without: vec!["nand".into()],
            ..r.clone()
        };
        assert_eq!(PhoneRecord::from_toml(&half.to_toml()), Some(half));
        assert!(!r.to_toml().contains("without"));
        let mut pinned = PhoneRecord {
            board: "ab12-0200".into(),
            slots: [("n.dsp".to_owned(), "lle".to_owned())].into(),
            fitted: [("n.I004".to_owned(), "panel-1".to_owned())].into(),
            ..r.clone()
        };
        assert_eq!(PhoneRecord::from_toml(&pinned.to_toml()), Some(pinned.clone()));
        pinned.set_dsp("hle");
        assert_eq!((pinned.dsp.as_str(), pinned.slots["n.dsp"].as_str()), ("hle", "hle"));
        assert_eq!(PhoneRecord::from_toml("name = 1"), None);
        assert_eq!(clean_name("  My\tnew \n phone\u{7}  "), "My new phone");
        assert_eq!(clean_name(&"x".repeat(200)).len(), NAME_MAX);
        assert_eq!(slug_of_name("My phone (V 01.08)", |_| false), "my-phone-v-01-08");
        assert_eq!(slug_of_name("!!!", |_| false), "phone");
        assert_eq!(slug_of_name("Ü", |n| n == "phone"), "phone-2");
        assert_eq!(
            slug_of_name(&"a b ".repeat(30), |_| false).len(),
            39,
            "40 at most, no dash at its end"
        );
        assert_eq!(
            unique_name("Test Phone", &["test phone", "Test Phone 2"]),
            "Test Phone 3"
        );
        assert_eq!(unique_name("Test Phone", &[]), "Test Phone");
        assert_eq!(
            snapshot_name_file("phones/p/snapshots/snap-20260921-141320.snap"),
            "phones/p/snapshots/snap-20260921-141320.snap.name"
        );
        assert_eq!(snapshot_time("snap-20260921-141320.snap"), Some(1_790_000_000));
        assert_eq!(snapshot_time("snap-lle-20260921-141320-2.snap"), Some(1_790_000_000));
        assert_eq!(snapshot_time("rewind-20260921-141320.snap"), Some(1_790_000_000));
        assert_eq!(snapshot_time("rewind-lle-20260921-141320-2.snap"), Some(1_790_000_000));
        assert_eq!(snapshot_time("rewind-lle-100.snap"), None);
        assert_eq!(snapshot_time("snap-2026.snap"), None);
    }

    #[test]
    fn a_folder_keeps_its_newest_captures_and_those_that_are_the_persons() {
        let old = "rewind-lle-20260919-080000.snap";
        let hle = "rewind-20260920-080000.snap";
        let last = "rewind-lle-20260921-141320.snap";
        let again = "rewind-lle-20260921-141320-2.snap";
        let saved = "snap-lle-20260101-000000.snap";
        // the newest two stay, of both modes, and a snapshot the person saved is none of them
        assert_eq!(captures_let_go(&[last, old], last), Vec::<&str>::new());
        assert_eq!(captures_let_go(&[last, saved, old, hle], last), [old]);
        // of one second, the one numbered after is the newer
        assert_eq!(captures_let_go(&[again, hle, last], again), [hle]);
        assert_eq!(
            captures_let_go(&[again, "rewind-lle-20260921-141320-10.snap", last], again),
            [last]
        );
        // more than one goes where more are left over
        assert_eq!(captures_let_go(&[old, hle, last, again], again), [old, hle]);
        // the one just written stays though the clock went back
        assert_eq!(captures_let_go(&[last, old, hle], old), [hle]);
        // one the person named, and those of an earlier version, neither count nor go
        let named = format!("{old}.name");
        assert_eq!(captures_let_go(&[last, old, &named, hle], last), Vec::<&str>::new());
        let steps = ["rewind-lle-100000000.snap", "rewind-5900000000.snap"];
        assert_eq!(
            captures_let_go(&[steps[0], steps[1], hle, last], last),
            Vec::<&str>::new()
        );
        assert_eq!(captures_let_go(&[steps[0], steps[1], old, hle, last], last), [old]);
    }

    #[test]
    fn stamps_round_trip() {
        let s = ImageStamp {
            source: r"C:\x\final.nor".into(),
            size: 16 << 20,
            sha256: "ab".repeat(32),
            product: "P".into(),
            version: "1.0".into(),
            build: "b".into(),
            factory: 3,
            factory_stamp: "cd".repeat(32),
            imported_from: String::new(),
        };
        assert_eq!(ImageStamp::from_toml(&s.to_toml()), Some(s.clone()));
        assert!(!s.source_unknown());
        assert!(ImageStamp::default().source_unknown());
        assert_eq!(ImageStamp::from_toml("size = \"x\""), None);
    }

    /// A medium kept beside the die shares its stem; the die, another file of the folder and a name with no extension
    /// are none.
    #[test]
    fn a_medium_beside_the_die_shares_its_stem() {
        assert!(beside_die("upp.nand") && beside_die(&NOR_FILE.replace("nor", "sim")));
        for n in [NOR_FILE, "card.png", "upp", "tiku.nand", "upp.nor.bak"] {
            assert!(!beside_die(n), "{n}");
        }
    }
}
