// SPDX-License-Identifier: MPL-2.0

//! What NPL-5's builds take as content (`ngfxe_desc::content`): one `ContentCaps` per build, measured on its die.
//!
//! **The 6220's file system** \[C:run\]: the phone's first boot extracts 3.17's content pack into its FileManager,
//! which holds the Gallery and Java folders as on the 6220 (read on the die with `ngfxe-fw fs list`: Gallery › Graphics
//! 5, Images 3, Tones 7; `java/games` 13, `java/applications` 12). The content test (`tests/tests/content_install.rs`)
//! runs RH-20's routes on it: a suite by id, a picture over the cable, a tone by infrared folder browsing.
//! **Infrared** is the 6220's (a vCard, a picture and a send). **The Java manager's bounds** are read in 3.17's code,
//! whose suite check has 04.08's and 06.22's shape: a JAD of 5,000 bytes, `MIDlet-Jar-Size` 200,000 (bracketed by a
//! run), `MIDlet-Data-Size` 32,768. The file's bound is RH-20 06.34's, derived.

use ngfxe_desc::content::{
    ContentCaps, ContentKind, ContentLimits, FolderCaps, FsFolder, InstallRecipe, JavaPlatform, Route, SendCaps,
    SettingsNote, SettingsOta, SyncCaps, Transport, TransportCaps, UserStep,
};
use ngfxe_desc::{Ev, Fact};

use crate::shared::content::*;

// --- evidence --------------------------------------------------------------------------------------------------------

/// The cable's routes on the die: a suite by id, a picture by id, read back.
const FS_MEDIA: &str = "ngfxe:tests/tests/content_install.rs (npl5-v0317, survey:dossiers: a MIDlet suite \
                        written by id into java/games and launched, a GIF into Gallery > Graphics, each read back \
                        over the cable) [C:run]; the other picture formats and the tones by id derived from RH-20's \
                        (survey:content) [D]";

/// The FileManager's folders on the die.
const TREE_0317: &str = "survey:dossiers (3.17's content extracted into the FileManager by its first boot); its \
                         folders' ids read on the die npl5-v0317 by ngfxe-fw fs list (survey:dossiers) [C:run]";

/// The limit not read in 3.17's code: the file's.
const LIMITS_D: &str = "not read in 3.17's code: RH-20 06.34's (survey:content), \
                        the same Java manager generation [D]";

/// The Java manager's suite check, read in 3.17's code (in 04.08's `0x013425EA` and 06.22's `0x0110E962` shape:
/// `survey:content`).
const JAVA_0317: &str = "survey:content (the Java manager's suite check, 04.08's \
                         0x013425EA): 3.17's at 0x015B56E2 (survey:dossiers's caps, read 2026-10-21) bounds the \
                         JAD's file at 5,000 bytes (0x015B5704; 5,001 to 5,015 read further, more refused 0x1A), \
                         MIDlet-Data-Size at 32,768 (0x015B57C8, refused 0x19) [C:fw]";

// --- what the person does ------------------------------------------------------------------------------------------

static IR_ON: [UserStep; 1] = [UserStep {
    text: "Turn on infrared: Menu › Settings › Connectivity › Infrared",
    ev: Ev::c(
        "ngfxe:tests/tests/hostlink_irda.rs (npl5-v0317, survey:dossiers: Infrared reception activated by the \
         five-way key's centre, a vCard and a picture taken) [C:run]",
    ),
}];

static FILE_AFTER: [UserStep; 1] = [UserStep {
    text: "The phone says \"File received\": Show, then Save into a Gallery folder",
    ev: Ev::c(
        "ngfxe:tests/tests/hostlink_irda.rs (npl5-v0317, survey:dossiers: a GIF pushed with a bare name, \"File \
         received\" shown and opened in Received files) [C:run]",
    ),
}];

// --- the transports -------------------------------------------------------------------------------------------------

static TRANSPORTS: [TransportCaps; 2] = [
    TransportCaps {
        transport: Transport::Fbus,
        before: &[],
        ev: Ev::c(
            "ngfxe:tests/tests/content_install.rs (npl5-v0317, survey:dossiers: the Pop-Port FBUS cable, from \
             the idle screen) [C:run]",
        ),
    },
    TransportCaps {
        transport: Transport::Irda,
        before: &IR_ON,
        ev: Ev::c("ngfxe:tests/tests/hostlink_irda.rs (npl5-v0317, survey:dossiers) [C:run]"),
    },
];

/// A picture of its Gallery, sent by a person.
static SENDS: [SendCaps; 1] = sent_by_infrared(
    "ngfxe:tests/tests/virtual_pc.rs (npl5-v0317: a picture's Options, Send, Via infrared, whole at the PC under its name, \
     twice) [C:run]",
);

// --- the routes -----------------------------------------------------------------------------------------------------

/// The inbox takes a picture: pushed with a bare name, it lands in Received files (a GIF measured; a JPEG derived).
const JPEG_INBOX: Route = Route {
    kind: ContentKind::Jpeg,
    transport: Transport::Irda,
    recipe: InstallRecipe::ObexInbox { mime: "image/jpeg" },
    lands: "Gallery › Received files",
    after: &FILE_AFTER,
    ev: Ev::d(
        "ngfxe:tests/tests/hostlink_irda.rs (npl5-v0317, survey:dossiers: a GIF pushed with a bare name, filed in \
         Received files) [C:run]; a JPEG so by RH-20's (survey:content) [D]",
    ),
};

