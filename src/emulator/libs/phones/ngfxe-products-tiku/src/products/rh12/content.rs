// SPDX-License-Identifier: MPL-2.0

//! What RH-12's builds take as content (`ngfxe_desc::content`): one [`ContentCaps`] per build where its runs measured
//! any. 05.50's holds the form of the operator's settings it takes and the way its menus open the browser's home page;
//! the node connects no cable or infrared for content yet, so it takes nothing over a link (no transports, routes or
//! folders), and its limits and Java platform are not measured.

use ngfxe_desc::content::{ContentCaps, ContentLimits, JavaPlatform, SettingsOta};
use ngfxe_desc::{Fact, SwVersion};

/// The runs that measured the settings' form: 05.50's factory die on the network's GPRS cell with the operator's
/// internet, the settings sent at step 600 M in each form.
const SETTINGS: &str = "run: ngfxe run on 05.50's factory die, --net gprs=1,internet=operator, --settings-in 600M:<form> \
                        (cp-netwpin and cp-mms: \"Connection settings received\", Options > Save: \"Settings saved and \
                        activated\"; ota: \"File received\"; oma-netwpin: \"Failed to save received connection \
                        settings\")";

/// The run that found the home page.
const HOME: &str = "run: ngfxe run on 05.50's factory die with the settings saved: Menu, Web (the ninth item), Home \
                    asks for the time, the time zone and the date, then creates the GPRS connection";

/// Not measured on this build.
const NOT_MEASURED: &str = "not measured on the 6230";

/// 6230, MCU 05.50: the operator's settings as OMA client provisioning with the network PIN ("Connection settings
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
    transports: &[],
    routes: &[],
    folders: &[],
    limits: ContentLimits {
        file_max: Fact::Unknown(NOT_MEASURED),
        name_max: Fact::Unknown(NOT_MEASURED),
        name_forbidden: Fact::Unknown(NOT_MEASURED),
        jar_max: Fact::Unknown(NOT_MEASURED),
        jad_max: Fact::Unknown(NOT_MEASURED),
        data_size_max: Fact::Unknown(NOT_MEASURED),
        fbus_write_max: Fact::Unknown(NOT_MEASURED),
    },
    java: JavaPlatform {
        profile: Fact::Unknown(NOT_MEASURED),
        configuration: Fact::Unknown(NOT_MEASURED),
    },
    settings_ota: Fact::c(SettingsOta::ClientProvisioning, SETTINGS),
    browser_home: Fact::c("Web › Home", HOME),
};
