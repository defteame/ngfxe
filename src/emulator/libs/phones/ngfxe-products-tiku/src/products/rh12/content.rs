// SPDX-License-Identifier: MPL-2.0

//! What RH-12's builds take as content (`ngfxe_desc::content`): one [`ContentCaps`] per build where its runs measured
//! any, 05.50's from its factory die.
//!
//! **Two file systems**, as on the 3220 \[C:run\]: the Phonet file system by id has the FileManager in the NOR, with the Java
//! suites (`java/games`, `java/applications`); the one by path has the NAND's FAT volume, with the Gallery
//! (`A:\predefgallery\…`; `C:` names it too, `B:` the memory card). So over the cable a suite goes by id, a picture, a tone or a
//! recording by path. Infrared's folder browsing starts in the Gallery, so it takes pictures, tones and recordings and
//! no Java app, and the inbox a card and a calendar entry. Over Bluetooth the inbox takes them all, once the phone's person
//! accepts. A Java app sent to the inbox is a file in the Gallery that the phone does not open.
//!
//! Music (MP3, AAC in ADTS frames) goes into Music files and a 3GP clip into Video clips, as Nokia's Audio Manager and PC
//! Suite put them there. Any other file goes only into a Gallery folder a person chose, as a PC's file browser puts it:
//! the phone keeps it and says what it does not open ([`Unopened`]).

use ngfxe_desc::content::{
    ContentCaps, ContentKind, ContentLimits, FolderCaps, FsFolder, InstallRecipe, JavaPlatform, Route, SendCaps,
    SettingsNote, SettingsOta, SyncCaps, Transport, TransportCaps, Unopened, UserStep,
};
use ngfxe_desc::{Ev, Fact, SwVersion};

// --- evidence --------------------------------------------------------------------------------------------------------

/// The cable and the two file systems.
const CABLE: &str = "run: 05.50's factory die from its idle screen, the Phonet file system by id (0x14, 0x02, 0x0C) and \
                     by path (0x68, 0x72, 0x58) over the FBUS cable";

/// A suite by id.
const SUITE: &str = "run: 05.50's factory die, a Java app written over FBUS by id (its folder in java/games, the JAD and \
                     the JAR, each CRC the phone's), listed in Applications > Games at once and run";

/// Pictures by path.
const PICTURES: &str = "run: 05.50's factory die, a JPEG, a GIF, a PNG, a BMP and a WBMP made by path in \
                        A:\\predefgallery\\predefgraphics, each listed in Gallery > Graphics";

/// A MIDI tone by path.
const TONE: &str = "run: 05.50's factory die, a MIDI file made by path in A:\\predefgallery\\predeftones, listed in \
                    Gallery > Tones";

/// An AMR recording by path.
const RECORDING: &str = "run: 05.50's factory die, an AMR file (narrowband, 12.2 kbit/s, four seconds) made by path in \
                         A:\\predefgallery\\predefrecordings, listed in Gallery > Recordings and played to its end, the \
                         tone heard";

/// An AMR recording by infrared.
const RECORDING_FTP: &str = "run: 05.50's factory die, OBEX folder browsing over infrared: the root lists Recordings \
                             among the Gallery's folders; an AMR file put into predefrecordings, listed there and in \
                             Gallery > Recordings, and played";

/// MP3 and AAC by path into Music files.
const MUSIC: &str = "run: 05.50's factory die, an MP3 and an AAC (ADTS) file made by path in \
                     A:\\predefgallery\\predefmusic over FBUS (each piece answered 0), listed in Gallery > Music files and \
                     played, the tone heard";

/// A 3GP clip by path into Video clips.
const VIDEO: &str = "run: 05.50's factory die, a 3GP clip (H.263 and AMR) made by path in A:\\predefgallery\\predefvideos \
                     over FBUS, listed in Gallery > Video clips; 3GP clips made elsewhere play with their sound";

/// Music and video by infrared: the folders taken, a file put not measured.
const MEDIA_FTP: &str = "run: 05.50's factory die, OBEX folder browsing over infrared: its root lists Music files and \
                         Video clips and SETPATH takes predefmusic and predefvideos, as predefgraphics, into which a \
                         picture is put and listed; a file put into the two not measured";

