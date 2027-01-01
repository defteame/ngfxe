// SPDX-License-Identifier: MPL-2.0

//! The desktop app's registries as the person keeps them: `registries.toml` in the configuration folder, listed in the
//! order they are asked ([`super::premade`] reads them).
//!
//! - ngfxe's own is always in it, once: its address the build's ([`super::premade::Defaults`]), off until the person
//!   turns it on (`enabled` left out: not chosen yet, which the banner offering it asks), turned off but never removed.
//!   A `code` key is ignored, and the next write drops it.
//! - The ones the person added, by address (an http(s) URL of an index or its folder, or a folder on this computer):
//!   each on or off, removed, moved; the key its index is held to (`key`, 64 hex digits: given when added, or pinned
//!   the first time its index came signed).
//! - The banner offering ngfxe's registry: `banner = "closed"` once it is closed, for good.

use std::path::{Path, PathBuf};

use ngfxe_host::url::{Authority, is_loopback_host};
use ngfxe_images::source::Source;
use ngfxe_signing::PublicKey;
use serde::{Deserialize, Serialize};

use crate::native::folders::write_atomic;

/// The file's name.
pub const FILE: &str = "registries.toml";

/// ngfxe's own registry's id (a change names the others by their address).
pub const NGFXE: &str = "ngfxe";

/// `banner` once the banner is closed.
const BANNER_CLOSED: &str = "closed";

/// One registry as it is kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// ngfxe's own: its address the build's (`url` left empty).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub ngfxe: bool,
    /// Its address (another's).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// On or off; left out: ngfxe's not chosen yet (off), another's on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The public key its index is held to (hex); empty: none yet.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
}

impl Kept {
    /// What a change names it by: [`NGFXE`], else its address.
    #[must_use]
    pub fn id(&self) -> &str {
        if self.ngfxe { NGFXE } else { &self.url }
    }

    /// Whether it is asked: ngfxe's once turned on, another's unless turned off.
    #[must_use]
    pub fn on(&self) -> bool {
        if self.ngfxe {
            self.enabled == Some(true)
        } else {
            self.enabled != Some(false)
        }
    }

    /// The key its index is held to, when one is kept and reads.
    #[must_use]
    pub fn key(&self) -> Option<PublicKey> {
        PublicKey::parse(&self.key.trim().to_ascii_lowercase()).ok()
    }
}

/// `registries.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct File {
    /// [`BANNER_CLOSED`], or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    banner: String,
    /// The registries, in order.
    #[serde(default, rename = "registry")]
    registries: Vec<Kept>,
}

/// The registries as kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registries {
    path: PathBuf,
    /// The banner that offers ngfxe's registry closed.
    pub banner_closed: bool,
    list: Vec<Kept>,
}

