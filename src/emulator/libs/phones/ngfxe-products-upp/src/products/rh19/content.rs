// SPDX-License-Identifier: MPL-2.0

//! What RH-19's builds take as content (`ngfxe_desc::content`): one [`ContentCaps`] per build, measured on its die
//! over the Pop-Port cable (`survey:boards`).
//!
//! **The cable alone** \[C:run\]: the 3100 has no infrared, so every route goes over the cable, by the Phonet file
//! system by id as the 6610i's builds take it, into the FileManager's folders, and a card by gnokii's phonebook write.
//! The folders' ids differ between the builds: 06.31's tree holds a folder 03.10's has not (`Serviceapplication`), so
//! each id after it is one higher. No camera, so no Photos folder; pictures go to Gallery › Images.

use ngfxe_desc::content::{
    ContentCaps, ContentKind, ContentLimits, FolderCaps, FsFolder, JavaPlatform, Route, SettingsNote, SettingsOta,
    Transport, TransportCaps,
};
use ngfxe_desc::{Ev, Fact};

use crate::shared::content::*;

// --- evidence --------------------------------------------------------------------------------------------------------

/// The cable and its file system, run on both dies.
const CABLE: &str = "survey:boards (the dies rh19-v0631 and rh19-v0310, factory revision 3: the Phonet file system \
                     by id over the Pop-Port FBUS cable, from the idle screen) [C:run]";

/// The FileManager's tree, walked on both dies.
const TREE: &str = "survey:boards (the FileManager's tree by 0x14 from the drive's root, ngfxe run --fbus-walk, on \
                    the dies rh19-v0631 and rh19-v0310) [C:run]";

/// A suite, pictures and a tone written over the cable.
const FS_MEDIA: &str = "survey:boards (a MIDlet suite written over FBUS by id and opened from Games, pictures of the \
                        five formats and a MIDI tone written with these types and listed in Gallery, on both dies) \
                        [C:run]";

/// A card by gnokii's phonebook write.
const PHONEBOOK_RH19: &str = "survey:boards (gnokii's phonebook write, as `ngfxe fbus write-phonebook` sends it, \
                              taken at location 1 and read back on both dies) [C:run]";

/// The file system's bounds, run on both dies.
const FILE_MAX: &str = "survey:boards (a file grown by 0x0C writes to 65,536 bytes taken, one byte more refused \
                        0x18, on both dies) [C:run]";
const NAME_MAX_RH19: &str = "survey:boards (a name of 99 characters taken, 100 refused 0x0A, on both dies) [C:run]";
const NAME_CHARS_RH19: &str = "survey:boards (each of \" * / : < > ? \\ | in a name refused 0x19, a letter taken, on \
                               both dies) [C:run]";
const WRITE_MAX_RH19: &str = "survey:boards (one 0x0C write of 16,000 bytes taken on both dies; no larger one tried: \
                              the request is a command line's argument) [C:run]";

/// A JAR is a file of the file system, so its bound caps one; the Java manager's own bound is not read.
const JAR_MAX: &str = "survey:boards (the file system's bound, 65,536 bytes, run on both dies, caps a JAR written over \
                       the cable; the Java manager's own bound not read on the 3100) [D]";

/// The Java manager's JAD and data-size bounds: inferred from the 6610i's, not read in the 3100's code.
const JAVA_BOUNDS: &str = "survey:content (the 6610i's Java manager bounds, read on its four builds; inferred for the \
                           3100's first-edition Java manager, not read in its code) [D]";

/// The operator's settings, announced and saved on both builds.
const SETTINGS: &str = "ngfxe:tests/scenarios/menus/rh19.toml (settings-in on rh19-v0631 and rh19-v0310: the OTA \
                        settings format announced, \"Service settings received\", viewed, saved, and read back under \
                        Services › Settings › Connection settings) [C:run]";

/// The operator's home page in its browser: Services' first item, once the settings are saved.
const HOME: &str = "ngfxe:tests/scenarios/menus/rh19.toml (browser-home and internet-ota on rh19-v0631 and rh19-v0310: \
                    the settings saved, Menu › Services › Home opens the operator's home page and its apps) [C:run]";

/// The Java platform the firmware's User-Agent names.
const JAVA_D: &str = "survey:boards (the User-Agent `Profile/MIDP-1.0 Configuration/CLDC-1.0`, read in the dies \
                      rh19-v0631 and rh19-v0310) [C:fw]";

// --- the transports -------------------------------------------------------------------------------------------------

static TRANSPORTS: [TransportCaps; 1] = [TransportCaps {
    transport: Transport::Fbus,
    before: &[],
    ev: Ev::c(CABLE),
}];

// --- the routes -----------------------------------------------------------------------------------------------------

/// The pictures' folder, Gallery › Images.
const IMAGES: &str = "Gallery › Images";