/// Any file by path into a folder a person chose.
const ANY_FILE: &str = "run: 05.50's factory die, files of any name and kind made by path in the Gallery's folders over \
                        FBUS (an M4A in predefmusic), listed there; one the phone does not open has a question mark";

/// The forms 05.50 keeps but does not open.
const UNOPENED: &str = "run: 05.50 with a memory card made here: an M4A, a WAV and an MP4 (MPEG-4 video, AAC) listed \
                        with a question mark and opened: \"File format not supported\"; the Music player's track list \
                        leaves the M4A and the WAV out; an M4A in phone memory has the same mark";

/// The MP3 player's check of each frame against the first.
const MP3_FRAMES: &str = "05.50's A-DSP MP3 code compares each frame's header with the first's, masked with 0x001E0CCF \
                          [C:fw]; a file whose first frame, a tag, has other flags resets the phone or stops [C:run]";

/// Themes.
const NO_THEMES: &str = "run: 05.50's menus: Display settings holds Wallpaper, Colour schemes, Menu view, Operator logo \
                         and Screen saver, no Themes; the Gallery has no theme folder";

/// A Nokia ringing tone: its playing is not measured.
const NOKIA_TONE: &str = "run: not made on 05.50; the volume types a file by its name, as the MIDI file's, and its playing \
                          is not measured on any build";

/// gnokii's phonebook write.
const PHONEBOOK: &str = "run: 05.50's factory die, gnokii's phonebook write taken at location 1 and read back";

/// Folder browsing.
const FTP: &str = "run: 05.50's factory die, OBEX folder browsing over infrared: its root lists the Gallery's folders by \
                   their names and no other (SETPATH to predefjava and predefgallery: Forbidden); pictures and a tone \
                   put into predefgraphics and predeftones from there";

/// Infrared, and how it goes on.
const INFRARED: &str = "run: 05.50's factory die, Menu, Settings, Connectivity, Infrared: \"Infrared reception \
                        activated\"; found, connected at 115,200 bit/s and pushed to by the virtual PC";

/// A picture sent from the Gallery by infrared.
const SENT: &str = "run: 05.50's factory die beside a PC with its infrared on: Menu, Gallery, Graphics, Clip-arts, its \
                    first picture, Options, Send, Via infrared: \"Sending file\", the GIF whole at the PC under its name \
                    and with its length, \"Sent\"; the phone's own Infrared stayed off";

/// Synchronised with a PC over USB.
const SYNCED: &str = "run: 05.50's factory die with a hardware version and its clock set, at its start screen, on a USB \
                      cable: the PC's message taken, contacts, calendar entries and notes both ways, new, changed and \
                      deleted; the phone says \"Contacts: OK\"";

/// A card and a calendar entry in the inbox.
const INBOX: &str = "run: 05.50's factory die, a vCard and a vCalendar pushed over infrared: \"Business card received\", \
                      Show, Save: \"Business card saved to phone memory\"; \"Calendar note received\", Show asks for the clock \
                      where it is not set, then shows the note, Save";

/// Bluetooth, and how it goes on.
const BLUETOOTH: &str = "run: 05.50's factory die, Menu, Settings, Connectivity, Bluetooth, Bluetooth, On, the phone's name \
                         asked for the first time (OK): \"Bluetooth switched on\"; found by the virtual PC's search, and \
                         pushed to by the channel its service records name";

/// What came over Bluetooth.
const PUSHED_BT: &str = "run: 05.50's factory die, a file of each kind pushed over Bluetooth, each once \"Receive data from? \
                         ngfxe PC\" was accepted. A picture (JPEG, GIF, PNG, BMP, WBMP), a tone (MIDI), a recording (AMR), \
                         music (MP3, AAC) and a 3GP clip: \"File received\", Show, \"Received files\", Save, a folder of the \
                         Gallery and a name: \"Saved to Images\" and the like; each opened or played. A vCard: \"Business card \
                         received\", Show, Save, then in Contacts; a vCalendar: \"Calendar note received\". A file that is \
                         too long: \"Not enough memory to receive file\", answered with 0xE0. A Java app is kept as a file \
                         it does not open (\"File format not supported\")";