/// 3.17: the shared routes, the cable's measured, the vCalendar's derived; then the inbox's picture.
static ROUTES_0317: [Route; 20] = with_route(shared_routes!(Ev::c(FS_MEDIA), VCAL_INBOX_D), JPEG_INBOX);

// --- the folders ----------------------------------------------------------------------------------------------------

static FOLDERS_0317: [FolderCaps; 5] = [
    folder(FsFolder::Games, GAMES, 0x0001_000D, "games", TREE_0317),
    folder(FsFolder::Applications, APPS, 0x0001_000C, "applications", TREE_0317),
    folder(FsFolder::Graphics, GRAPHICS, 0x0001_0005, "Graphics", TREE_0317),
    folder(FsFolder::Photos, PHOTOS, 0x0001_0003, "Images", TREE_0317),
    folder(FsFolder::Tones, TONES, 0x0001_0007, "Tones", TREE_0317),
];

// --- the limits -----------------------------------------------------------------------------------------------------

static LIMITS_0317: ContentLimits = ContentLimits {
    file_max: Fact::d(524_288, LIMITS_D),
    name_max: Fact::d(99, NAME_MAX),
    name_forbidden: Fact::d("\"*/:<>?\\|", NAME_CHARS),
    jar_max: Fact::c(
        200_000,
        "survey:content (the Java manager's suite check, 04.08's 0x013425EA): \
         3.17's at 0x015B56E2 bounds MIDlet-Jar-Size at 200,000 (0x015B5796, refused 0x16) [C:fw]; over the cable \
         on npl5-v0317 a JAR of 199,000 bytes and one of 200,000 listed in Games, one of 200,001 and one of 230,000 \
         greyed (survey:dossiers's caps, 2026-10-21) [C:run]",
    ),
    jad_max: Fact::c(5_000, JAVA_0317),
    data_size_max: Fact::c(32_768, JAVA_0317),
    fbus_write_max: Fact::d(30_000, WRITE_MAX_D),
};

// --- the operator's settings over the air ----------------------------------------------------------------------------

/// 3.17 takes OMA client provisioning: announced, saved by Options › Save and its home page opened.
const SETTINGS: &str = "ngfxe:tests/scenarios/scenarios.toml (settings-cp on npl5-v0317, survey:dossiers: \
                        the operator's provisioning announced, saved and Services > Home opened through it) \
                        [C:run]";

/// The operator's home page in its browser: Services' first item, once the settings are saved.
const HOME: &str = "ngfxe:tests/scenarios/menus/npl5.toml (browser-home and internet-ota on npl5-v0317: the settings \
                    saved, Menu › Services › Home opens the operator's home page and its apps) [C:run]";

/// The Java platform 3.17's User-Agent names.
const JAVA_D: &str = "the User-Agent `Profile/MIDP-2.0 Configuration/CLDC-1.1`, read in the die npl5-v0317 [C:fw] \
                      (survey:content)";
const JAVA: JavaPlatform = JavaPlatform {
    profile: Fact::c("MIDP-2.0", JAVA_D),
    configuration: Fact::c("CLDC-1.1", JAVA_D),
};

// --- the builds -----------------------------------------------------------------------------------------------------

/// The note the operator's settings bring up, and the presses to save them, in the phone's words.
const NOTE: SettingsNote = SettingsNote {
    received: "Connection settings received",
    save: "Options, then Save",
};

/// Where the note's words were read.
const NOTE_EV: &str =
    "ngfxe:tests/scenarios/menus/npl5.toml (settings-in on npl5-v0317: the note, then Options, Save) [C:run]";

/// Synchronised with a PC by infrared.
static SYNCS_0317: [SyncCaps; 1] = [SyncCaps {
    transport: Transport::Irda,
    notes: true,
    version: None,
    unversioned: false,
    names: None,
    quiet: false,
    ev: Ev::c(
        "run: 3.17's factory die, given a hardware version and started again, with its infrared on and its \
                      clock set, at its start screen: the PC's message taken by infrared, contacts, meetings, to-dos and notes from the PC, new, changed and \
                      deleted, and the phone's own to an empty PC; the version was 0000, assumed: no document at hand has \
                      its board's, and the phone only names it to the PC in its description of itself",
    ),
}];

/// 5140, MCU 3.17.
pub static NPL5_0317: ContentCaps = ContentCaps {
    id: "npl5-v0317",
    title: "Nokia 5140 (NPL-5), MCU 03.17",
    designator: "NPL-5",
    sw: sw(
        3,
        17,
        "survey:dossiers (the die npl5-v0317, factory revision 3; survey:dossiers)",
    ),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &SYNCS_0317,
    sync_off: None,
    routes: &ROUTES_0317,
    folders: &FOLDERS_0317,
    limits: LIMITS_0317,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::ClientProvisioning, SETTINGS),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Services › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};
