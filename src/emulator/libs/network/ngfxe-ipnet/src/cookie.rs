// SPDX-License-Identifier: MPL-2.0

//! The gateway's cookie jar, one per phone (RFC 6265's storage model, simplified). The gateway, not the phone, keeps
//! what sites set and sends it with each request upstream: a WSP browser has no cookies, and the gateway's links all
//! come back through it. It reads `Domain` (without it, host-only), `Path` (without it, the request path's directory),
//! `Secure` (sent only over `https`, which the gateway speaks upstream) and `Max-Age` ≤ 0 (removes). `Expires` is not
//! read (the jar has no date), so a cookie lasts as long as the machine's state \[S\]. A cookie past [`COOKIE_MAX`] is
//! not kept; past [`JAR_MAX`] cookies the oldest goes. Saved in `net.ip` ([`crate::state`]).

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_transcode::url;

/// Cookies kept at most \[S\].
pub const JAR_MAX: usize = 64;
/// The largest cookie kept, name and value together \[S\] (RFC 6265 §6.1's minimum for a user agent).
pub const COOKIE_MAX: usize = 4096;

/// One cookie.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Cookie {
    /// Its name.
    pub name: String,
    /// Its value.
    pub value: String,
    /// Its domain (lower case, no leading dot).
    pub domain: String,
    /// Its path.
    pub path: String,
    /// Sent only to the exact host (no `Domain` attribute).
    pub host_only: bool,
    /// Sent only over `https`.
    pub secure: bool,
}

/// The jar.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Jar {
    /// The cookies, oldest first.
    pub cookies: Vec<Cookie>,
}

/// RFC 6265 §5.1.3: `host` domain-matches `domain`.
fn domain_match(host: &str, domain: &str) -> bool {
    host == domain
        || (host.len() > domain.len()
            && host.ends_with(domain)
            && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
}

/// RFC 6265 §5.1.4: `path` path-matches the cookie's `cp`.
fn path_match(path: &str, cp: &str) -> bool {
    path == cp || (path.starts_with(cp) && (cp.ends_with('/') || path.as_bytes().get(cp.len()) == Some(&b'/')))
}

/// RFC 6265 §5.1.4: the default path of a request path.
fn default_path(path: &str) -> String {
    match path.rfind('/') {
        Some(0) | None => String::from("/"),
        Some(i) => String::from(&path[..i]),
    }
}

impl Jar {
    /// Stores a `Set-Cookie` value from the response to `from` (an absolute URL).
    pub fn set(&mut self, from: &str, set_cookie: &str) {
        let Some(u) = url::parse(from) else { return };
        let host = u.host();
        let mut parts = set_cookie.split(';');
        let Some((name, value)) = parts.next().and_then(|nv| nv.split_once('=')) else {
            return;
        };
        let (name, value) = (name.trim(), value.trim().trim_matches('"'));
        if name.is_empty() || name.len() + value.len() > COOKIE_MAX {
            return;
        }
        let mut c = Cookie {
            name: String::from(name),
            value: String::from(value),
            domain: host.clone(),
            path: default_path(if u.path.is_empty() { "/" } else { u.path }),
            host_only: true,
            secure: false,
        };
        let mut remove = false;
        for a in parts {
            let (k, v) = a.split_once('=').unwrap_or((a, ""));
            let (k, v) = (k.trim(), v.trim());
            if k.eq_ignore_ascii_case("domain") {
                let d = v.trim_start_matches('.').to_ascii_lowercase();
                if d.is_empty() {
                    continue;
                }
                if !domain_match(&host, &d) {
                    return; // RFC 6265 §5.3 step 6: a domain the host is not in
                }
                c.domain = d;
                c.host_only = false;
            } else if k.eq_ignore_ascii_case("path") {
                if v.starts_with('/') {
                    c.path = String::from(v);
                }
            } else if k.eq_ignore_ascii_case("secure") {
                c.secure = true;
            } else if k.eq_ignore_ascii_case("max-age") {
                remove = v.trim().starts_with('-') || v.trim() == "0";
            }
        }
        self.cookies
            .retain(|o| !(o.name == c.name && o.domain == c.domain && o.path == c.path));
        if !remove {
            if self.cookies.len() >= JAR_MAX {
                self.cookies.remove(0);
            }
            self.cookies.push(c);
        }
    }

    /// The `Cookie` header for a request to `to` (an absolute URL), if any cookie goes: longer paths first, then the
    /// older (RFC 6265 §5.4).
    #[must_use]
    pub fn header(&self, to: &str) -> Option<String> {
        let u = url::parse(to)?;
        let host = u.host();
        let https = u.scheme.eq_ignore_ascii_case("https");
        let path = if u.path.is_empty() { "/" } else { u.path };
        let mut go: Vec<&Cookie> = self
            .cookies
            .iter()
            .filter(|c| {
                (if c.host_only {
                    host == c.domain
                } else {
                    domain_match(&host, &c.domain)
                }) && path_match(path, &c.path)
                    && (!c.secure || https)
            })
            .collect();
        if go.is_empty() {
            return None;
        }
        go.sort_by_key(|c| core::cmp::Reverse(c.path.len()));
        let mut s = String::new();
        for (i, c) in go.iter().enumerate() {
            if i > 0 {
                s.push_str("; ");
            }
            s.push_str(&c.name);
            s.push('=');
            s.push_str(&c.value);
        }
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookies_follow_their_domain_path_and_scheme() {
        let mut j = Jar::default();
        j.set("https://www.ex.org/a/b", "sid=1; Path=/; Secure; HttpOnly");
        j.set("https://www.ex.org/a/b", "pref=x");
        j.set("https://www.ex.org/", "wide=2; Domain=.ex.org");
        j.set("https://www.ex.org/", "evil=3; Domain=other.org");
        assert_eq!(j.cookies.len(), 3);
        assert_eq!(
            j.header("https://www.ex.org/a/c").as_deref(),
            Some("pref=x; sid=1; wide=2")
        );
        assert_eq!(
            j.header("http://www.ex.org/a/c").as_deref(),
            Some("pref=x; wide=2"),
            "Secure: https only"
        );
        assert_eq!(j.header("https://img.ex.org/").as_deref(), Some("wide=2"));
        assert_eq!(j.header("https://ex.org.evil/").as_deref(), None);
        j.set("https://www.ex.org/", "sid=; Path=/; Max-Age=0");
        assert_eq!(j.header("https://www.ex.org/").as_deref(), Some("wide=2"));
        for k in 0..100 {
            j.set("http://x.org/", &alloc::format!("c{k}=v"));
        }
        assert_eq!(j.cookies.len(), JAR_MAX);
    }
}