/// What the phone sends over Bluetooth.
const SENT_BT: &str = "run: 05.50's factory die beside a PC with Bluetooth: Menu, Gallery, Graphics, Clip-arts, its first \
                       picture, Options, Send, Via Bluetooth, the PC picked from \"Devices found\": \"Sending file\", the GIF \
                       whole at the PC under its name, \"Sent\"; Names, a contact, Options, Send bus. card, Via Bluetooth: \
                       \"Business card sent\", the card whole at the PC as Nokia.vcf";

/// The folders' trees.
const TREE: &str = "run: 05.50's factory die, the FileManager's tree by 0x14 and the Gallery's volume by 0x68";

/// The limits measured with requests of growing size.
const LIMITS: &str = "run: 05.50's factory die, files made by id and by path over FBUS";

/// The runs that measured the settings' form: 05.50's factory die on the network's GPRS cell with the operator's
/// internet, the settings sent at step 600 M in each form.
const SETTINGS: &str = "run: ngfxe run on 05.50's factory die, --net gprs=1,internet=operator, --settings-in 600M:<form> \
                        (cp-netwpin and cp-mms: \"Connection settings received\", Options > Save: \"Settings saved and \
                        activated\"; ota: \"File received\"; oma-netwpin: \"Failed to save received connection \
                        settings\")";

/// The run that found the home page.
const HOME: &str = "run: ngfxe run on 05.50's factory die with the settings saved: Menu, Web (the ninth item), Home \
                    asks for the time, the time zone and the date, then creates the GPRS connection";

/// The Java platform the firmware's User-Agent names.
const JAVA: &str = "the User-Agent `Profile/MIDP-2.0 Configuration/CLDC-1.1`, read in 05.50's software [C:fw]";

/// The Java manager's check of a suite.
const SUITE_CHECK: &str = "the Java manager's check of a suite at 0x4E03D2, read in 05.50's software: a JAD over 5,000 \
                            bytes refused, a MIDlet-Jar-Size over 357,000, a MIDlet-Data-Size over 32,768 [C:fw]; JARs of \
                            up to 201,481 bytes written over the cable and listed in Applications > Collection [C:run]";

/// No bound on a file was met.
const NO_FILE_MAX: &str = "no bound met on 05.50: a file of 300,000 bytes taken by id and one of 600,006 by path, the free \
                            memory ending a file first";

// --- the transports -------------------------------------------------------------------------------------------------

static IR_ON: [UserStep; 1] = [UserStep {
    text: "Turn on infrared: Menu › Settings › Connectivity › Infrared",
    ev: Ev::c(INFRARED),
}];

static BT_ON: [UserStep; 1] = [UserStep {
    text: "Turn on Bluetooth: Menu › Settings › Connectivity › Bluetooth › Bluetooth: On",
    ev: Ev::c(BLUETOOTH),
}];

static TRANSPORTS: [TransportCaps; 3] = [
    TransportCaps {
        transport: Transport::Fbus,
        before: &[],
        ev: Ev::c(CABLE),
    },
    TransportCaps {
        transport: Transport::Irda,
        before: &IR_ON,
        ev: Ev::c(INFRARED),
    },
    TransportCaps {
        transport: Transport::Bluetooth,
        before: &BT_ON,
        ev: Ev::c(BLUETOOTH),
    },
];

static SENDS: [SendCaps; 2] = [
    SendCaps {
        transport: Transport::Irda,
        ev: Ev::c(SENT),
    },
    SendCaps {
        transport: Transport::Bluetooth,
        ev: Ev::c(SENT_BT),
    },
];

static SYNCS: [SyncCaps; 1] = [SyncCaps {
    transport: Transport::Usb,
    notes: true,
    version: Some("0660"),
    unversioned: false,
    names: None,
    quiet: false,
    ev: Ev::c(SYNCED),
}];

// --- the routes -----------------------------------------------------------------------------------------------------

static VCARD_AFTER: [UserStep; 1] = [UserStep {
    text: "The phone says \"Business card received\": Show, then Save",
    ev: Ev::c(INBOX),
}];

