// SPDX-License-Identifier: MPL-2.0

//! What RA-2's build takes as content (`ngfxe_desc::content`): the form of the operator's settings, the files and
//! programs it takes over the USB cable (`crate::content::drives`) and into its Inbox over Bluetooth and infrared
//! (`crate::content::inbox`), the links it sends files by, and how its contacts and calendar are kept the same as a PC's,
//! as its runs measured them.

use ngfxe_desc::content::{
    ContentCaps, ContentLimits, JavaPlatform, Route, SendCaps, SettingsNote, SettingsOta, SyncCaps, SyncNames,
    Transport, TransportCaps, UserStep,
};
use ngfxe_desc::{Ev, Fact, SwVersion};

use crate::content::{MyFiles, Opened, drives, inbox};

/// The run that measured the settings' form.
const SETTINGS: &str = "run: a new phone of 05.22(07), --net gprs=1,internet=operator: sent as authenticated \
                        client provisioning after the first registration, all of them come as one message (Open, \
                        Save, \"Settings saved. Your device has been configured.\"); the browser then asks the \
                        operator's HTTP proxy, with no question for a user name. The OTA settings format is taken \
                        too, but the phone then has the port of a WAP gateway for its proxy, opens no page \
                        (\"Failed to connect\") and asks for a user name at each connection. The phone makes three \
                        access points of the document and lists two by name where a person connects: ngfxe, \
                        NAPDEF's, with no proxy, always first, and ngfxe Web, the logical proxy's; the third is the \
                        multimedia access point. With no INTERNET on NAPDEF it lists ngfxe Web alone";

/// The note the settings bring up on the inner display, and the way to *Save* from it.
const NOTE: SettingsNote = SettingsNote {
    received: "Service provider, Prov. settings",
    save: "Open, then Save",
};

/// The run that found the home page.
const HOME: &str = "run: a phone of 05.22(07) with the settings saved: Web, Bookmarks lists the phone's own and the \
                    settings' page, which it calls New bookmark; Go to opens the operator's home page";

/// The Java platform the browser's User-Agent names.
const JAVA: &str = "run: 05.22(07)'s browser at the operator's gateway: the User-Agent `Mozilla/4.0 (compatible; MSIE \
                    5.0; Series80/2.0 Nokia9500/05.22 Profile/MIDP-2.0 Configuration/CLDC-1.1)`";

/// The cable, and what went over it.
const CABLE: &str = "run: a phone of 05.22(07) at its desk, a USB cable put into its Pop-Port: the phone offers itself to \
                     the PC with nothing pressed (its Cable setup stands on PC Suite), and PC Suite's service answers";

/// The programs that went over it.
const APPS: &str = "run: a phone of 05.22(07), a .jar and a .sis put into C:\\My files\\Downloaded over the USB cable and \
                    opened there: the phone's installer comes up by itself, asks, and installs both; the file stays, \
                    its delete refused until the installer's last question was answered, and done then. A delete 4.1 s \
                    after the opening came before the installer had the file: \"Unable to find the specified object.\", \
                    and nothing installed; from 5.7 s on it was refused";

/// The files that went over it.
const FILES: &str = "run: a phone of 05.22(07), a JPEG, a GIF, a PNG, a BMP and a WBMP written into C:\\My files\\Images over \
                     the USB cable, a tone, an AMR recording, an MP3 and an AAC file into Sound clips and a 3GP clip \
                     into Video clips; a file of 40,000 bytes read back equal and deleted; the folders are the phone's \
                     own. With a memory card in, which is D: there: a JPEG, a tone and a 3GP clip each written into a \
                     folder made for it and a text to the card's top, the JPEG read back equal, all in the phone's File \
                     manager after; folders made on both drives and deleted, one that was not empty with all in it";

/// Bluetooth, and how it goes on.
const BLUETOOTH: &str = "run: a phone of 05.22(07), first started with its Bluetooth chip: Chr with the left arrow at the \
                         desk switches Bluetooth on, with the phone shown to all, as Tools, Control panel, Connections, \
                         Bluetooth does; found by the virtual PC's search, and pushed to by the channel its service \
                         records name";

/// Infrared, and how it goes on.
const INFRARED: &str = "run: a phone of 05.22(07): Chr with the right arrow at the desk switches infrared on; found, \
                        connected at 115,200 bit/s and pushed to by the virtual PC";

/// What came into the Inbox over Bluetooth.
const PUSHED: &str = "run: a phone of 05.22(07), a file of each kind pushed over Bluetooth, each once the phone's question \
                      had its Receive: each came into Messaging, Inbox with the envelope on the desk alone to say so. \
                      Opened there, a picture, a tone and a program first bring up Save file (Open, Save); a .jar and a \
                      .sis were installed from it, a card added to Contacts and an entry to the calendar";

/// What came into the Inbox over infrared.
const PUSHED_IR: &str = "run: a phone of 05.22(07), a file of each kind pushed over infrared, one after another: each came \
                         into Messaging, Inbox with no question; a card was added to Contacts from there";

/// What the installer asks.
const INSTALLER: &str = "run: a phone of 05.22(07), a .jar and a .sis: About to install application (Install), before it \
                         for a .sis Installation security warning (Install anyway), after it for a .jar of no signature \
                         one question more (Continue); then Add to Desk, whose OK does nothing until a group was \
                         selected; then Installation complete (OK), the program's icon on the desk";

