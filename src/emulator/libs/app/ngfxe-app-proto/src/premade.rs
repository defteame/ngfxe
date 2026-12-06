// SPDX-License-Identifier: MPL-2.0

//! The pre-built images as the web core reports them to a page: a registry's offer per model and hardware revision, and
//! each download's progress, carried by the protocol ([`crate::protocol::Event`]).
//!
//! The rules behind the rows (grouping, order, whether an image fits this ngfxe, what storage holds of it, the words,
//! what to offer) are `ngfxe-images`' offer model (`ngfxe_images::offer`), which the desktop uses directly. In a
//! browser `@ngfxe/core`'s worker script answers these commands (fetching, hashing and unpacking are host plumbing, not
//! the machine module's): its twin of those rules, held to them by the cases `cargo xtask gen ts` writes, projects the
//! rows into these plain types, so a page draws them and decides nothing.

use serde::{Deserialize, Serialize};

/// What a page offers for a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ImageOfferAction {
    /// Fetch it into storage.
    Download,
    /// Fetch it over the other die of its build that storage holds.
    Replace,
    /// It is in storage and listed: start it (its library row is [`ImageOfferRow::key`]).
    PowerOn,
}

/// Where a row comes from: a registry, by the name its index gives and its host (a folder's path for one on this
/// computer).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImageOfferSource {
    /// The registry's name (`ngfxe`); for a plain manifest server, its host.
    pub name: String,
    /// Its host (`files.ngfxe.com`), or the folder.
    pub host: String,
}

/// The registry an offer came from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImageOfferRegistry {
    /// Its name, as its index gives it.
    pub name: String,
    /// Its host, or the folder.
    pub host: String,
    /// On what terms its files are offered (a URL); empty when it says not.
    pub terms: String,
    /// Where a rights holder asks for a file's removal (a URL or `mailto:`); empty when it says not.
    pub takedown: String,
    /// What it lists that this ngfxe skipped (`id: why`): a kind it does not read, an entry that breaks a rule.
    pub skipped: Vec<String>,
}

/// One of the registries a host lists from (the desktop app's), in the order they are asked: what its settings show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RegistryRow {
    /// What a change names it by ([`RegistryChange`]): `ngfxe` for ngfxe's own, else its address.
    pub id: String,
    /// Its address: an http(s) URL of its index or its folder, or a folder on this computer (ngfxe's own, the build's).
    pub url: String,
    /// Its name as its index gives it once read; its host before.
    pub name: String,
    /// Its host (`files.ngfxe.com`), or the folder.
    pub host: String,
    /// On: it is asked for its list.
    pub enabled: bool,
    /// ngfxe's own: turned off, never removed; its index held to ngfxe's keys (omitted for another's).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub ngfxe: bool,
    /// Named by the host's environment, or the local images folder: shown, never changed (omitted when kept in the
    /// settings).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub fixed: bool,
    /// How its index is signed (`signed by ngfxe's key 1A2B 3C4D 5E6F 7A8B`, `unsigned`); empty before it is read.
    pub signed: String,
    /// The fingerprint of the key its index is held to (given when added, or pinned the first time it came signed);
    /// empty: none.
    pub key: String,
    /// One quiet line of how it stands: what it lists, `off`, `loading`, or why its last read failed and what is kept.
    pub status: String,
    /// Its last read failed (`status` says why; the list it gave last is kept).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub failed: bool,
    /// Its terms, takedown and what it skipped, once read (omitted before, and for a plain manifest).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub registry: Option<ImageOfferRegistry>,
}

/// One change of a host's list of registries ([`crate::protocol::Command::ImageOffer`]'s `change`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RegistryChange {
    /// A registry added last, on.
    Add {
        /// Its address: an http(s) URL of its index or its folder, or a folder on this computer.
        url: String,
        /// The public key its index must be signed by (64 hex digits); empty: the key of its first signature is pinned.
        #[serde(default)]
        key: String,
    },
    /// A registry the person added, removed (ngfxe's own is only turned off).
    Remove {
        /// Its id ([`RegistryRow::id`]).
        id: String,
    },
    /// A registry turned on or off.
    Enable {
        /// Its id.
        id: String,
        /// On or off.
        enabled: bool,
    },
    /// A registry moved to another place in the order (0: asked first).
    Move {
        /// Its id.
        id: String,
        /// Its place.
        to: u32,
    },
}

/// One image of an offer: one hardware revision's firmware.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImageOfferRow {
    /// The manifest's id (`<build>-r<N>-m<M>`): what [`crate::protocol::Command::FetchImage`] names.
    pub id: String,
    /// The factory's build.
    pub build: String,
    /// The firmware, for people: `V 04.08 (date)`.
    pub firmware: String,
    /// The hardware revision, for people: `board (HWID h)`.
    pub revision: String,
    /// The board the image resolves to.
    pub board: String,
    /// Its HWID, where the catalogue of devices knows it.
    pub hwid: Option<String>,
    /// The die's size, bytes.
    pub size: u64,
    /// What comes down (the gzip member's size), bytes.
    pub download: u64,
    /// When the die was made (UTC).
    pub made: String,
    /// What storage holds of it (`not downloaded`, `in the cache`, …).
    pub state: String,
    /// Why it does not fit this ngfxe (another factory revision or machine behaviour); `null` when it fits.
    pub note: Option<String>,
    /// The offer's notes on the image (its manifest entry's `notes`, one line an admin wrote), shown under its
    /// firmware; empty when none.
    #[serde(default)]
    pub notes: String,
    /// Made by this ngfxe's factory revision and machine behaviour.
    pub fits: bool,
    /// What to offer.
    pub action: ImageOfferAction,
    /// The library row its die is, once it is in storage (the key `open` takes); `null` before.
    pub key: Option<String>,
    /// Where it comes from: the registries that offer it, the first asked first (omitted when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ImageOfferSource>>", optional))]
    pub sources: Vec<ImageOfferSource>,
}

