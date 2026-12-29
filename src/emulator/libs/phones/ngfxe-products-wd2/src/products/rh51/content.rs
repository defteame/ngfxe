// SPDX-License-Identifier: MPL-2.0

//! What RH-51's build takes as content (`ngfxe_desc::content`): the form of the operator's settings and its browser's
//! way to the operator's home page, as its runs measured them, and the files and programs it takes over the USB cable
//! (`crate::content::drives`) and into its Inbox over Bluetooth (`crate::content::inbox`), the link it sends files by,
//! and how its contacts, calendar and notes are kept the same as a PC's. Its files are not read from its flash.

use ngfxe_desc::content::{
    ContentCaps, ContentLimits, JavaPlatform, Route, SendCaps, SettingsNote, SettingsOta, SyncCaps, SyncNames,
    Transport, TransportCaps, UserStep,
};
use ngfxe_desc::{Ev, Fact, SwVersion};

use crate::content::{drives, inbox};

/// The runs that measured the settings' form: the build's factory die on the network's GPRS cell, the internet through
/// the host, at its first start.
const SETTINGS: &str = "run: V 4.0421.4's factory die, --net gprs=1,internet=host,relay=on: sent as authenticated \
                        client provisioning after the first registration, all of them come as one \"Configuration \
                        message\" with the access point, the browser's settings and the multimedia access point \
                        (Options, Save, \"Set as default settings?\": Yes, \"Saved\"); the browser then asks the \
                        operator's HTTP proxy. The OTA settings format is taken too, but it names a WAP gateway and no \
                        HTTP proxy, and the browser then opens each site itself. The phone makes three access points \
                        of the document and lists them by name (Settings, Connection, Access points): one of NAPDEF's \
                        name, the browser's of the logical proxy's, the multimedia one of its application's";

/// The note the settings bring up on the idle screen, that of any message, and the way to *Save* from it.
const NOTE: SettingsNote = SettingsNote {
    received: "1 new message",
    save: "Show, Options, then Save",
};

/// The run that found the home page.
const HOME: &str = "run: V 4.0421.4's factory die with the settings saved: Menu, Web lists the bookmarks, the first of \
                    them the operator's home page; 0 held at the idle screen opens it too";

/// The Java platform the browser's User-Agent names.
const JAVA: &str = "run: V 4.0421.4's factory die, its browser's requests at the operator's gateway: the User-Agent \
                    `Nokia7610/2.0 (4.0421.4) SymbianOS/7.0s Series60/2.1 Profile/MIDP-2.0 Configuration/CLDC-1.0`";

/// The cable, and what went over it.
const CABLE: &str = "run: V 4.0421.4's factory die at its idle screen, a USB cable put into its Pop-Port: the phone \
                     offers itself to the PC with nothing pressed, and PC Suite's service answers";

/// The programs that went over it.
const APPS: &str = "run: V 4.0421.4's factory die, a .jar and a .sis put into C:\\Nokia over the USB cable and opened \
                    there: the phone's installer comes up by itself, asks, and installs both; the phone then deletes \
                    the file; after a No it stays";

/// The files that went over it.
const FILES: &str = "run: V 4.0421.4's factory die, a file of 40,000 bytes written over the USB cable, listed, read back \
                     equal and deleted; the folders are the ones the phone makes at its first start";

/// Bluetooth, and how it goes on.
const BLUETOOTH: &str = "run: V 4.0421.4's factory die, Menu, Connect., Bluetooth: the first time it asks for the phone's name \
                         (OK), then Bluetooth: On, with the phone shown to all; found by the virtual PC's search, and \
                         pushed to by the channel its service records name";

/// What came into the Inbox over Bluetooth.
const PUSHED: &str = "run: V 4.0421.4's factory die, a file of each kind pushed over Bluetooth, each once \"Receive message \
                      via Bluetooth from ngfxe PC?\" was answered with Yes: each came as \"1 new message\" into \
                      Messaging, Inbox. A JPEG, a GIF, a PNG, a BMP and a WBMP opened as pictures (Options, Save: \"File \
                      saved to Gallery\"; the BMP's Save wasn't pressed), a MIDI tone and an AMR recording in the music \
                      player (Options, Save, then a folder of the Gallery); a card's Options saved it to Contacts, an \
                      entry's to the Calendar";

/// How a Symbian app is opened, counted.
const SYMBIAN: &str = "run: V 4.0421.4's factory die, a Symbian app pushed into the empty Inbox and opened by Show half a \
                       second to two seconds after it came: four of four at the installer's question, as a Java app";

/// What no run has met.
const NO_BOUND: &str = "not measured: no bound was met over the USB cable, a program of 145 KB the largest file sent";

static BT_ON: [UserStep; 1] = [UserStep {
    text: "Turn on Bluetooth: Menu › Connect. › Bluetooth › Bluetooth: On",
    ev: Ev::c(BLUETOOTH),
}];

static SYMBIAN_AFTER: [UserStep; 1] = [UserStep {
    text: "At \"1 new message\", press Show, then answer its questions",
    ev: Ev::c(SYMBIAN),
}];

