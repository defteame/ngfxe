// SPDX-License-Identifier: MPL-2.0

//! What the family's products' content caps share (`ngfxe_desc::content`): the evidence of what was run on all six
//! builds, the steps a person takes for a vCard or a vCalendar, the file types a PC writes, the routes every build
//! takes alike (`shared_routes!`), the predefined folders' aliases and the limits' evidence (`survey:content`).
//!
//! The shared routes go over the Pop-Port cable (the Phonet file system, resource `0x6D`) and over infrared (IrOBEX:
//! PC Suite's folder-browsing service and the inbox); a product without infrared (the 3220's 06.22) lists its own
//! routes, all over the cable. Routes of one kind are listed in the order a frontend offers them: the cable first where
//! it files the content as the phone does (Java suites, pictures, tones), the phone's own reader first where only the
//! phone parses the content (vCard, vCalendar).

use ngfxe_desc::content::{ContentKind, FolderCaps, FsFolder, InstallRecipe, Route, SendCaps, Transport, UserStep};
use ngfxe_desc::{Abilities, CableLists, Ev, Fact, NetProgram, StoreArea, SwVersion};

/// Where a phone of the family has no streaming player: read in every build the flash image factory makes.
pub(crate) const NO_STREAM: &str = "survey:firmware: none of RTSP's requests in its builds' MCU images (DESCRIBE, \
                                    TEARDOWN), which the images of RH-12, RH-51 and NHL-10 have; a URL's scheme rtsp \
                                    at most [C:fw]";

/// A model that gives a computer all its lists over the cable, on the runs of its builds.
pub(crate) const ALL_LISTS: Fact<CableLists> = Fact::c(
    CableLists::ALL,
    "ngfxe:tests/tests/personal_data.rs (on the model's builds: contacts, texts, calendar entries and calls made on the \
     phone, read back over its cable) [C:run]",
);

/// A model that gives a computer its own contacts alone, on the runs of its build.
pub(crate) const CONTACTS_ALONE: Fact<CableLists> = Fact::c(
    CableLists::CONTACTS,
    "ngfxe:tests/tests/virtual_pc.rs (asked_of_its_own: neither messages nor calendar, asked at the start and later), \
     ngfxe:tests/tests/personal_data.rs (own_trial: a call it has is counted and refused) [C:run]",
);

/// A model a computer may ask for its contacts.
pub(crate) const CONTACTS_ASKED: Fact<Option<StoreArea>> = Fact::c(
    None,
    "survey:firmware: its builds' answer to a computer has room for the letters it copies of a contact's name [C:fw]; \
     ngfxe:tests/tests/personal_data.rs [C:run]",
);

/// A model that can do all of it: multimedia messages and files, as run on its builds, Java apps and a browser for HTML.
/// `java` is where its builds name their Java platform, `html` where its browser is named (a browser for HTML is a
/// browser), `slots` on how many timeslots its downloads go, `mail` its e-mail program, `sync` its Sync program.
pub(crate) const fn all_abilities(
    java: &'static str,
    html: &'static str,
    slots: u8,
    mail: Fact<NetProgram>,
    sync: Fact<NetProgram>,
) -> Abilities {
    Abilities {
        multimedia: Fact::c(
            true,
            "ngfxe:tests/scenarios/scenarios.toml (mms-in and mms-out on the model's builds: a message from the network \
             fetched and shown, one from the phone sent) [C:run]",
        ),
        java: Fact::c(true, java),
        browser: Fact::c(true, html),
        html: Fact::c(true, html),
        pages_end_browser: Fact::Unknown("nobody has looked for such a page; no page of its runs ended it"),
        pages_slow: Fact::Unknown("not measured"),
        cache_menu: Fact::Unknown("not measured"),
        long_start_s: Fact::Unknown("no start of a minute was seen"),
        files: Fact::c(
            true,
            "ngfxe:tests/tests/phone_files.rs (on the model's builds: the files read from the flash are those the phone \
             gives over its cable, byte for byte) [C:run]",
        ),
        lists: ALL_LISTS,
        contacts_in: CONTACTS_ASKED,
        card_menu: Fact::Unknown("no slot for a memory card"),
        card_apps_numbered: Fact::Unknown("no slot for a memory card"),
        broadcast_menu: Fact::c(
            "Messages › Info messages",
            "survey:runs: the seven models' factory dies: Menu, Messages, Info messages has Info service (off at \
             first), Topics and Language [C:run]",
        ),
        broadcast_topic_first: Fact::c(
            false,
            "survey:runs: the seven models' factory dies show one sent before its topic was on too [C:run]",
        ),
        mail,
        stream: Fact::c(NetProgram::No, NO_STREAM),
        special_texts: Fact::c(
            &["card", "entry", "tone", "logo", "picture", "bookmark"],
            "survey:runs: each sent to all seven, announced and opened, the operator's logo then on the idle screen \
             in place of the name; a group's logo they refuse (RP cause 111) [C:run]",
        ),
        port_wait_s: Fact::c(
            0,
            "survey:runs: the notice of a multimedia message and a business card, each sent while the phone was off, \
             are kept after the power key on the factory dies of the 6610i, 3100, 3220 and 5140 [C:run]",
        ),
        first_settings_s: Fact::Unknown("no first start of a new one was seen to need longer than its later starts"),
        download_slots: Fact::c(
            slots,
            "survey:runs: the seven models' factory dies in coding scheme CS-4 on one to four timeslots: on three a Java \
             app of 30 KB comes in about half the time it takes on one, and a page of a few hundred octets with its \
             pictures no later; four gain nothing clear over three [C:run]",
        ),
        sync,
        flash_texts: Fact::c(
            true,
            "survey:runs: a text of class 0 stands on the screen with its words as it comes, with no key pressed; \
             Read opens it [C:run]",
        ),
        upload_menu: Fact::Unknown("no program that uploads pictures"),
    }
}

