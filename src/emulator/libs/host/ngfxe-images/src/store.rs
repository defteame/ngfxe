// SPDX-License-Identifier: MPL-2.0

//! The die cache on disk: what it holds of an image, a checked image installed where the factory would put it
//! ([`crate::cache`]), and the whole fetch ([`fetch`]). Nothing unchecked is ever written under a die's name, nothing
//! is written inside a git work tree (dies are Nokia's firmware), and another die of the build (the person's own
//! build, another image's) is replaced only when asked.

use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use ngfxe_host::files::{self, AtomicError, AtomicStep};

use ngfxe_host::files::inside_git_tree;

use crate::cache;
use crate::listing::{self, Listing};
use crate::manifest::{Image, MANIFEST_MAX, ManifestError, STAMP_MAX};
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
    files::write_atomic(path, &files::process_tmp(path), bytes).map_err(|AtomicError { step, at, error: e }| match step
    {
        AtomicStep::Dir => format!("cannot create {}: {e}", at.display()),
        AtomicStep::Write | AtomicStep::Rename => format!("cannot write {}: {e}", at.display()),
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
    /// A local file: why.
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
            FetchError::Io(why) | FetchError::Refused(why) | FetchError::Listing(why) => f.write_str(why),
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

/// The die cache (the `dies/` tree) on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DieCache {
    root: PathBuf,
}

impl DieCache {
    /// The cache whose `dies/` tree is `root`.
    #[must_use]
    pub fn new(root: PathBuf) -> DieCache {
        DieCache { root }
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
        let stamped = std::fs::read(self.path(&cache::image_stamp(img)))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| {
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
        if sha == img.image.sha256 && meta.len() == img.image.size {
            Local::Here
        } else {
            Local::Other { sha256: sha }
        }
    }

    /// Installs a checked die and its stamp where the factory puts them: the old stamp removed first (it described
    /// another die), then the die and the new stamp each written whole through a rename.
    ///
    /// # Errors
    /// The host's; a cache inside a git work tree is refused.
    pub fn install(&self, img: &Image, die: &[u8], stamp: Option<&[u8]>) -> Result<PathBuf, String> {
        if inside_git_tree(&self.root) {
            return Err(format!(
                "refusing to write {}: it is inside a git work tree (a flash image is Nokia's firmware)",
                self.root.display()
            ));
        }
        let path = self.die(img);
        let stamp_path = self.path(&cache::image_stamp(img));
        match std::fs::remove_file(&stamp_path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot remove {}: {e}", stamp_path.display())),
        }
        write_atomic(&path, die)?;
        if let Some(s) = stamp {
            write_atomic(&stamp_path, s)?;
        }
        Ok(path)
    }
}

/// A local file read with `progress` and `cancel`, stopped one byte past `limit` (the size check then refuses it).
fn read_local(
    path: &Path,
    limit: u64,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<Vec<u8>, FetchError> {
    let io = |e: std::io::Error| FetchError::Io(format!("{}: {e}", path.display()));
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
            let b = std::fs::read(p).map_err(|e| FetchError::Io(format!("{}: {e}", p.display())))?;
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
        (FetchError::Io(_), Location::Path(p)) => !p.exists(),
        _ => false,
    }
}

/// What a source offers ([`crate::listing`]): its index, else a folder's manifest. Each part that may hold flash
/// images is fetched and checked by its size and SHA-256; a part that fails is listed among the skips, and the rest
/// are read.
///
/// # Errors
/// The transfer's, or the refusal of what came.
pub fn fetch_listing(client: &Client, source: &Source) -> Result<Got, FetchError> {
    let first = source.manifest();
    let (bytes, at) = match get_small(client, &first, MANIFEST_MAX) {
        Ok(b) => (b, source.clone()),
        Err(e) if not_found(&e, &first) => match source.fallback() {
            Some(f) => (get_small(client, &f.manifest(), MANIFEST_MAX)?, f),
            None => return Err(e),
        },
        Err(e) => return Err(e),
    };
    let mut l = listing::read(&bytes, listing::VERSION).map_err(|e| FetchError::Listing(e.to_string()))?;
    for part in l.parts() {
        let got = at
            .resolve(&part.url)
            .and_then(|loc| get_small(client, &loc, part.size).map_err(|e| e.to_string()));
        let said = match got {
            Ok(b) => listing::add_part(&mut l, &part, &b, listing::VERSION).err(),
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
    let part = cache.path(&cache::partial(img));
    let mut resumed = 0;
    let mut track = |p: Progress| {
        resumed = p.resumed;
        progress(p);
    };
    // the file's place, then its mirrors: a transfer that fails tries the next (the same bytes, so the partial
    // file resumes); a cancel, or the last place's failure, ends it
    let places: Vec<&str> = std::iter::once(img.file.url.as_str())
        .chain(img.file.mirrors.iter().map(String::as_str))
        .collect();
    let mut got = None;
    let mut last = None;
    for (i, place) in places.iter().enumerate() {
        let loc = source.resolve(place).map_err(FetchError::Refused)?;
        let tried = match &loc {
            Location::Url(u) => client
                .download(u, &part, img.file.size, &mut track, cancel)
                .map_err(FetchError::Net)
                .and_then(|()| std::fs::read(&part).map_err(|e| FetchError::Io(format!("{}: {e}", part.display())))),
            Location::Path(p) => read_local(p, img.file.size, &mut track, cancel),
        };
        match tried {
            Ok(b) => {
                got = Some(b);
                break;
            }
            Err(FetchError::Net(NetError::Cancelled)) => return Err(FetchError::Net(NetError::Cancelled)),
            Err(e) if i + 1 < places.len() => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    let Some(got) = got else {
        return Err(last.unwrap_or(FetchError::Net(NetError::Cancelled)));
    };
    let die = match verify::open_image(img, &got) {
        Ok(d) => d,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(FetchError::Verify(e));
        }
    };
    let stamp = match &img.stamp {
        Some(r) => {
            let loc = source.resolve(&r.url).map_err(FetchError::Refused)?;
            let s = get_small(client, &loc, STAMP_MAX)?;
            verify::check_stamp(img, &s).map_err(FetchError::Verify)?;
            Some(s)
        }
        None => None,
    };
    let path = cache.install(img, &die, stamp.as_deref()).map_err(FetchError::Io)?;
    let _ = std::fs::remove_file(&part);
    if let Some(dir) = part.parent() {
        let _ = std::fs::remove_dir(dir); // only when no other download waits there
    }
    Ok(Fetched::Installed {
        path,
        bytes: (got.len() as u64).saturating_sub(resumed),
        resumed,
        was,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gzip;
    use crate::manifest::tests::image;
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
}
