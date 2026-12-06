// SPDX-License-Identifier: MPL-2.0

//! Java apps offered over the air at `apps.operator`, as operators offered MIDlet suites in 2004: the descriptor at
//! `/<name>.jad`, the archive where `MIDlet-Jar-URL` points, each with its MIDP 2.0 OTA content type. The phone's
//! browser fetches them and its installer checks the signature, which the cable route skips \[C:run\].
//!
//! A `MIDlet-Jar-URL` on another host is rewritten to `/<name>.jar` here \[S\]. A `Nokia-Update` is rewritten to the
//! descriptor's own address: the 5140's installer refuses ("Invalid file") any other, even another path on this host
//! \[C:run, 3.17\]. Nothing else changes: a MIDP 2.0 signature covers the untouched archive, and GPS 1.0.28's manifest
//! names neither attribute (where a manifest names one, the phone decides).
//!
//! **No state**: the suites are server content outside the phone, like the internet port's pages. A session that
//! restores a snapshot offers them again (`--ota-offer`; the app keeps its offers), and a replay's log carries each
//! offer whole.

use alloc::string::String;
use alloc::vec::Vec;

use crate::gate::{Req, Resp};

/// The host name (in [`crate::dns::ZONE`]).
pub const HOST: &str = "apps.operator";
/// The descriptor's content type (MIDP 2.0, OTA provisioning).
pub const JAD_TYPE: &str = "text/vnd.sun.j2me.app-descriptor";
/// The archive's content type (MIDP 2.0, OTA provisioning).
pub const JAR_TYPE: &str = "application/java-archive";
/// Most suites offered at once \[S\].
pub const SUITES_MAX: usize = 8;
/// Largest descriptor, octets \[S\].
pub const JAD_MAX: usize = 16 * 1024;
/// Largest archive, octets \[S\]: the gateway's bound on a body ([`crate::tcp::RECV_MAX`]); GPS 1.0.28's is 127,953.
pub const JAR_MAX: usize = crate::tcp::RECV_MAX;
/// Longest file name, characters \[S\].
pub const NAME_MAX: usize = 64;

/// An offered MIDlet suite.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Suite {
    /// `MIDlet-Name`.
    pub name: String,
    /// `MIDlet-Version`; empty if the descriptor has none.
    pub version: String,
    /// The descriptor's path (`/GPS.jad`).
    pub jad_path: String,
    /// The archive's path.
    pub jar_path: String,
    /// The descriptor as served.
    pub jad: Vec<u8>,
    /// The archive.
    pub jar: Vec<u8>,
}

impl Suite {
    /// The descriptor's URL.
    #[must_use]
    pub fn url(&self) -> String {
        alloc::format!("http://{HOST}{}", self.jad_path)
    }

    /// Name and version, the link text on the home page.
    #[must_use]
    pub fn title(&self) -> String {
        if self.version.is_empty() {
            self.name.clone()
        } else {
            alloc::format!("{} {}", self.name, self.version)
        }
    }
}

/// The offered suites.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Apps {
    /// In the order offered.
    pub suites: Vec<Suite>,
}

/// No suites, for tests.
#[cfg(test)]
pub(crate) static NONE: Apps = Apps { suites: Vec::new() };

/// The value of descriptor attribute `key` (case-sensitive): byte-order mark skipped, lines split at CR, LF or CRLF,
/// first of a repeated key, spaces and tabs trimmed. A copy of `ngfxe-content`'s reader; `tests/tests/copies.rs` holds
/// the two alike.
#[doc(hidden)]
#[must_use]
pub fn attr<'a>(jad: &'a str, key: &str) -> Option<&'a str> {
    let jad = jad.strip_prefix('\u{FEFF}').unwrap_or(jad);
    jad.split(['\r', '\n']).find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.trim_matches([' ', '\t']) == key).then(|| v.trim_matches([' ', '\t']))
    })
}

/// `text` with attribute `key` set to `value`, line endings kept; unchanged if `key` is absent.
fn set_attr(text: &str, key: &str, value: &str) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest
            .find(['\r', '\n'])
            .map_or(rest.len(), |i| i + if rest[i..].starts_with("\r\n") { 2 } else { 1 });
        let (l, next) = rest.split_at(end);
        let body = l.trim_end_matches(['\r', '\n']);
        match body.split_once(':') {
            Some((k, _)) if k.trim_matches([' ', '\t']) == key => {
                out.push_str(&alloc::format!("{key}: {value}{}", &l[body.len()..]));
            }
            _ => out.push_str(l),
        }
        rest = next;
    }
    out
}

