// SPDX-License-Identifier: MPL-2.0

//! What NHL-4JX's verified build takes as content (`ngfxe_desc::content`), measured on its die (`survey:dossiers`) as
//! the 6610i's were (`survey:content`). The family's shared routes, steps and limits are in
//! [`crate::shared::content`]. 5.41 is the 6610i's line: its predefined folders, read on its die, are the 6610i's, and
//! its installs over the cable and by infrared run as theirs.

use ngfxe_desc::content::{
    ContentCaps, ContentKind, ContentLimits, FolderCaps, FsFolder, InstallRecipe, JavaPlatform, Route, SendCaps,
    SettingsNote, SettingsOta, Transport, TransportCaps, UserStep,
};
use ngfxe_desc::{Ev, Fact};

use crate::shared::content::*;

// --- evidence --------------------------------------------------------------------------------------------------------

/// Installs run on the die over the cable (two suites, pictures, a tone) and by infrared (a card to the inbox; a suite,
/// a picture and a tone by folder browsing).
const RUNS_0541: &str = "survey:dossiers (the die nhl4jx-v0541, factory revision 3: \
                         ngfxe run --install over the cable and by infrared, each item installed)";

/// Pictures and a tone over the cable, run on the die (BMP and WBMP not run).
const FS_MEDIA: &str = "survey:dossiers (a GIF, a PNG, a JPEG and a MIDI tone written \
                        over FBUS with these types on the die nhl4jx-v0541 and filed by the phone; BMP and WBMP not \
                        run, the same file-system server and message)";

/// The predefined folders, read on the die.
const PREDEF: &str = "survey:dossiers (the die's file system: the five predefined folders' \
                      ids and names, the 6610i's)";

/// The limits: the 6610i's, the same line's.
const LIMITS_D: &str = "survey:dossiers; survey:content (the 6610i's bounds, read on its four builds; 5.41 is the same \
                        line, survey:dossiers)";

/// The operator's settings over the air, run on the die: the scenario `settings-in`.
const SETTINGS: &str = "survey:dossiers (the scenario settings-in on the die \
                        nhl4jx-v0541: the OTA settings format announced, saved and read back, its 19 screens the \
                        6610i's)";

/// The operator's home page in its browser: the 6610i's walk, Services' first item, once the settings are saved.
const HOME: &str = "ngfxe:tests/scenarios/menus/rm37.toml (internet-ota on nhl4jx-v0541, the 6610i's walk: the settings \
                    saved, Menu › Services › Home opens the operator's home page and its apps) [C:run]";

// --- what the person does ------------------------------------------------------------------------------------------

static IR_ON: [UserStep; 1] = [UserStep {
    text: "Turn on infrared: Menu › Connectivity › Infrared",
    ev: Ev::c(
        "survey:dossiers (the 6610i's menu, survey:dossiers: the same screens; the \
         scenario tier's infrared runs on the die)",
    ),
}];

// --- the transports -------------------------------------------------------------------------------------------------

static TRANSPORTS: [TransportCaps; 2] = [
    TransportCaps {
        transport: Transport::Fbus,
        before: &[],
        ev: Ev::c(RUNS_0541),
    },
    TransportCaps {
        transport: Transport::Irda,
        before: &IR_ON,
        ev: Ev::c(RUNS_0541),
    },
];

/// A contact's business card, sent by a person: its Gallery sends a picture as a multimedia message.
static SENDS: [SendCaps; 1] = sent_by_infrared(
    "ngfxe:tests/tests/virtual_pc.rs (nhl4jx-v0541: a contact's Options, Send bus. card, Via infrared, whole at the PC, \
     twice) [C:run]",
);

// --- the routes -----------------------------------------------------------------------------------------------------

/// The shared routes, the media's over the cable run on the die; the vCalendar's derived (not pushed here).
static ROUTES_0541: [Route; 19] = shared_routes!(Ev::c(FS_MEDIA), VCAL_INBOX_D);

// --- the folders ----------------------------------------------------------------------------------------------------

static FOLDERS: [FolderCaps; 5] = [
    folder(FsFolder::Games, GAMES, 0x0001_000A, "games", PREDEF),
    folder(FsFolder::Applications, APPS, 0x0001_0009, "applications", PREDEF),
    folder(FsFolder::Graphics, GRAPHICS, 0x0001_0004, "Graphics", PREDEF),
    folder(FsFolder::Photos, PHOTOS, 0x0001_0003, "Photos", PREDEF),
    folder(FsFolder::Tones, TONES, 0x0001_0005, "Tones", PREDEF),
];

// --- the limits -----------------------------------------------------------------------------------------------------

/// The 6610i's bounds, derived for its line's build.
const LIMITS_0541: ContentLimits = ContentLimits {
    file_max: Fact::d(65_536, LIMITS_D),
    name_max: Fact::d(99, LIMITS_D),
    name_forbidden: Fact::d("\"*/:<>?\\|", LIMITS_D),
    jar_max: Fact::d(65_536, LIMITS_D),
    jad_max: Fact::d(5_000, LIMITS_D),
    data_size_max: Fact::d(20_480, LIMITS_D),
    fbus_write_max: Fact::d(30_000, WRITE_MAX_D),
};

/// The Java platform the firmware's User-Agent names.
const JAVA_D: &str = "the User-Agent `Profile/MIDP-1.0 Configuration/CLDC-1.0`, read in \
                      the die nhl4jx-v0541 [C:fw] (survey:content)";
const JAVA: JavaPlatform = JavaPlatform {
    profile: Fact::c("MIDP-1.0", JAVA_D),
    configuration: Fact::c("CLDC-1.0", JAVA_D),
};

// --- the builds -----------------------------------------------------------------------------------------------------

/// The note the operator's settings bring up, and the presses to save them, in the phone's words.
const NOTE: SettingsNote = SettingsNote {
    received: "Service settings received",
    save: "Options, then Save",
};

/// Where the note's words were read.
const NOTE_EV: &str = "ngfxe:tests/scenarios/scenarios.toml (settings-in on nhl4jx-v0541: the note, and its Options \
                       View, Save and Discard) [C:run]";

/// 7250i, MCU 05.41.
pub static NHL4JX_0541: ContentCaps = ContentCaps {
    id: "nhl4jx-v0541",
    title: "Nokia 7250i (NHL-4JX), MCU 05.41",
    designator: "NHL-4JX",
    sw: sw(5, 41, "survey:dossiers (the die nhl4jx-v0541, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &[],
    sync_off: None,
    routes: &ROUTES_0541,
    folders: &FOLDERS,
    limits: LIMITS_0541,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::OtaSettings, SETTINGS),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Services › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};
