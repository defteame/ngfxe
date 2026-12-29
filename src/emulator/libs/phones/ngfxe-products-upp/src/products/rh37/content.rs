// SPDX-License-Identifier: MPL-2.0

//! What RH-37's builds take as content (`ngfxe_desc::content`): one `ContentCaps` per build, measured on its die
//! (`survey:dossiers`) as the six RH-20 and RM-37 builds' were (`survey:content`).
//!
//! **Two file systems** \[C:run\]: 06.22 (Series 40's second edition) serves the Phonet file system by id over the
//! cable, as the six do; its FileManager holds the Java suites (`java/games`, `java/applications`, with their own ids).
//! Beside it, messages by path reach the Gallery, a FAT volume in the content image (`A:\predefgallery\…`). So a suite
//! goes by id, a picture or a tone by path (`FsPathFile`), a card by gnokii's phonebook write. **No infrared** (the
//! catalog's `parts.irda`), so no inbox and no route for a calendar entry. The browser's download and multimedia
//! messages need the later generation's GPRS and are not routes here.

use ngfxe_desc::content::{
    ContentCaps, ContentKind, ContentLimits, FolderCaps, FsFolder, JavaPlatform, Route, SettingsNote, SettingsOta,
    SyncCaps, Transport, TransportCaps,
};
use ngfxe_desc::{Ev, Fact};

use crate::shared::content::*;

// --- evidence --------------------------------------------------------------------------------------------------------

/// The cable and the two file systems, run on the die.
const CABLE: &str = "survey:content (the die rh37-v0622, factory revision 3: the \
                     Phonet file system by id and by path over the Pop-Port FBUS cable, from the idle screen) [C:run]";

/// A suite by id, run on the die.
const SUITE_0622: &str = "survey:content (a MIDlet suite written over FBUS by id -- \
                          its folder in java/games, the JAD and the JAR, each CRC the phone's -- listed first in \
                          Applications > Games at once and run, its canvas filling the screen) [C:run]";

/// Pictures of the five formats by path, run on the die.
const PICTURES: &str = "survey:content (a JPEG, a GIF, a PNG, a BMP and a WBMP made by \
                        path in A:\\predefgallery\\predefgraphics, each listed in Gallery > Graphics at once) [C:run]";

/// A MIDI tone by path, run on the die.
const TONE: &str = "survey:content (a MIDI file made by path in \
                    A:\\predefgallery\\predeftones, listed in Gallery > Tones at once) [C:run]";

/// A Nokia ringing tone by path: the Gallery's volume types a file by its name; not run.
const NOKIA_TONE_0622: &str = "survey:content (not run: a .nrt made by path as the MIDI \
                               file was, the volume typing files by their names; its playing not measured, as on the \
                               six, survey:content)";

/// gnokii's phonebook write, run on the die.
const PHONEBOOK_0622: &str = "survey:content (gnokii's phonebook write, as \
                              `ngfxe fbus write-phonebook` sends it, taken at location 1 and read back) [C:run]";

/// The FileManager's tree and the Gallery's volume, read on the die.
const TREE_0622: &str = "survey:content (the FileManager's tree by 0x14 and the \
                            Gallery's volume by 0x68 on the die rh37-v0622) [C:run]";

/// The Java manager's bounds, read in 06.22's code as in 04.08's.
const JAVA_0622: &str = "survey:content (the Java manager's check, read in 06.22's \
                         code as 04.08's, survey:content) [C:fw]";

// --- the transports -------------------------------------------------------------------------------------------------

static TRANSPORTS: [TransportCaps; 1] = [TransportCaps {
    transport: Transport::Fbus,
    before: &[],
    ev: Ev::c(CABLE),
}];

// --- the routes -----------------------------------------------------------------------------------------------------

/// 06.22's routes, all over the cable.
static ROUTES_0622: [Route; 9] = [
    Route {
        lands: "Applications › Games or Applications › Collection",
        ev: Ev::c(SUITE_0622),
        ..SUITE_FS
    },
    path_file(
        ContentKind::Jpeg,
        FsFolder::Graphics,
        "Gallery › Graphics",
        Ev::c(PICTURES),
    ),
    path_file(
        ContentKind::Gif,
        FsFolder::Graphics,
        "Gallery › Graphics",
        Ev::c(PICTURES),
    ),
    path_file(
        ContentKind::Png,
        FsFolder::Graphics,
        "Gallery › Graphics",
        Ev::c(PICTURES),
    ),
    path_file(
        ContentKind::Bmp,
        FsFolder::Graphics,
        "Gallery › Graphics",
        Ev::c(PICTURES),
    ),
    path_file(
        ContentKind::Wbmp,
        FsFolder::Graphics,
        "Gallery › Graphics",
        Ev::c(PICTURES),
    ),
    path_file(ContentKind::Midi, FsFolder::Tones, "Gallery › Tones", Ev::c(TONE)),
    path_file(
        ContentKind::NokiaTone,
        FsFolder::Tones,
        "Gallery › Tones",
        Ev::d(NOKIA_TONE_0622),
    ),
    Route {
        ev: Ev::c(PHONEBOOK_0622),
        ..VCARD_PHONEBOOK
    },
];

// --- the folders ----------------------------------------------------------------------------------------------------

