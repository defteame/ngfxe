// SPDX-License-Identifier: MPL-2.0

//! The family's flat caps index (`ngfxe_desc::content`): every registered build's [`ContentCaps`], made from the builds
//! at compile time. Each product's caps are in `src/products/<slug>/content.rs`, as its runs measured them. The
//! network reads a build's form of the operator's settings from them (the session's `handset`); the PC side
//! (`ngfxe-content`) plans installs with them.
//!
//! **The Inbox** (`inbox`) takes a file of any kind by an OBEX PUT over Bluetooth or infrared: it is a message in
//! Messaging › Inbox, and opening it there installs an app, adds a card or shows a picture. **PC Suite's service**
//! (`drives`) shows the phone's own drive and its memory card's (D:) over the USB cable, takes files into the folders of
//! both and opens a program on its own.

use ngfxe_desc::Ev;
use ngfxe_desc::content::{CardFolder, ContentCaps, ContentKind, InstallRecipe, Route, Transport, UserStep};

/// What a phone's person does with what came into its Inbox, in the phone's words.
pub(crate) struct Opened {
    /// A program of either kind.
    pub(crate) app: &'static [UserStep],
    /// A business card.
    pub(crate) card: &'static [UserStep],
    /// A calendar entry.
    pub(crate) entry: &'static [UserStep],
    /// Any other file.
    pub(crate) file: &'static [UserStep],
}

/// Where the phone shows an installed program.
const DESK: &str = "Desk";
/// Where a pushed file waits.
const INBOX: &str = "Messaging › Inbox";

/// The routes of the Inbox over `transport`: how they are known, and how what came is opened, are the build's.
pub(crate) const fn inbox(transport: Transport, ev: Ev, opened: &Opened) -> [Route; 11] {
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
    const JAVA: &str = "application/java-archive";
    const SYMBIAN: &str = "application/vnd.symbian.install";
    let by = (transport, ev);
    let Opened { app, card, entry, file } = *opened;
    [
        to(ContentKind::MidletSuite, by, JAVA, DESK, app),
        to(ContentKind::SymbianApp, by, SYMBIAN, DESK, app),
        to(ContentKind::Jpeg, by, "image/jpeg", INBOX, file),
        to(ContentKind::Gif, by, "image/gif", INBOX, file),
        to(ContentKind::Png, by, "image/png", INBOX, file),
        to(ContentKind::Bmp, by, "image/bmp", INBOX, file),
        to(ContentKind::Wbmp, by, "image/vnd.wap.wbmp", INBOX, file),
        to(ContentKind::Midi, by, "audio/midi", INBOX, file),
        to(ContentKind::Amr, by, "audio/amr", INBOX, file),
        to(ContentKind::VCard, by, "text/x-vcard", "Contacts", card),
        to(ContentKind::VCalendar, by, "text/x-vcalendar", "Calendar", entry),
    ]
}

/// The folders of the phone's own drive that its people see as *My files*: a build's names for them. On a card a file goes
/// where one put there with the phone off goes, by the same names on every phone; the phone's File manager shows the card's
/// folders by those \[C:run: a 7710 of 2.300 with a song in `D:\Sounds`\].
pub(crate) struct MyFiles {
    /// Pictures.
    pub(crate) images: &'static str,
    /// Tones, recordings and music.
    pub(crate) sounds: &'static str,
    /// Video clips.
    pub(crate) videos: &'static str,
    /// Everything else, and the programs to install.
    pub(crate) downloaded: &'static str,
    /// The run that put files into them.
    pub(crate) ev: Ev,
}

/// The routes by PC Suite's service over `transport`: programs (`apps`: how they are known to go, and what the phone's
/// installer asks), opened in the folder of its own drive they are put into and left there by the phone, and files.
pub(crate) const fn drives(transport: Transport, my: &MyFiles, (apps, asks): (Ev, &'static [UserStep])) -> [Route; 13] {
    const fn onto(path: &'static str, lands: &'static str) -> Option<CardFolder> {
        Some(CardFolder { path, lands })
    }
    const fn put(
        kind: ContentKind,
        (transport, ev): (Transport, Ev),
        phone: &'static str,
        lands: &'static str,
        after: &'static [UserStep],
    ) -> Route {
        let app = kind.is_app();
        Route {
            kind,
            transport,
            recipe: InstallRecipe::PcSuiteFile {
                card: match kind {
                    _ if app => None,
                    ContentKind::Jpeg | ContentKind::Gif | ContentKind::Png | ContentKind::Bmp | ContentKind::Wbmp => {
                        onto("D:\\Images", "Memory card › Images")
                    }
                    ContentKind::Midi | ContentKind::Amr | ContentKind::Mp3 | ContentKind::Aac => {
                        onto("D:\\Sounds", "Memory card › Sounds")
                    }
                    ContentKind::ThreeGp => onto("D:\\Videos", "Memory card › Videos"),
                    _ => onto("D:", "Memory card"),
                },
                phone,
                open: app,
                stays: app,
            },
            lands,
            after,
            ev,
        }
    }
    const IMAGES: &str = "My files › Images";
    const SOUNDS: &str = "My files › Sound clips";
    let (app, by) = ((transport, apps), (transport, my.ev));
    [
        put(ContentKind::MidletSuite, app, my.downloaded, DESK, asks),
        put(ContentKind::SymbianApp, app, my.downloaded, DESK, asks),
        put(ContentKind::Jpeg, by, my.images, IMAGES, &[]),
        put(ContentKind::Gif, by, my.images, IMAGES, &[]),
        put(ContentKind::Png, by, my.images, IMAGES, &[]),
        put(ContentKind::Bmp, by, my.images, IMAGES, &[]),
        put(ContentKind::Wbmp, by, my.images, IMAGES, &[]),
        put(ContentKind::Midi, by, my.sounds, SOUNDS, &[]),
        put(ContentKind::Amr, by, my.sounds, SOUNDS, &[]),
        put(ContentKind::Mp3, by, my.sounds, SOUNDS, &[]),
        put(ContentKind::Aac, by, my.sounds, SOUNDS, &[]),
        put(ContentKind::ThreeGp, by, my.videos, "My files › Video clips", &[]),
        put(ContentKind::File, by, my.downloaded, "My files › Downloaded", &[]),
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