/// What no run has met.
const NO_BOUND: &str = "not measured: no bound was met, a program of 149,570 bytes the largest file sent";

static BT_ON: [UserStep; 1] = [UserStep {
    text: "Turn on Bluetooth: press Chr and the left arrow",
    ev: Ev::c(BLUETOOTH),
}];

static IR_ON: [UserStep; 1] = [UserStep {
    text: "Turn on infrared: press Chr and the right arrow",
    ev: Ev::c(INFRARED),
}];

static TRANSPORTS: [TransportCaps; 3] = [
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
    TransportCaps {
        transport: Transport::Irda,
        before: &IR_ON,
        ev: Ev::c(INFRARED),
    },
];

/// The folders of *My files*.
const MY_FILES: MyFiles = MyFiles {
    images: "My files\\Images",
    sounds: "My files\\Sound clips",
    videos: "My files\\Video clips",
    downloaded: "My files\\Downloaded",
    ev: Ev::c(FILES),
};

static ASKS: [UserStep; 1] = [UserStep {
    text: "Answer the phone's questions until \"Installation complete\". At \"Add to Desk\", press Select, then OK",
    ev: Ev::c(INSTALLER),
}];

/// How what came into the Inbox is opened.
const OPENED: Opened = Opened {
    app: &[UserStep {
        text: "Open it in Messaging › Inbox, then answer its questions. At \"Add to Desk\", press Select, then OK",
        ev: Ev::c(INSTALLER),
    }],
    card: &[UserStep {
        text: "Open it in Messaging › Inbox, then press Add to Contacts",
        ev: Ev::c(PUSHED),
    }],
    entry: &[UserStep {
        text: "Open it in Messaging › Inbox, then press Add to calendar",
        ev: Ev::c(PUSHED),
    }],
    file: &[UserStep {
        text: "Open it in Messaging › Inbox, then press Open or Save",
        ev: Ev::c(PUSHED),
    }],
};

/// Each kind over the cable, then each over Bluetooth, then each over infrared.
static ROUTES: [Route; 35] = {
    let usb = drives(Transport::Usb, &MY_FILES, (Ev::c(APPS), &ASKS));
    let bt = inbox(Transport::Bluetooth, Ev::c(PUSHED), &OPENED);
    let ir = inbox(Transport::Irda, Ev::c(PUSHED_IR), &OPENED);
    let mut all = [usb[0]; 35];
    let mut k = 0;
    while k < all.len() {
        all[k] = if k < usb.len() {
            usb[k]
        } else if k < usb.len() + bt.len() {
            bt[k - usb.len()]
        } else {
            ir[k - usb.len() - bt.len()]
        };
        k += 1;
    }
    all
};

/// The runs in which it sent files to a PC that was there for it.
const SENDS: &[SendCaps] = &[
    SendCaps {
        transport: Transport::Bluetooth,
        ev: Ev::c(
            "run: a phone of 05.22(07) beside a PC with its Bluetooth on: a contact (Contacts, File, Send, Via Bluetooth, \
             the PC picked from Available devices) arrived whole",
        ),
    },
    SendCaps {
        transport: Transport::Irda,
        ev: Ev::c(
            "run: a phone of 05.22(07) beside a PC with its infrared on: a contact and a document of 16,384 bytes (File, \
             Send, Via infrared) each arrived whole",
        ),
    },
];

/// The PC's names, as Nokia's PC Suite has them.
const PC_SUITE: SyncNames = SyncNames {
    pc: "PC Suite",
    stores: ["Contacts", "Calendar", "Notes"],
    ev: Ev::c("run: a phone of 05.22(07) synchronised with a PC and stores of these names; no other was tried"),
};

/// Its row over `transport`; no notes: it takes the PC's first message for them, never answers, and its services stay
/// silent until it is started again.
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
            "run: a phone of 05.22(07) at its desk, a USB cable in its Pop-Port and nothing pressed: its own contact and \
             calendar entry came to the PC, and the PC's to it",
        ),
    ),
    sync(
        Transport::Bluetooth,
        Ev::c(
            "run: a phone of 05.22(07) at its desk with its Bluetooth on, the PC's code entered the first time (Pair with \
             device) and \"Do you want to accept a connection request from device ngfxe PC?\" answered with Accept each \
             time: the PC's contact and calendar entry came to it",
        ),
    ),
];

/// 9500, 05.22(07) with the modem's 4.55.01.
pub(super) static RA2_V4_55_01: ContentCaps = ContentCaps {
    id: "ra2-v4.55.01",
    title: "Nokia 9500 Communicator (RA-2), V 05.22(07)",
    designator: "RA-2",
    sw: Fact::c(
        SwVersion::ShortDotted {
            major: 4,
            minor: 55,
            patch: 1,
            padded: true,
        },
        "builds.yaml: the build e58784048f26c913b9a0d99a0c2b1dc748ea5f86e4a2fe6777696bb63b2072be (4.55.01)",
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
        configuration: Fact::c("CLDC-1.1", JAVA),
    },
    settings_ota: Fact::c(SettingsOta::ClientProvisioningThroughProxy, SETTINGS),
    settings_note: Fact::c(NOTE, SETTINGS),
    browser_home: Fact::c("Web › Bookmarks › New bookmark", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("not measured: no MP3 was played on it"),
};