impl Registries {
    /// The list kept in the configuration folder `config`: `registries.toml`, else ngfxe's registry alone, not chosen
    /// yet.
    #[must_use]
    pub fn load(config: &Path) -> Registries {
        let path = config.join(FILE);
        let f = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| toml::from_str::<File>(&t).ok())
            .unwrap_or_default();
        let mut r = Registries {
            path,
            banner_closed: f.banner.trim() == BANNER_CLOSED,
            list: Vec::new(),
        };
        for k in f.registries {
            r.take(k);
        }
        if !r.list.iter().any(|k| k.ngfxe) {
            r.list.insert(
                0,
                Kept {
                    ngfxe: true,
                    ..Kept::default()
                },
            );
        }
        r
    }

    /// A row read, unless it repeats one or names nothing: ngfxe's once, another's once by its address.
    fn take(&mut self, mut k: Kept) {
        k.url = k.url.trim().to_owned();
        let repeat = if k.ngfxe {
            k.url.clear();
            self.list.iter().any(|o| o.ngfxe)
        } else {
            k.url.is_empty() || self.find(&k.url).is_some()
        };
        if !repeat {
            self.list.push(k);
        }
    }

    /// The registries, in the order they are asked.
    #[must_use]
    pub fn list(&self) -> &[Kept] {
        &self.list
    }

    /// ngfxe's own.
    #[must_use]
    pub fn ngfxe(&self) -> &Kept {
        self.list.iter().find(|k| k.ngfxe).unwrap_or(&self.list[0])
    }

    fn ngfxe_mut(&mut self) -> &mut Kept {
        let at = self.list.iter().position(|k| k.ngfxe).unwrap_or(0);
        &mut self.list[at]
    }

    /// A registry by its id ([`Kept::id`]).
    #[must_use]
    pub fn find(&self, id: &str) -> Option<&Kept> {
        self.list.iter().find(|k| k.id() == id)
    }

    fn at(&self, id: &str) -> Result<usize, String> {
        self.list
            .iter()
            .position(|k| k.id() == id)
            .ok_or_else(|| format!("no registry {id} is listed"))
    }

    /// ngfxe's registry turned on or off.
    pub fn set_ngfxe(&mut self, on: bool) {
        self.ngfxe_mut().enabled = Some(on);
    }

    /// Whether `url` can be a registry's address here. A phone or tablet (`device`) has no folder a person would type: an
    /// address without `https://` is a slip there, but for `http://` to a server on the device itself.
    ///
    /// # Errors
    /// Why not.
    fn addressed(url: &str, device: bool) -> Result<(), String> {
        let at = Authority::of(url);
        let host = at.host_port.split_once(':').map_or(at.host_port, |(h, _)| h);
        let own = |scheme: &str| scheme.eq_ignore_ascii_case("http") && is_loopback_host(host);
        if device && !at.scheme.is_some_and(|s| s.eq_ignore_ascii_case("https") || own(s)) {
            return Err("A registry's address begins with https://".to_owned());
        }
        Source::parse(url).map(|_| ())
    }

    /// A registry added last, on: its address, and the key its index must be signed by (hex; empty: the key it is first
    /// signed by is pinned). `ngfxe`: ngfxe's own address, which is not added again.
    ///
    /// # Errors
    /// An address that reads as none, one already listed, or a key that is not one.
    pub fn add(&mut self, url: &str, key: &str, ngfxe: &str) -> Result<(), String> {
        let url = url.trim();
        Self::addressed(url, cfg!(target_os = "android"))?;
        if url == ngfxe || self.find(url).is_some() {
            return Err(format!("{url} is listed already"));
        }
        // a key as people copy it: either case
        let key = key.trim().to_ascii_lowercase();
        if !key.is_empty() {
            PublicKey::parse(&key).map_err(|e| format!("the key: {e}"))?;
        }
        self.list.push(Kept {
            url: url.to_owned(),
            enabled: Some(true),
            key,
            ..Kept::default()
        });
        Ok(())
    }

    /// A registry the person added, removed.
    ///
    /// # Errors
    /// ngfxe's own (it is turned off instead), or one not listed.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let at = self.at(id)?;
        if self.list[at].ngfxe {
            return Err("ngfxe's registry is turned off, not removed".to_owned());
        }
        self.list.remove(at);
        Ok(())
    }

    /// A registry turned on or off.
    ///
    /// # Errors
    /// One not listed.
    pub fn set_enabled(&mut self, id: &str, on: bool) -> Result<(), String> {
        let at = self.at(id)?;
        self.list[at].enabled = Some(on);
        Ok(())
    }

    /// A registry moved to place `to` (0: asked first; past the end: last).
    ///
    /// # Errors
    /// One not listed.
    pub fn move_to(&mut self, id: &str, to: usize) -> Result<(), String> {
        let at = self.at(id)?;
        let k = self.list.remove(at);
        let to = to.min(self.list.len());
        self.list.insert(to, k);
        Ok(())
    }

    /// The key a registry's index came signed by, pinned where none is kept: whether it was.
    pub fn pin(&mut self, id: &str, key: &PublicKey) -> bool {
        match self.list.iter_mut().find(|k| k.id() == id && !k.ngfxe) {
            Some(k) if k.key.trim().is_empty() => {
                k.key = key.hex();
                true
            }
            _ => false,
        }
    }

    /// The banner closed (`false`) or offered again (`true`).
    pub fn set_banner(&mut self, offered: bool) {
        self.banner_closed = !offered;
    }

    /// The file it is kept in.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `registries.toml` written.
    ///
    /// # Errors
    /// The file system's error.
    pub fn write(&self) -> Result<(), String> {
        let text = toml::to_string(&File {
            banner: if self.banner_closed {
                BANNER_CLOSED.to_owned()
            } else {
                String::new()
            },
            registries: self.list.clone(),
        })
        .map_err(|e| e.to_string())?;
        let head = "# ngfxe: the registries flash images are listed and downloaded from, in the order they are asked -- \
                    ngfxe's own (its address the build's, off until turned on), the ones added by their address (on \
                    or off, the key each index is held to); whether the banner offering ngfxe's was closed. \
                    NGFXE_IMAGE_SERVER names one that wins over them all.\n";
        write_atomic(&self.path, format!("{head}{text}").as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    #[test]
    fn a_device_takes_no_address_without_https() {
        let ok = |url, device| Registries::addressed(url, device).is_ok();
        for url in [
            "nonsense",
            "r.example",
            "/sdcard/images",
            "file:///sdcard/images",
            "http://r.example/",
        ] {
            assert!(!ok(url, true), "{url}");
            assert!(
                ok(url, false),
                "{url}: a computer's folder, or its own network's server"
            );
        }
        assert!(ok("https://r.example/", true) && ok("HTTPS://r.example/", true));
        assert!(
            ok("http://127.0.0.1:8080/registry.json", true) && ok("http://localhost/", true),
            "a server on the device itself"
        );
        assert!(!ok("https:///images", true), "no host");
        assert_eq!(
            Registries::addressed("nonsense", true).unwrap_err(),
            "A registry's address begins with https://"
        );
    }

    #[test]
    fn ngfxe_is_listed_once_off_until_chosen_and_the_others_are_added_moved_and_removed() {
        let scratch = TempDir::new("registries-list").unwrap();
        let d = scratch.path();
        let mut r = Registries::load(d);
        assert_eq!(r.list().len(), 1);
        assert!(r.ngfxe().ngfxe && !r.ngfxe().on() && r.ngfxe().enabled.is_none());
        r.add(
            "https://r.example/registry.json",
            "",
            "https://files.ngfxe.com/registry.json",
        )
        .unwrap();
        r.add("D:/my images", &"AB".repeat(32), "").unwrap();
        assert!(
            r.add("https://r.example/registry.json", "", "").is_err(),
            "listed already"
        );
        assert!(
            r.add(
                "https://files.ngfxe.com/registry.json",
                "",
                "https://files.ngfxe.com/registry.json"
            )
            .is_err()
        );
        assert!(r.add("https://x.example/", "not a key", "").is_err());
        assert!(r.add("  ", "", "").is_err());
        assert_eq!(r.find("D:/my images").unwrap().key, "ab".repeat(32));
        assert!(r.remove(NGFXE).is_err(), "ngfxe's is turned off, never removed");
        r.move_to("D:/my images", 0).unwrap();
        r.set_enabled("https://r.example/registry.json", false).unwrap();
        r.set_ngfxe(true);
        r.set_banner(false);
        let ids: Vec<&str> = r.list().iter().map(Kept::id).collect();
        assert_eq!(ids, ["D:/my images", NGFXE, "https://r.example/registry.json"]);
        let key = PublicKey::from_bytes([7; 32]);
        assert!(r.pin("https://r.example/registry.json", &key));
        assert!(
            !r.pin("https://r.example/registry.json", &PublicKey::from_bytes([8; 32])),
            "pinned once"
        );
        assert!(!r.pin("D:/my images", &key), "a key given is kept");
        r.write().unwrap();
        let back = Registries::load(d);
        assert_eq!(back, r);
        assert!(back.banner_closed && back.ngfxe().on());
        assert!(!back.find("https://r.example/registry.json").unwrap().on());
        r.remove("D:/my images").unwrap();
        assert_eq!(r.list().len(), 2);
    }

    /// An `images.toml` is not read: with no `registries.toml`, the list is ngfxe's registry alone, not chosen yet, its
    /// banner offered.
    #[test]
    fn an_images_toml_beside_it_is_not_read() {
        let scratch = TempDir::new("registries-images-toml").unwrap();
        let d = scratch.path();
        std::fs::write(
            d.join("images.toml"),
            "server = \"D:/my images\"\nenabled = true\nbanner = \"closed\"\ncode = \"c\"\n",
        )
        .unwrap();
        let r = Registries::load(d);
        assert_eq!(r.list().iter().map(Kept::id).collect::<Vec<_>>(), [NGFXE]);
        assert!(!r.banner_closed && r.ngfxe().enabled.is_none());
    }

    /// A `code` kept with ngfxe's registry is not read, and the next write drops it; the rest of the file is kept.
    #[test]
    fn an_access_code_an_earlier_build_kept_is_dropped_at_the_next_write() {
        let scratch = TempDir::new("registries-old-code").unwrap();
        let d = scratch.path();
        std::fs::write(
            d.join(FILE),
            "[[registry]]\nngfxe = true\nenabled = true\ncode = \"s3cret\"\n",
        )
        .unwrap();
        let mut r = Registries::load(d);
        assert!(r.ngfxe().on(), "the rest of it read");
        r.set_banner(false);
        r.write().unwrap();
        let text = std::fs::read_to_string(d.join(FILE)).unwrap();
        assert!(!text.contains("s3cret") && !text.contains("code ="), "{text}");
        assert!(Registries::load(d).ngfxe().on(), "{text}");
    }
}
