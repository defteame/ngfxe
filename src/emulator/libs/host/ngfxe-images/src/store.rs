// SPDX-License-Identifier: MPL-2.0

//! The die cache on disk: what it holds of an image, a checked image installed where the factory would put it
//! ([`crate::cache`]), and the whole fetch ([`fetch`]). Nothing unchecked is ever written under a die's name, nothing
//! is written inside a git work tree (dies are Nokia's firmware), and another die of the build (the person's own
//! build, another image's) is replaced only when asked. Another die is one whose first medium is another: a die of two
//! media whose NOR is the image's and whose NAND is missing or wrong is the same one, half there, and comes again
//! unasked.
//!
//! The translator's profile that may come with an image is worth speed alone: one that does not come, or not as the
//! listing names it, is left out, and the image is installed without it.

use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ngfxe_host::files::{self, AtomicError, AtomicStep};

use ngfxe_host::files::inside_git_tree;

use crate::cache;
use crate::listing::{self, Listing, Reads};
use crate::manifest::{Image, MANIFEST_MAX, ManifestError, Medium, Remote, STAMP_MAX};
use crate::net::{Client, NetError, Progress};
use crate::offer::Local;
use crate::source::{Location, Source};
use crate::verify::{self, VerifyError};

/// Writes `path` whole through `path.tmp-<pid>` and a rename: the file is as it was, or all new
/// ([`ngfxe_host::files::write_atomic`], with this crate's errors).
///
/// # Errors
/// The host's, naming the file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    files::write_atomic(path, &files::process_tmp(path), bytes).map_err(|AtomicError { step, at, error: e }| {
        files::refused(&e, || match step {
            AtomicStep::Dir => format!("cannot create {}: {e}", at.display()),
            AtomicStep::Write | AtomicStep::Rename => format!("cannot write {}: {e}", at.display()),
        })
    })
}

/// Why a fetch failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The transfer.
    Net(NetError),
    /// What came down is not what the manifest names.
    Verify(VerifyError),
    /// The manifest.
    Manifest(ManifestError),
    /// The registry index (or the manifest) was refused: why.
    Listing(String),
    /// A file of a registry that is a folder could not be read: why.
    Folder(String),
    /// A file of this computer's own (the die cache's, a download's) could not be read or written: why.
    Io(String),
    /// Refused before anything was fetched: why.
    Refused(String),
    /// Another die of the image's build is in the cache (the person's own build, or another image), and the fetch was
    /// not asked to replace it. Nothing was fetched.
    AnotherDie {
        /// The build.
        build: String,
        /// The other die's SHA-256.
        sha256: String,
    },
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FetchError::Net(e) => write!(f, "{e}"),
            FetchError::Verify(e) => write!(f, "{e} (nothing was installed)"),
            FetchError::Manifest(e) => write!(f, "{e}"),
            FetchError::Folder(why) | FetchError::Io(why) | FetchError::Refused(why) | FetchError::Listing(why) => {
                f.write_str(why)
            }
            FetchError::AnotherDie { build, .. } => {
                write!(
                    f,
                    "the cache holds another flash image of {build}: replace it to download this one"
                )
            }
        }
    }
}

impl std::error::Error for FetchError {}

impl From<NetError> for FetchError {
    fn from(e: NetError) -> Self {
        FetchError::Net(e)
    }
}

/// What a fetch did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// The die cache holds this very die already.
    AlreadyHere(PathBuf),
    /// Installed.
    Installed {
        /// The die.
        path: PathBuf,
        /// Bytes that came down in this fetch.
        bytes: u64,
        /// Where the download resumed (0: from the start).
        resumed: u64,
        /// What the die cache held of the build before (another die was replaced when `Other`).
        was: Local,
    },
}

/// What a host needs of a die before another takes its place in the cache ([`DieCache::guarded`]): the apps keep it for
/// the phones whose snapshots were taken on it.
pub trait GivesWay: Send + Sync {
    /// Keeps what is needed of the die at `die` (none may be there), then runs `replace`, which puts the other there;
    /// nothing reads the die between the two.
    ///
    /// # Errors
    /// Why it could not be kept, in words: `replace` was not run then; else `replace`'s own.
    fn give_way(&self, die: &Path, replace: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String>;
}

/// A cache's [`GivesWay`], none in most.
#[derive(Clone, Default)]
struct Guard(Option<Arc<dyn GivesWay>>);

impl fmt::Debug for Guard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_some() { "guarded" } else { "unguarded" })
    }
}