/// `s` as a file name: its first [`NAME_MAX`] characters, each other than a letter, digit, `.`, `-` or `_` made `-`.
fn file_name(s: &str) -> String {
    s.chars()
        .take(NAME_MAX)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect()
}

impl Apps {
    /// Offers the suite of descriptor `jad` and archive `jar`, replacing one of the same `MIDlet-Name`; returns the
    /// descriptor's URL.
    ///
    /// # Errors
    ///
    /// Why the suite was refused: a descriptor that is not UTF-8 or lacks `MIDlet-Name`, `MIDlet-Jar-URL` or
    /// `MIDlet-Jar-Size`; an archive that is not a ZIP file (`PK`) or not that size; either too large; too many suites.
    pub fn offer(&mut self, jad: &[u8], jar: &[u8]) -> Result<String, String> {
        if jad.len() > JAD_MAX {
            return Err(alloc::format!(
                "its descriptor is {} octets (at most {JAD_MAX})",
                jad.len()
            ));
        }
        if jar.len() > JAR_MAX {
            return Err(alloc::format!(
                "its archive is {} octets (at most {JAR_MAX})",
                jar.len()
            ));
        }
        let Ok(text) = core::str::from_utf8(jad) else {
            return Err(String::from("its descriptor is not text (UTF-8)"));
        };
        // served without a byte-order mark
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let Some(name) = attr(text, "MIDlet-Name").filter(|n| !n.is_empty()) else {
            return Err(String::from("its descriptor names no suite (MIDlet-Name)"));
        };
        let Some(jar_url) = attr(text, "MIDlet-Jar-URL").filter(|u| !u.is_empty()) else {
            return Err(alloc::format!(
                "{name}: its descriptor names no archive (MIDlet-Jar-URL)"
            ));
        };
        match attr(text, "MIDlet-Jar-Size").map(str::parse::<usize>) {
            Some(Ok(n)) if n == jar.len() => {}
            Some(Ok(n)) => {
                return Err(alloc::format!(
                    "{name}: its descriptor's MIDlet-Jar-Size is {n}, its archive {} octets",
                    jar.len()
                ));
            }
            _ => return Err(alloc::format!("{name}: its descriptor has no MIDlet-Jar-Size")),
        }
        if !jar.starts_with(b"PK") {
            return Err(alloc::format!("{name}: its archive is not a JAR (a ZIP file)"));
        }
        let base = file_name(name);
        let jad_path = alloc::format!("/{base}.jad");
        let here = alloc::format!("http://{HOST}/");
        let mut out = String::from(text);
        let jar_path = if !jar_url.contains("://") {
            alloc::format!("/{}", jar_url.trim_start_matches('/'))
        } else if let Some(p) = jar_url.strip_prefix(here.as_str()) {
            alloc::format!("/{p}")
        } else {
            let path = alloc::format!("/{base}.jar");
            out = set_attr(&out, "MIDlet-Jar-URL", &alloc::format!("http://{HOST}{path}"));
            path
        };
        if attr(text, "Nokia-Update").is_some() {
            out = set_attr(&out, "Nokia-Update", &alloc::format!("http://{HOST}{jad_path}"));
        }
        let jad_out = out.into_bytes();
        let s = Suite {
            name: String::from(name),
            version: String::from(attr(text, "MIDlet-Version").unwrap_or("")),
            jad_path,
            jar_path,
            jad: jad_out,
            jar: Vec::from(jar),
        };
        let url = s.url();
        if let Some(old) = self.suites.iter_mut().find(|o| o.name == s.name) {
            *old = s;
        } else if self.suites.len() >= SUITES_MAX {
            return Err(alloc::format!("{name}: {SUITES_MAX} suites are offered already"));
        } else {
            self.suites.push(s);
        }
        Ok(url)
    }

    /// Answers a GET or HEAD for [`HOST`] with a suite's descriptor or archive; `None` for anything else.
    #[must_use]
    pub fn serve(&self, r: &Req) -> Option<Resp> {
        let (_, path) = crate::gate::split(&r.url);
        let path = path.split('?').next().unwrap_or("/");
        if r.method != "GET" && r.method != "HEAD" {
            return None;
        }
        let (ty, body, what) = self.suites.iter().find_map(|s| {
            if path == s.jad_path {
                Some((JAD_TYPE, &s.jad, alloc::format!("{}: its descriptor", s.title())))
            } else if path == s.jar_path {
                Some((JAR_TYPE, &s.jar, alloc::format!("{}: its archive", s.title())))
            } else {
                None
            }
        })?;
        let mut a = Resp::ok(ty, if r.method == "HEAD" { Vec::new() } else { body.clone() });
        a.what = what;
        Some(a)
    }

