// SPDX-License-Identifier: MPL-2.0

//! What RM-30's builds take as content (`ngfxe_desc::content`): one `ContentCaps` per build, measured on its die.
//!
//! **The 3220's two file systems** \[C:run\]: the Phonet file system serves the FileManager by id over the cable, with
//! the Java suites in it (`java/games`, `java/applications`, the 3220's ids), and messages by path reach the Gallery, a
//! FAT volume in the content image (`A:\predefgallery\…`). So a suite goes by id, a picture or a tone by path
//! (`FsPathFile`), a card by gnokii's phonebook write. **And infrared**, which the 3220 has not: the inbox takes a
//! card, a calendar entry and a picture. Its folder browsing shows the Gallery alone, its folders by the names on the
//! display (`Tones`, `Graphics`), and refuses the aliases the other phones go down by (`predefgallery`): no route here.

use ngfxe_desc::content::{
    ContentCaps, ContentKind, ContentLimits, FolderCaps, FsFolder, InstallRecipe, JavaPlatform, Route, SendCaps,
    SettingsNote, SettingsOta, SyncCaps, Transport, TransportCaps, UserStep,
};
use ngfxe_desc::{Ev, Fact};

use crate::shared::content::*;

// --- evidence --------------------------------------------------------------------------------------------------------

/// The cable and the two file systems, run on the die.
const CABLE: &str = "survey:content (the die rm30-v0522, factory revision 3: the Phonet file system by id and by path \
                     over the Pop-Port FBUS cable, from the idle screen) [C:run]";

/// A suite by id, run on the die.
const SUITE_0522: &str = "survey:content (the die rm30-v0522: two MIDlet suites written over FBUS by id -- each its \
                          folder, its JAD and its JAR --, one listed in Applications > Games and one in Applications > \
                          Collection, both run) [C:run]";

/// Pictures of the five formats by path, run on the die.
const PICTURES: &str = "survey:content (the die rm30-v0522: a JPEG, a GIF, a PNG, a BMP and a WBMP made by path in \
                        A:\\predefgallery\\predefgraphics, each listed in Gallery > Graphics) [C:run]";

/// A MIDI tone by path, run on the die.
const TONE: &str = "survey:content (the die rm30-v0522: a MIDI file made by path in A:\\predefgallery\\predeftones, \
                    listed in Gallery > Tones) [C:run]";

/// A Nokia ringing tone by path: the Gallery's volume types a file by its name; not run.
const NOKIA_TONE_0522: &str = "survey:content (not run: a .nrt made by path as the MIDI file was, the volume typing \
                               files by their names; its playing not measured)";

/// gnokii's phonebook write, run on the die.
const PHONEBOOK_0522: &str = "survey:content (the die rm30-v0522: gnokii's phonebook write taken at the first free \
                              location, the name and the number shown in Contacts) [C:run]";

/// The FileManager's tree and the Gallery's volume, read in the die.
const TREE_0522: &str = "survey:content (the die rm30-v0522: the FileManager's tree and the Gallery's volume, read in \
                         the image) [C:fw]";

/// The Java manager's bounds, read in 05.22's code, whose check has the 3220's 06.22's shape.
const JAVA_0522: &str = "survey:content (the Java manager's check, read in 05.22's code at 0x0110DDE6 in 06.22's \
                         shape: the JAD's bound at 0x0110DE0A, MIDlet-Data-Size's at 0x0110DED4) [C:fw]";

/// Infrared's pushes, run on the die.
const INBOX_0522: &str = "ngfxe:tests/tests/hostlink_irda.rs (rm30-v0522: a vCard pushed, \"Business card received\" \
                          announced, shown) [C:run]";
const INBOX_PICTURE: &str = "survey:content (the die rm30-v0522: a JPEG pushed with a bare name, \"Image received\" \
                             announced, shown among Received files) [C:run]; a GIF so in \
                             ngfxe:tests/tests/hostlink_irda.rs";
const INBOX_VCAL_0522: &str = "survey:content (the die rm30-v0522: a vCalendar pushed, \"Calendar note received\" \
                               announced, shown) [C:run]";

// --- what the person does -------------------------------------------------------------------------------------------

static IR_ON: [UserStep; 1] = [UserStep {
    text: "Turn on infrared: Menu › Settings › Connectivity › Infrared",
    ev: Ev::c(
        "ngfxe:tests/tests/hostlink_irda.rs (rm30-v0522: Infrared reception activated by the middle key, a vCard and a \
         picture taken) [C:run]",
    ),
}];