static VCAL_AFTER: [UserStep; 1] = [UserStep {
    text: "The phone says \"Calendar note received\": Show (it asks for the time and date first where they are not set), then Save",
    ev: Ev::c(INBOX),
}];

static FILE_AFTER: [UserStep; 1] = [UserStep {
    text: "The phone says \"File received\": Show, then Save, and choose a folder",
    ev: Ev::c(PUSHED_BT),
}];

/// The folders a kind's pictures, tones and recordings go into, in the phone's words.
const GRAPHICS: &str = "Gallery › Graphics";
const TONES: &str = "Gallery › Tones";
const RECORDINGS: &str = "Gallery › Recordings";
const MUSIC_FILES: &str = "Gallery › Music files";
const VIDEO_CLIPS: &str = "Gallery › Video clips";
/// The phone's list of what came over Bluetooth, until its person saves it into a folder.
const RECEIVED: &str = "Received files";
const APPS: &str = "Applications › Games or Applications › Collection";

const fn route(kind: ContentKind, transport: Transport, recipe: InstallRecipe, lands: &'static str, ev: Ev) -> Route {
    Route {
        kind,
        transport,
        recipe,
        lands,
        after: &[],
        ev,
    }
}

/// A picture or a tone over the cable, by path into a Gallery folder.
const fn cable(kind: ContentKind, folder: FsFolder, lands: &'static str, ev: Ev) -> Route {
    route(kind, Transport::Fbus, InstallRecipe::FsPathFile { folder }, lands, ev)
}

/// The same over infrared, by folder browsing.
const fn infrared(kind: ContentKind, folder: FsFolder, lands: &'static str, ev: Ev) -> Route {
    route(
        kind,
        Transport::Irda,
        InstallRecipe::ObexFolderFile { folder },
        lands,
        ev,
    )
}

/// A file over Bluetooth, into the phone's inbox.
const fn bluetooth(kind: ContentKind, mime: &'static str, lands: &'static str, after: &'static [UserStep]) -> Route {
    Route {
        after,
        ..route(
            kind,
            Transport::Bluetooth,
            InstallRecipe::ObexInbox { mime },
            lands,
            Ev::c(PUSHED_BT),
        )
    }
}

/// A picture, a tone, music or a clip over Bluetooth: the phone lists it as received, and its person saves it.
const fn received(kind: ContentKind, mime: &'static str) -> Route {
    bluetooth(kind, mime, RECEIVED, &FILE_AFTER)
}