impl PartialEq for Guard {
    fn eq(&self, other: &Guard) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Eq for Guard {}

/// The die cache (the `dies/` tree) on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DieCache {
    root: PathBuf,
    guard: Guard,
}

impl DieCache {
    /// The cache whose `dies/` tree is `root`.
    #[must_use]
    pub fn new(root: PathBuf) -> DieCache {
        DieCache {
            root,
            guard: Guard::default(),
        }
    }

    /// The cache with `guard` asked before a die in it gives way to another ([`DieCache::install`]).
    #[must_use]
    pub fn guarded(self, guard: Arc<dyn GivesWay>) -> DieCache {
        DieCache {
            guard: Guard(Some(guard)),
            ..self
        }
    }

    /// The `dies/` tree.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// A cache path ([`crate::cache`]'s, `/`-separated) on disk.
    #[must_use]
    pub fn path(&self, rel: &str) -> PathBuf {
        files::under(&self.root, rel)
    }

    /// Where an image's die is, or would be.
    #[must_use]
    pub fn die(&self, img: &Image) -> PathBuf {
        self.path(&cache::image_die(img))
    }

    /// What the cache holds of `img`'s build at its revision, quickly: the stamp's hash when the stamp names a die of
    /// the file's size, else the die's hash.
    #[must_use]
    pub fn local(&self, img: &Image) -> Local {
        self.judge(img, false)
    }

    /// The same, the die always hashed: what a fetch trusts.
    #[must_use]
    pub fn local_exact(&self, img: &Image) -> Local {
        self.judge(img, true)
    }

    fn judge(&self, img: &Image, exact: bool) -> Local {
        let die = self.die(img);
        let Ok(meta) = std::fs::metadata(&die) else {
            return Local::Absent;
        };
        if !meta.is_file() {
            return Local::Absent;
        }
        let stamp = std::fs::read(self.path(&cache::image_stamp(img)))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        let stamped = stamp.as_ref().and_then(|v| {
            let img = v.get("die")?.get("image")?;
            Some((img.get("size")?.as_u64()?, img.get("sha256")?.as_str()?.to_owned()))
        });
        let sha = match stamped {
            Some((size, sha)) if !exact && size == meta.len() => sha,
            _ => match std::fs::read(&die) {
                Ok(b) => ngfxe_digest::sha256_hex(&b).to_string(),
                Err(_) => return Local::Absent,
            },
        };
        if sha != img.image.sha256 || meta.len() != img.image.size {
            return Local::Other { sha256: sha };
        }
        // this die's first medium: whole only with its others, else fetched again (module docs)
        let named = !exact && stamp.is_some_and(|v| verify::stamps_media(&v, &img.media));
        if img.media.iter().all(|m| self.holds(img, m, named)) {
            Local::Here
        } else {
            Local::Absent
        }
    }

    /// Whether the cache holds `img`'s medium `m`: by its size where the stamp names it (`named`), else by its hash.
    fn holds(&self, img: &Image, m: &Medium, named: bool) -> bool {
        let at = self.path(&cache::image_medium(img, m));
        let sized = std::fs::metadata(&at).is_ok_and(|f| f.is_file() && f.len() == m.image.size);
        sized && (named || std::fs::read(&at).is_ok_and(|b| ngfxe_digest::sha256_hex(&b).as_str() == m.image.sha256))
    }

    /// Installs a checked die, its other media (`media`, in the image's order) and its stamp where the factory puts
    /// them: the old stamp removed first (it described another die), then the other media, the die and the new stamp,
    /// each written whole through a rename. A stamp is therefore never beside a die whose other media are not its own.
    /// Another die there gives way first ([`DieCache::guarded`]).
    ///
    /// # Errors
    /// The host's; a cache inside a git work tree is refused; not every medium given; a die there that could not give
    /// way, which stays as it is.
    pub fn install(&self, img: &Image, die: &[u8], media: &[Vec<u8>], stamp: Option<&[u8]>) -> Result<PathBuf, String> {
        if media.len() != img.media.len() {
            return Err(format!(
                "{}: {} other media for its {}",
                img.id,
                media.len(),
                img.media.len()
            ));
        }
        if inside_git_tree(&self.root) {
            return Err(format!(
                "refusing to write {}: it is inside a git work tree (a flash image is Nokia's firmware)",
                self.root.display()
            ));
        }
        let path = self.die(img);
        let mut put = || self.put(img, die, media, stamp);
        match &self.guard.0 {
            // the same die of one medium, come again: nothing gives way
            Some(g) if !(media.is_empty() && std::fs::read(&path).is_ok_and(|b| b == die)) => {
                g.give_way(&path, &mut put)?;
            }
            _ => put()?,
        }
        Ok(path)
    }