static CARD_AFTER: [UserStep; 1] = [UserStep {
    text: "The phone says \"Business card received\": Show, then Save",
    ev: Ev::c(INBOX_0522),
}];

static NOTE_AFTER: [UserStep; 1] = [UserStep {
    text: VCAL_STEP,
    ev: Ev::c(INBOX_VCAL_0522),
}];

static FILE_AFTER: [UserStep; 1] = [UserStep {
    text: "The phone says \"Image received\": Show lists it in Received files, Save keeps it in the Gallery",
    ev: Ev::c(INBOX_PICTURE),
}];

// --- the transports -------------------------------------------------------------------------------------------------

static TRANSPORTS: [TransportCaps; 2] = [
    TransportCaps {
        transport: Transport::Fbus,
        before: &[],
        ev: Ev::c(CABLE),
    },
    TransportCaps {
        transport: Transport::Irda,
        before: &IR_ON,
        ev: Ev::c(INBOX_0522),
    },
];

/// A picture of its Gallery, sent by a person.
static SENDS: [SendCaps; 1] = sent_by_infrared(
    "ngfxe:tests/tests/virtual_pc.rs (rm30-v0522: a picture's Options, Send, Via infrared, whole at the PC under its name, \
     twice) [C:run]",
);

/// The same on 03.52.
static SENDS_0352: [SendCaps; 1] = sent_by_infrared(
    "ngfxe:tests/tests/virtual_pc.rs (rm30-v0352: a picture's Options, Send, Via infrared, whole at the PC under its name, \
     twice) [C:run]",
);

// --- the routes -----------------------------------------------------------------------------------------------------

/// The Gallery's folder a picture by path goes to.
const GRAPHICS_LANDS: &str = "Gallery › Graphics";

/// A picture by path.
const fn picture(kind: ContentKind) -> Route {
    path_file(kind, FsFolder::Graphics, GRAPHICS_LANDS, Ev::c(PICTURES))
}

/// 05.22's routes: the cable's as the 3220's, then the inbox's.
static ROUTES_0522: [Route; 12] = [
    Route {
        lands: "Applications › Games or Applications › Collection",
        ev: Ev::c(SUITE_0522),
        ..SUITE_FS
    },
    picture(ContentKind::Jpeg),
    picture(ContentKind::Gif),
    picture(ContentKind::Png),
    picture(ContentKind::Bmp),
    picture(ContentKind::Wbmp),
    path_file(ContentKind::Midi, FsFolder::Tones, "Gallery › Tones", Ev::c(TONE)),
    path_file(
        ContentKind::NokiaTone,
        FsFolder::Tones,
        "Gallery › Tones",
        Ev::d(NOKIA_TONE_0522),
    ),
    Route {
        after: &CARD_AFTER,
        ev: Ev::c(INBOX_0522),
        ..VCARD_INBOX
    },
    Route {
        ev: Ev::c(PHONEBOOK_0522),
        ..VCARD_PHONEBOOK
    },
    Route {
        after: &NOTE_AFTER,
        ev: Ev::c(INBOX_VCAL_0522),
        ..VCAL_INBOX
    },
    Route {
        kind: ContentKind::Jpeg,
        transport: Transport::Irda,
        recipe: InstallRecipe::ObexInbox { mime: "image/jpeg" },
        lands: "Gallery › Received files",
        after: &FILE_AFTER,
        ev: Ev::c(INBOX_PICTURE),
    },
];

// --- the folders ----------------------------------------------------------------------------------------------------

/// The Java folders by id in the FileManager; the Gallery's by path, shown as Graphics (`predefgraphics`), Images
/// (`predefphotos`, the camera's) and Tones (`predeftones`).
static FOLDERS_0522: [FolderCaps; 5] = [
    folder(FsFolder::Games, &[], 0x0001_0008, "games", TREE_0522),
    folder(FsFolder::Applications, &[], 0x0001_0007, "applications", TREE_0522),
    path_folder(FsFolder::Graphics, GRAPHICS, "predefgraphics", TREE_0522),
    path_folder(FsFolder::Photos, PHOTOS, "predefphotos", TREE_0522),
    path_folder(FsFolder::Tones, TONES, "predeftones", TREE_0522),
];

// --- the limits -----------------------------------------------------------------------------------------------------

