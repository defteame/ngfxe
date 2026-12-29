// SPDX-License-Identifier: MPL-2.0

//! What RM-12's build takes as content (`ngfxe_desc::content`): the form of the operator's settings, the files and
//! programs it takes over the USB cable (`crate::content::drives`) and into its Inbox over Bluetooth
//! (`crate::content::inbox`), the link it sends files by, and how its contacts and calendar are kept the same as a PC's,
//! as its runs measured them.

use ngfxe_desc::content::{
    ContentCaps, ContentLimits, JavaPlatform, Route, SendCaps, SettingsNote, SettingsOta, SyncCaps, SyncNames,
    Transport, TransportCaps, UserStep,
};
use ngfxe_desc::{Ev, Fact, SwVersion};

use crate::content::{MyFiles, Opened, drives, inbox};

/// The run that measured the settings' form.
const SETTINGS: &str = "run: a 7710 of 04.10.0, --net gprs=1,internet=operator: sent as authenticated client \
                        provisioning, all of them come as one message (Open, Save, a short \"Saving\"); the browser \
                        then asks the operator's HTTP proxy, with no question for a user name. The OTA settings format \
                        is taken too, but the phone then has the port of a WAP gateway for its proxy and opens no page \
                        (\"General: System error\"). The phone makes an access point of each part of the document and \
                        lists them by name where a person connects (\"Connect to Internet?\"): without names of their \
                        own they are all called ngfxe, and only the logical proxy's reaches the proxy. NAPDEF's, with no \
                        proxy, comes first; with no INTERNET on NAPDEF the phone lists the proxy's alone";

/// The note the settings bring up on the display, and the way to *Save* from it.
const NOTE: SettingsNote = SettingsNote {
    received: "Service provider, Config. msg.",
    save: "Open, then Save",
};

/// The run that opened the operator's home page.
const HOME: &str = "run: a 7710 of 04.10.0, --net gprs=1,internet=operator, its settings saved: Web starts with a page \
                    of the phone's own; the page the settings bring stands among its bookmarks as \"Bookmark\", which \
                    asks \"Connect to Internet?\" and then shows the operator's page";

/// The cable, and what went over it.
const CABLE: &str = "run: a 7710 of 04.10.0 at its desk, a USB cable put into its Pop-Port: the phone offers itself to the \
                     PC with nothing pressed, and PC Suite's service answers";

/// The programs that went over it.
const APPS: &str = "run: a 7710 of 04.10.0, a .jar and a .sis put into C:\\Mydocs\\Downloaded over the USB cable and opened \
                    there: the phone's installer comes up by itself, asks, and installs both; the file stays, its \
                    delete refused until \"File installation complete\" was there, and done then. A delete 0.5 s after \
                    the opening came before the installer had the file, which ended without a word; from 2.9 s on it was \
                    refused";

/// The files that went over it.
const FILES: &str = "run: a 7710 of 04.10.0, a JPEG, a GIF, a PNG, a BMP and a WBMP written into C:\\Mydocs\\Images over the \
                     USB cable, a tone, an AMR recording, an MP3 and an AAC file into Sound clips and a 3GP clip into \
                     Video clips, each folder made with its first file; a file of 40,000 bytes read back equal and \
                     deleted; the phone calls C:\\Mydocs My files. With a memory card in, which is D: there: a JPEG, a \
                     tone and a 3GP clip each written into a folder made for it and a text to the card's top, the JPEG \
                     opened from there in the phone's File manager; folders made on both drives and deleted, one that \
                     was not empty with all in it";

/// Bluetooth, and how it goes on.
const BLUETOOTH: &str = "run: a 7710 of 04.10.0: Desk, Control panel, Bluetooth: Switch Bluetooth on, OK, with the phone \
                         visible to all; found by the virtual PC's search, and pushed to by the channel its service \
                         records name";

/// What came into the Inbox over Bluetooth.
const PUSHED: &str = "run: a 7710 of 04.10.0, a file of each kind pushed over Bluetooth, each once \"Receive Bluetooth \
                      message from this device?\" had its Receive: each came into Messaging, Inbox, and \
                      \"Incoming/outgoing\" named it (Open, Delete, Close). Open shows the message, whose Open installed \
                      a .jar and a .sis and showed a card and an entry, each with its Save";

/// What the installer asks.
const INSTALLER: &str = "run: a 7710 of 04.10.0, a .jar and a .sis: Confirm installation (Next), and for one of no \
                         signature Certificate verification (Next); then \"File installation complete\" (OK), the \
                         program among all of the Desk's";