    /// [`DieCache::install`]'s files written in their order.
    fn put(&self, img: &Image, die: &[u8], media: &[Vec<u8>], stamp: Option<&[u8]>) -> Result<(), String> {
        let stamp_path = self.path(&cache::image_stamp(img));
        match std::fs::remove_file(&stamp_path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot remove {}: {e}", stamp_path.display())),
        }
        // the profile beside it is the other die's too; one that stays costs its reader time alone
        let _ = std::fs::remove_file(self.path(&cache::image_profile(img)));
        for (m, bytes) in img.media.iter().zip(media) {
            write_atomic(&self.path(&cache::image_medium(img, m)), bytes)?;
        }
        write_atomic(&self.die(img), die)?;
        if let Some(s) = stamp {
            write_atomic(&stamp_path, s)?;
        }
        Ok(())
    }
}

/// A file of a folder's registry read with `progress` and `cancel`, stopped one byte past `limit` (the size check then refuses it).
fn read_local(
    path: &Path,
    limit: u64,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<Vec<u8>, FetchError> {
    let io = |e: std::io::Error| FetchError::Folder(format!("{}: {e}", path.display()));
    let f = std::fs::File::open(path).map_err(io)?;
    let total = f.metadata().map_err(io)?.len();
    let mut r = f.take(limit + 1);
    let mut out = Vec::with_capacity(usize::try_from(total.min(limit + 1)).unwrap_or(0));
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(FetchError::Net(NetError::Cancelled));
        }
        let n = r.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(buf.get(..n).unwrap_or_default());
        progress(Progress {
            done: out.len() as u64,
            total,
            resumed: 0,
        });
    }
    Ok(out)
}

/// A small file a manifest names, whole.
fn get_small(client: &Client, loc: &Location, max: u64) -> Result<Vec<u8>, FetchError> {
    match loc {
        Location::Url(u) => client.get(u, max).map_err(FetchError::Net),
        Location::Path(p) => {
            let b = std::fs::read(p).map_err(|e| FetchError::Folder(format!("{}: {e}", p.display())))?;
            if b.len() as u64 > max {
                return Err(FetchError::Refused(format!("{}: more than {max} bytes", p.display())));
            }
            Ok(b)
        }
    }
}

/// What [`fetch_listing`] got.
#[derive(Clone, Debug, PartialEq)]
pub struct Got {
    /// What the source offers.
    pub listing: Listing,
    /// The index (or the manifest) as it came, for its signature.
    pub bytes: Vec<u8>,
    /// Where it was: the source asked, or its fallback (a folder's `manifest.json`) when no index was there.
    pub at: Source,
}

/// Whether a fetch failed for want of the file (an HTTP 404; a local file that is not there).
fn not_found(e: &FetchError, loc: &Location) -> bool {
    match (e, loc) {
        (FetchError::Net(NetError::Status { status: 404, .. }), _) => true,
        (FetchError::Folder(_), Location::Path(p)) => !p.exists(),
        _ => false,
    }
}

/// What a source offers ([`crate::listing`]) of what `reads` takes: its index, else a folder's manifest. Each part that
/// may hold flash images it reads is fetched and checked by its size and SHA-256; a part that fails is listed among the
/// skips, and the rest are read.
///
/// # Errors
/// The transfer's, or the refusal of what came.
pub fn fetch_listing(client: &Client, source: &Source, reads: Reads<'_>) -> Result<Got, FetchError> {
    let first = source.manifest();
    let (bytes, at) = match get_small(client, &first, MANIFEST_MAX) {
        Ok(b) => (b, source.clone()),
        Err(e) if not_found(&e, &first) => match source.fallback() {
            Some(f) => (get_small(client, &f.manifest(), MANIFEST_MAX)?, f),
            None => return Err(e),
        },
        Err(e) => return Err(e),
    };
    let mut l = listing::read(&bytes, reads).map_err(|e| FetchError::Listing(e.to_string()))?;
    for part in l.parts(reads) {
        let got = at
            .resolve(&part.url)
            .and_then(|loc| get_small(client, &loc, part.size).map_err(|e| e.to_string()));
        let said = match got {
            Ok(b) => listing::add_part(&mut l, &part, &b, reads).err(),
            Err(e) => Some(format!("the registry's part `{}`: {e}", part.url)),
        };
        l.skipped.extend(said);
    }
    Ok(Got { listing: l, bytes, at })
}

