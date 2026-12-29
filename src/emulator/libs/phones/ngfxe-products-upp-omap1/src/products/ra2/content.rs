// SPDX-License-Identifier: MPL-2.0

//! What RA-2's build takes as content (`ngfxe_desc::content`): so far the form of the operator's settings alone, as its
//! runs measured it. No file or program has been put on it from a computer.

use ngfxe_desc::content::{ContentCaps, ContentLimits, JavaPlatform, SettingsNote, SettingsOta};
use ngfxe_desc::{Fact, SwVersion};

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

/// Nothing was put on it.
const NOTHING_PUT: &str = "not measured: nothing was put on it from a computer";

/// The Java platform the browser's User-Agent names.
const JAVA: &str = "run: 05.22(07)'s browser at the operator's gateway: the User-Agent `Mozilla/4.0 (compatible; MSIE \
                    5.0; Series80/2.0 Nokia9500/05.22 Profile/MIDP-2.0 Configuration/CLDC-1.1)`";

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
    transports: &[],
    sends: &[],
    syncs: &[],
    sync_off: None,
    routes: &[],
    folders: &[],
    limits: ContentLimits {
        file_max: Fact::Unknown(NOTHING_PUT),
        name_max: Fact::Unknown(NOTHING_PUT),
        name_forbidden: Fact::Unknown(NOTHING_PUT),
        jar_max: Fact::Unknown(NOTHING_PUT),
        jad_max: Fact::Unknown(NOTHING_PUT),
        data_size_max: Fact::Unknown(NOTHING_PUT),
        fbus_write_max: Fact::Unknown(NOTHING_PUT),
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
