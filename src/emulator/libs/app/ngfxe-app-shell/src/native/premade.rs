// SPDX-License-Identifier: MPL-2.0

//! The launcher's pre-built images natively: the registries' lists loaded, checked and merged, and their images
//! downloaded into the die cache, each on its own thread so the core never waits; the same host code as `ngfxe images`
//! (`ngfxe_images::{source, net, store}`) and the same shared model (`ngfxe_images::offer`).
//!
//! The registries ([`super::registries`]: the configuration folder's `registries.toml`) are asked in order: ngfxe's
//! own, off until the person turns it on (by the banner a model's list shows, or in the settings), at the host's
//! address ([`Defaults`]: the desktop app's build names ngfxe's public registry, [`Defaults::ngfxe`]; a test host
//! none); then the ones the person added, each on or off. Before them the local images folder, the data folder's
//! `images/` when it holds a published folder (`ngfxe factory publish`'s, copied there), is always on. When
//! `NGFXE_IMAGE_SERVER` is set it is the only registry asked, shown without a way to change it. Nothing reaches the
//! network until the section asks for the offer, and a registry that is off is never asked.
//!
//! Trust: ngfxe's registry's index must be signed by a key the build carries ([`Defaults::keys`]); another's is held to
//! the key kept for it (given when added, else pinned the first time its index came signed), and one that comes
//! unsigned with no key kept is reported as unsigned. An index's `sequence` may not fall below the last one taken from
//! its registry. A registry that fails (the network, its index refused, its signature refused) is skipped with a quiet
//! line in its settings row, and its last list is kept, in memory and across starts beside the die cache
//! (`registries/`: the list as checked, with its sequence).
//!
//! Merged: an image two registries offer (the same die, by SHA-256) is one row, with both as its sources in order; an
//! image whose id names an earlier registry's different image is skipped, and its registry's line says so. A download
//! comes from the first registry offering it that answers (each at its own address and mirrors), into the first die
//! cache (`ngfxe factory`'s, or `NGFXE_CACHE`'s), where the factory would have put the die, and is checked before it is
//! installed; its progress and cancel go through shared state the core reads; a cancelled download's partial file
//! stays, and the next download resumes it.
//!
//! The desktop app's native core uses the same threads and state: it is told of a change by the notifier it gave
//! ([`Notify`]) and reads the offer as the protocol carries it ([`Premade::protocol_offer`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ngfxe_app_proto::premade::{
    ImageOffer, ImageOfferAction, ImageOfferGroup, ImageOfferRegistry, ImageOfferRow, ImageOfferSource, RegistryChange,
    RegistryRow,
};
use ngfxe_images::listing::Reads;
use ngfxe_images::manifest::{Image, Manifest};
use ngfxe_images::net::{Client, NetError, Trust};
/// A download as it stands ([`Premade::transfers`]).
pub use ngfxe_images::offer::Transfer;
use ngfxe_images::offer::{self, Action, Local};
pub use ngfxe_images::offer::{Lay, Ours, This};
use ngfxe_images::source::{Location, Source};
pub use ngfxe_images::store::GivesWay;
use ngfxe_images::store::{self, DieCache, FetchError, Fetched, Signed};
use ngfxe_signing::PublicKey;
use serde::{Deserialize, Serialize};

use crate::native::folders::{Roots, unix_now, write_atomic};
use crate::native::registries::{NGFXE, Registries};

/// What a change of the pre-built images' state calls (an offer loaded, a download's progress, its end): wakes the
/// desktop app's core.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// The local images folder's name in the data folder.
pub const LOCAL_DIR: &str = "images";

/// The folder beside the die cache that keeps each registry's last good list.
const KEPT_DIR: &str = "registries";

/// A kept list's schema id.
const KEPT_SCHEMA: &str = "ngfxe.registry-kept/1";

/// What the host gives by default: ngfxe's registry's address and the keys its index is held to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Defaults {
    /// ngfxe's registry's address for this build; empty: none.
    pub server: String,
    /// The keys ngfxe's registry's index must be signed by (the build's: `ngfxe_signing::built_in`); none: nothing it
    /// serves is taken.
    pub keys: Vec<PublicKey>,
}

impl Defaults {
    /// ngfxe's own registry: its public index (`ngfxe_signing::REGISTRY`), its index held to the keys built in
    /// (`ngfxe_signing::built_in`).
    #[must_use]
    pub fn ngfxe() -> Self {
        Self {
            server: ngfxe_signing::REGISTRY.to_owned(),
            keys: ngfxe_signing::built_in(),
        }
    }
}

/// The settings a page changes at once ([`Premade::settle`]): each left out as it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Settings<'a> {
    /// ngfxe's registry on or off.
    pub enabled: Option<bool>,
    /// A registry's address: one not listed is added, on (ngfxe's own, or one listed, changes nothing).
    pub server: Option<&'a str>,
    /// The banner offered (`true`) or closed (`false`).
    pub banner: Option<bool>,
    /// One change of the list.
    pub change: Option<&'a RegistryChange>,
}

/// Why a fetch failed, for the person: the server or the folder, and what is wrong in words, never the system's error;
/// this computer's alone (another die of its build kept, a die that could not give way, a full disk: no registry's
/// doing) as it is, without the registry's name.
fn why(e: &FetchError, source: &Source) -> String {
    let said = match e {
        FetchError::AnotherDie { .. } | FetchError::Io(_) | FetchError::Net(NetError::Io(_) | NetError::Cancelled) => {
            return e.to_string();
        }
        FetchError::Net(NetError::Unreachable { .. }) => "the server doesn't answer".to_owned(),
        FetchError::Net(NetError::Status { status: 404, .. }) => "nothing at this address (404)".to_owned(),
        FetchError::Net(NetError::Status { status, .. }) => format!("the server answered {status}"),
        FetchError::Net(NetError::TooLarge { limit, .. }) => format!("more than {limit} bytes"),
        // a certificate refused is not the connection's doing
        FetchError::Net(NetError::Transport { why, .. }) if why.contains("certificate") => why.clone(),
        FetchError::Net(NetError::Transport { .. }) => "no connection to the server".to_owned(),
        FetchError::Listing(why) if why.contains("is not JSON") => "no registry at this address".to_owned(),
        FetchError::Folder(_) => match source {
            Source::Dir(p) if p.parent().is_some_and(|d| !d.is_dir()) => "no such folder".to_owned(),
            Source::Dir(p) if !p.exists() => "no registry in this folder".to_owned(),
            Source::Dir(_) => "its files can't be read".to_owned(),
            Source::Http(_) => return e.to_string(),
        },
        other => other.to_string(),
    };
    format!("{}: {said}", host_of(source))
}

