// SPDX-License-Identifier: MPL-2.0

//! The types both content settings share: the browser's [`Markup`] and [`Profile`] (read from its request, with the
//! limits measured on the phones), the [`Upstream`] response, the [`Answer`] to the phone, and the [`notice`] page for
//! a response that cannot be passed.

use alloc::string::String;
use alloc::vec::Vec;

use crate::doc::{Block, Inline};
use crate::image::{self, Format, Formats};
use crate::render::{self, Nav};
use crate::url;

/// The markup the gateway writes for a browser, with its content type.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Markup {
    /// XHTML-MP as `application/vnd.wap.xhtml+xml` (a WAP 2.0 browser over HTTP).
    XhtmlMp,
    /// XHTML-MP as `application/xhtml+xml` (an HTTP browser that does not name the WAP type).
    Xhtml,
    /// XHTML-MP as `text/html` (an HTTP browser that names HTML and neither XHTML type, as the 9500's \[C:run\]).
    Html,
    /// WML 1.1 as text (an HTTP browser that asks for WML).
    Wml,
    /// WML 1.1 compiled to WBXML (a WAP 1.x browser over WSP).
    Wmlc,
}

impl Markup {
    /// The markup for a browser that sent `accept`. Over WSP (`wsp`): compiled WML. Over HTTP: WML as text when
    /// `accept` names WML but neither XHTML type, else XHTML-MP, typed `application/vnd.wap.xhtml+xml` when `accept`
    /// names that type or is empty, `text/html` when it names HTML and neither XHTML type, and `application/xhtml+xml`
    /// otherwise.
    #[must_use]
    pub fn of(wsp: bool, accept: &str) -> Markup {
        if wsp {
            Markup::Wmlc
        } else if !accepts(accept, "application/vnd.wap.xhtml+xml")
            && !accepts(accept, "application/xhtml+xml")
            && accepts(accept, "text/vnd.wap.wml")
        {
            Markup::Wml
        } else if accepts(accept, "application/vnd.wap.xhtml+xml") || accept.is_empty() {
            Markup::XhtmlMp
        } else if accepts(accept, "text/html") && !accepts(accept, "application/xhtml+xml") {
            Markup::Html
        } else {
            Markup::Xhtml
        }
    }

    /// Its content type. HTML's names the charset: a browser of HTML need not read the XML declaration that names it
    /// \[C:run: RA-2 05.22(07) showed a UTF-8 page of an XHTML type, its charset in the declaration alone, as
    /// windows-1252\].
    #[must_use]
    pub const fn content_type(self) -> &'static str {
        match self {
            Markup::Html => "text/html; charset=utf-8",
            _ => self.media_type(),
        }
    }

    /// Its media type, [`Markup::content_type`] without a parameter.
    #[must_use]
    pub const fn media_type(self) -> &'static str {
        match self {
            Markup::XhtmlMp => "application/vnd.wap.xhtml+xml",
            Markup::Xhtml => "application/xhtml+xml",
            Markup::Html => "text/html",
            Markup::Wml => "text/vnd.wap.wml",
            Markup::Wmlc => "application/vnd.wap.wmlc",
        }
    }

    /// Whether it is XHTML-MP, as any of its types.
    #[must_use]
    pub const fn is_xhtml(self) -> bool {
        matches!(self, Markup::XhtmlMp | Markup::Xhtml | Markup::Html)
    }
}

/// The largest page the XHTML-MP browser takes, in octets: RH-20 04.08 showed pages of 10,000 to 10,241 octets and
/// *Memory full* for 10,500 and more \[C\]; the gateway keeps to 10,000 \[S\].
pub(crate) const XHTML_PAGE_MAX: usize = 10_000;
/// The largest compiled deck the WSP browser takes, in octets: RM-37 03.10 and 04.40 showed decks of 10,000 octets and
/// *File too large to be loaded* for 10,240 and more \[C\].
pub(crate) const WMLC_DECK_MAX: usize = 10_000;
/// The largest file a phone is given unchanged (a tone, an app), in octets \[S\]: about what a Series 40 phone of 2004
/// keeps in one piece. A phone that takes longer ones says so ([`Profile::taking`]).
pub(crate) const FILE_MAX: usize = 256 * 1024;
/// The size the gateway fills a page to, in octets \[S\]: well under either limit, as a page's pictures and links also
/// use the browser's memory; about 4 seconds of GPRS at CS-1.
pub const PAGE_BUDGET: usize = 5_000;
/// The most pieces of a page the gateway writes for a WAP 1.x browser ([`Profile::pieces`]) \[S\]. A browser keeps each
/// text, link and picture of a page as objects of its own, however short. RH-19 03.10 showed 350 lines of a number
/// each and dropped 400, 2,707 octets compiled, without a word; its 06.31 showed 400 and dropped about 700
/// \[C:run\]. The XHTML-MP browsers showed as many as a page of [`PAGE_BUDGET`] holds \[C:run\].
const WMLC_PIECES_MAX: usize = 250;
/// The octets of a browser's room for each piece of such a page \[S\]. NHM-7 06.20, whose session takes 2,800 octets,
/// spends seven or eight of its 760 free memory blocks on a text or a link, whatever its length. With 104 texts, a deck
/// of 1,155 octets, no block is left, and a second of its clock that begins then stops the phone until its watchdog
/// switches it off; with more it says *File too large to be loaded* \[C:run\]. This gives it 69 pieces.
const ROOM_PER_PIECE: usize = 40;
/// The widest picture the gateway sends \[D\]: both browsers draw a 128-pixel picture with its last columns under the
/// scroll bar and crop a wider one without scaling it (measured), so all 120 columns are seen.
pub(crate) const PICTURE_W: u32 = 120;
/// The widest picture for a one-bit screen \[C:run\]: NHM-7 06.20's browser draws a picture's first 83 columns on its
/// 84-pixel screen, unscaled.
pub(crate) const PICTURE_W_TWO_TONE: u32 = 83;
/// The tallest picture the gateway sends \[S\]: a few screens tall when scaled to the screen's width.
pub(crate) const PICTURE_H: u32 = 480;
/// The largest picture the gateway sends, in octets \[S\].
pub(crate) const PICTURE_MAX: usize = 12_000;