    /// The home page's links: each suite's title and descriptor URL, in the order offered.
    #[must_use]
    pub fn links(&self) -> Vec<(String, String)> {
        self.suites.iter().map(|s| (s.title(), s.url())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JAD: &str =
        "MIDlet-Name: GPS\r\nMIDlet-Version: 1.0.28\r\nMIDlet-Jar-URL: GPS_V1_0_28.jar\r\nMIDlet-Jar-Size: 6\r\n";

    fn get(url: &str) -> Req {
        Req {
            method: String::from("GET"),
            url: String::from(url),
            headers: Vec::new(),
            content_type: String::new(),
            body: Vec::new(),
        }
    }

    /// A relative archive is served beside the descriptor, each with its type.
    #[test]
    fn a_suite_is_served_where_its_descriptor_points() {
        let mut a = Apps::default();
        let url = a.offer(JAD.as_bytes(), b"PK\x03\x04ab").expect("offered");
        assert_eq!(url, "http://apps.operator/GPS.jad");
        let d = a.serve(&get("http://apps.operator/GPS.jad")).expect("the descriptor");
        assert_eq!(
            (d.status, d.content_type.as_str(), &d.body[..]),
            (200, JAD_TYPE, JAD.as_bytes())
        );
        let j = a
            .serve(&get("http://apps.operator/GPS_V1_0_28.jar"))
            .expect("the archive");
        assert_eq!((j.content_type.as_str(), &j.body[..]), (JAR_TYPE, &b"PK\x03\x04ab"[..]));
        assert!(a.serve(&get("http://apps.operator/other.jar")).is_none());
        assert_eq!(a.links(), [(String::from("GPS 1.0.28"), url)]);
    }

    /// An archive on another host: `MIDlet-Jar-URL` is rewritten to this host, the other lines kept.
    #[test]
    fn an_archive_elsewhere_is_served_here() {
        let jad = JAD.replace("GPS_V1_0_28.jar", "http://example.com/x/GPS.jar");
        let mut a = Apps::default();
        a.offer(jad.as_bytes(), b"PK\x03\x04ab").expect("offered");
        let d = a.serve(&get("http://apps.operator/GPS.jad")).expect("the descriptor");
        assert_eq!(
            core::str::from_utf8(&d.body).unwrap(),
            JAD.replace("GPS_V1_0_28.jar", "http://apps.operator/GPS.jar")
        );
        assert!(a.serve(&get("http://apps.operator/GPS.jar")).is_some());
    }

    /// A `Nokia-Update` naming another address is rewritten to the descriptor's own.
    #[test]
    fn the_update_address_is_the_descriptors_own() {
        let jad = alloc::format!("{JAD}Nokia-Update: http://example.com/real_update/GPS.jad\r\n");
        let mut a = Apps::default();
        a.offer(jad.as_bytes(), b"PK\x03\x04ab").expect("offered");
        let d = a.serve(&get("http://apps.operator/GPS.jad")).expect("the descriptor");
        assert_eq!(
            core::str::from_utf8(&d.body).unwrap(),
            alloc::format!("{JAD}Nokia-Update: http://apps.operator/GPS.jad\r\n")
        );
    }

    /// A byte-order mark is dropped; with CR line ends the rewritten line keeps its end, the rest byte for byte.
    #[test]
    fn a_descriptor_with_a_byte_order_mark_is_offered() {
        let jad = JAD
            .replace("GPS_V1_0_28.jar", "http://example.com/GPS.jar")
            .replace("\r\n", "\r");
        let mut a = Apps::default();
        let url = a
            .offer(alloc::format!("\u{FEFF}{jad}").as_bytes(), b"PK\x03\x04ab")
            .expect("offered");
        assert_eq!(url, "http://apps.operator/GPS.jad");
        let d = a.serve(&get(&url)).expect("the descriptor");
        assert_eq!(
            core::str::from_utf8(&d.body).unwrap(),
            jad.replace("http://example.com/GPS.jar", "http://apps.operator/GPS.jar")
        );
    }

    /// Refusals: a size that is not the archive's, an archive that is not a ZIP file, no name.
    #[test]
    fn a_suite_that_does_not_add_up_is_refused() {
        let mut a = Apps::default();
        let why = a.offer(JAD.as_bytes(), b"PK\x03\x04abc").unwrap_err();
        assert!(why.contains("MIDlet-Jar-Size is 6, its archive 7 octets"), "{why}");
        let why = a.offer(JAD.as_bytes(), b"NOTZIP").unwrap_err();
        assert!(why.contains("not a JAR"), "{why}");
        let why = a.offer(b"MIDlet-Version: 1\n", b"PK").unwrap_err();
        assert!(why.contains("names no suite"), "{why}");
        assert!(a.suites.is_empty());
    }
}