/// 05.50's routes, the cable's first but for what only the phone's own reader takes whole.
static ROUTES_0550: [Route; 40] = [
    route(
        ContentKind::MidletSuite,
        Transport::Fbus,
        InstallRecipe::FsSuite {
            game: FsFolder::Games,
            other: FsFolder::Applications,
            jad_type: 0x0001_0005,
            jar_type: 0x0010_0001,
        },
        APPS,
        Ev::c(SUITE),
    ),
    cable(ContentKind::Jpeg, FsFolder::Graphics, GRAPHICS, Ev::c(PICTURES)),
    infrared(ContentKind::Jpeg, FsFolder::Graphics, GRAPHICS, Ev::c(FTP)),
    received(ContentKind::Jpeg, "image/jpeg"),
    cable(ContentKind::Gif, FsFolder::Graphics, GRAPHICS, Ev::c(PICTURES)),
    infrared(ContentKind::Gif, FsFolder::Graphics, GRAPHICS, Ev::c(FTP)),
    received(ContentKind::Gif, "image/gif"),
    cable(ContentKind::Png, FsFolder::Graphics, GRAPHICS, Ev::c(PICTURES)),
    infrared(ContentKind::Png, FsFolder::Graphics, GRAPHICS, Ev::c(FTP)),
    received(ContentKind::Png, "image/png"),
    cable(ContentKind::Bmp, FsFolder::Graphics, GRAPHICS, Ev::c(PICTURES)),
    infrared(ContentKind::Bmp, FsFolder::Graphics, GRAPHICS, Ev::c(FTP)),
    received(ContentKind::Bmp, "image/bmp"),
    cable(ContentKind::Wbmp, FsFolder::Graphics, GRAPHICS, Ev::c(PICTURES)),
    infrared(ContentKind::Wbmp, FsFolder::Graphics, GRAPHICS, Ev::c(FTP)),
    received(ContentKind::Wbmp, "image/vnd.wap.wbmp"),
    cable(ContentKind::Midi, FsFolder::Tones, TONES, Ev::c(TONE)),
    infrared(ContentKind::Midi, FsFolder::Tones, TONES, Ev::c(FTP)),
    received(ContentKind::Midi, "audio/midi"),
    cable(ContentKind::NokiaTone, FsFolder::Tones, TONES, Ev::d(NOKIA_TONE)),
    infrared(ContentKind::NokiaTone, FsFolder::Tones, TONES, Ev::d(NOKIA_TONE)),
    cable(ContentKind::Amr, FsFolder::Recordings, RECORDINGS, Ev::c(RECORDING)),
    infrared(ContentKind::Amr, FsFolder::Recordings, RECORDINGS, Ev::c(RECORDING_FTP)),
    received(ContentKind::Amr, "audio/amr"),
    cable(ContentKind::Mp3, FsFolder::Music, MUSIC_FILES, Ev::c(MUSIC)),
    infrared(ContentKind::Mp3, FsFolder::Music, MUSIC_FILES, Ev::d(MEDIA_FTP)),
    received(ContentKind::Mp3, "audio/mpeg"),
    cable(ContentKind::Aac, FsFolder::Music, MUSIC_FILES, Ev::c(MUSIC)),
    infrared(ContentKind::Aac, FsFolder::Music, MUSIC_FILES, Ev::d(MEDIA_FTP)),
    received(ContentKind::Aac, "audio/aac"),
    cable(ContentKind::ThreeGp, FsFolder::Videos, VIDEO_CLIPS, Ev::c(VIDEO)),
    infrared(ContentKind::ThreeGp, FsFolder::Videos, VIDEO_CLIPS, Ev::d(MEDIA_FTP)),
    received(ContentKind::ThreeGp, "video/3gpp"),
    route(
        ContentKind::File,
        Transport::Fbus,
        InstallRecipe::FsPathInto,
        "the Gallery folder chosen",
        Ev::c(ANY_FILE),
    ),
    // to this phone a Symbian app is a file as any other
    route(
        ContentKind::SymbianApp,
        Transport::Fbus,
        InstallRecipe::FsPathInto,
        "the Gallery folder chosen",
        Ev::c(ANY_FILE),
    ),
    Route {
        after: &VCARD_AFTER,
        ..route(
            ContentKind::VCard,
            Transport::Irda,
            InstallRecipe::ObexInbox { mime: "text/x-vcard" },
            "Contacts",
            Ev::c(INBOX),
        )
    },
    route(
        ContentKind::VCard,
        Transport::Fbus,
        InstallRecipe::PhonebookWrite,
        "Contacts (the name and the numbers)",
        Ev::c(PHONEBOOK),
    ),
    bluetooth(ContentKind::VCard, "text/x-vcard", "Contacts", &VCARD_AFTER),
    Route {
        after: &VCAL_AFTER,
        ..route(
            ContentKind::VCalendar,
            Transport::Irda,
            InstallRecipe::ObexInbox {
                mime: "text/x-vcalendar",
            },
            "Organiser › Calendar",
            Ev::c(INBOX),
        )
    },
    bluetooth(
        ContentKind::VCalendar,
        "text/x-vcalendar",
        "Organiser › Calendar",
        &VCAL_AFTER,
    ),
];

// --- the folders ----------------------------------------------------------------------------------------------------

/// A Java folder, by id in the FileManager: no other way reaches it.
const fn java(role: FsFolder, id: u32, name: &'static str) -> FolderCaps {
    FolderCaps {
        folder: role,
        aliases: &[],
        browse: None,
        id: Some(id),
        name,
        ev: Ev::c(TREE),
    }
}