/// A model whose software has no packet data.
pub(crate) const NO_PACKET_DATA: &str = "its software has no packet data";

// --- evidence --------------------------------------------------------------------------------------------------------

/// The file-system server on the six dies: the PC's writes, and a suite written over the cable (its folder, JAD and
/// JAR) listed at once by the Java application manager.
pub(crate) const FS_SIX: &str = "survey:content (the PN_FILE dispatch of \
                                 the six dies; a MIDlet suite written over FBUS listed in Games and run on all six)";

/// A Nokia tone: the file type the file-transfer service gives `.nrt`; its playing is not measured.
pub(crate) const NOKIA_TONE_EV: &str = "survey:content (the file-transfer service \
                                        types .nrt 0x00040006 on 04.08 and 03.10; the tone's playing is not measured)";

/// Folder browsing: a suite and pictures and a tone pushed over infrared on all six builds, the suite run.
pub(crate) const FTP_SIX: &str = "survey:content (OBEX folder browsing: a MIDlet \
                                  suite, five pictures and a tone pushed on all six builds, the suite listed in Games \
                                  and run)";

/// A vCard to the inbox, on all six builds.
pub(crate) const INBOX_VCARD: &str = "survey:content (a vCard pushed: Business card \
                                      received, shown and saved on all six builds)";

pub(crate) const INBOX_VCAL: &str = "survey:content (a vCalendar pushed to 04.08 and \
                                     03.10: Calendar note received, shown after the phone asks for its clock)";

/// The vCalendar on the builds it was not pushed to: derived from 04.08 and 03.10.
pub(crate) const INBOX_VCAL_D: &str = "survey:content (not run on 06.34, 04.10, \
                                       04.20 and 04.40: the inbox that takes a vCard on all six builds took a \
                                       vCalendar on 04.08 and 03.10: Calendar note received)";

/// gnokii's phonebook write, on all six builds.
pub(crate) const PHONEBOOK: &str = "survey:content (gnokii's phonebook write taken and \
                                    read back on all six builds)";

// --- what the person does ------------------------------------------------------------------------------------------

pub(crate) static VCARD_AFTER: [UserStep; 1] = [UserStep {
    text: "The phone says \"Business card received\": Show, then Save",
    ev: Ev::c(INBOX_VCARD),
}];

pub(crate) const VCAL_STEP: &str = "The phone says \"Calendar note received\": Show (it asks for its time and date \
                                    when its clock is not set), then save the note from Options";

pub(crate) static VCAL_AFTER: [UserStep; 1] = [UserStep {
    text: VCAL_STEP,
    ev: Ev::c(INBOX_VCAL),
}];

pub(crate) static VCAL_AFTER_D: [UserStep; 1] = [UserStep {
    text: VCAL_STEP,
    ev: Ev::d(INBOX_VCAL_D),
}];

// --- the routes -----------------------------------------------------------------------------------------------------

/// The file types a PC gives the files it writes over the cable, the same on all six builds: the factory content's
/// types where it has the kind (JAD, JAR, JPEG, GIF, MIDI, read in the dies' file systems), else the file-transfer
/// service's own (PNG, BMP, WBMP, Nokia tones).
pub(crate) const JAD_TYPE: u32 = 0x0001_0005;

pub(crate) const JAR_TYPE: u32 = 0x0010_0001;

pub(crate) const JPEG_TYPE: u32 = 0x0002_0001;

pub(crate) const GIF_TYPE: u32 = 0x0002_0005;

pub(crate) const PNG_TYPE: u32 = 0x0002_0006;

pub(crate) const BMP_TYPE: u32 = 0x0002_0007;