/// What the gateway knows of a browser, from its request.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Profile {
    /// Its markup and content type ([`Markup::of`]).
    pub markup: Markup,
    /// The largest page it takes unchanged, in octets.
    pub page_max: usize,
    /// The size a page the gateway writes is filled to, in octets.
    pub budget: usize,
    /// The most pieces of a page the gateway writes (`crate::page`): `WMLC_PIECES_MAX` for a WAP 1.x browser, fewer
    /// for one that takes only short pages, as it has little memory for them either ([`Profile::within`]).
    pub pieces: usize,
    /// What it shows of pictures.
    pub pictures: image::Policy,
    /// The largest body it takes at all, in octets ([`Profile::within`]).
    pub room: usize,
    /// The largest file it is given unchanged (a tone, an app), in octets: `FILE_MAX`, unless its phone takes longer
    /// ones ([`Profile::taking`]).
    pub file_max: usize,
    /// Its `Accept`, lower case (the types it names are passed through).
    pub accept: String,
}

/// The `Accept` the gateway keeps for an app's request ([`is_app`]): the content rules pass its answer as served.
pub const APP_ACCEPT: &str = "*/*";

/// Whether a request with `headers` is an app's (a Java app's `HttpConnection`), not the browser's, so that the content
/// rules leave its answer as served. `wsp_own_accept` is for WSP: whether a session's method names an `Accept` itself
/// rather than taking the session's (a connectionless request, which names every header itself, gives `false`); `None`
/// over HTTP.
///
/// The basis \[C:run\]: the 6220 (RH-20 04.08) and the 5140 (NPL-5 03.17) over the HTTP proxy, the 3220 (RH-37 06.22)
/// over HTTP to the site itself, the 6610i (RM-37 04.40) and the 7250i (NHL-4JX 05.41) over a WSP session. Neither the
/// `User-Agent` nor the UAProf header parts the two (the same for the browser and Java on all but the 5140, whose
/// unsigned app says `UNTRUSTED/1.0`), and `Pragma: no-cache` comes with the browser's Reload as with Java. What does
/// is how each names what it takes. Java asks with no `Accept` (the 3220, the 5140) or `*/*` alone (the others) unless
/// the app sets its own. The browser always names types: over HTTP its page requests carry its `Accept-Charset` and its
/// picture requests name picture types alone, where Java's carry no `Accept-Charset`; over WSP the browser's requests
/// take their `Accept` from the session, where Java names its own.
#[must_use]
pub fn is_app(headers: &[(String, String)], wsp_own_accept: Option<bool>) -> bool {
    let types: Vec<&str> = headers
        .iter()
        .filter(|(n, _)| n.eq_ignore_ascii_case("accept"))
        .flat_map(|(_, v)| v.split(','))
        .map(|t| t.split(';').next().unwrap_or("").trim())
        .filter(|t| !t.is_empty())
        .collect();
    // Java's own Accept: none, or `*/*` alone
    if types.iter().all(|t| *t == "*/*") {
        return true;
    }
    if let Some(own) = wsp_own_accept {
        return own;
    }
    let pictures = types
        .iter()
        .all(|t| t.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("image/")));
    !headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("accept-charset")) && !pictures
}

/// Whether the `Accept` list `a` names the type `t` (parameters ignored; no wildcard counts).
#[must_use]
pub fn accepts(a: &str, t: &str) -> bool {
    a.split(',')
        .any(|x| x.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case(t))
}

impl Profile {
    /// Whether it is an app's: its `Accept` is [`APP_ACCEPT`], which the gateway keeps for an app's request
    /// ([`is_app`]).
    #[must_use]
    pub fn is_app(&self) -> bool {
        self.accept == APP_ACCEPT
    }

