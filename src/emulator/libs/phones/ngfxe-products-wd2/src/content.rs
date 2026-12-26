// SPDX-License-Identifier: MPL-2.0

//! The family's flat caps index (`ngfxe_desc::content`): every registered build's [`ContentCaps`], made from the builds
//! at compile time. Each product's caps are in `src/products/<slug>/content.rs`, as its runs measured them. The
//! network reads a build's form of the operator's settings from them (the session's `handset`).
//!
//! **Series 60's Inbox** (`inbox`) takes a file of any kind by an OBEX PUT, whatever link carries it: it is a message
//! in Messaging › Inbox, and opening it is what installs an app, saves a card or shows a picture. The phone asks all of it;
//! over Bluetooth it asks first whether the file may come.

use ngfxe_desc::Ev;
use ngfxe_desc::content::{ContentCaps, ContentKind, InstallRecipe, Route, Transport, UserStep};

/// A step whose words and evidence are the family's.
const fn step(text: &'static str, ev: Ev) -> [UserStep; 1] {
    [UserStep { text, ev }]
}

/// How Series 60 says that a file came, and how it is opened, in the phone's words.
const OPENED: &str = "run: V 5.53.0's factory die, files pushed over infrared: on the idle screen \"1 new message\", Show \
                      opens it; with a program open only the envelope sign comes, and the file waits in Messaging, Inbox";

static APP_AFTER: [UserStep; 1] = step(
    "The phone says \"1 new message\": Show, then answer its questions (Yes, OK, Yes) until \"Installation complete\"",
    Ev::c(OPENED),
);
static SYMBIAN_AFTER: [UserStep; 1] = step(
    "The phone says \"1 new message\": Show, then answer its questions (Yes, Yes, OK) and the app's own pages (OK) until \
     \"Installation complete\"",
    Ev::c(OPENED),
);
static CARD_AFTER: [UserStep; 1] = step(
    "The phone says \"1 new message\": Show, then Options › Save business card",
    Ev::c(OPENED),
);
static ENTRY_AFTER: [UserStep; 1] = step(
    "The phone says \"1 new message\": Show, then Options › Save to Calendar",
    Ev::c(OPENED),
);
static FILE_AFTER: [UserStep; 1] = step(
    "The phone says \"1 new message\": Show opens it, and its Options save it",
    Ev::c(OPENED),
);

/// Where a file waits.
const INBOX: &str = "Messaging › Inbox";

/// The routes of Series 60's Inbox over `transport`: how each is known is the build's (`ev`).
pub(crate) const fn inbox(transport: Transport, ev: Ev) -> [Route; 11] {
    const fn to(
        kind: ContentKind,
        (transport, ev): (Transport, Ev),
        mime: &'static str,
        lands: &'static str,
        after: &'static [UserStep],
    ) -> Route {
        Route {
            kind,
            transport,
            recipe: InstallRecipe::ObexInbox { mime },
            lands,
            after,
            ev,
        }
    }
    let by = (transport, ev);
    [
        to(
            ContentKind::MidletSuite,
            by,
            "application/java-archive",
            "Menu",
            &APP_AFTER,
        ),
        to(
            ContentKind::SymbianApp,
            by,
            "application/vnd.symbian.install",
            "Menu",
            &SYMBIAN_AFTER,
        ),
        to(ContentKind::Jpeg, by, "image/jpeg", INBOX, &FILE_AFTER),
        to(ContentKind::Gif, by, "image/gif", INBOX, &FILE_AFTER),
        to(ContentKind::Png, by, "image/png", INBOX, &FILE_AFTER),
        to(ContentKind::Bmp, by, "image/bmp", INBOX, &FILE_AFTER),
        to(ContentKind::Wbmp, by, "image/vnd.wap.wbmp", INBOX, &FILE_AFTER),
        to(ContentKind::Midi, by, "audio/midi", INBOX, &FILE_AFTER),
        to(ContentKind::Amr, by, "audio/amr", INBOX, &FILE_AFTER),
        to(ContentKind::VCard, by, "text/x-vcard", "Contacts", &CARD_AFTER),
        to(ContentKind::VCalendar, by, "text/x-vcalendar", "Calendar", &ENTRY_AFTER),
    ]
}

/// The `k`-th registered build's caps, in the catalogue's order (each product's builds in turn); `None` past the last.
const fn caps_at(k: usize) -> Option<&'static ContentCaps> {
    let mut seen = 0;
    let mut i = 0;
    while i < crate::PRODUCTS.len() {
        let builds = crate::PRODUCTS[i].builds;
        let mut j = 0;
        while j < builds.len() {
            if let Some(c) = builds[j].content {
                if seen == k {
                    return Some(c);
                }
                seen += 1;
            }
            j += 1;
        }
        i += 1;
    }
    None
}

/// How many registered builds of this family carry content caps.
const fn caps_count() -> usize {
    let mut n = 0;
    while caps_at(n).is_some() {
        n += 1;
    }
    n
}

/// Builds the flat caps index at compile time.
const fn caps_index() -> [&'static ContentCaps; caps_count()] {
    let Some(first) = caps_at(0) else {
        panic!("no build of the family carries content caps")
    };
    let mut out = [first; caps_count()];
    let mut k = 1;
    while let Some(c) = caps_at(k) {
        out[k] = c;
        k += 1;
    }
    out
}

/// The index's rows.
static INDEX: [&ContentCaps; caps_count()] = caps_index();

/// Every registered build's caps, in the catalogue's order. The index holds no product, so its reader (the PC module)
/// links none of the catalogue.
pub static CAPS: &[&ContentCaps] = &INDEX;
