// SPDX-License-Identifier: MPL-2.0

//! **The internet port's words**: a page's size bound, a request's method, and why the host has no page. A host's fetch
//! applies the bound (`ngfxe-host-fetch`'s `LIMITS`, which the hosted gateway's client uses too); the machine's gateway
//! (`ngfxe-ipnet`'s `inet`) applies it where no host does (a canned internet), and its connections' send buffers hold
//! such a page. With them, the content type a file's name stands for ([`type_of_name`]).
//!
//! The protocol writes [`Method`] and [`Failure`] by variant index, so a variant is only ever appended.

/// A page's octets as served, at most \[S\]; a Symbian phone's files may be longer ([`file_max`]).
pub const PAGE_MAX: usize = 512 * 1024;

/// The longest file a Symbian phone is given, octets \[S\]: an application's installer is often longer than
/// [`PAGE_MAX`], and the phone keeps it in some megabytes of its own or on its memory card.
pub const SYMBIAN_FILE_MAX: usize = 4 * 1024 * 1024;

/// The longest file for the phone whose `User-Agent` is `agent`, where it takes longer ones than every phone does:
/// [`SYMBIAN_FILE_MAX`] for one that names Symbian OS \[C:run: the 7610 04.0421.4 and the 6600 5.53.0 name
/// `SymbianOS/7.0s`\]. The host's fetch and the machine's gateway both ask here, so neither stops what the other lets
/// through.
#[must_use]
pub fn file_max(agent: &[u8]) -> Option<usize> {
    const SYMBIAN: &[u8] = b"symbian";
    agent
        .windows(SYMBIAN.len())
        .any(|w| w.eq_ignore_ascii_case(SYMBIAN))
        .then_some(SYMBIAN_FILE_MAX)
}

/// The content type the extension of the file name (or path) `name` stands for: the pages, the pictures and the files
/// for a phone's other programs, a Java app's two as MIDP 2.0 says a site serves them.
#[must_use]
pub fn type_of_name(name: &str) -> Option<&'static str> {
    const TYPES: [(&[&str], &str); 30] = [
        (&["wml"], "text/vnd.wap.wml"),
        (&["wmlc"], "application/vnd.wap.wmlc"),
        (&["xhtml"], "application/vnd.wap.xhtml+xml"),
        (&["html", "htm"], "text/html"),
        (&["txt"], "text/plain"),
        (&["gif"], "image/gif"),
        (&["jpg", "jpeg"], "image/jpeg"),
        (&["png"], "image/png"),
        (&["wbmp"], "image/vnd.wap.wbmp"),
        (&["bmp"], "image/bmp"),
        (&["mid", "midi"], "audio/midi"),
        (&["amr"], "audio/amr"),
        (&["awb"], "audio/amr-wb"),
        (&["mp3"], "audio/mpeg"),
        (&["aac"], "audio/aac"),
        (&["wav"], "audio/wav"),
        (&["mmf"], "application/vnd.smaf"),
        (&["3gp"], "video/3gpp"),
        (&["mp4"], "video/mp4"),
        (&["rm"], "application/vnd.rn-realmedia"),
        (&["vcf"], "text/x-vcard"),
        (&["vcs"], "text/x-vcalendar"),
        (&["ics"], "text/calendar"),
        (&["nth"], "application/vnd.nok-s40theme"),
        (&["dm"], "application/vnd.oma.drm.message"),
        (&["dcf"], "application/vnd.oma.drm.content"),
        (&["sis"], "application/vnd.symbian.install"),
        (&["sisx"], "x-epoc/x-sisx-app"),
        (&["jad"], "text/vnd.sun.j2me.app-descriptor"),
        (&["jar"], "application/java-archive"),
    ];
    let (_, ext) = name.rsplit_once('.')?;
    TYPES
        .iter()
        .find(|(of, _)| of.iter().any(|e| e.eq_ignore_ascii_case(ext)))
        .map(|&(_, t)| t)
}

/// A request's method.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Method {
    /// GET.
    #[default]
    Get = 0,
    /// HEAD.
    Head = 1,
    /// POST.
    Post = 2,
}

impl Method {
    /// Its name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Head => "HEAD",
            Method::Post => "POST",
        }
    }

    /// The method a saved value names.
    #[must_use]
    pub const fn from_u8(v: u8) -> Option<Method> {
        Some(match v {
            0 => Method::Get,
            1 => Method::Head,
            2 => Method::Post,
            _ => return None,
        })
    }

    /// The method a request names; `None` (not fetched) for any but `GET`, `HEAD` and `POST`.
    #[must_use]
    pub fn of(name: &str) -> Option<Method> {
        Some(match name {
            "GET" => Method::Get,
            "HEAD" => Method::Head,
            "POST" => Method::Post,
            _ => return None,
        })
    }
}

/// Why the host has no page, which the gateway's error page shows.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Failure {
    /// The name does not exist.
    NoSuchName = 1,
    /// The site refused the connection or could not be reached.
    Refused = 2,
    /// No answer in time.
    Timeout = 3,
    /// The page is past the host's bound.
    TooLarge = 4,
    /// Too many redirects.
    Redirects = 5,
    /// The host does not fetch this address (a private one, or a scheme it does not speak).
    Blocked = 6,
    /// The secure connection failed.
    Tls = 7,
    /// The host is busy (a rate limit).
    Busy = 8,
    /// The host has no internet for the phone (none set up, or its hosted gateway not answering).
    Off = 9,
    /// Anything else.
    Other = 10,
}

impl Failure {
    /// Its name, for the trace.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Failure::NoSuchName => "no such name",
            Failure::Refused => "refused",
            Failure::Timeout => "timed out",
            Failure::TooLarge => "too large",
            Failure::Redirects => "too many redirects",
            Failure::Blocked => "blocked",
            Failure::Tls => "TLS failed",
            Failure::Busy => "busy",
            Failure::Off => "no internet",
            Failure::Other => "failed",
        }
    }
}