    /// Whether it is a browser of HTML that shows pictures: its `Accept` names HTML, neither XHTML type, and a type of
    /// picture (the 9500's \[C:run\]). An app that asks for HTML names no picture.
    #[must_use]
    pub fn shows_html(&self) -> bool {
        self.markup == Markup::Html && self.accept.split(',').any(|t| t.trim_start().starts_with("image/"))
    }

    /// The profile of a browser that sent `accept`, over WSP when `wsp` (markup by [`Markup::of`]).
    #[must_use]
    pub fn of(wsp: bool, accept: &str) -> Profile {
        let a = accept.to_ascii_lowercase();
        let markup = Markup::of(wsp, &a);
        // both families showed GIF, JPEG and WBMP; RH-20 04.08 drew its broken-picture sign for PNG, so a PNG goes as
        // GIF [C]. `*/*` or `image/*` counts as all three (RH-20 06.34 names no picture type, only `*/*`).
        let mut formats = Formats::default();
        let any = a.is_empty() || accepts(&a, "*/*") || accepts(&a, "image/*");
        for (t, f) in [
            ("image/gif", Format::Gif),
            ("image/jpeg", Format::Jpeg),
            ("image/jpg", Format::Jpeg),
            ("image/vnd.wap.wbmp", Format::Wbmp),
        ] {
            if any || accepts(&a, t) {
                formats = formats.with(f);
            }
        }
        if formats == Formats::default() {
            formats = formats.with(Format::Gif);
        }
        // a browser that names WBMP and no JPEG has a one-bit screen [D: NHM-7 06.20's names GIF and WBMP; every
        // browser of a colour screen names JPEG too, or `*/*`]
        let two_tone = formats.has(Format::Wbmp) && !formats.has(Format::Jpeg);
        Profile {
            markup,
            page_max: if wsp { WMLC_DECK_MAX } else { XHTML_PAGE_MAX },
            budget: PAGE_BUDGET,
            pieces: if wsp { WMLC_PIECES_MAX } else { usize::MAX },
            pictures: image::Policy {
                formats,
                max_w: if two_tone { PICTURE_W_TWO_TONE } else { PICTURE_W },
                max_h: PICTURE_H,
                max_bytes: PICTURE_MAX,
                two_tone,
            },
            room: usize::MAX,
            file_max: FILE_MAX,
            accept: a,
        }
    }

    /// This profile for a phone that takes files of up to `file_max` octets, its browser's room allowing.
    #[must_use]
    pub fn taking(mut self, file_max: usize) -> Profile {
        self.file_max = file_max.min(self.room);
        self
    }

    /// This profile for a browser that takes bodies of at most `room` octets, as a WSP session does: the pages and
    /// pictures the gateway makes and the files it passes are kept to it, and a page's pieces to one for every
    /// `ROOM_PER_PIECE` octets of it. A limit above the profile's own changes nothing.
    #[must_use]
    pub fn within(mut self, room: usize) -> Profile {
        self.room = self.room.min(room);
        self.page_max = self.page_max.min(room);
        self.budget = self.budget.min(room);
        self.pieces = self.pieces.min(room / ROOM_PER_PIECE);
        self.pictures.max_bytes = self.pictures.max_bytes.min(room);
        self.file_max = self.file_max.min(room);
        self
    }
}

/// The response from the internet (or the operator's sample of it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Upstream<'a> {
    /// The URL fetched, after any redirections the fetcher followed.
    pub url: &'a str,
    /// The HTTP status.
    pub status: u16,
    /// The `Content-Type` header's whole value.
    pub content_type: &'a str,
    /// The `Content-Encoding`, or empty.
    pub encoding: &'a str,
    /// The `Location`, or empty.
    pub location: &'a str,
    /// The body.
    pub body: &'a [u8],
}

/// The response to the phone.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Answer {
    /// The HTTP status.
    pub status: u16,
    /// The content type.
    pub content_type: String,
    /// Headers besides the type and length (`Location`, `Content-Encoding`).
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
    /// What was done, for the trace: `passed`, `compiled`, `page 2 of 5`, `picture 120x90 image/gif` …
    pub what: String,
}

impl Answer {
    /// An answer with no other headers.
    pub(crate) fn new(status: u16, ct: &str, body: Vec<u8>, what: String) -> Answer {
        Answer {
            status,
            content_type: String::from(ct),
            headers: Vec::new(),
            body,
            what,
        }
    }
}

/// The media type alone, lower case.
pub(crate) fn media(ct: &str) -> String {
    ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase()
}

/// A short page for the phone: `title`, a paragraph per line, and a *Try again* link to `back` when given.
#[must_use]
pub fn notice(p: &Profile, status: u16, title: &str, lines: &[&str], back: Option<&str>) -> Answer {
    let mut blocks: Vec<Block> = lines
        .iter()
        .map(|l| Block::Para(alloc::vec![Inline::Text(String::from(*l))]))
        .collect();
    if let Some(u) = back.and_then(url::for_phone) {
        blocks.push(Block::Para(alloc::vec![Inline::Link(u, String::from("Try again"))]));
    }
    let (ct, body) = render::page(p.markup, title, &blocks, &Nav::default());
    Answer::new(status, ct, body, String::from("notice"))
}
