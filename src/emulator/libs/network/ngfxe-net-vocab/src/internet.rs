// SPDX-License-Identifier: MPL-2.0

//! **The internet port's words**: a page's size bound, a request's method, and why the host has no page. A host's fetch
//! applies the bound (`ngfxe-host-fetch`'s `LIMITS`, which the hosted gateway's client uses too); the machine's gateway
//! (`ngfxe-ipnet`'s `inet`) applies it where no host does (a canned internet), and its connections' send buffers hold
//! such a page.
//!
//! The protocol writes [`Method`] and [`Failure`] by variant index, so a variant is only ever appended.

/// A page's octets as served, at most \[S\].
pub const PAGE_MAX: usize = 512 * 1024;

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