/// How an index's signature stands (`check_signature`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signed {
    /// Signed by one of the keys trusted.
    Trusted(ngfxe_signing::PublicKey),
    /// Signed by the key the index names, which is not pinned (a registry seen for the first time).
    Named(ngfxe_signing::PublicKey),
    /// No signature (a manifest, or an unsigned index).
    Unsigned,
}

/// Checks the index in `got` against its signature (`<index>.sig`, fetched). With `trusted` given (ngfxe's registry
/// and its built-in keys, or a registry whose key is pinned), a signature by one of those keys is required; without, a
/// signed index is checked against the key it names. `last` is the sequence last accepted from the registry.
///
/// # Errors
/// The signature's refusal (missing where required, an untrusted key, bytes it does not match, an older index), or
/// the transfer's.
pub fn check_signature(
    client: &Client,
    got: &Got,
    trusted: Option<&[ngfxe_signing::PublicKey]>,
    last: Option<u64>,
) -> Result<Signed, String> {
    use ngfxe_registry::signed::{self, Trust, Verdict};
    let Some(index) = got.listing.index.as_ref() else {
        return match trusted {
            Some(_) => Err("the registry has no signed index, and this one must be signed".to_owned()),
            None => Ok(Signed::Unsigned),
        };
    };
    let sig = fetch_signature(client, &got.at).map_err(|e| e.to_string())?;
    let named = signed::first_key(index);
    let keys: Vec<ngfxe_signing::PublicKey> = trusted.map_or_else(|| named.into_iter().collect(), <[_]>::to_vec);
    let trust = Trust {
        keys: &keys,
        required: trusted.is_some(),
        last,
    };
    match signed::check(&got.bytes, index, sig.as_deref(), trust).map_err(|e| e.to_string())? {
        Verdict::Signed(k) if trusted.is_some() => Ok(Signed::Trusted(k)),
        Verdict::Signed(k) => Ok(Signed::Named(k)),
        Verdict::Unsigned => Ok(Signed::Unsigned),
    }
}

