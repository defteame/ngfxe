// SPDX-License-Identifier: MPL-2.0

//! What NHL-10's build takes as content (`ngfxe_desc::content`): the form of the operator's settings, its browser's
//! way to the operator's home page, the files its Inbox takes over infrared and Bluetooth ([`crate::content::inbox`])
//! and the links it sends files by, as its runs measured them. Its files are not read from its flash.

use ngfxe_desc::content::{
    ContentCaps, ContentLimits, JavaPlatform, Route, SendCaps, SettingsNote, SettingsOta, Transport, TransportCaps,
    UserStep,
};
use ngfxe_desc::{Ev, Fact, SwVersion};

use crate::content::inbox;

/// The runs that measured the settings' form: the build's factory die on the network's GPRS cell, the internet through
/// the host, at its first start.
const SETTINGS: &str = "run: V 5.53.0's factory die, --net gprs=1,internet=host,relay=on: sent as authenticated client \
                        provisioning after the first registration, all of them come as one \"Configuration message\" \
                        with the access point, the browser's settings and the multimedia access point (Options, Save, \
                        \"Set as default settings?\": Yes, \"Saved\"); the browser then asks the operator's HTTP \
                        proxy. The OTA settings format is taken too, but it names a WAP gateway and no HTTP proxy, and \
                        the browser then opens each site itself. The phone makes three access points of the document \
                        and lists them by name (Tools, Settings, Connection, Access points): one of NAPDEF's name, the \
                        browser's of the logical proxy's, the multimedia one of its application's";

/// The note the settings bring up on the idle screen, that of any message, and the way to *Save* from it.
const NOTE: SettingsNote = SettingsNote {
    received: "1 new message",
    save: "Show, Options, then Save",
};

/// The run that found the home page.
const HOME: &str = "run: V 5.53.0's factory die with the settings saved: Menu, Services lists the bookmarks, the first \
                    of them the operator's home page; 0 held at the idle screen opens it too";

/// The Java platform the browser's User-Agent names.
const JAVA: &str = "run: V 5.53.0's factory die, its browser's requests at the operator's gateway: the User-Agent \
                    `Nokia6600/1.0 (5.53.0) SymbianOS/7.0s Series60/2.0 Profile/MIDP-2.0 Configuration/CLDC-1.0`";

/// Infrared, and how it goes on and off.
const INFRARED: &str = "run: V 5.53.0's factory die, Menu, Connect., Infrared: \"Infrared activated\"; found, connected at \
                        115,200 bit/s and pushed to by the virtual PC; it goes off by itself about a minute after its last use";

/// What came into the Inbox over infrared.
const PUSHED: &str = "run: V 5.53.0's factory die, a file of each kind pushed over infrared and opened from the Inbox: a \
                      Java app and a Symbian app installed (\"Installation complete\", their names and icons in the \
                      menu at once) and started, a business card saved to Contacts, an entry to Calendar, a JPEG, a GIF, a \
                      PNG, a BMP and a WBMP picture shown, a tone and a voice recording played";

/// Bluetooth, and how it goes on.
const BLUETOOTH: &str = "run: V 5.53.0's factory die, Menu, Connect., Bluetooth: the first time it asks for the phone's name \
                         (OK), then Bluetooth: On, with the phone shown to all; found by the virtual PC's search, and \
                         pushed to by the channel its service records name";

/// What came into the Inbox over Bluetooth.
const PUSHED_BT: &str = "run: V 5.53.0's factory die, a file of each kind pushed over Bluetooth, each once \"Receive \
                         message via Bluetooth from ngfxe PC?\" had its Yes, then \"1 new message\" as over infrared: a \
                         Java app installed (its icon in the menu), a business card saved to Contacts, a JPEG, a GIF and a \
                         BMP picture shown, a voice recording open in the recorder; a PNG and a WBMP picture, a tone and a \
                         calendar entry in the Inbox beside them";