/// The routes over the cable: a suite, five pictures, two tones and a card.
static ROUTES: [Route; 9] = [
    Route {
        ev: Ev::c(FS_MEDIA),
        ..SUITE_FS
    },
    fs_file(
        ContentKind::Jpeg,
        FsFolder::Graphics,
        JPEG_TYPE,
        IMAGES,
        Ev::c(FS_MEDIA),
    ),
    fs_file(ContentKind::Gif, FsFolder::Graphics, GIF_TYPE, IMAGES, Ev::c(FS_MEDIA)),
    fs_file(ContentKind::Png, FsFolder::Graphics, PNG_TYPE, IMAGES, Ev::c(FS_MEDIA)),
    fs_file(ContentKind::Bmp, FsFolder::Graphics, BMP_TYPE, IMAGES, Ev::c(FS_MEDIA)),
    fs_file(
        ContentKind::Wbmp,
        FsFolder::Graphics,
        WBMP_TYPE,
        IMAGES,
        Ev::c(FS_MEDIA),
    ),
    fs_file(
        ContentKind::Midi,
        FsFolder::Tones,
        MIDI_TYPE,
        "Gallery › Tones",
        Ev::c(FS_MEDIA),
    ),
    fs_file(
        ContentKind::NokiaTone,
        FsFolder::Tones,
        NOKIA_TONE_TYPE,
        "Gallery › Tones",
        Ev::d(NOKIA_TONE_EV),
    ),
    Route {
        ev: Ev::c(PHONEBOOK_RH19),
        ..VCARD_PHONEBOOK
    },
];

// --- the folders ----------------------------------------------------------------------------------------------------

/// A FileManager folder by id: no aliases (the 3100 takes nothing by path).
const fn by_id(role: FsFolder, id: u32, name: &'static str) -> FolderCaps {
    FolderCaps {
        folder: role,
        aliases: &[],
        browse: None,
        id: Some(id),
        name,
        ev: Ev::c(TREE),
    }
}

/// 06.31's folders.
static FOLDERS_0631: [FolderCaps; 4] = [
    by_id(FsFolder::Games, 0x0001_000B, "games"),
    by_id(FsFolder::Applications, 0x0001_000A, "applications"),
    by_id(FsFolder::Graphics, 0x0001_0004, "Images"),
    by_id(FsFolder::Tones, 0x0001_0005, "Tones"),
];

/// 03.10's folders: each one lower.
static FOLDERS_0310: [FolderCaps; 4] = [
    by_id(FsFolder::Games, 0x0001_000A, "games"),
    by_id(FsFolder::Applications, 0x0001_0009, "applications"),
    by_id(FsFolder::Graphics, 0x0001_0003, "Images"),
    by_id(FsFolder::Tones, 0x0001_0004, "Tones"),
];

// --- the limits -----------------------------------------------------------------------------------------------------

const LIMITS: ContentLimits = ContentLimits {
    file_max: Fact::c(65_536, FILE_MAX),
    name_max: Fact::c(99, NAME_MAX_RH19),
    name_forbidden: Fact::c("\"*/:<>?\\|", NAME_CHARS_RH19),
    jar_max: Fact::d(65_536, JAR_MAX),
    // inferred from the 6610i (RM-37): its Java manager's JAD bound 5,000 and MIDlet-Data-Size bound 20,480, read in
    // its four builds' code; the 3100 runs the same first edition of Series 40's Java (MIDP 1.0, CLDC 1.0), whose
    // bounds were not read in its own code. A reading of the 3100's supersedes them.
    jad_max: Fact::d(5_000, JAVA_BOUNDS),
    data_size_max: Fact::d(20_480, JAVA_BOUNDS),
    fbus_write_max: Fact::c(16_000, WRITE_MAX_RH19),
};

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
const NOTE_EV: &str = "ngfxe:tests/scenarios/menus/rh19.toml (settings-in on rh19-v0631 and rh19-v0310: the note, then \
                       Options, View, Save) [C:run]";

/// 3100, MCU 06.31.
pub static RH19_0631: ContentCaps = ContentCaps {
    id: "rh19-v0631",
    title: "Nokia 3100 (RH-19), MCU 06.31",
    designator: "RH-19",
    sw: sw(6, 31, "survey:boards (the die rh19-v0631, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &[],
    syncs: &[],
    sync_off: None,
    routes: &ROUTES,
    folders: &FOLDERS_0631,
    limits: LIMITS,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::OtaSettings, SETTINGS),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Services › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};

/// 3100, MCU 03.10.
pub static RH19_0310: ContentCaps = ContentCaps {
    id: "rh19-v0310",
    title: "Nokia 3100 (RH-19), MCU 03.10",
    designator: "RH-19",
    sw: sw(3, 10, "survey:boards (the die rh19-v0310, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &[],
    syncs: &[],
    sync_off: None,
    routes: &ROUTES,
    folders: &FOLDERS_0310,
    limits: LIMITS,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::OtaSettings, SETTINGS),
    settings_note: Fact::c(NOTE, NOTE_EV),
    browser_home: Fact::c("Services › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("no MP3 is taken"),
};