static TRANSPORTS: [TransportCaps; 2] = [
    TransportCaps {
        transport: Transport::Usb,
        // nothing: the PC puts the cable in, and the phone needs no menu for it
        before: &[],
        ev: Ev::c(CABLE),
    },
    TransportCaps {
        transport: Transport::Bluetooth,
        before: &BT_ON,
        ev: Ev::c(BLUETOOTH),
    },
];

/// Each kind over the cable, then each over Bluetooth: business cards and calendar entries go that way alone.
static ROUTES: [Route; 25] = {
    let (usb, bt) = (
        drives(Transport::Usb, (Ev::c(APPS), Ev::c(FILES))),
        inbox(Transport::Bluetooth, Ev::c(PUSHED), &SYMBIAN_AFTER),
    );
    let mut all = [usb[0]; 25];
    let mut k = 0;
    while k < all.len() {
        all[k] = if k < usb.len() { usb[k] } else { bt[k - usb.len()] };
        k += 1;
    }
    all
};

/// The run in which it sent a file to a PC that was there for it.
const SENDS: &[SendCaps] = &[SendCaps {
    transport: Transport::Bluetooth,
    ev: Ev::c(
        "run: V 4.0421.4's factory die beside a PC with its Bluetooth on: a contact (Contacts, Options, Send, Via \
         Bluetooth, the PC picked from \"Devices found\") arrived whole, and the phone said \"Data sent\"",
    ),
}];

/// Its own profile for a PC: the first message is refused under another PC's name, and a store of another name isn't
/// found.
const PC_SUITE: SyncNames = SyncNames {
    pc: "PC Suite",
    stores: ["Contacts", "Calendar", "Notes"],
    ev: Ev::c(
        "survey:firmware: 4.0421.4's ready Sync profiles, NSmlDSProfileRes.r01 (0x51C28E80), .r16 (0x51CA6180) and \
         .r93 (0x51D2C520), each have one for the server \"PC Suite\" with the stores Contacts, Calendar, Notes and \
         Multimedia Messages; nsmldsalert.dll (0x50E70484) looks for the profile of the PC's name, nsmldsagent.dll \
         (0x50E835A8) in it for the store's [C:fw]; run: its factory die refused the first message under another \
         PC's name, and said \"Database not found\" to the stores' names in small letters",
    ),
};

static SYNCS: [SyncCaps; 2] = [
    SyncCaps {
        transport: Transport::Usb,
        notes: true,
        // its cable has no function that says one, and it synchronises without
        version: None,
        unversioned: false,
        names: Some(PC_SUITE),
        quiet: true,
        ev: Ev::c(
            "run: V 4.0421.4's factory die at its idle screen, a USB cable in its Pop-Port and nothing pressed: \
             contacts, meetings, to-dos and notes from the PC, new, changed and deleted, and the phone's own to an \
             empty PC",
        ),
    },
    SyncCaps {
        transport: Transport::Bluetooth,
        notes: true,
        version: None,
        unversioned: false,
        names: Some(PC_SUITE),
        quiet: true,
        ev: Ev::c(
            "run: V 4.0421.4's factory die at its idle screen with its Bluetooth on, the PC's code entered the first \
             time and \"Accept connection request from ngfxe PC?\" answered with Yes each time: contacts, a meeting, \
             a to-do and a note from the PC, new, changed and deleted, and the phone's own to an empty PC",
        ),
    },
];

/// 7610, V 4.0421.4. The operator's settings as authenticated client provisioning, one message for the internet and the
/// picture messages, saved from the Inbox \[C:run\]; the home page is the browser's first bookmark \[C:run\]. Files and
/// programs over the USB cable, and into the Inbox over Bluetooth, and its entries the same as a PC's over either
/// \[C:run\].
pub static RH51_4_0421_4: ContentCaps = ContentCaps {
    id: "rh51-v4.0421.4",
    title: "Nokia 7610 (RH-51), V 4.0421.4",
    designator: "RH-51",
    sw: Fact::c(
        SwVersion::Dotted {
            major: 4,
            build: 421,
            patch: 4,
            china: false,
        },
        "builds.yaml: the build 77f655a15db6f4f3c3c36e56ac370f25a35790d56c1e2e02c77a3260d14e17b1 (V 4.0421.4)",
    ),
    transports: &TRANSPORTS,
    sends: SENDS,
    syncs: &SYNCS,
    sync_off: None,
    routes: &ROUTES,
    folders: &[],
    limits: ContentLimits {
        file_max: Fact::Unknown(NO_BOUND),
        name_max: Fact::Unknown(NO_BOUND),
        name_forbidden: Fact::Unknown("not measured: no name with one of them was sent"),
        jar_max: Fact::Unknown(NO_BOUND),
        jad_max: Fact::Unknown("not measured: the JAR goes without its JAD"),
        data_size_max: Fact::Unknown(NO_BOUND),
        fbus_write_max: Fact::Unknown("not measured: nothing is written over FBUS"),
    },
    java: JavaPlatform {
        profile: Fact::c("MIDP-2.0", JAVA),
        configuration: Fact::c("CLDC-1.0", JAVA),
    },
    settings_ota: Fact::c(SettingsOta::ClientProvisioningByName, SETTINGS),
    settings_note: Fact::c(NOTE, SETTINGS),
    browser_home: Fact::c("Web › the first bookmark", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("not measured: no MP3 was played on it"),
};
