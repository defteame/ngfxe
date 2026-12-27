// SPDX-License-Identifier: MPL-2.0

//! What NHM-7's verified build takes as content, and how (`ngfxe_desc::content`), measured on its die: business cards,
//! by infrared, both ways. It has no file system, so there is nothing to put a picture, a tone or an app into.

use ngfxe_desc::content::{
    ContentCaps, ContentLimits, JavaPlatform, Route, SendCaps, Transport, TransportCaps, UserStep,
};
use ngfxe_desc::{Ev, Fact};

use crate::shared::content::{VCARD_INBOX, sent_by_infrared, sw};

/// A card pushed to it, run on the die.
const CARD: &str = "ngfxe:tests/tests/hostlink_irda.rs (nhm7-v0620: a vCard pushed, \"Business card received\" \
                    announced, shown) [C:run]";

/// A card it sent, run on the die.
const SENT: &str = "ngfxe:tests/tests/virtual_pc.rs (nhm7-v0620: a name's business card, Via infrared, whole at the PC) \
                    [C:run]";

static IR_ON: [UserStep; 1] = [UserStep {
    text: "Turn on infrared: Menu › Infrared",
    ev: Ev::c(
        "ngfxe:tests/tests/hostlink_irda.rs (nhm7-v0620: \"IR reception activated\", then a vCard taken) [C:run]",
    ),
}];

static CARD_AFTER: [UserStep; 1] = [UserStep {
    text: "The phone says \"Business card received\": Show, then Options › Save",
    ev: Ev::c(CARD),
}];

static TRANSPORTS: [TransportCaps; 1] = [TransportCaps {
    transport: Transport::Irda,
    before: &IR_ON,
    ev: Ev::c(CARD),
}];

static SENDS: [SendCaps; 1] = sent_by_infrared(SENT);

static ROUTES: [Route; 1] = [Route {
    after: &CARD_AFTER,
    ev: Ev::c(CARD),
    ..VCARD_INBOX
}];

/// It keeps no files.
const NONE: &str = "it has no file system (its abilities)";
/// It runs no Java.
const NO_JAVA: &str = "it runs no Java apps (its abilities)";
/// The operator's settings: read by the scenarios alone.
const NOT_ENTERED: &str =
    "not entered (ngfxe:tests/scenarios/menus/nhm7.toml, welcome-nhm7: the OTA settings format taken)";

/// 8310, MCU 06.20.
pub static NHM7_0620: ContentCaps = ContentCaps {
    id: "nhm7-v0620",
    title: "Nokia 8310 (NHM-7), MCU 06.20",
    designator: "NHM-7",
    sw: sw(6, 20, "survey:boards (the die nhm7-v0620)"),
    transports: &TRANSPORTS,
    sends: &SENDS,
    syncs: &[],
    sync_off: None,
    routes: &ROUTES,
    folders: &[],
    limits: ContentLimits {
        file_max: Fact::Unknown(NONE),
        name_max: Fact::Unknown(NONE),
        name_forbidden: Fact::Unknown(NONE),
        jar_max: Fact::Unknown(NO_JAVA),
        jad_max: Fact::Unknown(NO_JAVA),
        data_size_max: Fact::Unknown(NO_JAVA),
        fbus_write_max: Fact::Unknown(NONE),
    },
    java: JavaPlatform {
        profile: Fact::Unknown(NO_JAVA),
        configuration: Fact::Unknown(NO_JAVA),
    },
    settings_ota: Fact::Unknown(NOT_ENTERED),
    settings_note: Fact::Unknown(NOT_ENTERED),
    browser_home: Fact::Unknown(NOT_ENTERED),
    unopened: &[],
    mp3_first_frame: Fact::Unknown(NONE),
};