/// One registry as it is asked.
#[derive(Clone, Debug)]
struct Asked {
    /// What a change names it by.
    id: String,
    /// Its address; empty: none (ngfxe's, on a host that names none).
    url: String,
    enabled: bool,
    ngfxe: bool,
    /// The environment's, or the local images folder.
    fixed: bool,
    /// The keys its index is held to, a signature required (ngfxe's: the build's; another's: the key kept for it);
    /// `None`: any signature it names is checked, or none.
    trusted: Option<Vec<PublicKey>>,
    /// The key its index first comes signed by is pinned (one the person added, no key kept).
    pin: bool,
}

/// A registry's list in use.
#[derive(Clone, Debug)]
struct Loaded {
    manifest: Manifest,
    registry: Option<ImageOfferRegistry>,
    /// Where its files are named from.
    at: Source,
    /// Its signed index's sequence.
    sequence: Option<u64>,
}

/// One registry's load, as the threads leave it.
#[derive(Clone, Debug, Default)]
struct Slot {
    id: String,
    url: String,
    loading: bool,
    /// The list in use: this load's, else the last good one.
    got: Option<Loaded>,
    /// Why the last load failed.
    error: Option<String>,
    /// How its index is signed.
    signed: String,
}

/// What the threads share with the core.
#[derive(Default)]
struct Shared {
    /// Bumped by each load: an older load's answer is dropped.
    generation: u64,
    /// The registries' loads, in the order they are asked.
    slots: Vec<Slot>,
    /// A change refused, or the settings not kept: the offer's error until the next load.
    said: Option<String>,
    local: BTreeMap<String, Local>,
    transfers: BTreeMap<String, Transfer>,
    cancels: BTreeMap<String, Arc<AtomicBool>>,
    /// The registry each download came from (its address).
    from: BTreeMap<String, String>,
    installed: bool,
    /// A thread's change made and its notifier not yet called: [`Premade::wait`] waits for it too.
    telling: usize,
}