/// A model's rows: by board (the hardware revision), then firmware.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImageOfferGroup {
    /// The heading: `model (product)`.
    pub title: String,
    /// The marketing name, from the catalogue of devices.
    pub model: String,
    /// The type designator.
    pub product: String,
    /// Its images.
    pub rows: Vec<ImageOfferRow>,
}

/// A registry's offer ([`crate::protocol::Command::ImageOffer`]'s answer).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImageOffer {
    /// The server as asked.
    pub server: String,
    /// The manifest's URL, as read.
    pub source: String,
    /// When the manifest was made; empty when it did not load.
    pub made: String,
    /// One line about it: `N images of M models, K in the cache`.
    pub summary: String,
    /// Why it did not load (then no groups): no server, the network, a manifest of another version …
    pub error: Option<String>,
    /// The HTTP status the server answered the list's request with, when that is why it did not load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub status: Option<u16>,
    /// The images, per model.
    pub groups: Vec<ImageOfferGroup>,
    /// The host's environment names the server (`NGFXE_IMAGE_SERVER`): a page shows it and cannot change it (a host
    /// that keeps the server itself, `image_server`; omitted otherwise).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub fixed: bool,
    /// Every registry is off in the host's settings (a host that keeps its registries itself): nothing was asked, and
    /// the page shows none of their flash images (omitted when one is on).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub off: bool,
    /// The host's own server, the one *Reset* restores (its build's); omitted where it has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub default_server: String,
    /// The registry is off and nothing was chosen yet (a host that keeps the server itself, not named by its
    /// environment): the page shows the banner offering to turn it on, above the list, until it is turned on or closed
    /// (omitted: no banner).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub banner: bool,
    /// The registry it came from, when the server is one (omitted for a plain manifest, or none); for a host that lists
    /// several, the first that answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub registry: Option<ImageOfferRegistry>,
    /// The registries a host lists from, in the order they are asked (the desktop app's settings; omitted where the
    /// host reads one alone).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<RegistryRow>>", optional))]
    pub registries: Vec<RegistryRow>,
}

/// A download's progress and its end ([`crate::protocol::Event::Image`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImageTransfer {
    /// Coming down.
    Running {
        /// Bytes the partial file holds.
        done: u64,
        /// Bytes the file has.
        total: u64,
        /// Where this download resumed (0: from the start).
        resumed: u64,
    },
    /// Checked (the file's and the die's SHA-256, the factory stamp) and installed.
    Done {
        /// The library row the die is (the key `open` takes).
        key: String,
    },
    /// Failed, and why. Nothing was installed; a file that failed its check is deleted, a broken transfer's part stays
    /// for the next download to resume.
    Failed {
        /// Why.
        why: String,
    },
    /// Cancelled: the partial file stays, and the next download resumes it.
    Cancelled,
}

impl ImageTransfer {
    /// Whether it is still coming down.
    #[must_use]
    pub fn running(&self) -> bool {
        matches!(self, ImageTransfer::Running { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_spells_them_as_a_page_reads_them() {
        let t = ImageTransfer::Running {
            done: 1,
            total: 2,
            resumed: 0,
        };
        assert_eq!(
            serde_json::to_string(&t).unwrap(),
            r#"{"kind":"running","done":1,"total":2,"resumed":0}"#
        );
        assert!(t.running());
        assert_eq!(
            serde_json::to_string(&ImageTransfer::Cancelled).unwrap(),
            r#"{"kind":"cancelled"}"#
        );
        assert_eq!(
            serde_json::to_string(&ImageOfferAction::PowerOn).unwrap(),
            r#""power_on""#
        );
        let c = ImageOffer {
            server: "https://images.example/x/".into(),
            error: Some("no server".into()),
            ..ImageOffer::default()
        };
        let back: ImageOffer = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
        // the command and its answer keep the word pages send and read: `catalog`
        let asked = crate::protocol::Command::ImageOffer {
            server: String::new(),
            enabled: None,
            banner: None,
            change: None,
        };
        assert_eq!(
            crate::protocol::Command::from_json(r#"{"type":"catalog","server":""}"#),
            Ok(asked)
        );
        let answered = crate::protocol::Event::ImageOffer(Box::new(c.clone()));
        assert_eq!(serde_json::to_value(&answered).unwrap()["type"], "catalog");
        // the web's offer says nothing of the host's settings; the desktop's says them
        let json = serde_json::to_string(&c).unwrap();
        assert!(
            !json.contains("off") && !json.contains("default_server") && !json.contains("banner"),
            "{json}"
        );
        let d = ImageOffer {
            off: true,
            default_server: "https://files.ngfxe.com/manifest.json".into(),
            banner: true,
            ..ImageOffer::default()
        };
        let json = serde_json::to_string(&d).unwrap();
        assert!(
            json.contains(r#""off":true"#) && json.contains(r#""banner":true"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<ImageOffer>(&json).unwrap(), d);
        // a change of the list, as a page sends it
        let add: RegistryChange =
            serde_json::from_str(r#"{"kind":"add","url":"https://r.example/registry.json"}"#).unwrap();
        assert_eq!(
            add,
            RegistryChange::Add {
                url: "https://r.example/registry.json".into(),
                key: String::new()
            }
        );
        assert_eq!(
            serde_json::to_string(&RegistryChange::Move {
                id: "ngfxe".into(),
                to: 1
            })
            .unwrap(),
            r#"{"kind":"move","id":"ngfxe","to":1}"#
        );
        assert!(!json.contains("registries"), "{json}");
    }
}
