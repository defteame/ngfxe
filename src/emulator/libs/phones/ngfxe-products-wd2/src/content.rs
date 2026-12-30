// SPDX-License-Identifier: MPL-2.0

//! The family's flat caps index (`ngfxe_desc::content`): every registered build's [`ContentCaps`], made from the builds
//! at compile time. Each product's caps are in `src/products/<slug>/content.rs`, as its runs measured them. The
//! network reads a build's form of the operator's settings from them (the session's `handset`).
//!
//! **Series 60's Inbox** (`inbox`) takes a file of any kind by an OBEX PUT, whatever link carries it: it is a message
//! in Messaging › Inbox, and opening it is what installs an app, saves a card or shows a picture. The phone asks all of it;
//! over Bluetooth it asks first whether the file may come.

use ngfxe_desc::Ev;
use ngfxe_desc::content::{CardFolder, ContentCaps, ContentKind, InstallRecipe, Route, Transport, UserStep};

/// A step whose words and evidence are the family's.
const fn step(text: &'static str, ev: Ev) -> [UserStep; 1] {
    [UserStep { text, ev }]
}

/// How Series 60 says that a file came, and how it is opened, in the phone's words.
const OPENED: &str = "run: V 5.53.0's factory die, files pushed over infrared: on the idle screen \"1 new message\", Show \
                      opens it, or the Inbox with the newest first in its list (seen with two unread, and with one); with \
                      a program open only the envelope sign comes, and the file waits in Messaging, Inbox. V 4.0421.4's, \
                      pushed over Bluetooth: the same note; Show opened the file in 11 of 15 cases, and in 4 brought the \
                      Inbox, the file the first in its list";

static APP_AFTER: [UserStep; 1] = step(
    "At \"1 new message\", press Show, then answer its questions",
    Ev::c(OPENED),
);
static CARD_AFTER: [UserStep; 1] = step(
    "At \"1 new message\", press Show, then Options › Save business card. If the Inbox opens instead, open its first \
     message",
    Ev::c(OPENED),
);
static ENTRY_AFTER: [UserStep; 1] = step(
    "At \"1 new message\", press Show, then Options › Save to Calendar. If the Inbox opens instead, open its first message",
    Ev::c(OPENED),
);
static FILE_AFTER: [UserStep; 1] = step(
    "At \"1 new message\", press Show; its Options save it. If the Inbox opens instead, open its first message",
    Ev::c(OPENED),
);

/// Where a file waits.
const INBOX: &str = "Messaging › Inbox";

/// The routes of Series 60's Inbox over `transport`: how each is known is the build's (`ev`), and so is how its person
/// opens a Symbian app (`symbian`), whose installer the note's *Show* doesn't serve well on every build.
pub(crate) const fn inbox(transport: Transport, ev: Ev, symbian: &'static [UserStep]) -> [Route; 11] {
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
            symbian,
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

/// The questions of the phone's installer, which a file opened on its drive brings up at once.
static OPENED_AFTER: [UserStep; 1] = step(
    "Answer the phone's questions until \"Installation complete\"",
    Ev::c(
        "run: V 4.0421.4's factory die, a .jar and a .sis put into C:\\Nokia and opened there over the USB cable: \
         \"Install <name>?\", for a Java app of no known maker one question more, \"Installation complete\"; \
         the phone then deletes the file",
    ),
);

/// The routes by PC Suite's service over `transport`, for a phone whose service shows its drives and opens a file there:
/// programs, given to the phone's installer, and files, each into the folder the phone has for its kind (the ones it makes
/// itself on a card and in its own memory). `ev`: how programs are known to go, and files.
///
/// A program goes to the phone's own memory also with a card in: once it is installed the phone deletes it there, and
/// leaves one that was opened on the card. That it is gone is how the PC knows of the installation.
pub(crate) const fn drives(transport: Transport, (apps, files): (Ev, Ev)) -> [Route; 14] {
    const fn app(kind: ContentKind, transport: Transport, ev: Ev) -> Route {
        Route {
            kind,
            transport,
            recipe: InstallRecipe::PcSuiteFile {
                card: None,
                phone: "Nokia",
                open: true,
                stays: false,
            },
            lands: "Menu",
            after: &OPENED_AFTER,
            ev,
        }
    }
    const fn file(
        kind: ContentKind,
        (transport, ev): (Transport, Ev),
        (card, phone): (&'static str, &'static str),
        lands: &'static str,
    ) -> Route {
        Route {
            kind,
            transport,
            recipe: InstallRecipe::PcSuiteFile {
                // the phone's Gallery and its File manager show the card's files too: the same words
                card: Some(CardFolder { path: card, lands }),
                phone,
                open: false,
                stays: false,
            },
            lands,
            after: &[],
            ev,
        }
    }
    const PICTURES: (&str, &str) = ("E:\\Images", "Nokia\\Images");
    const SOUNDS: (&str, &str) = ("E:\\Sounds", "Nokia\\Sounds");
    const VIDEOS: (&str, &str) = ("E:\\Videos", "Nokia\\Videos");
    // the card's top is where the phone's File manager shows such a file at once
    const OTHERS: (&str, &str) = ("E:", "Nokia\\Others");
    const IMAGES: &str = "Gallery › Images";
    const CLIPS: &str = "Gallery › Sound clips";
    let by = (transport, files);
    [
        app(ContentKind::MidletSuite, transport, apps),
        app(ContentKind::SymbianApp, transport, apps),
        file(ContentKind::Jpeg, by, PICTURES, IMAGES),
        file(ContentKind::Gif, by, PICTURES, IMAGES),
        file(ContentKind::Png, by, PICTURES, IMAGES),
        file(ContentKind::Bmp, by, PICTURES, IMAGES),
        file(ContentKind::Wbmp, by, PICTURES, IMAGES),
        file(ContentKind::Midi, by, SOUNDS, CLIPS),
        file(ContentKind::NokiaTone, by, SOUNDS, CLIPS),
        file(ContentKind::Amr, by, SOUNDS, CLIPS),
        file(ContentKind::Mp3, by, SOUNDS, CLIPS),
        file(ContentKind::Aac, by, SOUNDS, CLIPS),
        file(ContentKind::ThreeGp, by, VIDEOS, "Gallery › Video clips"),
        file(ContentKind::File, by, OTHERS, "File manager"),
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