/// How a Symbian app is opened, counted.
const SYMBIAN: &str = "run: V 5.53.0's factory die, a Symbian app pushed over Bluetooth and begun at twelve times after \
                       it, half a second apart: by the note's Show, which starts the message centre and its installer \
                       together, the installer of a phone's first message ended with a fault in 8 to 12 of 12 (\"Installation\" \
                       stays, Cancel gives the Inbox back), with older messages there in none of 12; from Messaging, Inbox \
                       in none of 12. Over infrared the same message centre opens it: by Show the installer stopped in \
                       none of 12 in one run, but in one of three walks on the page; from Messaging, Inbox one walk \
                       on the page installed to the end";

/// What an Inbox route does not show.
const NO_BOUND: &str = "not measured: no bound was met, a Java app of 901 KB over infrared the largest file sent";

/// What only a PC's file browser would meet.
const NO_FOLDERS: &str = "not measured: files go to the Inbox alone, under the names they are sent by";

static IR_ON: [UserStep; 1] = [UserStep {
    text: "Turn on infrared: Menu › Connect. › Infrared. It goes off after a minute.",
    ev: Ev::c(INFRARED),
}];

static BT_ON: [UserStep; 1] = [UserStep {
    text: "Turn on Bluetooth: Menu › Connect. › Bluetooth › Bluetooth: On",
    ev: Ev::c(BLUETOOTH),
}];

static TRANSPORTS: [TransportCaps; 2] = [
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

static SYMBIAN_AFTER: [UserStep; 1] = [UserStep {
    text: "At \"1 new message\", press Exit. Open it in Messaging › Inbox, then answer its questions",
    ev: Ev::c(SYMBIAN),
}];

/// Each kind over infrared, then each over Bluetooth.
static ROUTES: [Route; 22] = {
    let (air, bt) = (
        inbox(Transport::Irda, Ev::c(PUSHED), &SYMBIAN_AFTER),
        inbox(Transport::Bluetooth, Ev::c(PUSHED_BT), &SYMBIAN_AFTER),
    );
    let mut all = [air[0]; 22];
    let mut k = 0;
    while k < air.len() {
        all[k] = air[k];
        all[air.len() + k] = bt[k];
        k += 1;
    }
    all
};

/// The runs in which it sent files to a PC that was there for it.
const SENDS: &[SendCaps] = &[
    SendCaps {
        transport: Transport::Irda,
        ev: Ev::c(
            "run: V 5.53.0 beside a PC with its infrared on: a contact (Contacts, Options, Send, Via infrared), a GIF \
             and a picture just taken with the camera (Options, Send, Via infrared) each arrived whole, and the phone \
             said \"Data sent\"",
        ),
    },
    SendCaps {
        transport: Transport::Bluetooth,
        ev: Ev::c(
            "run: V 5.53.0 beside a PC with its Bluetooth on: a contact (Contacts, Options, Send, Via Bluetooth, the PC \
             picked from \"Devices found\") arrived whole, and the phone said \"Data sent\"",
        ),
    },
];

/// 6600, V 5.53.0. The operator's settings as authenticated client provisioning, one message for the internet and the
/// picture messages, saved from the Inbox \[C:run\]; the home page is the browser's first bookmark \[C:run\]. Files over
/// infrared and Bluetooth, to the Inbox \[C:run\].
pub(super) static NHL10_5_53_0: ContentCaps = ContentCaps {
    id: "nhl10-v5.53.0",
    title: "Nokia 6600 (NHL-10), V 5.53.0",
    designator: "NHL-10",
    sw: Fact::c(
        SwVersion::ShortDotted {
            major: 5,
            minor: 53,
            patch: 0,
            padded: false,
        },
        "builds.yaml: the build 43c7abce4ce9cec9ae80dd201cbdc9f15c1651fee4a4a62276c0cd3487bf54ed (V 5.53.0)",
    ),
    transports: &TRANSPORTS,
    sends: SENDS,
    syncs: &[],
    sync_off: None,
    routes: &ROUTES,
    folders: &[],
    limits: ContentLimits {
        file_max: Fact::Unknown(NO_BOUND),
        name_max: Fact::Unknown(NO_FOLDERS),
        name_forbidden: Fact::Unknown(NO_FOLDERS),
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
    browser_home: Fact::c("Services › the first bookmark", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("not measured: no MP3 was played on it"),
};