impl Shared {
    fn loading(&self) -> bool {
        self.slots.iter().any(|s| s.loading)
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The registries' lists as one.
struct Merged {
    /// The images, in the registries' order; `None` while no registry gave a list.
    manifest: Option<Manifest>,
    /// Each image's registries (their slots' places), the first the one asked first.
    offered: BTreeMap<String, Vec<usize>>,
    /// Per slot, its images skipped because their ids name an earlier registry's different image.
    clashes: BTreeMap<usize, usize>,
}

fn merge(slots: &[Slot]) -> Merged {
    let mut manifest: Option<Manifest> = None;
    let mut offered: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut by_die: BTreeMap<String, String> = BTreeMap::new();
    let mut clashes = BTreeMap::new();
    for (i, slot) in slots.iter().enumerate() {
        let Some(got) = &slot.got else { continue };
        let m = manifest.get_or_insert_with(|| Manifest {
            schema: got.manifest.schema.clone(),
            made: got.manifest.made.clone(),
            producer: got.manifest.producer.clone(),
            images: Vec::new(),
        });
        for img in &got.manifest.images {
            if let Some(id) = by_die.get(&img.content()) {
                let o = offered.entry(id.clone()).or_default();
                if !o.contains(&i) {
                    o.push(i);
                }
            } else if offered.contains_key(&img.id) {
                *clashes.entry(i).or_insert(0) += 1;
            } else {
                by_die.insert(img.content(), img.id.clone());
                offered.insert(img.id.clone(), vec![i]);
                m.images.push(img.clone());
            }
        }
    }
    Merged {
        manifest,
        offered,
        clashes,
    }
}

/// The registry a listing came from, as the protocol carries it: its index's name, the source's host (or folder), its
/// terms, takedown and what it skipped; `None` for a plain manifest.
fn registry_of(got: &store::Got, source: &Source) -> Option<ImageOfferRegistry> {
    let index = got.listing.index.as_ref()?;
    Some(ImageOfferRegistry {
        name: index.name.clone(),
        host: host_of(source),
        terms: index.terms.clone(),
        takedown: index.takedown.clone(),
        skipped: got.listing.skipped.clone(),
    })
}

/// A source's host and port (`files.ngfxe.com`) without its user information, or its folder.
pub(crate) fn host_of(source: &Source) -> String {
    match source {
        Source::Http(u) => ngfxe_host::url::Authority::of(u).host_port.to_owned(),
        Source::Dir(p) => p
            .parent()
            .map_or_else(|| p.display().to_string(), |d| d.display().to_string()),
    }
}

/// An address's host, or the address where it reads as none.
fn host_of_url(url: &str) -> String {
    Source::parse(url).map_or_else(|_| url.to_owned(), |s| host_of(&s))
}

/// Whether a folder holds a published folder: its index, or a manifest of today's format.
fn holds_published(dir: &Path) -> bool {
    let Ok(s) = Source::parse(&dir.display().to_string()) else {
        return false;
    };
    core::iter::once(s.clone())
        .chain(s.fallback())
        .any(|x| matches!(x.manifest(), Location::Path(p) if p.is_file()))
}

/// A kept list, on disk.
#[derive(Serialize, Deserialize)]
struct KeptList {
    schema: String,
    /// The registry's address.
    url: String,
    /// Where its files are named from.
    at: String,
    /// When it was read.
    taken: u64,
    #[serde(default)]
    sequence: Option<u64>,
    #[serde(default)]
    registry: Option<ImageOfferRegistry>,
    /// Its images judged by the one pair, each of one medium.
    manifest: Manifest,
    /// Its images of a lay of its own (more than one medium among them), apart from the manifest's: another version of
    /// the app reads this file too (they share the cache), and one that does not know this field must not find such an
    /// image in `manifest`, where it would take it for one of one medium judged by its one pair.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    media: Vec<Image>,
}

fn kept_path(dir: &Path, url: &str) -> PathBuf {
    let h = ngfxe_digest::sha256_hex(url.as_bytes()).to_string();
    dir.join(format!("{}.json", &h[..16]))
}

/// A registry's last good list, kept beside the die cache, when one is there and reads: its images of a lay of its own
/// where this host runs that lay (`lays`).
fn read_kept(dir: Option<&Path>, url: &str, lays: &[Lay]) -> Option<Loaded> {
    let bytes = std::fs::read(kept_path(dir?, url)).ok()?;
    let k: KeptList = serde_json::from_slice(&bytes).ok()?;
    if k.schema != KEPT_SCHEMA || k.url != url {
        return None;
    }
    let mut manifest = k.manifest;
    manifest.images.retain(|i| !i.of_own_lay());
    let runs = |i: &Image| i.of_own_lay() && lays.iter().any(|l| l.procedure == i.procedure);
    manifest.images.extend(k.media.into_iter().filter(runs));
    manifest.check().ok()?;
    Some(Loaded {
        manifest,
        registry: k.registry,
        at: Source::parse(&k.at).ok()?,
        sequence: k.sequence,
    })
}

/// A registry's list kept as its last good one (best effort: a cache that cannot be written keeps none).
fn write_kept(dir: Option<&Path>, url: &str, l: &Loaded) {
    let Some(dir) = dir else { return };
    let mut manifest = l.manifest.clone();
    let (media, one) = manifest.images.into_iter().partition(|i| i.of_own_lay());
    manifest.images = one;
    let k = KeptList {
        schema: KEPT_SCHEMA.to_owned(),
        url: url.to_owned(),
        at: l.at.to_string(),
        taken: unix_now(),
        sequence: l.sequence,
        registry: l.registry.clone(),
        manifest,
        media,
    };
    if let Ok(text) = serde_json::to_vec(&k)
        && std::fs::create_dir_all(dir).is_ok()
    {
        let _ = write_atomic(&kept_path(dir, url), &text);
    }
}

/// How an index is signed.
fn signed_words(s: &Signed, a: &Asked) -> String {
    match s {
        Signed::Trusted(k) if a.ngfxe => format!("signed by ngfxe's key {}", k.fingerprint()),
        Signed::Trusted(k) => format!("signed by its key {}", k.fingerprint()),
        Signed::Named(k) if a.pin => format!("signed by its key {}, pinned", k.fingerprint()),
        Signed::Named(k) => format!("signed by its key {}, not pinned", k.fingerprint()),
        Signed::Unsigned => "unsigned".to_owned(),
    }
}

/// A registry's list read and checked: the list and how it is signed, or why not. `lays`: the lays with their own pair
/// this host runs, whose images it reads.
fn load_one(
    client: &Client,
    a: &Asked,
    source: &Source,
    lays: &[Lay],
    last: Option<u64>,
) -> Result<(Loaded, Signed), String> {
    let reads = Reads { lays, ..Reads::ONE };
    let got = store::fetch_listing(client, source, reads).map_err(|e| why(&e, source))?;
    let signed =
        store::check_signature(client, &got, a.trusted.as_deref(), last).map_err(|e| format!("{source}: {e}"))?;
    let registry = registry_of(&got, source);
    let sequence = got.listing.index.as_ref().map(|i| i.sequence);
    Ok((
        Loaded {
            manifest: got.listing.manifest,
            registry,
            at: got.at,
            sequence,
        },
        signed,
    ))
}

/// `n` of a thing: `1 image`, `2 images`.
fn count(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// A registry's row of the settings (the protocol's).
fn row_of(a: &Asked, slot: Option<&Slot>, clashes: usize) -> RegistryRow {
    let got = slot.and_then(|s| s.got.as_ref());
    let host = if a.url.is_empty() {
        String::new()
    } else {
        host_of_url(&a.url)
    };
    let name = got
        .and_then(|g| g.registry.as_ref())
        .map(|r| r.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| {
            if a.ngfxe {
                "ngfxe's registry".to_owned()
            } else {
                host.clone()
            }
        });
    let error = slot.and_then(|s| s.error.as_ref());
    let listed = got.map(|g| {
        let mut t = count(g.manifest.images.len(), "flash image");
        let skipped = g.registry.as_ref().map_or(0, |r| r.skipped.len()) + clashes;
        if skipped > 0 {
            t.push_str(&format!(", {skipped} skipped"));
        }
        if clashes > 0 {
            t.push_str(&format!(" ({})", count(clashes, "duplicate")));
        }
        t
    });
    let status = if !a.enabled {
        "off".to_owned()
    } else if a.url.is_empty() {
        "no address".to_owned()
    } else if slot.is_some_and(|s| s.loading) {
        "loading…".to_owned()
    } else {
        match (error, got, listed) {
            (Some(e), Some(_), Some(_)) => format!("{e} (last list kept)"),
            (Some(e), _, _) => e.clone(),
            (None, _, Some(l)) => l,
            (None, _, None) => String::new(),
        }
    };
    RegistryRow {
        id: a.id.clone(),
        url: a.url.clone(),
        name,
        host,
        enabled: a.enabled,
        ngfxe: a.ngfxe,
        fixed: a.fixed,
        signed: if a.enabled {
            slot.map(|s| s.signed.clone()).unwrap_or_default()
        } else {
            String::new()
        },
        key: match &a.trusted {
            Some(k) if !a.ngfxe => k.first().map(PublicKey::fingerprint).unwrap_or_default(),
            _ => String::new(),
        },
        status,
        failed: a.enabled && error.is_some(),
        registry: if a.enabled {
            got.and_then(|g| g.registry.clone())
        } else {
            None
        },
    }
}

/// The pre-built images of the launcher.
pub struct Premade {
    env: Option<String>,
    /// The registries as kept (`registries.toml`); a load's thread pins a key in it.
    registries: Arc<Mutex<Registries>>,
    /// The host's defaults.
    defaults: Defaults,
    /// Whose certificates a registry's server is trusted by.
    trust: Trust,
    /// The local images folder: the data folder's `images/`.
    local: PathBuf,
    cache: Option<PathBuf>,
    shared: Arc<Mutex<Shared>>,
    notify: Option<Notify>,
    /// What a pre-built image must have been made by to fit: its host's factory revision and machine behaviour, and the
    /// lays' with their own (the shell links no machine: its host says which it runs).
    ours: Ours,
    /// What a die of the cache gives way through, where the host keeps some.
    guard: Option<Arc<dyn GivesWay>>,
}

impl Premade {
    /// The pre-built images over `roots` (their configuration folder and first die cache), judged by `ours`, the
    /// factory revisions and machine behaviours of the machines its host runs; `notify` is called on every change.
    #[must_use]
    pub fn new(roots: &Roots, ours: impl Into<Ours>, notify: Option<Notify>) -> Premade {
        Premade::with(roots, ours, ngfxe_images::source::from_env(), notify)
    }

    /// The same with the environment's server given (tests).
    #[must_use]
    pub fn with(roots: &Roots, ours: impl Into<Ours>, env: Option<String>, notify: Option<Notify>) -> Premade {
        Premade {
            env,
            registries: Arc::new(Mutex::new(Registries::load(&roots.config))),
            defaults: Defaults::default(),
            trust: Trust::System,
            local: roots.data.join(LOCAL_DIR),
            cache: roots.caches.first().cloned(),
            shared: Arc::new(Mutex::new(Shared::default())),
            notify,
            ours: ours.into(),
            guard: None,
        }
    }

    /// The host's guard, asked before a die of the cache gives way to a download ([`DieCache::guarded`]).
    pub fn set_guard(&mut self, guard: Arc<dyn GivesWay>) {
        self.guard = Some(guard);
    }

    /// The host's defaults, given after the start (the desktop app's build's).
    pub fn set_defaults(&mut self, defaults: Defaults) {
        self.defaults = defaults;
    }

    /// Whose certificates the registries' servers are trusted by, where the system's own store does not read.
    pub fn set_trust(&mut self, trust: Trust) {
        self.trust = trust;
    }

    /// Whether an address is ngfxe's own registry's: its public index, or the build's.
    fn is_ngfxe(&self, url: &str) -> bool {
        let u = url.trim();
        u == ngfxe_signing::REGISTRY || (!self.defaults.server.is_empty() && u == self.defaults.server)
    }

    /// The registries in the order they are asked.
    fn asked(&self) -> Vec<Asked> {
        let reg = lock(&self.registries);
        if let Some(url) = &self.env {
            let ngfxe = self.is_ngfxe(url);
            return vec![Asked {
                id: url.clone(),
                url: url.clone(),
                enabled: true,
                ngfxe,
                fixed: true,
                trusted: ngfxe.then(|| self.defaults.keys.clone()),
                pin: false,
            }];
        }
        let mut out = Vec::new();
        if holds_published(&self.local) {
            let at = self.local.display().to_string();
            out.push(Asked {
                id: at.clone(),
                url: at,
                enabled: true,
                ngfxe: false,
                fixed: true,
                trusted: None,
                pin: false,
            });
        }
        for k in reg.list() {
            out.push(if k.ngfxe {
                Asked {
                    id: NGFXE.to_owned(),
                    url: self.defaults.server.clone(),
                    enabled: k.on(),
                    ngfxe: true,
                    fixed: false,
                    trusted: Some(self.defaults.keys.clone()),
                    pin: false,
                }
            } else {
                // a key kept that does not read trusts nothing: the registry is refused, never taken unchecked
                let (trusted, pin) = if k.key.trim().is_empty() {
                    (None, true)
                } else {
                    (Some(k.key().into_iter().collect()), false)
                };
                Asked {
                    id: k.url.clone(),
                    url: k.url.clone(),
                    enabled: k.on(),
                    ngfxe: false,
                    fixed: false,
                    trusted,
                    pin,
                }
            });
        }
        out
    }

    /// The registry asked first, and whether the environment names it: the environment's, else the first one on, else
    /// ngfxe's.
    #[must_use]
    pub fn server(&self) -> (String, bool) {
        if let Some(s) = &self.env {
            return (s.clone(), true);
        }
        let asked = self.asked();
        let first = asked
            .iter()
            .find(|a| a.enabled && !a.url.is_empty())
            .or_else(|| asked.iter().find(|a| a.ngfxe));
        (first.map(|a| a.url.clone()).unwrap_or_default(), false)
    }

    /// Whether any registry is on: the environment's always, the local images folder, else as chosen.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.asked().iter().any(|a| a.enabled)
    }

    /// Whether the page offers to turn ngfxe's registry on: not chosen yet, its banner not closed, no registry named by
    /// the environment.
    #[must_use]
    pub fn banner(&self) -> bool {
        let reg = lock(&self.registries);
        self.env.is_none() && reg.ngfxe().enabled.is_none() && !reg.banner_closed
    }

    /// The settings changed: kept in `registries.toml`, then the lists loaded again (a registry that is off is not
    /// asked). A refused change, or a file that cannot be written, is reported as the offer's error.
    pub fn settle(&mut self, s: Settings<'_>) {
        let said = {
            let mut reg = lock(&self.registries);
            if let Some(e) = s.enabled {
                reg.set_ngfxe(e);
            }
            if let Some(b) = s.banner {
                reg.set_banner(b);
            }
            let mut refused = None;
            if let Some(url) = s.server.map(str::trim).filter(|u| !u.is_empty())
                && !self.is_ngfxe(url)
                && reg.find(url).is_none()
            {
                refused = reg.add(url, "", &self.defaults.server).err();
            }
            if let Some(c) = s.change {
                let r = match c {
                    RegistryChange::Add { url, .. } if self.is_ngfxe(url) => {
                        Err(format!("{} is ngfxe's registry, listed already", url.trim()))
                    }
                    RegistryChange::Add { url, key } => reg.add(url, key, &self.defaults.server),
                    RegistryChange::Remove { id } => reg.remove(id),
                    RegistryChange::Enable { id, enabled } => reg.set_enabled(id, *enabled),
                    RegistryChange::Move { id, to } => reg.move_to(id, usize::try_from(*to).unwrap_or(usize::MAX)),
                };
                refused = refused.or(r.err());
            }
            let written = reg.write().err().map(|e| format!("Not saved: {e}"));
            refused.or(written)
        };
        self.reload();
        if let Some(e) = said {
            lock(&self.shared).said = Some(e);
        }
    }

    /// The die cache downloads go to.
    #[must_use]
    pub fn cache(&self) -> Option<DieCache> {
        let cache = DieCache::new(self.cache.clone()?);
        Some(match &self.guard {
            Some(g) => cache.guarded(Arc::clone(g)),
            None => cache,
        })
    }

    /// Where the last good lists are kept: beside the die cache.
    fn kept_dir(&self) -> Option<PathBuf> {
        Some(self.cache.as_ref()?.parent()?.join(KEPT_DIR))
    }

    fn repaint(notify: Option<&Notify>) {
        if let Some(n) = notify {
            n();
        }
    }

    /// Loads each registry's list on its own thread; a registry that is off is forgotten, asking nothing.
    pub fn reload(&mut self) {
        let asked = self.asked();
        let generation = {
            let mut s = lock(&self.shared);
            s.generation += 1;
            s.said = None;
            let old = std::mem::take(&mut s.slots);
            s.slots = asked
                .iter()
                .map(|a| {
                    let fresh = Slot {
                        id: a.id.clone(),
                        url: a.url.clone(),
                        ..Slot::default()
                    };
                    if !a.enabled || a.url.is_empty() {
                        return fresh;
                    }
                    // the list it gave last stays while it is asked again
                    let mut slot = old
                        .iter()
                        .find(|o| o.id == a.id && o.url == a.url)
                        .cloned()
                        .unwrap_or(fresh);
                    slot.loading = true;
                    slot
                })
                .collect();
            s.generation
        };
        for a in asked.into_iter().filter(|a| a.enabled && !a.url.is_empty()) {
            self.spawn_load(a, generation);
        }
    }

    /// One registry's load, on a thread.
    fn spawn_load(&self, a: Asked, generation: u64) {
        let on_slot = |shared: &Mutex<Shared>, f: &mut dyn FnMut(&mut Slot)| {
            let mut s = lock(shared);
            if s.generation == generation
                && let Some(slot) = s.slots.iter_mut().find(|x| x.id == a.id)
            {
                f(slot);
            }
        };
        let source = match Source::parse(&a.url) {
            Ok(src) => src,
            Err(e) => {
                on_slot(&self.shared, &mut |slot| {
                    slot.loading = false;
                    slot.error = Some(e.clone());
                });
                return;
            }
        };
        let client = Client::trusting(&self.trust);
        let prev = lock(&self.shared)
            .slots
            .iter()
            .find(|x| x.id == a.id)
            .and_then(|x| x.got.clone());
        let (shared, notify, cache, kept_dir, list) = (
            Arc::clone(&self.shared),
            self.notify.clone(),
            self.cache(),
            self.kept_dir(),
            Arc::clone(&self.registries),
        );
        let failed = Arc::clone(&self.shared);
        let id = a.id.clone();
        let lays = self.ours.lays.clone();
        let spawned = std::thread::Builder::new()
            .name("ngfxe-premade-list".to_owned())
            .spawn(move || {
                let kept = prev.or_else(|| read_kept(kept_dir.as_deref(), &a.url, &lays));
                let r = load_one(&client, &a, &source, &lays, kept.as_ref().and_then(|k| k.sequence));
                if let Ok((l, signed)) = &r {
                    if let Signed::Named(k) = signed
                        && a.pin
                    {
                        let mut reg = lock(&list);
                        if reg.pin(&a.id, k) {
                            let _ = reg.write();
                        }
                    }
                    write_kept(kept_dir.as_deref(), &a.url, l);
                }
                let (got, error, signed) = match r {
                    Ok((l, signed)) => (Some(l), None, Some(signed_words(&signed, &a))),
                    Err(e) => (kept, Some(e), None),
                };
                let local: BTreeMap<String, Local> = match (&got, &cache) {
                    (Some(g), Some(c)) => g.manifest.images.iter().map(|i| (i.id.clone(), c.local(i))).collect(),
                    _ => BTreeMap::new(),
                };
                let mut s = lock(&shared);
                if s.generation == generation
                    && let Some(slot) = s.slots.iter_mut().find(|x| x.id == a.id)
                {
                    slot.loading = false;
                    slot.got = got;
                    slot.error = error;
                    if let Some(w) = signed {
                        slot.signed = w;
                    }
                    s.local.extend(local);
                }
                s.telling += 1;
                drop(s);
                Premade::repaint(notify.as_ref());
                lock(&shared).telling -= 1;
            });
        if spawned.is_err() {
            let mut s = lock(&failed);
            if let Some(slot) = s.slots.iter_mut().find(|x| x.id == id) {
                slot.loading = false;
                slot.error = Some("cannot start a thread to load the catalogue".to_owned());
            }
        }
    }

    /// The offer as the protocol carries it (the desktop app's; the web's worker makes the same rows by the same rules,
    /// `ngfxe_images::offer`): the registries' lists merged, what their loads reported, each row with its sources and
    /// the library's key of its die once the die cache holds it (`key_of`: the launcher's key of a die's path, when
    /// listed), and the registries as the settings show them.
    #[must_use]
    pub fn protocol_offer(&self, key_of: &dyn Fn(&Path) -> Option<String>) -> ImageOffer {
        let asked = self.asked();
        let (server, fixed) = self.server();
        let banner = self.banner();
        let enabled = asked.iter().any(|a| a.enabled);
        let cache = self.cache();
        let s = lock(&self.shared);
        let merged = merge(&s.slots);
        let groups = merged.manifest.as_ref().map_or_else(Vec::new, |m| {
            offer::offer(m, &self.ours, &|img| {
                s.local.get(&img.id).cloned().unwrap_or(Local::Absent)
            })
        });
        let error = if let Some(e) = &s.said {
            // a change refused, also while no registry is on
            Some(e.clone())
        } else if !enabled {
            None
        } else if !asked.iter().any(|a| a.enabled && !a.url.is_empty()) {
            Some("No registry is on: add one in Settings › Registries…".to_owned())
        } else if s.loading() {
            Some("Still loading".to_owned())
        } else if merged.manifest.is_none() {
            let whys: Vec<String> = s.slots.iter().filter_map(|x| x.error.clone()).collect();
            Some(if whys.is_empty() {
                "Couldn't load the list".to_owned()
            } else {
                whys.join("; ")
            })
        } else {
            None
        };
        let manifest = merged.manifest.as_ref();
        let key = |id: &str| -> Option<String> {
            let img = manifest?.find(id)?;
            let die = cache.as_ref()?.die(img);
            if die.is_file() { key_of(&die) } else { None }
        };
        let source_of = |i: usize| -> Option<ImageOfferSource> {
            let slot = s.slots.get(i)?;
            let got = slot.got.as_ref()?;
            let host = got
                .registry
                .as_ref()
                .map_or_else(|| host_of(&got.at), |r| r.host.clone());
            let name = got
                .registry
                .as_ref()
                .map(|r| r.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| host.clone());
            Some(ImageOfferSource { name, host })
        };
        let first = s.slots.iter().find_map(|x| x.got.as_ref());
        ImageOffer {
            server,
            source: first.map(|g| g.at.to_string()).unwrap_or_default(),
            made: manifest.map(|m| m.made.clone()).unwrap_or_default(),
            summary: if error.is_none() {
                offer::summary(&groups)
            } else {
                String::new()
            },
            error,
            status: None,
            groups: groups
                .iter()
                .map(|g| ImageOfferGroup {
                    title: g.title(),
                    model: g.model.clone(),
                    product: g.product.clone(),
                    rows: g
                        .rows
                        .iter()
                        .map(|r| ImageOfferRow {
                            id: r.id.clone(),
                            build: r.build.clone(),
                            firmware: r.firmware_text(),
                            revision: r.revision(),
                            board: r.board.clone(),
                            hwid: r.hwid.clone(),
                            size: r.size,
                            download: r.download,
                            made: r.made.clone(),
                            state: r.state().to_owned(),
                            note: r.note(),
                            notes: r.notes.clone(),
                            fits: r.fits(),
                            action: match r.action() {
                                Action::Download => ImageOfferAction::Download,
                                Action::Replace => ImageOfferAction::Replace,
                                Action::PowerOn => ImageOfferAction::PowerOn,
                            },
                            key: if r.action() == Action::PowerOn {
                                key(&r.id)
                            } else {
                                None
                            },
                            sources: merged
                                .offered
                                .get(&r.id)
                                .into_iter()
                                .flatten()
                                .filter_map(|&i| source_of(i))
                                .collect(),
                        })
                        .collect(),
                })
                .collect(),
            fixed,
            off: !enabled,
            default_server: self.defaults.server.clone(),
            banner,
            registry: s.slots.iter().find_map(|x| x.got.as_ref()?.registry.clone()),
            registries: asked
                .iter()
                .map(|a| {
                    let at = s.slots.iter().position(|x| x.id == a.id);
                    let clashes = at.and_then(|i| merged.clashes.get(&i).copied()).unwrap_or(0);
                    row_of(a, at.and_then(|i| s.slots.get(i)), clashes)
                })
                .collect(),
        }
    }

    /// Whether a list is loading.
    #[must_use]
    pub fn loading(&self) -> bool {
        lock(&self.shared).loading()
    }

    /// Every download as it stands, by image id.
    #[must_use]
    pub fn transfers(&self) -> BTreeMap<String, Transfer> {
        lock(&self.shared).transfers.clone()
    }

    /// An image of the offer (as the first registry offering it lists it).
    #[must_use]
    pub fn image(&self, id: &str) -> Option<Image> {
        merge(&lock(&self.shared).slots).manifest?.find(id).cloned()
    }

    /// The registry a download of an image came from (its address), once it came.
    #[must_use]
    pub fn origin_of(&self, id: &str) -> Option<String> {
        lock(&self.shared).from.get(id).cloned()
    }

    /// Where an image's die is in the die cache, when the cache holds it.
    #[must_use]
    pub fn die_of(&self, id: &str) -> Option<PathBuf> {
        let img = self.image(id)?;
        let path = self.cache()?.die(&img);
        path.is_file().then_some(path)
    }

    /// Downloads an image on a thread, from the first registry offering it that answers; `replace`: over another die of
    /// its build.
    pub fn download(&mut self, id: &str, replace: bool) {
        let (Some(img), Some(cache)) = (self.image(id), self.cache()) else {
            return;
        };
        let asked = self.asked();
        // each registry offering this die: its address, where its files are named from, its entry
        let offers: Vec<(Asked, Source, Image)> = {
            let s = lock(&self.shared);
            let merged = merge(&s.slots);
            merged
                .offered
                .get(id)
                .into_iter()
                .flatten()
                .filter_map(|&i| {
                    let slot = s.slots.get(i)?;
                    let got = slot.got.as_ref()?;
                    let theirs = got.manifest.images.iter().find(|x| x.content() == img.content())?;
                    let a = asked.iter().find(|a| a.id == slot.id)?;
                    Some((a.clone(), got.at.clone(), theirs.clone()))
                })
                .collect()
        };
        if offers.is_empty() {
            lock(&self.shared).transfers.insert(
                id.to_owned(),
                Transfer::Failed {
                    why: format!("{id} is no longer offered"),
                },
            );
            return;
        }
        let offers: Vec<(String, Client, Source, Image)> = offers
            .into_iter()
            .map(|(a, source, theirs)| (a.url.clone(), Client::trusting(&self.trust), source, theirs))
            .collect();
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut s = lock(&self.shared);
            if s.transfers.get(id).is_some_and(Transfer::running) {
                return;
            }
            s.transfers.insert(
                id.to_owned(),
                Transfer::Running {
                    done: 0,
                    total: img.download(),
                    resumed: 0,
                },
            );
            s.cancels.insert(id.to_owned(), Arc::clone(&cancel));
        }
        let (shared, notify, tid) = (Arc::clone(&self.shared), self.notify.clone(), id.to_owned());
        let spawned = std::thread::Builder::new()
            .name("ngfxe-premade-fetch".to_owned())
            .spawn(move || {
                let mut whys = Vec::new();
                // how it ended: installed (or already there) from a registry, or cancelled; `None`: every one failed
                let mut end: Option<Option<(Fetched, String)>> = None;
                for (url, client, source, theirs) in &offers {
                    let r = store::fetch(
                        client,
                        source,
                        &cache,
                        theirs,
                        replace,
                        &mut |p| {
                            lock(&shared).transfers.insert(
                                tid.clone(),
                                Transfer::Running {
                                    done: p.done,
                                    total: p.total,
                                    resumed: p.resumed,
                                },
                            );
                            Premade::repaint(notify.as_ref());
                        },
                        &cancel,
                    );
                    match r {
                        Ok(f) => {
                            end = Some(Some((f, url.clone())));
                            break;
                        }
                        Err(FetchError::Net(NetError::Cancelled)) => {
                            end = Some(None);
                            break;
                        }
                        // refused before anything came (the cache, another die of its build): no other registry helps
                        Err(e @ (FetchError::Refused(_) | FetchError::AnotherDie { .. })) => {
                            whys.push(why(&e, source));
                            break;
                        }
                        Err(e) => whys.push(why(&e, source)),
                    }
                }
                let local = cache.local(&img);
                let mut s = lock(&shared);
                let t = match end {
                    Some(Some((f, url))) => {
                        s.installed |= matches!(f, Fetched::Installed { .. });
                        s.from.insert(tid.clone(), url);
                        Transfer::Done
                    }
                    Some(None) => Transfer::Cancelled,
                    None => Transfer::Failed { why: whys.join("; ") },
                };
                s.transfers.insert(tid.clone(), t);
                s.cancels.remove(&tid);
                s.local.insert(tid, local);
                s.telling += 1;
                drop(s);
                Premade::repaint(notify.as_ref());
                lock(&shared).telling -= 1;
            });
        if spawned.is_err() {
            let mut s = lock(&self.shared);
            s.cancels.remove(id);
            s.transfers.insert(
                id.to_owned(),
                Transfer::Failed {
                    why: "cannot start a thread to download it".to_owned(),
                },
            );
        }
    }

    /// Cancels a download (its partial file stays).
    pub fn cancel(&mut self, id: &str) {
        if let Some(c) = lock(&self.shared).cancels.get(id) {
            c.store(true, Ordering::Relaxed);
        }
    }

    /// Whether a download installed a die since the last call.
    pub fn take_installed(&mut self) -> bool {
        std::mem::take(&mut lock(&self.shared).installed)
    }

    /// Waits until nothing loads or comes down, and the notifier has been told of the last change (tests).
    pub fn wait(&self) {
        loop {
            let busy = {
                let s = lock(&self.shared);
                s.loading() || s.telling > 0 || s.transfers.values().any(Transfer::running)
            };
            if !busy {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    /// A registry that cannot be read says so in words: the server's name or the folder, no address whole, no system's
    /// number.
    #[test]
    fn a_registry_not_read_is_said_in_words() {
        let client = Client::new();
        let words = |address: &str| {
            let source = Source::parse(address).unwrap();
            why(
                &store::fetch_listing(&client, &source, Reads::ONE).expect_err("nothing there"),
                &source,
            )
        };
        let scratch = TempDir::new("premade-words").unwrap();
        let d = scratch.path();
        let at = d.display().to_string();
        assert_eq!(
            words(&format!("{at}/nonsense")),
            format!("{at}/nonsense: no such folder")
        );
        assert_eq!(words(&at), format!("{at}: no registry in this folder"));
        write_atomic(&d.join("registry.json"), b"<html>").unwrap();
        assert_eq!(words(&at), format!("{at}: no registry at this address"));
        // a port nothing listens on any more
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        assert_eq!(
            words(&format!("http://127.0.0.1:{port}/images/")),
            format!("127.0.0.1:{port}: the server doesn't answer")
        );
        let url = || "https://r.example/images/registry.json".to_owned();
        let source = Source::parse(&url()).unwrap();
        let net = |e| why(&FetchError::Net(e), &source);
        let broken = |why: &str| NetError::Transport {
            url: url(),
            why: why.to_owned(),
        };
        assert_eq!(
            net(broken("io: Connection reset by peer (os error 104)")),
            "r.example: no connection to the server"
        );
        assert_eq!(
            net(broken("io: invalid peer certificate: Expired")),
            "r.example: io: invalid peer certificate: Expired"
        );
        assert_eq!(
            net(NetError::Status {
                url: url(),
                status: 404
            }),
            "r.example: nothing at this address (404)"
        );
    }

    /// An image of a folder's registry that this computer does not take in says this computer's reason, whole; the
    /// folder's words are for a file of the folder that cannot be read.
    #[test]
    fn an_image_that_cannot_give_way_says_why_with_a_folder_as_registry() {
        /// What an app says for a phone whose image it could not keep.
        struct Stays;
        impl GivesWay for Stays {
            fn give_way(&self, _: &Path, _: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
                Err(crate::startdie::image_not_kept("Alone", "the disk is full"))
            }
        }
        let scratch = TempDir::new("premade-stays").unwrap();
        let served = scratch.path().join("served");
        // one image of the example registry, its die a synthetic one
        let example = include_str!("../../../../../../../schemas/examples/registry.json");
        let mut index: serde_json::Value = serde_json::from_str(example).unwrap();
        index.as_object_mut().unwrap().remove("signing");
        let die = vec![0xA5u8; 20_000];
        let gz = ngfxe_images::gzip::gzip(&die);
        let mut entry = index["entries"][0].clone();
        let mut file = entry["files"][0].clone();
        file["size"] = gz.len().into();
        file["sha256"] = ngfxe_digest::sha256_hex(&gz).to_string().into();
        file["unpacked"]["size"] = die.len().into();
        file["unpacked"]["sha256"] = ngfxe_digest::sha256_hex(&die).to_string().into();
        let member = served.join(file["path"].as_str().unwrap());
        entry["files"] = vec![file].into();
        let id = entry["id"].as_str().unwrap().to_owned();
        index["entries"] = vec![entry].into();
        write_atomic(&member, &gz).unwrap();
        write_atomic(&served.join("registry.json"), index.to_string().as_bytes()).unwrap();

        let this = This {
            factory: 3,
            machine_behaviour: 20,
        };
        let at = served.display().to_string();
        let roots = Roots::under(&scratch.path().join("home"));
        let mut p = Premade::with(&roots, this, Some(at.clone()), None);
        p.set_guard(Arc::new(Stays));
        p.reload();
        p.wait();
        let mut failed = || {
            p.download(&id, true);
            p.wait();
            match p.transfers().remove(&id) {
                Some(Transfer::Failed { why }) => why,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            failed(),
            "Alone needs the flash image that is here now, and a copy of it could not be kept: the disk is full. Free \
             some space, or delete Alone's snapshots, then try again"
        );
        std::fs::remove_file(&member).unwrap();
        assert_eq!(failed(), format!("{at}: its files can't be read"));
    }

    /// A new app has no registry on: a change refused there says why too, until the next change.
    #[test]
    fn a_change_refused_is_said_while_every_registry_is_off() {
        let scratch = TempDir::new("premade-refused").unwrap();
        let this = This {
            factory: 1,
            machine_behaviour: 1,
        };
        let mut p = Premade::with(&Roots::under(scratch.path()), this, None, None);
        let refused = RegistryChange::Add {
            url: "https://r.example/".to_owned(),
            key: "not a key".to_owned(),
        };
        let mut after = |change: Option<&RegistryChange>| {
            p.settle(Settings {
                change,
                ..Settings::default()
            });
            let o = p.protocol_offer(&|_| None);
            assert!(o.off, "no registry is on");
            o.error
        };
        assert!(after(Some(&refused)).is_some());
        assert_eq!(after(None), None);
    }

    /// The kept list's `manifest` never holds an image of a lay of its own: an app from before them reads the same file,
    /// and would judge it by its one pair, or take one of two media for one of one medium and install its NOR alone.
    #[test]
    fn a_kept_list_is_safe_for_an_app_from_before_two_media() {
        /// The file as such an app reads it.
        #[derive(Deserialize)]
        struct Before {
            schema: String,
            manifest: Manifest,
        }
        let example = include_str!("../../../../../../../schemas/examples/registry.json");
        let mut l = ngfxe_images::listing::read(example.as_bytes(), Reads::ONE)
            .unwrap()
            .manifest;
        let mut two = l.images[0].clone();
        two.id = "two".to_owned();
        two.media = vec![ngfxe_images::manifest::Medium {
            name: "final.nand".to_owned(),
            image: two.image.clone(),
            file: two.file.clone(),
        }];
        two.procedure = "test-lay".to_owned();
        l.upsert(two.clone());
        let mut own = l.images[0].clone();
        own.id = "own".to_owned();
        own.procedure = "test-lay".to_owned();
        l.upsert(own.clone());
        let loaded = Loaded {
            manifest: l,
            registry: None,
            at: Source::parse("https://files.example/registry.json").unwrap(),
            sequence: None,
        };
        let scratch = TempDir::new("premade-kept").expect("a scratch directory");
        let (dir, url) = (Some(scratch.path()), "https://files.example/registry.json");
        write_kept(dir, url, &loaded);
        let bytes = std::fs::read(kept_path(scratch.path(), url)).unwrap();
        let before: Before = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(before.schema, KEPT_SCHEMA, "the same file to both");
        assert_eq!(before.manifest.images.len(), 9);
        assert!(before.manifest.find("two").is_none() && before.manifest.find("own").is_none());
        // this app: with its lay, as it was; without it, as the other
        let lays = [Lay {
            procedure: "test-lay".to_owned(),
            by: This {
                factory: 1,
                machine_behaviour: 1,
            },
        }];
        let with = read_kept(dir, url, &lays).unwrap().manifest;
        assert_eq!(
            (with.images.len(), with.find("two"), with.find("own")),
            (11, Some(&two), Some(&own))
        );
        assert_eq!(read_kept(dir, url, &[]).unwrap().manifest.images.len(), 9);
    }

    #[test]
    fn a_sources_host_leaves_out_its_user_information() {
        let host = |u: &str| host_of(&Source::Http(u.to_owned()));
        assert_eq!(
            host("https://u:p@files.example:8443/images/index.json"),
            "files.example:8443"
        );
        assert_eq!(host("https://files.example/images/index.json"), "files.example");
        assert_eq!(host("http://127.0.0.1:8444/manifest.json?x"), "127.0.0.1:8444");
    }
}