/// The index's signature file (`<index>.sig`), when the source has one: `None` when it is not there.
///
/// # Errors
/// The transfer's; a missing file is `None`.
pub fn fetch_signature(client: &Client, source: &Source) -> Result<Option<Vec<u8>>, FetchError> {
    let loc = source.signature();
    match get_small(client, &loc, ngfxe_signing::SIG_MAX as u64) {
        Ok(b) => Ok(Some(b)),
        Err(e) if not_found(&e, &loc) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Fetches `img` from `source` into `cache`. Unless `force`, it fetches nothing when the cache holds this very die, and
/// returns [`FetchError::AnotherDie`] when it holds another die of the build (both judged by the die's hash).
/// Otherwise the file comes down into the partial folder (resuming a partial file) and is checked and inflated, the
/// stamp comes down and is checked, the die and stamp are installed, and the partial file is removed. `progress`
/// after every chunk; `cancel` before every read (a cancelled download's partial file stays for the next fetch).
///
/// # Errors
/// [`FetchError`]; a file that fails its check is removed, never resumed.
pub fn fetch(
    client: &Client,
    source: &Source,
    cache: &DieCache,
    img: &Image,
    force: bool,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<Fetched, FetchError> {
    if inside_git_tree(cache.root()) {
        return Err(FetchError::Refused(format!(
            "refusing to write {}: it is inside a git work tree (a flash image is Nokia's firmware)",
            cache.root().display()
        )));
    }
    let was = cache.local_exact(img);
    if !force {
        match &was {
            Local::Here => return Ok(Fetched::AlreadyHere(cache.die(img))),
            // the person's own build, another image's: kept unless asked, before anything comes
            Local::Other { sha256 } => {
                return Err(FetchError::AnotherDie {
                    build: img.build.clone(),
                    sha256: sha256.clone(),
                });
            }
            Local::Absent => {}
        }
    }
    let io = Io { client, source, cancel };
    // the members in turn, their progress one download's
    let mut sum = Sum {
        total: (!img.media.is_empty()).then(|| img.download()),
        ..Sum::default()
    };
    let part = cache.path(&cache::partial(img));
    let got = io.member(&img.file, &part, &mut |p| progress(sum.at(p)))?;
    let die = opened(verify::open_image(img, &got), &part)?;
    sum.next(got.len() as u64);
    let mut parts = vec![part];
    let mut media = Vec::with_capacity(img.media.len());
    for m in &img.media {
        let part = cache.path(&cache::medium_partial(img, m));
        let got = io.member(&m.file, &part, &mut |p| progress(sum.at(p)))?;
        media.push(opened(verify::open_medium(m, &got), &part)?);
        sum.next(got.len() as u64);
        parts.push(part);
    }
    let stamp = match &img.stamp {
        Some(r) => {
            let loc = source.resolve(&r.url).map_err(FetchError::Refused)?;
            let s = get_small(client, &loc, STAMP_MAX)?;
            verify::check_stamp(img, &s).map_err(FetchError::Verify)?;
            Some(s)
        }
        None => None,
    };
    let path = cache
        .install(img, &die, &media, stamp.as_deref())
        .map_err(FetchError::Io)?;
    if let Some(b) = io.profile(img) {
        let _ = write_atomic(&cache.path(&cache::image_profile(img)), &b);
    }
    for part in &parts {
        let _ = std::fs::remove_file(part);
    }
    if let Some(dir) = parts.first().and_then(|p| p.parent()) {
        let _ = std::fs::remove_dir(dir); // only when no other download waits there
    }
    Ok(Fetched::Installed {
        path,
        bytes: sum.done.saturating_sub(sum.resumed),
        resumed: sum.resumed,
        was,
    })
}

/// The progress of an image's members as one download's.
#[derive(Default)]
struct Sum {
    /// What comes down in all, for an image of more than one member; one member's own is its transfer's.
    total: Option<u64>,
    /// The members that came: their bytes, and how many of those were there before.
    done: u64,
    resumed: u64,
    /// Where the member coming down resumed.
    now: u64,
}

impl Sum {
    /// The member's progress as the download's.
    fn at(&mut self, p: Progress) -> Progress {
        self.now = p.resumed;
        Progress {
            done: self.done + p.done,
            total: self.total.unwrap_or(p.total),
            resumed: self.resumed + p.resumed,
        }
    }

    /// A member of `bytes` came whole.
    fn next(&mut self, bytes: u64) {
        self.done += bytes;
        self.resumed += self.now;
        self.now = 0;
    }
}

/// What a member opened to; a file that fails its check is removed, never resumed.
fn opened(r: Result<Vec<u8>, VerifyError>, part: &Path) -> Result<Vec<u8>, FetchError> {
    r.map_err(|e| {
        let _ = std::fs::remove_file(part);
        FetchError::Verify(e)
    })
}

/// A download's means.
struct Io<'a> {
    client: &'a Client,
    source: &'a Source,
    cancel: &'a AtomicBool,
}

impl Io<'_> {
    /// The member `file`, down into `part` (a partial file resumes) or read where it is: its place, then its mirrors. A
    /// transfer that fails tries the next (the same bytes, so the partial file resumes); a cancel, or the last place's
    /// failure, ends it.
    fn member(&self, file: &Remote, part: &Path, track: &mut dyn FnMut(Progress)) -> Result<Vec<u8>, FetchError> {
        let places: Vec<&str> = std::iter::once(file.url.as_str())
            .chain(file.mirrors.iter().map(String::as_str))
            .collect();
        let mut last = None;
        for (i, place) in places.iter().enumerate() {
            let loc = self.source.resolve(place).map_err(FetchError::Refused)?;
            let tried = match &loc {
                Location::Url(u) => self
                    .client
                    .download(u, part, file.size, track, self.cancel)
                    .map_err(FetchError::Net)
                    .and_then(|()| std::fs::read(part).map_err(|e| FetchError::Io(format!("{}: {e}", part.display())))),
                Location::Path(p) => read_local(p, file.size, track, self.cancel),
            };
            match tried {
                Ok(b) => return Ok(b),
                Err(FetchError::Net(NetError::Cancelled)) => return Err(FetchError::Net(NetError::Cancelled)),
                Err(e) if i + 1 < places.len() => last = Some(e),
                Err(e) => return Err(e),
            }
        }
        Err(last.unwrap_or(FetchError::Net(NetError::Cancelled)))
    }

    /// The translator's profile that comes with `img`, checked; `None` where the image has none, or where no place
    /// gives the one its listing names (module docs).
    fn profile(&self, img: &Image) -> Option<Vec<u8>> {
        let p = img.profile.as_ref()?;
        std::iter::once(&p.file.url).chain(&p.file.mirrors).find_map(|place| {
            let loc = self.source.resolve(place).ok()?;
            let got = get_small(self.client, &loc, p.file.size.max(p.image.size)).ok()?;
            verify::open_profile(p, &got).ok()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gzip;
    use crate::manifest::tests::{image, two_media};
    use ngfxe_digest::sha256_hex;
    use ngfxe_testkit::scratch::TempDir;

    /// A folder that serves one synthetic die's member (no stamp): the entry, the die, and the source naming it.
    fn served(dir: &Path) -> (Image, Vec<u8>, Source) {
        let die: Vec<u8> = (0..20_000u32)
            .map(|i| if i % 7 == 0 { 0xFF } else { (i % 13) as u8 })
            .collect();
        let gz = gzip::gzip(&die);
        let mut img = image("ab12-0100");
        img.image.size = die.len() as u64;
        img.image.sha256 = sha256_hex(&die).to_string();
        img.file.size = gz.len() as u64;
        img.file.sha256 = sha256_hex(&gz).to_string();
        img.stamp = None;
        write_atomic(&dir.join(&img.file.url), &gz).unwrap();
        let source = Source::parse(&dir.join("manifest.json").display().to_string()).unwrap();
        (img, die, source)
    }

    /// What a die goes through before another takes its place: the dies it was asked for, and whether it lets them go.
    struct Keeper(std::sync::Mutex<Vec<Vec<u8>>>, bool);

    impl GivesWay for Keeper {
        fn give_way(&self, die: &Path, replace: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
            let there = std::fs::read(die).unwrap_or_default();
            self.0.lock().unwrap().push(there);
            if self.1 {
                replace()
            } else {
                Err("a phone needs it".to_owned())
            }
        }
    }

    /// A guarded cache asks before another die takes the place of the one there, whole at that moment, and never for
    /// the same die come again; one that does not give way stays, with its stamp, and why is said.
    #[test]
    fn a_die_gives_way_to_another_only_once_its_keeper_lets_it() {
        let scratch = TempDir::new("images-guard").expect("a scratch directory");
        let (img, die, source) = served(&scratch.path().join("served"));
        let own = vec![0xA5u8; die.len()];
        let (client, cancel) = (Client::new(), AtomicBool::new(false));
        for lets in [false, true] {
            let keeper = Arc::new(Keeper(std::sync::Mutex::default(), lets));
            let cache = DieCache::new(scratch.path().join(format!("dies-{lets}"))).guarded(keeper.clone());
            write_atomic(&cache.die(&img), &own).unwrap();
            let stamp = cache.path(&cache::image_stamp(&img));
            write_atomic(&stamp, b"its stamp").unwrap();
            let r = fetch(&client, &source, &cache, &img, true, &mut |_| {}, &cancel);
            assert_eq!(*keeper.0.lock().unwrap(), std::slice::from_ref(&own));
            if lets {
                assert!(matches!(r, Ok(Fetched::Installed { .. })), "{r:?}");
                assert_eq!(std::fs::read(cache.die(&img)).unwrap(), die);
                // the same die again: not asked
                cache.install(&img, &die, &[], None).unwrap();
                assert_eq!(keeper.0.lock().unwrap().len(), 1);
            } else {
                assert!(r.is_err_and(|e| e.to_string().contains("a phone needs it")));
                assert_eq!(std::fs::read(cache.die(&img)).unwrap(), own);
                assert_eq!(std::fs::read(&stamp).unwrap(), b"its stamp");
            }
        }
    }

    /// Another die of the build in the cache is kept unless the fetch is forced: refused before anything comes; forced,
    /// replaced and reported. This very die is left as it is.
    #[test]
    fn another_die_of_the_build_is_kept_unless_forced() {
        let scratch = TempDir::new("images-store").expect("a scratch directory");
        let (img, die, source) = served(&scratch.path().join("served"));
        let cache = DieCache::new(scratch.path().join("dies"));
        let own = vec![0xA5u8; die.len()];
        write_atomic(&cache.die(&img), &own).unwrap();
        let (client, cancel) = (Client::new(), AtomicBool::new(false));
        let mut came = 0;
        match fetch(&client, &source, &cache, &img, false, &mut |p| came = p.done, &cancel) {
            Err(e) => assert_eq!(
                e.to_string(),
                "the cache holds another flash image of ab12-0100: replace it to download this one"
            ),
            Ok(f) => panic!("fetched over another die of the build: {f:?}"),
        }
        assert_eq!(came, 0, "nothing came");
        assert_eq!(std::fs::read(cache.die(&img)).unwrap(), own, "the other die kept");
        // forced: replaced, and reported
        let r = fetch(&client, &source, &cache, &img, true, &mut |_| {}, &cancel);
        assert!(
            matches!(
                r,
                Ok(Fetched::Installed {
                    was: Local::Other { .. },
                    ..
                })
            ),
            "{r:?}"
        );
        assert_eq!(std::fs::read(cache.die(&img)).unwrap(), die);
        // this very die: left
        let r = fetch(&client, &source, &cache, &img, false, &mut |_| {}, &cancel);
        assert_eq!(r, Ok(Fetched::AlreadyHere(cache.die(&img))));
    }

    /// A folder that serves one synthetic die of two media with its stamp: the entry, its two media and the source.
    fn served_two(dir: &Path) -> (Image, Vec<u8>, Vec<u8>, Source) {
        let (_, die, source) = served(dir);
        let nand: Vec<u8> = (0..9_000u32).map(|i| (i % 11) as u8).collect();
        let mut img = two_media("ab12-0200");
        let blob = |b: &[u8]| (b.len() as u64, sha256_hex(b).to_string());
        let put = |r: &mut Remote, b: &[u8]| {
            (r.size, r.sha256) = blob(b);
            write_atomic(&dir.join(&r.url), b).unwrap();
        };
        (img.image.size, img.image.sha256) = blob(&die);
        put(&mut img.file, &gzip::gzip(&die));
        (img.media[0].image.size, img.media[0].image.sha256) = blob(&nand);
        put(&mut img.media[0].file, &gzip::gzip(&nand));
        let stamp = serde_json::to_vec(&serde_json::json!({
            "schema": verify::STAMP_SCHEMA,
            "build": img.build,
            "key": {"factory": img.factory, "machine": img.machine_behaviour},
            "die": {
                "image": {"size": img.image.size, "sha256": img.image.sha256},
                "media": [{"slot": "soc.nand", "image": {"size": img.media[0].image.size,
                                                         "sha256": img.media[0].image.sha256}}],
            },
        }))
        .unwrap();
        put(img.stamp.as_mut().unwrap(), &stamp);
        (img, die, nand, source)
    }

    /// Every medium of a die comes and is checked before any is installed; its progress is one download's.
    #[test]
    fn a_die_of_two_media_is_installed_whole() {
        let scratch = TempDir::new("images-two").expect("a scratch directory");
        let dir = scratch.path().join("served");
        let (img, die, nand, source) = served_two(&dir);
        let cache = DieCache::new(scratch.path().join("dies"));
        let (client, cancel) = (Client::new(), AtomicBool::new(false));
        let nand_at = cache.path(&cache::image_medium(&img, &img.media[0]));
        assert_eq!(cache.local(&img), Local::Absent);
        let mut seen: Vec<Progress> = Vec::new();
        let r = fetch(&client, &source, &cache, &img, false, &mut |p| seen.push(p), &cancel).unwrap();
        assert!(matches!(r, Fetched::Installed { bytes, resumed: 0, .. } if bytes == img.download()));
        assert!(seen.iter().all(|p| p.total == img.download()) && seen.is_sorted_by_key(|p| p.done));
        assert_eq!(seen.last().map(|p| p.done), Some(img.download()));
        assert_eq!(std::fs::read(cache.die(&img)).unwrap(), die);
        assert_eq!(std::fs::read(&nand_at).unwrap(), nand);
        assert_eq!((cache.local(&img), cache.local_exact(&img)), (Local::Here, Local::Here));
        // a bad member of the other medium: refused, and nothing of the image installed
        let bad = DieCache::new(scratch.path().join("bad"));
        let gz = dir.join(&img.media[0].file.url);
        let mut bytes = std::fs::read(&gz).unwrap();
        bytes[20] ^= 1;
        write_atomic(&gz, &bytes).unwrap();
        let e = fetch(&client, &source, &bad, &img, false, &mut |_| {}, &cancel).unwrap_err();
        assert!(e.to_string().starts_with("the other medium's file's SHA-256 is"), "{e}");
        assert!(!bad.die(&img).exists() && !bad.path(&cache::image_medium(&img, &img.media[0])).exists());
    }

    /// The translator's profile comes with its image and goes where a session looks for it. One that is not there, is not
    /// the one the listing names or does not inflate leaves the image installed without it, and nothing said; the one of
    /// a die that is replaced goes with it.
    #[test]
    fn a_profile_that_does_not_come_costs_nothing_else() {
        let scratch = TempDir::new("images-profile").expect("a scratch directory");
        let dir = scratch.path().join("served");
        let (mut img, die, _, source) = served_two(&dir);
        let list = b"XLP3 a list".repeat(40);
        let gz = gzip::gzip(&list);
        let mut p = crate::manifest::tests::profile(&img.id);
        (p.image.size, p.image.sha256) = (list.len() as u64, sha256_hex(&list).to_string());
        (p.file.size, p.file.sha256) = (gz.len() as u64, sha256_hex(&gz).to_string());
        let served = dir.join(&p.file.url);
        img.profile = Some(p);
        let (client, cancel) = (Client::new(), AtomicBool::new(false));
        let mut bent = gz.clone();
        bent[20] ^= 1;
        let came: [(&str, Option<&[u8]>, bool); 5] = [
            ("as listed", Some(&gz), true),
            ("inflated on the way", Some(&list), true),
            ("not there", None, false),
            ("a byte changed", Some(&bent), false),
            ("cut short", Some(&gz[..gz.len() - 1]), false),
        ];
        for (i, (what, bytes, kept)) in came.into_iter().enumerate() {
            let cache = DieCache::new(scratch.path().join(format!("dies-{i}")));
            // another die of the build, with its own profile
            write_atomic(&cache.die(&img), &vec![0xA5u8; die.len()]).unwrap();
            let at = cache.path(&cache::image_profile(&img));
            write_atomic(&at, b"the other die's").unwrap();
            match bytes {
                Some(b) => write_atomic(&served, b).unwrap(),
                None => std::fs::remove_file(&served).unwrap(),
            }
            let r = fetch(&client, &source, &cache, &img, true, &mut |_| {}, &cancel);
            assert!(
                matches!(r, Ok(Fetched::Installed { bytes, .. }) if bytes == img.download()),
                "{what}: {r:?}"
            );
            assert_eq!(cache.local_exact(&img), Local::Here, "{what}");
            assert_eq!(std::fs::read(&at).ok(), kept.then(|| list.clone()), "{what}");
        }
    }

    /// The person's own die is never replaced unasked: another first medium is another die, whatever is beside it, and
    /// asks. The image's own first medium with its other medium missing or wrong is half an install, and comes again.
    #[test]
    fn a_die_of_two_media_replaces_another_only_when_asked() {
        let scratch = TempDir::new("images-two-kept").expect("a scratch directory");
        let (img, die, nand, source) = served_two(&scratch.path().join("served"));
        let (client, cancel) = (Client::new(), AtomicBool::new(false));
        let nand_of = |c: &DieCache| c.path(&cache::image_medium(&img, &img.media[0]));
        // their build: another NOR, with this image's NAND, another, or none
        for (i, theirs) in [Some(nand.clone()), Some(vec![7u8; nand.len()]), None]
            .iter()
            .enumerate()
        {
            let cache = DieCache::new(scratch.path().join(format!("theirs-{i}")));
            let own = vec![0xA5u8; die.len()];
            write_atomic(&cache.die(&img), &own).unwrap();
            if let Some(n) = theirs {
                write_atomic(&nand_of(&cache), n).unwrap();
            }
            assert!(matches!(cache.local(&img), Local::Other { .. }), "{i}");
            let e = fetch(&client, &source, &cache, &img, false, &mut |_| {}, &cancel).unwrap_err();
            assert!(matches!(e, FetchError::AnotherDie { .. }), "{i}: {e}");
            assert_eq!(std::fs::read(cache.die(&img)).unwrap(), own, "{i}: kept");
            assert_eq!(
                std::fs::read(nand_of(&cache)).ok(),
                *theirs,
                "{i}: and what is beside it"
            );
            fetch(&client, &source, &cache, &img, true, &mut |_| {}, &cancel).unwrap();
            assert_eq!(cache.local_exact(&img), Local::Here, "{i}: replaced when asked");
        }
        // this image's own, half there
        for (i, half) in [None, Some(vec![7u8; nand.len()]), Some(nand[1..].to_vec())]
            .iter()
            .enumerate()
        {
            let cache = DieCache::new(scratch.path().join(format!("half-{i}")));
            write_atomic(&cache.die(&img), &die).unwrap();
            if let Some(n) = half {
                write_atomic(&nand_of(&cache), n).unwrap();
            }
            assert_eq!(
                (cache.local(&img), cache.local_exact(&img)),
                (Local::Absent, Local::Absent),
                "{i}"
            );
            fetch(&client, &source, &cache, &img, false, &mut |_| {}, &cancel).unwrap();
            assert_eq!(std::fs::read(nand_of(&cache)).unwrap(), nand, "{i}");
        }
    }
}
