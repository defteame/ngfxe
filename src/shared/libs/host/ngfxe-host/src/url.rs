// SPDX-License-Identifier: MPL-2.0

//! A URL's authority, found as every reader of one finds it (RFC 3986 §3.2): the scheme before the first `://`, the
//! authority up to the first `/`, `?` or `#` after it, the user information before the authority's last `@`, the host
//! and port after it.
//!
//! Nothing is decoded, lowered or checked, and the host and port are not split: the schemes a reader takes, a host's
//! form (brackets, a trailing dot, its case), where its port starts and what one may be, and whether user information
//! is refused are each reader's own rules (the fetcher's hop, a site, a canned page's key, a registry's host, an
//! origin). The one shared rule is which hosts a configured `http://` origin may name: [`is_loopback_host`].

/// A URL around its authority: every part a slice of the URL, as written.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Authority<'a> {
    /// The scheme, when the URL has a `://`: what comes before the first one.
    pub scheme: Option<&'a str>,
    /// The whole authority, its user information included.
    pub raw: &'a str,
    /// The user information: what comes before the authority's last `@`.
    pub userinfo: Option<&'a str>,
    /// The host and its port: what comes after the authority's last `@`, else the whole authority.
    pub host_port: &'a str,
    /// What follows the authority: its path, query and fragment, from the first `/`, `?` or `#`.
    pub rest: &'a str,
}

impl<'a> Authority<'a> {
    /// `url` split around its authority. A URL with no `://` is read as an authority and what follows it, with no
    /// scheme: a reader that needs a scheme refuses it by [`Authority::scheme`].
    #[must_use]
    pub fn of(url: &'a str) -> Authority<'a> {
        let (scheme, after) = match url.split_once("://") {
            Some((s, r)) => (Some(s), r),
            None => (None, url),
        };
        let (raw, rest) = after.split_at(after.find(['/', '?', '#']).unwrap_or(after.len()));
        let (userinfo, host_port) = match raw.rsplit_once('@') {
            Some((u, h)) => (Some(u), h),
            None => (None, raw),
        };
        Authority {
            scheme,
            raw,
            userinfo,
            host_port,
            rest,
        }
    }
}

/// Whether `host`, as a configured origin writes it (lower case, an IPv6 address in brackets), is this computer:
/// exactly `127.0.0.1`, `localhost` or `[::1]`. The app's environment files and the gateway take an `http://` origin
/// only on these.
///
/// Wider sets judge other things: the fetch guard's loopback switch passes any `127.0.0.0/8` or `::1` address where it
/// connects; ngfxe-images skips the proxy for any `127.` host; the updater's test server takes `localhost` in any case.
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_is_split_around_its_authority() {
        assert_eq!(
            Authority::of("https://User:pw@WAP.Example:8080/a/b?q=1#f"),
            Authority {
                scheme: Some("https"),
                raw: "User:pw@WAP.Example:8080",
                userinfo: Some("User:pw"),
                host_port: "WAP.Example:8080",
                rest: "/a/b?q=1#f",
            }
        );
        // the authority ends at the first of /, ? and #, whichever comes first
        assert_eq!(Authority::of("http://host?q/x").rest, "?q/x");
        assert_eq!(Authority::of("http://host#f/x").rest, "#f/x");
        assert_eq!(Authority::of("http://host").rest, "");
        // the last @ ends the user information; brackets and a trailing dot are kept as written
        let a = Authority::of("http://a@b@[::1]:80/");
        assert_eq!((a.userinfo, a.host_port), (Some("a@b"), "[::1]:80"));
        assert_eq!(Authority::of("http://wap.example.:80").host_port, "wap.example.:80");
        // the first :// ends the scheme; none, and the whole is an authority and what follows it
        assert_eq!(Authority::of("ftp://x://y").scheme, Some("ftp"));
        let bare = Authority::of("2.28.44.4:8080/a");
        assert_eq!((bare.scheme, bare.host_port, bare.rest), (None, "2.28.44.4:8080", "/a"));
        // an empty authority is empty, not refused
        let empty = Authority::of("http:///path");
        assert_eq!(
            (empty.raw, empty.userinfo, empty.host_port, empty.rest),
            ("", None, "", "/path")
        );
        // an @ after the authority is the path's
        assert_eq!(Authority::of("http://host/a@b").userinfo, None);
    }

    #[test]
    fn loopback_is_three_hosts_as_an_origin_writes_them() {
        for h in ["127.0.0.1", "localhost", "[::1]"] {
            assert!(is_loopback_host(h), "{h}");
        }
        for h in [
            "127.0.0.2",
            "localhost.evil.example",
            "LOCALHOST",
            "::1",
            "",
            "127.0.0.1:80",
        ] {
            assert!(!is_loopback_host(h), "{h}");
        }
    }
}
