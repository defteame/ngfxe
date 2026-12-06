// SPDX-License-Identifier: MPL-2.0

//! Where a registry index (or a manifest) is, as the configuration names it (`NGFXE_IMAGE_SERVER`, `--server`, a
//! frontend's setting): an `http://` or `https://` URL, either the index's own (any `.json`) or a folder's (with
//! `registry.json` added), or a folder on this computer or a share (a path, or a `file://` URL). A folder without
//! `registry.json` is read through its `manifest.json` ([`Source::fallback`]). An index's references resolve against
//! it as a page's links do: a relative path from its folder, an absolute URL as it is. There is no built-in server: an
//! empty setting is none.

use std::fmt;
use std::path::{Path, PathBuf};

use ngfxe_bytes::percent;
use ngfxe_registry::INDEX_NAME;

use crate::manifest::{MANIFEST_NAME, is_http, is_reference};

/// The variable that names the registry (a row of the host's table, `ngfxe_host::roots`).
pub const ENV_VAR: &str = "NGFXE_IMAGE_SERVER";

/// The registry [`ENV_VAR`] names, trimmed; `None` when it is unset or blank.
#[must_use]
pub fn from_env() -> Option<String> {
    let v = ngfxe_host::roots::read_env(ENV_VAR)?;
    Some(v.to_string_lossy().trim().to_owned()).filter(|s| !s.is_empty())
}

/// Where the index or manifest is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// On a server: the manifest's URL.
    Http(String),
    /// In a folder: the manifest's path.
    Dir(PathBuf),
}

/// Where a file a manifest names is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    /// On a server.
    Url(String),
    /// On this computer or a share.
    Path(PathBuf),
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Location::Url(u) => f.write_str(u),
            Location::Path(p) => write!(f, "{}", p.display()),
        }
    }
}

/// `%XX` decoded (a `file://` URL's path), lossily as UTF-8; a bad escape is kept as it is.
fn unescape(s: &str) -> String {
    String::from_utf8_lossy(&percent::decode_lenient(s)).into_owned()
}

/// The path of a `file://` URL (`file:///D:/images` is `D:/images` on Windows; `file:///srv/images` is
/// `/srv/images`; `file://server/share/images` is `//server/share/images`).
fn file_url_path(rest: &str) -> PathBuf {
    let p = unescape(rest);
    let drive = |s: &str| {
        let b = s.as_bytes();
        b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':'
    };
    if drive(&p) {
        PathBuf::from(&p[1..])
    } else if p.starts_with('/') {
        PathBuf::from(p)
    } else {
        PathBuf::from(format!("//{p}"))
    }
}

impl Source {
    /// A source from the configured text.
    ///
    /// # Errors
    /// Empty, a scheme other than `http`, `https` and `file`, or a URL with a space or a control character.
    pub fn parse(text: &str) -> Result<Source, String> {
        let t = text.trim();
        if t.is_empty() {
            return Err("no registry is set (NGFXE_IMAGE_SERVER, --server or Settings › Registries…)".to_owned());
        }
        if is_http(t) {
            if !t.bytes().all(|c| c.is_ascii_graphic()) {
                return Err(format!("`{t}` is not a URL (a space or a character outside ASCII)"));
            }
            let path = t.split(['?', '#']).next().unwrap_or(t);
            let host = path.split_once("://").map_or("", |(_, r)| r);
            if host.is_empty() || host.starts_with('/') {
                return Err(format!("`{t}` names no host"));
            }
            let url = if path.to_ascii_lowercase().ends_with(".json") {
                t.to_owned()
            } else if path.ends_with('/') {
                format!("{path}{INDEX_NAME}")
            } else {
                format!("{path}/{INDEX_NAME}")
            };
            return Ok(Source::Http(url));
        }
        let dir = match t.get(..7).map(str::to_ascii_lowercase).as_deref() {
            Some("file://") => file_url_path(&t[7..]),
            _ if t.contains("://") => {
                return Err(format!(
                    "`{t}`: a registry is an http:// or https:// URL, a file:// URL or a folder"
                ));
            }
            _ => PathBuf::from(t),
        };
        let is_json = dir.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"));
        Ok(Source::Dir(if is_json { dir } else { dir.join(INDEX_NAME) }))
    }

    /// Where the manifest is when the index is not there: a folder's `manifest.json` beside its `registry.json` (an
    /// index named by its own `.json` has none).
    #[must_use]
    pub fn fallback(&self) -> Option<Source> {
        match self {
            Source::Http(u) => u
                .strip_suffix(&format!("/{INDEX_NAME}"))
                .map(|dir| Source::Http(format!("{dir}/{MANIFEST_NAME}"))),
            Source::Dir(p) => (p.file_name().and_then(|n| n.to_str()) == Some(INDEX_NAME))
                .then(|| Source::Dir(p.with_file_name(MANIFEST_NAME))),
        }
    }