/// The Java folders by id in the FileManager (by path, `A:\predefjava` answers "no such path"); the Gallery's by path,
/// shown as Graphics (`predefgraphics`), Images (`predefphotos`, the camera's) and Tones (`predeftones`).
static FOLDERS_0622: [FolderCaps; 5] = [
    folder(FsFolder::Games, &[], 0x0001_0008, "games", TREE_0622),
    folder(FsFolder::Applications, &[], 0x0001_0007, "applications", TREE_0622),
    path_folder(FsFolder::Graphics, GRAPHICS, "predefgraphics", TREE_0622),
    path_folder(FsFolder::Photos, PHOTOS, "predefphotos", TREE_0622),
    path_folder(FsFolder::Tones, TONES, "predeftones", TREE_0622),
];

// --- the limits -----------------------------------------------------------------------------------------------------

/// 06.22's bounds.
const LIMITS: ContentLimits = ContentLimits {
    file_max: Fact::c(
        524_288,
        "survey:content (the FileManager's write bound 1 << 19 read at 06.22 \
         0x012FE14A, 0x18 past it as 04.08's [C:fw]; on the die its drive's free memory ends a file first, 0x15 \
         [C:run]; the Gallery's volume took a file of 400,000 bytes by path [C:run], the plans keeping every route \
         under this one bound [S])",
    ),
    name_max: Fact::c(
        99,
        "survey:content (by id: a 99-character name taken, the object's 0xC8 bytes \
         its bound; by path the request's one-byte count bounds the whole path to 127 characters, a 98-character \
         name taken in the Gallery's Tones) [C:run]",
    ),
    name_forbidden: Fact::c(
        "\"*/:<>?\\|",
        "survey:content (by path: \" * : < > ? | refused 0x0C, / and \\ 0x06) \
         [C:run]",
    ),
    jar_max: Fact::c(
        140_000,
        "survey:content (the manager's MIDlet-Jar-Size bound 140,000 read at 06.22 \
         0x0110EA1E [C:fw]; a JAR of 132,549 bytes listed, one of 161,477 greyed [C:run])",
    ),
    jad_max: Fact::c(10_240, JAVA_0622),
    data_size_max: Fact::c(32_768, JAVA_0622),
    fbus_write_max: Fact::c(
        30_000,
        "survey:content (one write of 30,000 bytes taken by id, 0x0C, and by path, \
         0x58: the cable's longest message, 255 frames; no larger one tried) [C:run]",
    ),
};

// --- the operator's settings over the air ----------------------------------------------------------------------------

/// 06.22 takes OMA client provisioning, authenticated by the network PIN: announced and saved.
const SETTINGS_0622: &str = "survey:dossiers (the document authenticated \
                             by the network PIN announced, Configuration sett. received, and saved on the die \
                             rh37-v0622, the scenario settings-cp to its home page, which waits on GPRS) [C:run]; \
                             survey:runs: its e-mail program fetches and sends with a server's address in an APPADDR, \
                             and says that its settings are incomplete with one in the application itself [C:run]";

/// The operator's home page in its browser: Web's first item, once the settings are saved.
const HOME: &str = "ngfxe:tests/scenarios/menus/rh37.toml (browser-home and internet-ota on rh37-v0622: the settings \
                    saved, Menu › Web › Home opens the operator's home page and its apps) [C:run]";

/// The Java platform the firmware's User-Agent names.
const JAVA_D: &str = "the User-Agent `Profile/MIDP-2.0 Configuration/CLDC-1.1`, read in \
                      the die rh37-v0622 [C:fw] (survey:content)";
const JAVA: JavaPlatform = JavaPlatform {
    profile: Fact::c("MIDP-2.0", JAVA_D),
    configuration: Fact::c("CLDC-1.1", JAVA_D),
};

// --- the builds -----------------------------------------------------------------------------------------------------

/// The note the operator's settings bring up, and the presses to save them, in the phone's words.
const NOTE: SettingsNote = SettingsNote {
    received: "Configuration sett. received",
    save: "Show, then Save",
};

/// Where the note's words were read.
const NOTE_EV: &str = "ngfxe:tests/scenarios/menus/rh37.toml (settings-in on rh37-v0622: the note with the set's name, \
                       Show, then the details' Save) [C:run]";

/// Synchronised with a PC over the cable.
static SYNCS_0622: [SyncCaps; 1] = [SyncCaps {
    transport: Transport::Fbus,
    notes: true,
    version: Some("6253"),
    unversioned: false,
    names: None,
    quiet: false,
    ev: Ev::c(
        "run: 06.22's factory die, given a hardware version and started again, with its clock \
                      set, at its start screen: the PC's message taken over the cable, contacts, meetings, to-dos and \
                      notes from the PC, new, changed and deleted, and the phone's own to an empty PC",
    ),
}];

/// 3220, MCU 06.22.
pub static RH37_0622: ContentCaps = ContentCaps {
    id: "rh37-v0622",
    title: "Nokia 3220 (RH-37), MCU 06.22",
    designator: "RH-37",
    sw: sw(6, 22, "survey:content (the die rh37-v0622, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &[],
    syncs: &SYNCS_0622,
    sync_off: None,
    routes: &ROUTES_0622,
    folders: &FOLDERS_0622,
    limits: LIMITS,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::ClientProvisioningAppAddr, SETTINGS_0622),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Web › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};
