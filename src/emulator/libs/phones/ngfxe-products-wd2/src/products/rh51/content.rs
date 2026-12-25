// SPDX-License-Identifier: MPL-2.0

//! What RH-51's build takes as content (`ngfxe_desc::content`): the form of the operator's settings and its browser's
//! way to the operator's home page, as its runs measured them. No route is known yet: nothing was put on the phone from
//! a computer, and its files are not read from its flash.

use ngfxe_desc::content::{ContentCaps, ContentLimits, JavaPlatform, SettingsNote, SettingsOta};
use ngfxe_desc::{Fact, SwVersion};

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

/// Nothing goes to the phone from a computer yet.
const NO_ROUTE: &str = "not measured: no route puts a file on the phone yet";

/// 7610, V 4.0421.4. The operator's settings as authenticated client provisioning, one message for the internet and the
/// picture messages, saved from the Inbox \[C:run\]; the home page is the browser's first bookmark \[C:run\].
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
    transports: &[],
    sends: &[],
    routes: &[],
    folders: &[],
    limits: ContentLimits {
        file_max: Fact::Unknown(NO_ROUTE),
        name_max: Fact::Unknown(NO_ROUTE),
        name_forbidden: Fact::Unknown(NO_ROUTE),
        jar_max: Fact::Unknown(NO_ROUTE),
        jad_max: Fact::Unknown(NO_ROUTE),
        data_size_max: Fact::Unknown(NO_ROUTE),
        fbus_write_max: Fact::Unknown(NO_ROUTE),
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
