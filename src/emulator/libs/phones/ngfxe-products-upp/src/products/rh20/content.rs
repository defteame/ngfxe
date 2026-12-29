// SPDX-License-Identifier: MPL-2.0

//! What RH-20's two builds take as content (`ngfxe_desc::content`): one [`ContentCaps`] per build, measured on its die
//! (`survey:content`). The family's shared routes, steps and limits are in [`crate::shared::content`].

use ngfxe_desc::content::{
    ContentCaps, ContentKind, ContentLimits, FolderCaps, FsFolder, InstallRecipe, JavaPlatform, Route, SendCaps,
    SettingsNote, SettingsOta, SyncCaps, SyncOff, Transport, TransportCaps, UserStep,
};
use ngfxe_desc::{Ev, Fact};

use crate::shared::content::*;

// --- evidence --------------------------------------------------------------------------------------------------------

/// Pictures and a tone written over the cable with these types, shown and played on 04.08.
const FS_MEDIA: &str = "survey:content (pictures of the five formats and \
                        a MIDI tone written over FBUS with these types, shown in Gallery and played on 04.08)";

/// 06.34: pictures and tones over the cable not run; derived from 04.08.
const FS_MEDIA_D: &str = "survey:content (not run on 06.34: \
                          the same file-system server and messages as 04.08, where pictures of the five formats \
                          and a MIDI tone written with these types were shown and played)";

// --- what the person does ------------------------------------------------------------------------------------------

static IR_ON: [UserStep; 1] = [UserStep {
    text: "Turn on infrared: Menu › Settings › Connectivity › Infrared",
    ev: Ev::c(
        "survey:content (04.08 and 06.34: Infrared reception \
               activated); ngfxe:tests/tests/virtual_pc.rs (12 key presses from the idle screen, \
               before the virtual PC's discovery, on both RH-20 builds)",
    ),
}];

static FILE_AFTER: [UserStep; 1] = [UserStep {
    text: "The phone says \"Image received\" (04.08) or \"File received\" (06.34): Show, then Options › Save, a name \
           and a Gallery folder",
    ev: Ev::c(
        "survey:content (a JPEG pushed to 04.08 and 06.34, saved into \
               Gallery)",
    ),
}];

// --- the transports -------------------------------------------------------------------------------------------------

static TRANSPORTS: [TransportCaps; 2] = [
    TransportCaps {
        transport: Transport::Fbus,
        before: &[],
        ev: Ev::c(
            "survey:content (the Pop-Port FBUS \
                   cable, Levels 0-1 on both RH-20 builds)",
        ),
    },
    TransportCaps {
        transport: Transport::Irda,
        before: &IR_ON,
        ev: Ev::c("survey:content"),
    },
];

/// A picture of its Gallery, sent by a person.
static SENDS: [SendCaps; 1] = sent_by_infrared(
    "ngfxe:tests/tests/virtual_pc.rs (rh20-0408 and rh20-0634: a picture's Options, Send, Via infrared, whole at the PC \
     under its name, twice) [C:run]",
);

// --- the routes -----------------------------------------------------------------------------------------------------

/// RH-20's inbox takes a picture: a JPEG pushed with a bare name, which the phone asks where to save (offered last).
/// The four other picture formats' inbox pushes are not measured.
const JPEG_INBOX: Route = Route {
    kind: ContentKind::Jpeg,
    transport: Transport::Irda,
    recipe: InstallRecipe::ObexInbox { mime: "image/jpeg" },
    lands: "a Gallery folder the person picks",
    after: &FILE_AFTER,
    ev: Ev::c(
        "survey:content (a JPEG pushed to 04.08 and 06.34 with a bare name, \
         saved into Gallery)",
    ),
};

/// 04.08: pictures, tones and a vCalendar run; the shared routes, then the inbox's picture.
static ROUTES_0408: [Route; 20] = with_route(shared_routes!(Ev::c(FS_MEDIA), VCAL_INBOX), JPEG_INBOX);