/// A Gallery folder: `path` in the volume, its last name alone (`browse`) for folder browsing.
const fn gallery(role: FsFolder, path: &'static [&'static str; 2], browse: &'static [&'static str; 1]) -> FolderCaps {
    FolderCaps {
        folder: role,
        aliases: path,
        browse: Some(browse),
        id: None,
        name: path[1],
        ev: Ev::c(TREE),
    }
}

static FOLDERS_0550: [FolderCaps; 8] = [
    java(FsFolder::Games, 0x0001_0005, "games"),
    java(FsFolder::Applications, 0x0001_0004, "applications"),
    gallery(
        FsFolder::Graphics,
        &["predefgallery", "predefgraphics"],
        &["predefgraphics"],
    ),
    gallery(FsFolder::Photos, &["predefgallery", "predefphotos"], &["predefphotos"]),
    gallery(FsFolder::Tones, &["predefgallery", "predeftones"], &["predeftones"]),
    gallery(
        FsFolder::Recordings,
        &["predefgallery", "predefrecordings"],
        &["predefrecordings"],
    ),
    gallery(FsFolder::Music, &["predefgallery", "predefmusic"], &["predefmusic"]),
    gallery(FsFolder::Videos, &["predefgallery", "predefvideos"], &["predefvideos"]),
];

/// The forms 05.50 keeps and does not open.
static UNOPENED_0550: [Unopened; 4] = [
    Unopened {
        ext: "m4a",
        words: "doesn't play M4A files. It plays MP3 and AAC (.aac).",
        ev: Ev::c(UNOPENED),
    },
    Unopened {
        ext: "wav",
        words: "doesn't play WAV files.",
        ev: Ev::c(UNOPENED),
    },
    Unopened {
        ext: "mp4",
        words: "doesn't play MP4 videos. It plays 3GP.",
        ev: Ev::c(UNOPENED),
    },
    Unopened {
        ext: "nth",
        words: "has no themes.",
        ev: Ev::c(NO_THEMES),
    },
];

// --- the build ------------------------------------------------------------------------------------------------------

/// The note the operator's settings bring up, and the presses to save them, in the phone's words.
const NOTE: SettingsNote = SettingsNote {
    received: "Connection settings received",
    save: "Options, then Save",
};

/// 6230, MCU 05.50. The operator's settings as OMA client provisioning with the network PIN ("Connection settings
/// received", Options › Save: "Settings saved and activated"; the OTA settings format is shown as "File received" and
/// not taken, an unauthenticated document fails to save) \[C:run\], and the home page at Menu › Web › Home, which asks
/// for the clock first \[C:run\].
pub static RH12_0550: ContentCaps = ContentCaps {
    id: "rh12-v0550",
    title: "Nokia 6230 (RH-12), MCU 05.50",
    designator: "RH-12",
    sw: Fact::c(
        SwVersion::MajorMinor { major: 5, minor: 50 },
        "builds.yaml: the build 1c72832b24ed1261cffabe9c5ef426d2f3a6486a273ccd771296173c4f88ba08 (MCU 5.50)",
    ),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &SYNCS,
    sync_off: None,
    routes: &ROUTES_0550,
    folders: &FOLDERS_0550,
    limits: ContentLimits {
        file_max: Fact::Unknown(NO_FILE_MAX),
        name_max: Fact::c(99, LIMITS),
        name_forbidden: Fact::c("\"*/:<>?\\|", LIMITS),
        jar_max: Fact::c(357_000, SUITE_CHECK),
        jad_max: Fact::c(5_000, SUITE_CHECK),
        data_size_max: Fact::c(32_768, SUITE_CHECK),
        fbus_write_max: Fact::c(30_000, LIMITS),
    },
    java: JavaPlatform {
        profile: Fact::c("MIDP-2.0", JAVA),
        configuration: Fact::c("CLDC-1.1", JAVA),
    },
    settings_ota: Fact::c(SettingsOta::ClientProvisioning, SETTINGS),
    settings_note: Fact::c(NOTE, SETTINGS),
    browser_home: Fact::c("Web › Home", HOME),
    unopened: &UNOPENED_0550,
    mp3_first_frame: Fact::c(true, MP3_FRAMES),
};
