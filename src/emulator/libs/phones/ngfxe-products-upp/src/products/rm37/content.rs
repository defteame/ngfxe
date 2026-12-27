// SPDX-License-Identifier: MPL-2.0

//! What RM-37's four builds take as content (`ngfxe_desc::content`): one [`ContentCaps`] per build, measured on its die
//! (`survey:content`). The family's shared routes, steps and limits are in [`crate::shared::content`].

use ngfxe_desc::content::{
    ContentCaps, ContentKind, ContentLimits, FolderCaps, FsFolder, InstallRecipe, JavaPlatform, Route, SendCaps,
    SettingsNote, SettingsOta, Transport, TransportCaps, UserStep,
};
use ngfxe_desc::{Ev, Fact};

use crate::shared::content::*;

// --- evidence --------------------------------------------------------------------------------------------------------

/// Pictures of the five formats and a MIDI tone written over the cable with these types on 03.10.
const FS_MEDIA: &str = "survey:content (pictures of the five formats and \
                        a MIDI tone written over FBUS with these types on 03.10, the pictures shown in Gallery)";

/// 04.10, 04.20, 04.40: pictures and tones over the cable not run; derived from 03.10.
const FS_MEDIA_D: &str = "survey:content (not run on 04.10, \
                          04.20 and 04.40: the same file-system server and messages as 03.10, where pictures of \
                          the five formats and a MIDI tone were written with these types and shown)";

// --- what the person does ------------------------------------------------------------------------------------------

static IR_ON: [UserStep; 1] = [UserStep {
    text: "Turn on infrared: Menu › Connectivity › Infrared",
    ev: Ev::c(
        "survey:content (the four RM-37 builds); \
         ngfxe:tests/tests/virtual_pc.rs (7 key presses from the idle screen, before the virtual PC's discovery, on \
         the four RM-37 builds)",
    ),
}];

// --- the transports -------------------------------------------------------------------------------------------------

static TRANSPORTS: [TransportCaps; 2] = [
    TransportCaps {
        transport: Transport::Fbus,
        before: &[],
        ev: Ev::c(
            "survey:content (the Pop-Port FBUS \
                   cable, Levels 0-1 on the four RM-37 builds)",
        ),
    },
    TransportCaps {
        transport: Transport::Irda,
        before: &IR_ON,
        ev: Ev::c("survey:content"),
    },
];

/// A contact's business card, sent by a person: its Gallery sends a picture as a multimedia message.
static SENDS: [SendCaps; 1] = sent_by_infrared(
    "ngfxe:tests/tests/virtual_pc.rs (rm37-0440: a contact's Options, Send bus. card, Via infrared, whole at the PC, twice) \
     [C:run]; the same walked by hand on 03.10, 04.10 and 04.20 [C:run]",
);

// --- the routes -----------------------------------------------------------------------------------------------------

/// RM-37: the shared routes. A picture pushed to its inbox with a bare name is refused (`survey:content`): no inbox
/// route for pictures. 03.10: pictures, tones and a vCalendar run.
static ROUTES_0310: [Route; 19] = shared_routes!(Ev::c(FS_MEDIA), VCAL_INBOX);

/// 04.10, 04.20, 04.40: the same routes, those run on 03.10 only derived.
static ROUTES_LATER: [Route; 19] = shared_routes!(Ev::d(FS_MEDIA_D), VCAL_INBOX_D);

// --- the folders ----------------------------------------------------------------------------------------------------

const PREDEF: &str = "survey:content (the four RM-37 builds: the alias \
                      table and the folder tree, identical)";

static FOLDERS: [FolderCaps; 5] = [
    folder(FsFolder::Games, GAMES, 0x0001_000A, "games", PREDEF),
    folder(FsFolder::Applications, APPS, 0x0001_0009, "applications", PREDEF),
    folder(FsFolder::Graphics, GRAPHICS, 0x0001_0004, "Graphics", PREDEF),
    folder(FsFolder::Photos, PHOTOS, 0x0001_0003, "Photos", PREDEF),
    folder(FsFolder::Tones, TONES, 0x0001_0005, "Tones", PREDEF),
];

// --- the limits -----------------------------------------------------------------------------------------------------

