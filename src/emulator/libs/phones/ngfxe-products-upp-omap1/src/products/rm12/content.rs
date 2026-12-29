// SPDX-License-Identifier: MPL-2.0

//! What RM-12's build takes as content (`ngfxe_desc::content`): so far the form of the operator's settings alone, as
//! its runs measured it. No file or program has been put on it from a computer.

use ngfxe_desc::content::{ContentCaps, ContentLimits, JavaPlatform, SettingsNote, SettingsOta};
use ngfxe_desc::{Fact, SwVersion};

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

/// Nothing was put on it.
const NOTHING_PUT: &str = "not measured: nothing was put on it from a computer";

/// 7710, 04.10.0 with the modem's 2.300.
pub(super) static RM12_V2_300: ContentCaps = ContentCaps {
    id: "rm12-v2.300",
    title: "Nokia 7710 (RM-12), V 04.10.0",
    designator: "RM-12",
    sw: Fact::c(
        SwVersion::MajorMinor { major: 2, minor: 300 },
        "builds.yaml: the build da1d38aba98416e6815136d427070a9d26d0b7903cf158f218fbe7311befac20 (2.300)",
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
        profile: Fact::Unknown("not measured: its browser's User-Agent is not read yet"),
        configuration: Fact::Unknown("not measured: its browser's User-Agent is not read yet"),
    },
    settings_ota: Fact::c(SettingsOta::ClientProvisioningThroughProxy, SETTINGS),
    settings_note: Fact::c(NOTE, SETTINGS),
    browser_home: Fact::c("Web › Bookmarks › Bookmark", HOME),
    unopened: &[],
    mp3_first_frame: Fact::Unknown("not measured: no MP3 was played on it"),
};