/// The bounds not run on 05.22: the 3220's 06.22's, its sister build of the same file system.
const BY_0622: &str = "survey:content (not run on 05.22: the 3220's 06.22's bound, measured by id and by path, the same \
                       file system and messages) [D]";

static LIMITS: ContentLimits = ContentLimits {
    file_max: Fact::c(
        524_288,
        "survey:content (the FileManager's write bound 1 << 19 read at 05.22 0x0132F8AE, as 06.22's 0x012FE14A) [C:fw]",
    ),
    name_max: Fact::d(99, BY_0622),
    name_forbidden: Fact::d("\"*/:<>?\\|", BY_0622),
    jar_max: Fact::c(
        140_000,
        "survey:content (the manager's MIDlet-Jar-Size bound 140,000 read at 05.22 0x0110DEA2) [C:fw]",
    ),
    jad_max: Fact::c(10_240, JAVA_0522),
    data_size_max: Fact::c(32_768, JAVA_0522),
    fbus_write_max: Fact::d(30_000, BY_0622),
};

// --- the operator's settings over the air ----------------------------------------------------------------------------

/// 05.22 takes OMA client provisioning, authenticated by the network PIN: announced, shown and saved.
const SETTINGS_0522: &str = "ngfxe:tests/scenarios/menus/rm30.toml (settings-cp on rm30-v0522: the document \
                             authenticated by the network PIN announced, \"Configuration sett. received\", shown and \
                             saved) [C:run]; survey:runs: its e-mail program fetches and sends with a server's address \
                             in an APPADDR, and says that its settings are incomplete with one in the application \
                             itself [C:run]";

/// The note the settings arrive with, and the way to *Save* from it: the 3220's words.
const NOTE: SettingsNote = SettingsNote {
    received: "Configuration sett. received",
    save: "Show, then Save",
};

/// The operator's home page in its browser: Web's first item, once the settings are saved.
const HOME: &str = "ngfxe:tests/scenarios/menus/rm30.toml (browser-home on rm30-v0522: the settings saved, Menu › Web \
                    › Home opens the operator's home page) [C:run]";

// --- 03.52 ----------------------------------------------------------------------------------------------------------

/// What 03.52 takes, run on its die: 05.22's routes, each by the same recipe.
const RUN_0352: &str = "ngfxe:tests/tests/content_install.rs (rm30-v0352: a game over the cable into Games, opened; a \
                        GIF in Gallery > Graphics, a MIDI file in Gallery > Tones) [C:run]";

/// The routes not run on 03.52: 05.22's, the same file systems and inbox.
const BY_0522: &str = "survey:content (not run on 03.52: 05.22's route, by the same file system by id and by path and \
                       the same inbox) [D]";

/// 03.52 takes OMA client provisioning, authenticated by the network PIN or by a user PIN, and files the OTA settings
/// format as an unknown file.
const SETTINGS_0352: &str = "ngfxe:tests/scenarios/menus/rm30.toml (settings-cp on rm30-v0352: the document \
                             authenticated by the network PIN announced, \"Configuration sett. received\", shown and \
                             saved) [C:run]; survey:runs: its e-mail program, 05.22's own, fetches and sends with a \
                             server's address in an APPADDR [C:run]";

/// The operator's home page in its browser: Web's first item, once the settings are saved.
const HOME_0352: &str = "ngfxe:tests/scenarios/menus/rm30.toml (browser-home on rm30-v0352: the settings saved, Menu › \
                         Web › Home opens the operator's home page) [C:run]";

/// The bounds not measured on 03.52: 05.22's.
const BOUND_0522: &str = "survey:content (not read in 03.52's code: 05.22's bound, the same file system and Java \
                          manager) [D]";

static LIMITS_0352: ContentLimits = ContentLimits {
    file_max: Fact::d(524_288, BOUND_0522),
    name_max: Fact::d(99, BOUND_0522),
    name_forbidden: Fact::d("\"*/:<>?\\|", BOUND_0522),
    jar_max: Fact::d(140_000, BOUND_0522),
    jad_max: Fact::d(10_240, BOUND_0522),
    data_size_max: Fact::d(32_768, BOUND_0522),
    fbus_write_max: Fact::d(30_000, BOUND_0522),
};

/// 03.52's routes: 05.22's, in its order.
static ROUTES_0352: [Route; 12] = {
    let mut routes = ROUTES_0522;
    let mut k = 0;
    while k < routes.len() {
        routes[k].ev = match routes[k].kind {
            ContentKind::MidletSuite | ContentKind::Gif | ContentKind::Midi => Ev::c(RUN_0352),
            _ => Ev::d(BY_0522),
        };
        k += 1;
    }
    routes
};