/// What no run has met.
const NO_BOUND: &str = "not measured: no bound was met, a file of 40,000 bytes the largest sent";

static BT_ON: [UserStep; 1] = [UserStep {
    text: "Turn on Bluetooth: Desk › Control panel › Bluetooth › Switch Bluetooth on, then OK",
    ev: Ev::c(BLUETOOTH),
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

/// The folders of *My files*.
const MY_FILES: MyFiles = MyFiles {
    images: "Mydocs\\Images",
    sounds: "Mydocs\\Sound clips",
    videos: "Mydocs\\Video clips",
    downloaded: "Mydocs\\Downloaded",
    ev: Ev::c(FILES),
};

static ASKS: [UserStep; 1] = [UserStep {
    text: "Answer the phone's questions until \"File installation complete\"",
    ev: Ev::c(INSTALLER),
}];

/// How what came into the Inbox is opened.
const OPENED: Opened = Opened {
    app: &[UserStep {
        text: "At \"Incoming/outgoing\", press Open, then Open again, and answer its questions",
        ev: Ev::c(PUSHED),
    }],
    card: &[UserStep {
        text: "At \"Incoming/outgoing\", press Open, then Open again, then Save",
        ev: Ev::c(PUSHED),
    }],
    entry: &[UserStep {
        text: "At \"Incoming/outgoing\", press Open, then Open again, then Save",
        ev: Ev::c(PUSHED),
    }],
    file: &[UserStep {
        text: "At \"Incoming/outgoing\", press Open, then Open again or Save",
        ev: Ev::c(PUSHED),
    }],
};

/// Each kind over the cable, then each over Bluetooth.
static ROUTES: [Route; 24] = {
    let usb = drives(Transport::Usb, &MY_FILES, (Ev::c(APPS), &ASKS));
    let bt = inbox(Transport::Bluetooth, Ev::c(PUSHED), &OPENED);
    let mut all = [usb[0]; 24];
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
        "run: a 7710 of 04.10.0 beside a PC with its Bluetooth on: a contact sent via Bluetooth, the PC picked from the \
         devices found, arrived whole",
    ),
}];

/// The PC's names, as Nokia's PC Suite has them.
const PC_SUITE: SyncNames = SyncNames {
    pc: "PC Suite",
    stores: ["Contacts", "Calendar", "Notes"],
    ev: Ev::c("run: a 7710 of 04.10.0 synchronised with a PC and stores of these names; no other was tried"),
};

/// Its row over `transport`; no notes: it takes the PC's store for them and tells of contacts and the calendar alone.
const fn sync(transport: Transport, ev: Ev) -> SyncCaps {
    SyncCaps {
        transport,
        notes: false,
        // asked over the cable it says that it has none, and it synchronises without
        version: None,
        unversioned: true,
        names: Some(PC_SUITE),
        quiet: true,
        ev,
    }
}

static SYNCS: [SyncCaps; 2] = [
    sync(
        Transport::Usb,
        Ev::c(
            "run: a 7710 of 04.10.0 at its desk, a USB cable in its Pop-Port and nothing pressed: its own contact came to \
             the PC, and the PC's contact and calendar entry to it",
        ),
    ),
    sync(
        Transport::Bluetooth,
        Ev::c(
            "run: a 7710 of 04.10.0 with its Bluetooth on, the PC's code entered the first time (Pair with device) and \
             \"Accept connection request from device?\" answered with Accept each time: the same",
        ),
    ),
];

/// 7710, 04.10.0 with the modem's 2.300.
pub(super) static RM12_V2_300: ContentCaps = ContentCaps {
    id: "rm12-v2.300",
    title: "Nokia 7710 (RM-12), V 04.10.0",
    designator: "RM-12",
    sw: Fact::c(
        SwVersion::MajorMinor { major: 2, minor: 300 },
        "builds.yaml: the build da1d38aba98416e6815136d427070a9d26d0b7903cf158f218fbe7311befac20 (2.300)",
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
        profile: Fact::Unknown("not measured: its browser's User-Agent is not read yet"),
        configuration: Fact::Unknown("not measured: its browser's User-Agent is not read yet"),
    },
    settings_ota: Fact::c(SettingsOta::ClientProvisioningThroughProxy, SETTINGS),
    settings_note: Fact::c(NOTE, SETTINGS),
    browser_home: Fact::c("Web › Bookmarks › Bookmark", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("not measured: no MP3 was played on it"),
};