/// 03.10's: the file and name bounds run, the others read on the four RM-37 builds.
const LIMITS_0310: ContentLimits = ContentLimits {
    file_max: Fact::c(
        65_536,
        "survey:content (03.10: 65,536 bytes created, 65,537 refused 0x18; \
         the bound 1 << 16 read on the four RM-37 builds)",
    ),
    name_max: Fact::c(99, NAME_MAX),
    name_forbidden: Fact::c("\"*/:<>?\\|", NAME_CHARS),
    jar_max: Fact::c(
        65_536,
        "survey:content (the bound 1 << 16 read on the four RM-37 builds; \
         03.10: 63,488 bytes listed, 69,000 greyed)",
    ),
    jad_max: Fact::c(5_000, JAD_MAX),
    data_size_max: Fact::c(
        20_480,
        "survey:content (the MIDlet-Data-Size bound read on the four RM-37 \
         builds)",
    ),
    fbus_write_max: Fact::c(30_000, WRITE_MAX),
};

/// 04.10's, 04.20's and 04.40's: the same bounds, the largest write derived.
const LIMITS_LATER: ContentLimits = ContentLimits {
    fbus_write_max: Fact::d(30_000, WRITE_MAX_D),
    ..LIMITS_0310
};

// --- the operator's settings over the air ----------------------------------------------------------------------------

/// RM-37 takes the OTA settings format: announced, shown, saved and read back on its four builds.
const SETTINGS: &str = "survey:content (the OTA settings format \
                        announced, viewed, saved and read back on the four RM-37 builds; OMA client \
                        provisioning passes unannounced there); \
                        survey:content (again on 03.10 and 04.40, in both \
                        DSP modes)";

/// The operator's home page in its browser: Services' first item, once the settings are saved.
const HOME: &str = "ngfxe:tests/scenarios/menus/rm37.toml (browser-home and internet-ota on the four RM-37 builds: the \
                    settings saved, Menu › Services › Home opens the operator's home page and its apps) [C:run]";

/// The Java platform the firmware's User-Agent names.
const JAVA_D: &str = "the User-Agent `Profile/MIDP-1.0 Configuration/CLDC-1.0`, read in \
                      the dies rm37-0310, rm37-0410, rm37-0420 and rm37-0440 [C:fw] (survey:content)";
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
const NOTE_EV: &str = "ngfxe:tests/scenarios/scenarios.toml (settings-in: \"Service settings received\" on RM-37; read \
                       again on rm37-0440 in both DSP modes, its Options View, Save and Discard) [C:run]";

/// 6610i, MCU 03.10.
pub static RM37_0310: ContentCaps = ContentCaps {
    id: "rm37-0310",
    title: "Nokia 6610i (RM-37), MCU 03.10",
    designator: "RM-37",
    sw: sw(3, 10, "survey:content (the die rm37-0310, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &[],
    sync_off: None,
    routes: &ROUTES_0310,
    folders: &FOLDERS,
    limits: LIMITS_0310,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::OtaSettings, SETTINGS),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Services › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};

/// 6610i, MCU 04.10.
pub static RM37_0410: ContentCaps = ContentCaps {
    id: "rm37-0410",
    title: "Nokia 6610i (RM-37), MCU 04.10",
    designator: "RM-37",
    sw: sw(4, 10, "survey:content (the die rm37-0410, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &[],
    sync_off: None,
    routes: &ROUTES_LATER,
    folders: &FOLDERS,
    limits: LIMITS_LATER,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::OtaSettings, SETTINGS),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Services › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};

/// 6610i, MCU 04.20.
pub static RM37_0420: ContentCaps = ContentCaps {
    id: "rm37-0420",
    title: "Nokia 6610i (RM-37), MCU 04.20",
    designator: "RM-37",
    sw: sw(4, 20, "survey:content (the die rm37-0420, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &[],
    sync_off: None,
    routes: &ROUTES_LATER,
    folders: &FOLDERS,
    limits: LIMITS_LATER,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::OtaSettings, SETTINGS),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Services › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};

/// 6610i, MCU 04.40.
pub static RM37_0440: ContentCaps = ContentCaps {
    id: "rm37-0440",
    title: "Nokia 6610i (RM-37), MCU 04.40",
    designator: "RM-37",
    sw: sw(4, 40, "survey:content (the die rm37-0440, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &[],
    sync_off: None,
    routes: &ROUTES_LATER,
    folders: &FOLDERS,
    limits: LIMITS_LATER,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::OtaSettings, SETTINGS),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Services › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};