// --- the Java platform ----------------------------------------------------------------------------------------------

/// The Java platform the firmware's User-Agent names.
const JAVA_D: &str = "survey:content (the User-Agent `Profile/MIDP-2.0 Configuration/CLDC-1.1`, read in 05.22 at \
                      0x014F9868) [C:fw]";
const JAVA: JavaPlatform = JavaPlatform {
    profile: Fact::c("MIDP-2.0", JAVA_D),
    configuration: Fact::c("CLDC-1.1", JAVA_D),
};

// --- the builds -----------------------------------------------------------------------------------------------------

/// Synchronised with a PC over the cable, where the phone needs nothing turned on, and by infrared.
static SYNCS_0522: [SyncCaps; 2] = [CABLE_SYNC_0522, INFRARED_SYNC_0522];
/// 03.52's, by infrared alone: it takes no OBEX over the cable.
static SYNCS_0352: [SyncCaps; 1] = [SyncCaps {
    transport: Transport::Irda,
    notes: true,
    version: None,
    unversioned: false,
    names: None,
    quiet: false,
    ev: Ev::c(
        "run: 03.52's factory die, given a hardware version and started again, with its infrared on and its clock set, \
         at its start screen: the PC's message taken, contacts, a meeting, a to-do and a note from the PC, changes and \
         deletions both ways, and the phone's own to an empty PC; the version was 0000, assumed, as 05.22's",
    ),
}];
const CABLE_SYNC_0522: SyncCaps = SyncCaps {
    transport: Transport::Fbus,
    notes: true,
    version: None,
    unversioned: false,
    names: None,
    quiet: false,
    ev: Ev::c(
        "run: 05.22's factory die, given a hardware version and started again, with its clock \
                      set, at its start screen: the PC's message taken over the cable, contacts, meetings, to-dos and \
                      notes from the PC, new, changed and deleted, and the phone's own to an empty PC; the version was \
                      0000, assumed: no document at hand has its board's, and the phone only names it to the PC in its \
                      description of itself",
    ),
};
const INFRARED_SYNC_0522: SyncCaps = SyncCaps {
    transport: Transport::Irda,
    notes: true,
    version: None,
    unversioned: false,
    names: None,
    quiet: false,
    ev: Ev::c(
        "run: 05.22's factory die, given a hardware version and started again, with its infrared on and its \
                      clock set, at its start screen: the PC's message taken by infrared, contacts, meetings, to-dos and notes from the PC, new, changed and \
                      deleted, and the phone's own to an empty PC; the version was 0000, assumed: no document at hand has \
                      its board's, and the phone only names it to the PC in its description of itself",
    ),
};

/// 6020, MCU 05.22.
pub static RM30_0522: ContentCaps = ContentCaps {
    id: "rm30-v0522",
    title: "Nokia 6020 (RM-30), MCU 05.22",
    designator: "RM-30",
    sw: sw(5, 22, "survey:content (the die rm30-v0522, factory revision 3)"),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &SYNCS_0522,
    sync_off: None,
    routes: &ROUTES_0522,
    folders: &FOLDERS_0522,
    limits: LIMITS,
    java: JAVA,
    settings_ota: Fact::c(SettingsOta::ClientProvisioningAppAddr, SETTINGS_0522),
    settings_note: Fact::c(NOTE, SETTINGS_0522),
    browser_home: Fact::c("Web › Home", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("not measured on the 6020"),
};

/// 6020, MCU 03.52: what it takes is 05.22's, by the routes run on its own die; its bounds are not measured.
pub static RM30_0352: ContentCaps = ContentCaps {
    id: "rm30-v0352",
    title: "Nokia 6020 (RM-30), MCU 03.52",
    sw: sw(3, 52, "survey:content (the die rm30-v0352, factory revision 3)"),
    sends: &SENDS_0352,
    syncs: &SYNCS_0352,
    sync_off: None,
    routes: &ROUTES_0352,
    limits: LIMITS_0352,
    settings_ota: Fact::c(SettingsOta::ClientProvisioningAppAddr, SETTINGS_0352),
    settings_note: Fact::c(NOTE, SETTINGS_0352),
    browser_home: Fact::c("Web › Home", HOME_0352),
    ..RM30_0522
};