pub(crate) const WBMP_TYPE: u32 = 0x0002_0009;

pub(crate) const MIDI_TYPE: u32 = 0x0004_0002;

pub(crate) const NOKIA_TONE_TYPE: u32 = 0x0004_0006;

/// A route over the cable of one file type into a Gallery folder.
pub(crate) const fn fs_file(kind: ContentKind, folder: FsFolder, fs_type: u32, lands: &'static str, ev: Ev) -> Route {
    Route {
        kind,
        transport: Transport::Fbus,
        recipe: InstallRecipe::FsFile { folder, fs_type },
        lands,
        after: &[],
        ev,
    }
}

/// A route over the cable of one file by path into a Gallery folder of Series 40's second edition, whose volume types a
/// file by its name.
pub(crate) const fn path_file(kind: ContentKind, folder: FsFolder, lands: &'static str, ev: Ev) -> Route {
    Route {
        kind,
        transport: Transport::Fbus,
        recipe: InstallRecipe::FsPathFile { folder },
        lands,
        after: &[],
        ev,
    }
}

/// A route over infrared folder browsing of one file into a Gallery folder.
pub(crate) const fn ftp_file(kind: ContentKind, folder: FsFolder, lands: &'static str) -> Route {
    Route {
        kind,
        transport: Transport::Irda,
        recipe: InstallRecipe::ObexFolderFile { folder },
        lands,
        after: &[],
        ev: Ev::c(FTP_SIX),
    }
}

/// Routes every build shares, with recipes that do not depend on the build: a suite over the cable and over folder
/// browsing, the vCard inbox push and the phonebook write.
pub(crate) const SUITE_FS: Route = Route {
    kind: ContentKind::MidletSuite,
    transport: Transport::Fbus,
    recipe: InstallRecipe::FsSuite {
        game: FsFolder::Games,
        other: FsFolder::Applications,
        jad_type: JAD_TYPE,
        jar_type: JAR_TYPE,
    },
    lands: "Games or Applications",
    after: &[],
    ev: Ev::c(FS_SIX),
};

pub(crate) const SUITE_FTP: Route = Route {
    kind: ContentKind::MidletSuite,
    transport: Transport::Irda,
    recipe: InstallRecipe::ObexFolderSuite {
        game: FsFolder::Games,
        other: FsFolder::Applications,
    },
    lands: "Games or Applications",
    after: &[],
    ev: Ev::c(FTP_SIX),
};

pub(crate) const VCARD_INBOX: Route = Route {
    kind: ContentKind::VCard,
    transport: Transport::Irda,
    recipe: InstallRecipe::ObexInbox { mime: "text/x-vcard" },
    lands: "Contacts",
    after: &VCARD_AFTER,
    ev: Ev::c(INBOX_VCARD),
};

pub(crate) const VCARD_PHONEBOOK: Route = Route {
    kind: ContentKind::VCard,
    transport: Transport::Fbus,
    recipe: InstallRecipe::PhonebookWrite,
    lands: "Contacts (the name and the numbers)",
    after: &[],
    ev: Ev::c(PHONEBOOK),
};

/// The routes every build takes the same way: the suites, pictures and tones over the cable and over folder browsing
/// (`$media`: the cable routes' evidence), then the vCard inbox push, the phonebook write and the vCalendar route
/// (`$vcal`).
macro_rules! shared_routes {
    ($media:expr, $vcal:expr) => {
        [
            SUITE_FS,
            SUITE_FTP,
            fs_file(
                ContentKind::Jpeg,
                FsFolder::Graphics,
                JPEG_TYPE,
                "Gallery › Graphics",
                $media,
            ),
            ftp_file(ContentKind::Jpeg, FsFolder::Graphics, "Gallery › Graphics"),
            fs_file(
                ContentKind::Gif,
                FsFolder::Graphics,
                GIF_TYPE,
                "Gallery › Graphics",
                $media,
            ),
            ftp_file(ContentKind::Gif, FsFolder::Graphics, "Gallery › Graphics"),
            fs_file(
                ContentKind::Png,
                FsFolder::Graphics,
                PNG_TYPE,
                "Gallery › Graphics",
                $media,
            ),
            ftp_file(ContentKind::Png, FsFolder::Graphics, "Gallery › Graphics"),
            fs_file(
                ContentKind::Bmp,
                FsFolder::Graphics,
                BMP_TYPE,
                "Gallery › Graphics",
                $media,
            ),
            ftp_file(ContentKind::Bmp, FsFolder::Graphics, "Gallery › Graphics"),
            fs_file(
                ContentKind::Wbmp,
                FsFolder::Graphics,
                WBMP_TYPE,
                "Gallery › Graphics",
                $media,
            ),
            ftp_file(ContentKind::Wbmp, FsFolder::Graphics, "Gallery › Graphics"),
            fs_file(ContentKind::Midi, FsFolder::Tones, MIDI_TYPE, "Gallery › Tones", $media),
            ftp_file(ContentKind::Midi, FsFolder::Tones, "Gallery › Tones"),
            fs_file(
                ContentKind::NokiaTone,
                FsFolder::Tones,
                NOKIA_TONE_TYPE,
                "Gallery › Tones",
                Ev::d(NOKIA_TONE_EV),
            ),
            Route {
                kind: ContentKind::NokiaTone,
                transport: Transport::Irda,
                recipe: InstallRecipe::ObexFolderFile {
                    folder: FsFolder::Tones,
                },
                lands: "Gallery › Tones",
                after: &[],
                ev: Ev::d(NOKIA_TONE_EV),
            },
            VCARD_INBOX,
            VCARD_PHONEBOOK,
            $vcal,
        ]
    };
}
pub(crate) use shared_routes;