/// 06.34: the same routes, those run on 04.08 only derived.
static ROUTES_0634: [Route; 20] = with_route(shared_routes!(Ev::d(FS_MEDIA_D), VCAL_INBOX_D), JPEG_INBOX);

// --- the folders ----------------------------------------------------------------------------------------------------

const PREDEF_04: &str = "survey:content (04.08: the alias table and the \
                         folder tree read over FBUS)";

const PREDEF_06: &str = "survey:content (06.34: the alias table and the \
                         folder tree read over FBUS)";

static FOLDERS_0408: [FolderCaps; 5] = [
    folder(FsFolder::Games, GAMES, 0x0001_000D, "games", PREDEF_04),
    folder(FsFolder::Applications, APPS, 0x0001_000C, "applications", PREDEF_04),
    folder(FsFolder::Graphics, GRAPHICS, 0x0001_0005, "Graphics", PREDEF_04),
    folder(FsFolder::Photos, PHOTOS, 0x0001_0003, "Images", PREDEF_04),
    folder(FsFolder::Tones, TONES, 0x0001_0006, "Tones", PREDEF_04),
];

static FOLDERS_0634: [FolderCaps; 5] = [
    folder(FsFolder::Games, GAMES, 0x0001_000E, "games", PREDEF_06),
    folder(FsFolder::Applications, APPS, 0x0001_000D, "applications", PREDEF_06),
    folder(FsFolder::Graphics, GRAPHICS, 0x0001_0006, "Graphics", PREDEF_06),
    folder(FsFolder::Photos, PHOTOS, 0x0001_0004, "Images", PREDEF_06),
    folder(FsFolder::Tones, TONES, 0x0001_0007, "Tones", PREDEF_06),
];

// --- the limits -----------------------------------------------------------------------------------------------------

static LIMITS_0408: ContentLimits = ContentLimits {
    file_max: Fact::c(
        524_288,
        "survey:content (04.08: 524,288 bytes created, 524,289 refused 0x18)",
    ),
    name_max: Fact::c(99, NAME_MAX),
    name_forbidden: Fact::c("\"*/:<>?\\|", NAME_CHARS),
    jar_max: Fact::c(
        79_000,
        "survey:content (04.08: the bound read; 76,000 bytes listed, 80,000 \
         greyed)",
    ),
    jad_max: Fact::c(5_000, JAD_MAX),
    data_size_max: Fact::c(20_480, "survey:content (04.08: the MIDlet-Data-Size bound read)"),
    fbus_write_max: Fact::c(30_000, WRITE_MAX),
};

static LIMITS_0634: ContentLimits = ContentLimits {
    file_max: Fact::c(524_288, "survey:content (06.34: the file-create bound 1 << 19 read)"),
    name_max: Fact::c(99, NAME_MAX),
    name_forbidden: Fact::c("\"*/:<>?\\|", NAME_CHARS),
    jar_max: Fact::c(85_000, "survey:content (06.34: the bound read, not run)"),
    jad_max: Fact::c(5_000, JAD_MAX),
    data_size_max: Fact::c(32_768, "survey:content (06.34: the MIDlet-Data-Size bound read)"),
    fbus_write_max: Fact::d(30_000, WRITE_MAX_D),
};

// --- the operator's settings over the air ----------------------------------------------------------------------------

/// RH-20 takes OMA client provisioning, authenticated: announced, saved and its home page opened on both builds.
const SETTINGS: &str = "survey:content (a document authenticated by the \
                        network PIN or by a user PIN announced, saved and activated, and Services > Home \
                        opened through it, on 04.08 and 06.34 in both DSP modes; an unauthenticated one \
                        refused); survey:content (the OTA settings format \
                        passes unannounced)";