    /// The index's signature: its location with `.sig` added.
    #[must_use]
    pub fn signature(&self) -> Location {
        match self {
            Source::Http(u) => {
                let (path, query) = u.split_once('?').map_or((u.as_str(), ""), |(p, q)| (p, q));
                Location::Url(if query.is_empty() {
                    format!("{path}{}", ngfxe_signing::SUFFIX)
                } else {
                    format!("{path}{}?{query}", ngfxe_signing::SUFFIX)
                })
            }
            Source::Dir(p) => {
                let mut s = p.clone().into_os_string();
                s.push(ngfxe_signing::SUFFIX);
                Location::Path(PathBuf::from(s))
            }
        }
    }

    /// The manifest's location.
    #[must_use]
    pub fn manifest(&self) -> Location {
        match self {
            Source::Http(u) => Location::Url(u.clone()),
            Source::Dir(p) => Location::Path(p.clone()),
        }
    }

    /// A reference the manifest holds, resolved against the manifest's location.
    ///
    /// # Errors
    /// The reference is not one a manifest may hold.
    pub fn resolve(&self, reference: &str) -> Result<Location, String> {
        if !is_reference(reference) {
            return Err(format!("`{reference}` is not a reference a manifest may hold"));
        }
        if is_http(reference) {
            return Ok(Location::Url(reference.to_owned()));
        }
        Ok(match self {
            Source::Http(u) => {
                let path = u.split(['?', '#']).next().unwrap_or(u);
                let base = path.rfind('/').map_or(path, |i| &path[..=i]);
                Location::Url(format!("{base}{reference}"))
            }
            Source::Dir(p) => {
                let dir = p
                    .parent()
                    .map_or_else(|| Path::new(".").to_path_buf(), Path::to_path_buf);
                Location::Path(ngfxe_host::files::under(&dir, reference))
            }
        })
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.manifest())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_and_folders_parse() {
        assert_eq!(
            Source::parse("https://objects.example/b/images/").unwrap(),
            Source::Http("https://objects.example/b/images/registry.json".into())
        );
        assert_eq!(
            Source::parse(" http://127.0.0.1:8431/images ").unwrap(),
            Source::Http("http://127.0.0.1:8431/images/registry.json".into())
        );
        let signed = "https://o.example/m.json?X-Sig=abc";
        assert_eq!(Source::parse(signed).unwrap(), Source::Http(signed.into()));
        assert!(Source::parse("").is_err());
        assert!(Source::parse("ftp://h/x").is_err());
        assert!(Source::parse("https:///x").is_err());
        assert!(Source::parse("https://h/a b").is_err());
        assert_eq!(
            Source::parse("D:/pub").unwrap(),
            Source::Dir(PathBuf::from("D:/pub").join("registry.json"))
        );
        assert_eq!(
            Source::parse("/srv/pub/manifest.json").unwrap(),
            Source::Dir(PathBuf::from("/srv/pub/manifest.json"))
        );
        assert_eq!(
            Source::parse("file:///D:/my%20images").unwrap(),
            Source::Dir(PathBuf::from("D:/my images").join("registry.json"))
        );
        assert_eq!(
            Source::parse("file:///srv/pub").unwrap(),
            Source::Dir(PathBuf::from("/srv/pub").join("registry.json"))
        );
        assert_eq!(
            Source::parse("file:///srv/a%+5b").unwrap(),
            Source::Dir(PathBuf::from("/srv/a%+5b").join("registry.json")),
            "an escape's digits take no sign: the escape is kept as it is"
        );
    }

    #[test]
    fn a_folder_falls_back_to_its_manifest_and_an_index_has_its_signature_beside_it() {
        let s = Source::parse("https://files.example/").unwrap();
        assert_eq!(
            s.fallback(),
            Some(Source::Http("https://files.example/manifest.json".into()))
        );
        assert_eq!(
            s.signature(),
            Location::Url("https://files.example/registry.json.sig".into())
        );
        let named = Source::parse("https://files.example/registry-dev.json?x=1").unwrap();
        assert_eq!(named.fallback(), None);
        assert_eq!(
            named.signature(),
            Location::Url("https://files.example/registry-dev.json.sig?x=1".into())
        );
        let d = Source::parse("D:/pub").unwrap();
        assert_eq!(
            d.fallback(),
            Some(Source::Dir(PathBuf::from("D:/pub").join("manifest.json")))
        );
        assert_eq!(
            d.signature(),
            Location::Path(PathBuf::from("D:/pub").join("registry.json.sig"))
        );
    }

    #[test]
    fn references_resolve_against_the_manifest() {
        let s = Source::parse("https://o.example/b/images/manifest.json?sig=1").unwrap();
        assert_eq!(
            s.resolve("x-r3-m2.nor.gz").unwrap(),
            Location::Url("https://o.example/b/images/x-r3-m2.nor.gz".into())
        );
        assert_eq!(
            s.resolve("https://cdn.example/x.gz").unwrap(),
            Location::Url("https://cdn.example/x.gz".into())
        );
        assert!(s.resolve("../x.gz").is_err());
        let d = Source::parse("D:/pub").unwrap();
        assert_eq!(
            d.resolve("sub/x.gz").unwrap(),
            Location::Path(PathBuf::from("D:/pub").join("sub").join("x.gz"))
        );
    }
}