/// A product's routes: the shared ones (`shared_routes!`), then one more.
pub(crate) const fn with_route(shared: [Route; 19], extra: Route) -> [Route; 20] {
    let mut all = [extra; 20];
    let mut i = 0;
    while i < shared.len() {
        all[i] = shared[i];
        i += 1;
    }
    all
}

/// A vCalendar to the inbox, where it was pushed (04.08, 03.10).
pub(crate) const VCAL_INBOX: Route = Route {
    kind: ContentKind::VCalendar,
    transport: Transport::Irda,
    recipe: InstallRecipe::ObexInbox {
        mime: "text/x-vcalendar",
    },
    lands: "Organiser › Calendar",
    after: &VCAL_AFTER,
    ev: Ev::c(INBOX_VCAL),
};

/// The same where it was not pushed: derived.
pub(crate) const VCAL_INBOX_D: Route = Route {
    after: &VCAL_AFTER_D,
    ev: Ev::d(INBOX_VCAL_D),
    ..VCAL_INBOX
};

// --- the folders ----------------------------------------------------------------------------------------------------

pub(crate) const fn folder(
    role: FsFolder,
    aliases: &'static [&'static str],
    id: u32,
    name: &'static str,
    ev: &'static str,
) -> FolderCaps {
    FolderCaps {
        folder: role,
        aliases,
        browse: None,
        id: Some(id),
        name,
        ev: Ev::c(ev),
    }
}

/// A Gallery folder by path: no id, its aliases and its name in the volume.
pub(crate) const fn path_folder(
    role: FsFolder,
    aliases: &'static [&'static str],
    name: &'static str,
    ev: &'static str,
) -> FolderCaps {
    FolderCaps {
        folder: role,
        aliases,
        browse: None,
        id: None,
        name,
        ev: Ev::c(ev),
    }
}

pub(crate) const GAMES: &[&str] = &["predefjava", "predefgames"];

pub(crate) const APPS: &[&str] = &["predefjava", "predefapplications"];

pub(crate) const GRAPHICS: &[&str] = &["predefgallery", "predefgraphics"];

pub(crate) const PHOTOS: &[&str] = &["predefgallery", "predefphotos"];

pub(crate) const TONES: &[&str] = &["predefgallery", "predeftones"];

// --- the limits -----------------------------------------------------------------------------------------------------

pub(crate) const NAME_MAX: &str = "survey:content (99 characters taken, 100 refused \
                                   0x0A on 03.10; the name check's bound 0x63 read on all six)";

pub(crate) const NAME_CHARS: &str = "survey:content (the name check's characters, \
                                     read on all six; `:` and `/` refused 0x19 on 04.08 and 03.10)";

pub(crate) const JAD_MAX: &str = "survey:content (the Java application manager's JAD \
                                  bound 5,000 read on all six)";

pub(crate) const WRITE_MAX: &str = "survey:content (one 0x0C write of 30,000 bytes \
                                    taken on 04.08 and 03.10; no larger one tried)";

pub(crate) const WRITE_MAX_D: &str = "survey:content (not run on 06.34, 04.10, \
                                      04.20 and 04.40: the same file-system server and write message as 04.08 and \
                                      03.10, which each took one 0x0C write of 30,000 bytes)";

// --- the builds -----------------------------------------------------------------------------------------------------

/// The files a person sends from the phone by infrared, seen to arrive whole at a PC that was there for them (`src`).
pub(crate) const fn sent_by_infrared(src: &'static str) -> [SendCaps; 1] {
    [SendCaps {
        transport: Transport::Irda,
        ev: Ev::c(src),
    }]
}

pub(crate) const fn sw(major: u16, minor: u16, src: &'static str) -> Fact<SwVersion> {
    Fact::c(SwVersion::MajorMinor { major, minor }, src)
}