/// The operator's home page in its browser: Services' first item, once the settings are saved.
const HOME: &str = "ngfxe:tests/scenarios/menus/rh20.toml (settings-cp on rh20-0408 and rh20-0634: the settings saved, \
                    Menu › Services › Home opens the operator's home page) [C:run]";

/// The Java platform the firmware's User-Agent names.
const JAVA_D: &str = "the User-Agent `Profile/MIDP-1.0 Configuration/CLDC-1.0`, read in \
                      the dies rh20-0408 and rh20-0634 [C:fw] (survey:content)";
const JAVA: JavaPlatform = JavaPlatform {
    profile: Fact::c("MIDP-1.0", JAVA_D),
    configuration: Fact::c("CLDC-1.0", JAVA_D),
};

// --- the builds -----------------------------------------------------------------------------------------------------

/// The note the operator's settings bring up, and the presses to save them, in the phone's words.
const NOTE: SettingsNote = SettingsNote {
    received: "Connection settings received",
    save: "Options, then Save",
};

/// Where the note's words were read.
const NOTE_EV: &str = "ngfxe:tests/scenarios/scenarios.toml (settings-in on rh20-0634: the note, and its Options View, \
                       Save and Discard) [C:run]; the same note on 04.08 and 06.34 in both DSP modes (ngfxe-vnet's \
                       ota/prov.rs) [C]";

/// Its own Sync program, switched off in the middle of a session, may end none after it.
const SYNC_OFF_0408: Option<SyncOff> = Some(SyncOff {
    why: "Switched off in the middle of a synchronisation, this phone may not synchronise its contacts again until \
          they are all deleted, so this is left out.",
    ev: Ev::c(
        "run: 04.08's factory die, a session over the network, the phone switched off with its key before all \
         entries had arrived: it starts again as it goes off, and from then on sends its first contact, numbered 0, \
         without end, so that no session comes to its end; a session of its own, off and on, a new start with an \
         empty service and changes made on the phone do not end that. Over infrared, switched off once new contacts \
         had come: with 8 on it before, it does the same every time; with 3 it lists a few and goes on, with 30 it \
         goes on once and stops after a second time; off and on, an empty service, a contact written and one deleted \
         do not end it, all its contacts deleted do; 06.34 does none of it",
    ),
});

/// 6220, MCU 04.08.
pub static RH20_0408: ContentCaps = ContentCaps {
    id: "rh20-0408",
    title: "Nokia 6220 (RH-20), MCU 04.08",
    designator: "RH-20",
    sw: sw(4, 8, "survey:content (the die rh20-0408, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &[],
    sync_off: SYNC_OFF_0408,
    routes: &ROUTES_0408,
    folders: &FOLDERS_0408,
    limits: LIMITS_0408,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::ClientProvisioning, SETTINGS),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Services › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};

/// Synchronised with a PC by infrared.
static SYNCS_0634: [SyncCaps; 1] = [SyncCaps {
    transport: Transport::Irda,
    notes: false,
    version: Some("0901"),
    unversioned: false,
    names: None,
    quiet: false,
    ev: Ev::c(
        "run: 06.34's factory die with its infrared on and its clock set, at its start screen: the PC's \
                      message taken by infrared, contacts, meetings and to-dos from the PC, new, changed and deleted, and \
                      the phone's own to an empty PC; it has no notes to synchronise and stays silent when asked for them; \
                      what its own keys change afterwards was not run",
    ),
}];

/// 6220, MCU 06.34.
pub static RH20_0634: ContentCaps = ContentCaps {
    id: "rh20-0634",
    title: "Nokia 6220 (RH-20), MCU 06.34",
    designator: "RH-20",
    sw: sw(6, 34, "survey:content (the die rh20-0634, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &SYNCS_0634,
    sync_off: None,
    routes: &ROUTES_0634,
    folders: &FOLDERS_0634,
    limits: LIMITS_0634,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::ClientProvisioning, SETTINGS),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Services › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};
