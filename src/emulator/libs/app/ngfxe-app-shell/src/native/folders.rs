// SPDX-License-Identifier: MPL-2.0

//! The desktop app's files: where they live, and the phone folders' I/O (made, read, reset, listed, written a file at a
//! time through a temporary file and a rename, so what is on disk is always a whole file, what a power cut would
//! leave).
//!
//! | Root | Default | What |
//! |---|---|---|
//! | the data root | `%LOCALAPPDATA%\ngfxe` (XDG data home, `~/Library/Application Support`) | `phones/<slug>/`, `images/` (the local images folder), `dsp-xlat/<program>.xlp` (the DSP translator's profiles kept by DSP program: `crate::dsp`) |
//! | the configuration | `%APPDATA%\ngfxe` (XDG config home) | `keymap.ini`, `gui.toml` (the launcher's memory), `dsp.toml`, `registries.toml`, `skins/<id>/` (the imported skins) |
//! | the die cache | `$NGFXE_CACHE/dies`, else `ngfxe factory`'s (`%LOCALAPPDATA%\ngfxe\dies`) | `<build>/r<N>/final.nor` |
//!
//! Those are an installed program's. A portable copy keeps all three in its `data\` beside the program
//! ([`Roots::portable`]: the data root that folder, `config\` and `dies\` in it), and `--data DIR` under `DIR`
//! ([`Roots::under`]: `data/`, `config/`, `dies/`); `ngfxe_host::portable::home` decides which ([`Roots::of_home`]).
//!
//! The desktop app's window keeps its web view's profile in the same home, in [`WEBVIEW`] ([`Roots::webview`]):
//! `DIR/webview/` beside the roots, a portable copy's `data\webview\` inside its data root; an installed program's
//! where the web view keeps it for the program. Its files are the web view's, never ngfxe's data.

use std::path::{Path, PathBuf};

use ngfxe_app_model::folder::{self, CardStep, ImageStamp, MEDIA_DIR};
use ngfxe_app_model::options::PhoneOptions;
use ngfxe_app_model::store::layout;
use ngfxe_app_proto::library::CardSlot;
use ngfxe_host::files::{self, AtomicError, AtomicStep};

/// The roots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roots {
    /// `<data>/ngfxe`.
    pub data: PathBuf,
    /// `<config>/ngfxe`.
    pub config: PathBuf,
    /// The die caches to list, in order.
    pub caches: Vec<PathBuf>,
    /// Where the desktop app's window keeps its web view's profile, where the home holds it ([`WEBVIEW`]: beside the
    /// roots under `--data`, inside the data root in a portable copy); `None` in the user's folders, where the web view
    /// keeps its own under the program's identifier. The web view's files, never ngfxe's data: *Storage…* neither
    /// counts nor clears them.
    pub webview: Option<PathBuf>,
}

/// The folder of a data home that holds the desktop app's web view profile ([`Roots::webview`]).
pub const WEBVIEW: &str = "webview";

/// The file in the data root that the desktop app locks while it runs ([`Roots::in_use`]).
const IN_USE: &str = "in-use";

impl Roots {
    /// The host's roots: the user's folders, `NGFXE_CACHE` for the die cache.
    ///
    /// # Errors
    /// When the host names no home folder.
    pub fn of_host() -> Result<Roots, String> {
        let base = directories::BaseDirs::new().ok_or("the host names no home folder")?;
        let data = base.data_local_dir().join("ngfxe");
        let config = base.config_dir().join("ngfxe");
        // `ngfxe factory`'s cache, the host's spelling of it: `NGFXE_CACHE`, else the user's cache directory
        // (`%LOCALAPPDATA%\ngfxe`, `$XDG_CACHE_HOME/ngfxe`, `~/Library/Caches/ngfxe`), its `dies/`
        let cache = ngfxe_host::roots::cache().map_err(|_| "the host names no cache folder")?;
        Ok(Roots {
            data,
            config,
            caches: vec![cache.join(layout::DIES)],
            webview: None,
        })
    }

    /// Roots under one folder (tests, `--data`): `data/`, `config/`, `dies/`, the web view's profile in `webview/`.
    #[must_use]
    pub fn under(dir: &Path) -> Roots {
        Roots {
            data: dir.join("data"),
            config: dir.join(layout::CONFIG),
            caches: vec![dir.join(layout::DIES)],
            webview: Some(dir.join(WEBVIEW)),
        }
    }

    /// A portable copy's roots in its data folder `dir` beside the program: the data root is the folder itself (its
    /// `phones/`, `images/`, `dsp-xlat/`), with `config/` and `dies/` in it, and the web view's profile in `webview/`,
    /// where every portable copy has kept it.
    #[must_use]
    pub fn portable(dir: &Path) -> Roots {
        Roots {
            data: dir.to_path_buf(),
            config: dir.join(layout::CONFIG),
            caches: vec![dir.join(layout::DIES)],
            webview: Some(dir.join(WEBVIEW)),
        }
    }

    /// The roots of a data home (`ngfxe_host::portable::home`, where the desktop decides): a named folder's
    /// ([`Roots::under`]), a portable copy's ([`Roots::portable`]), else the user's folders ([`Roots::of_host`]),
    /// including a portable copy that cannot write its folder once the person has chosen the user's folders.
    ///
    /// # Errors
    /// [`Roots::of_host`]'s.
    pub fn of_home(home: &ngfxe_host::portable::Home) -> Result<Roots, String> {
        use ngfxe_host::portable::Home;
        match home {
            Home::Given(dir) => Ok(Roots::under(dir)),
            Home::Beside(dir) => Ok(Roots::portable(dir)),
            Home::User | Home::Unwritable { .. } => Roots::of_host(),
        }
    }

    /// The empty file the desktop app locks while it runs, so that one copy has the data folder (its `one_copy`): only
    /// the system's lock on it counts, never the file. *Storage…* neither counts nor clears it.
    #[must_use]
    pub fn in_use(&self) -> PathBuf {
        self.data.join(IN_USE)
    }

    /// The phones' root.
    #[must_use]
    pub fn phones(&self) -> PathBuf {
        self.data.join(layout::PHONES)
    }

    /// Where a host keeps the images picked for it that are copies of its own: each in a folder of its own.
    #[must_use]
    pub fn images(&self) -> PathBuf {
        self.data.join(layout::IMAGES)
    }

    /// Where such a host keeps the pictures and sounds picked for a phone's options.
    #[must_use]
    pub fn media(&self) -> PathBuf {
        self.data.join(layout::MEDIA)
    }

    /// Where the DSP translator profile kept for the DSP program of identity `id` lies
    /// ([`crate::dsp::program_profile_of`]): `<data>/dsp-xlat/<id>.xlp`.
    #[must_use]
    pub fn program_profile(&self, id: &str) -> PathBuf {
        self.data.join(crate::dsp::PROGRAMS).join(format!("{id}.xlp"))
    }

    /// The translators' stores' folder ([`crate::xlat_store`]): `<data>/xlat`.
    #[must_use]
    pub fn xlat_stores(&self) -> PathBuf {
        self.data.join(crate::xlat_store::DIR)
    }

    /// The key map.
    #[must_use]
    pub fn keymap(&self) -> PathBuf {
        self.config.join(layout::KEYMAP_FILE)
    }

    /// The launcher's memory.
    #[must_use]
    pub fn gui_toml(&self) -> PathBuf {
        self.config.join(layout::LAUNCHER_FILE)
    }

    /// The installed skin packages, a folder each (`<configuration>/skins/<id>/`).
    #[must_use]
    pub fn skins(&self) -> PathBuf {
        self.config.join(layout::SKINS)
    }

    /// A person's skin drafts, a folder each beside the installed packages (`skin-drafts/<id>/`).
    #[must_use]
    pub fn skin_drafts(&self) -> PathBuf {
        self.config.join(layout::SKIN_DRAFTS)
    }
}

/// Writes `bytes` as the whole of `path` through `path.tmp` and a rename, so the file is either as it was or all new
/// (the host's atomic write, [`ngfxe_host::files::write_atomic`], with the app's temporary name, which the folder walks
/// skip, and its words).
///
/// # Errors
/// The host's; the message names the file, but for want of room ([`files::NO_ROOM`]).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = files::sibling(path, ".tmp");
    files::write_atomic(path, &tmp, bytes).map_err(|AtomicError { step, at, error: e }| {
        files::refused(&e, || match step {
            AtomicStep::Dir => format!("cannot create {}: {e}", at.display()),
            AtomicStep::Write => format!("cannot write {}: {e}", tmp.display()),
            AtomicStep::Rename => format!("cannot rename {} to {}: {e}", tmp.display(), path.display()),
        })
    })
}

/// `text` as the whole of `path`, or why not in a person's words.
fn plainly(path: &Path, text: &str) -> Result<(), String> {
    files::write_atomic(path, &files::sibling(path, ".tmp"), text.as_bytes())
        .map_err(|e| files::refusal(&e.error).to_owned())
}

/// Writes a phone's kept state into its folder `dir`, all of it or none: `files`, each its path there and its bytes, and
/// `adds`, what goes to the end of a file there (a memory card's pieces).
///
/// # Errors
/// The host's: the folder holds the state before, whole.
pub fn keep_together(dir: &Path, files: &[(String, Vec<u8>)], adds: &[files::Added<'_>]) -> Result<(), AtomicError> {
    files::write_and_add_together(dir, folder::COMMIT_FILE, files, adds)
}

/// Copies `from` to `to` through `to.tmp` and a rename, as [`write_atomic`] writes: `to` is either as it was or the
/// whole copy, never part of it (a phone's files duplicated or taken in, the app closed mid-way). The copy can be
/// written whatever `from` allows, which stays as it is.
///
/// # Errors
/// The host's; the message names the file, but for want of room ([`files::NO_ROOM`]).
pub fn copy_atomic(from: &Path, to: &Path) -> Result<(), String> {
    let tmp = files::sibling(to, ".tmp");
    let r = to
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .map_err(|e| files::refused(&e, || format!("cannot create the folder of {}: {e}", to.display())))
        .and_then(|()| {
            std::fs::copy(from, &tmp)
                .and_then(|_| make_writable(&tmp))
                // synced through a handle that may write (Windows flushes no file opened to read)
                .and_then(|()| std::fs::OpenOptions::new().write(true).open(&tmp).and_then(|f| f.sync_all()))
                .map_err(|e| files::refused(&e, || format!("cannot copy {} to {}: {e}", from.display(), tmp.display())))
        })
        .and_then(|()| {
            std::fs::rename(&tmp, to).map_err(|e| format!("cannot rename {} to {}: {e}", tmp.display(), to.display()))
        });
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Lets this user write the file at `path`: a copy of a read-only file is read-only too.
fn make_writable(path: &Path) -> std::io::Result<()> {
    let mut may = std::fs::metadata(path)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if may.mode() & 0o200 != 0 {
            return Ok(());
        }
        may.set_mode(may.mode() | 0o200);
    }
    #[cfg(not(unix))]
    {
        if !may.readonly() {
            return Ok(());
        }
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "Unix, where it lets everybody write, is above"
        )]
        may.set_readonly(false);
    }
    std::fs::set_permissions(path, may)
}

/// Every file under `dir`, each as its `/`-separated path below it (after `top` when that is not empty: the walked
/// folder's own name, where a zip holds the folder), with where it is on disk, sorted by path. A linked folder inside
/// is not followed; a file or a link to a file is listed. At most `max` files, and `max` folders entered (past that,
/// the first the host listed; the caller reports it). A folder that does not read holds none.
#[must_use]
pub fn walk(dir: &Path, top: &str, max: usize) -> Vec<(String, PathBuf)> {
    walked(dir, top, max).0
}

/// Every file under `dir` as [`walk`] lists them, all of them.
///
/// # Errors
/// The first folder that does not read, unless it went meanwhile.
pub fn walk_all(dir: &Path, top: &str) -> Result<Vec<(String, PathBuf)>, String> {
    let (files, unread) = walked(dir, top, usize::MAX);
    unread.map_or(Ok(files), Err)
}

/// [`walk`], with why the first folder of those that did not read did not.
fn walked(dir: &Path, top: &str, max: usize) -> (Vec<(String, PathBuf)>, Option<String>) {
    let mut out = Vec::new();
    let mut unread = None;
    let mut entered = 0;
    let mut todo = vec![(top.to_owned(), dir.to_path_buf())];
    while let Some((rel, d)) = todo.pop() {
        if entered >= max {
            break;
        }
        entered += 1;
        let mut refused = |e: std::io::Error| {
            if e.kind() != std::io::ErrorKind::NotFound {
                unread.get_or_insert_with(|| format!("{}: {e}", d.display()));
            }
        };
        let rd = match std::fs::read_dir(&d) {
            Ok(rd) => rd,
            Err(e) => {
                refused(e);
                continue;
            }
        };
        for e in rd {
            if out.len() >= max {
                break;
            }
            let (e, kind) = match e.and_then(|e| e.file_type().map(|kind| (e, kind))) {
                Ok(e) => e,
                Err(e) => {
                    refused(e);
                    continue;
                }
            };
            let name = e.file_name();
            let name = name.to_string_lossy();
            let r = if rel.is_empty() {
                name.into_owned()
            } else {
                format!("{rel}/{name}")
            };
            let p = e.path();
            if kind.is_dir() {
                todo.push((r, p));
            } else if !kind.is_symlink() || p.is_file() {
                out.push((r, p));
            }
        }
    }
    out.sort();
    (out, unread)
}

/// Opens a folder or a file with the system's own program (the file manager, the editor), as the desktop app opens its
/// folders.
pub fn open_path(path: &str) {
    let r = if cfg!(windows) {
        std::process::Command::new("explorer").arg(path).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path).spawn()
    };
    drop(r);
}

/// The person's Downloads folder, as the system names it (Windows' own, `$XDG_DOWNLOAD_DIR`, `~/Downloads`): where the
/// save dialog of a copy they keep starts. `None` where the host names none.
#[must_use]
pub fn downloads() -> Option<PathBuf> {
    directories::UserDirs::new().and_then(|u| u.download_dir().map(Path::to_path_buf))
}

/// Seconds since 1970 now (the host's wall clock, `ngfxe_host::clock::unix_now`; 0 if it reads before 1970):
/// `rtc.txt`'s `saved_unix`, file names.
#[must_use]
pub fn unix_now() -> u64 {
    ngfxe_host::clock::unix_now().unwrap_or(0)
}

/// A phone folder on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneDir {
    /// Its path.
    pub path: PathBuf,
}

impl PhoneDir {
    /// The folder at `path`.
    #[must_use]
    pub fn new(path: PathBuf) -> PhoneDir {
        PhoneDir { path }
    }

    /// The folder for a slug under the phones' root.
    #[must_use]
    pub fn of(roots: &Roots, slug: &str) -> PhoneDir {
        PhoneDir::new(roots.phones().join(slug))
    }

    /// Its name (the slug).
    #[must_use]
    pub fn slug(&self) -> String {
        self.path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    }

    /// The kept die.
    #[must_use]
    pub fn die(&self) -> PathBuf {
        self.path.join(MEDIA_DIR).join(folder::NOR_FILE)
    }

    /// The backup domain.
    #[must_use]
    pub fn rtc(&self) -> PathBuf {
        self.path.join(folder::RTC_FILE)
    }

    /// The options.
    #[must_use]
    pub fn options_path(&self) -> PathBuf {
        self.path.join(folder::OPTIONS_FILE)
    }

    /// The source image's record.
    #[must_use]
    pub fn stamp_path(&self) -> PathBuf {
        self.path.join(folder::STAMP_FILE)
    }

    /// The snapshots.
    #[must_use]
    pub fn snapshots(&self) -> PathBuf {
        self.path.join(folder::SNAPSHOTS_DIR)
    }

    /// The replay logs.
    #[must_use]
    pub fn replays(&self) -> PathBuf {
        self.path.join(folder::REPLAYS_DIR)
    }

    /// The moment its running phone was left in ([`crate::resume::FILE`]).
    #[must_use]
    pub fn left(&self) -> PathBuf {
        self.path.join(folder::RESUME_FILE)
    }

    /// The mark that it was gone on from ([`crate::resume::TRIED`]).
    #[must_use]
    pub fn left_tried(&self) -> PathBuf {
        self.path.join(folder::RESUME_TRIED)
    }

    /// Whether it holds a kept die: a file with something in it (an empty one is no memory: [`Self::die_is_empty`]).
    #[must_use]
    pub fn has_die(&self) -> bool {
        std::fs::metadata(self.die()).is_ok_and(|m| m.is_file() && m.len() > 0)
    }

    /// Whether its kept die is an empty file: no memory (`ngfxe_app_shell::launch::Place::empty_die`; a die from a save
    /// cut short).
    #[must_use]
    pub fn die_is_empty(&self) -> bool {
        std::fs::metadata(self.die()).is_ok_and(|m| m.is_file() && m.len() == 0)
    }

    /// The options it keeps, over `base`; `base` when it keeps none (or they do not read).
    #[must_use]
    pub fn options(&self, base: &PhoneOptions) -> PhoneOptions {
        std::fs::read_to_string(self.options_path())
            .ok()
            .and_then(|t| PhoneOptions::from_toml(&t, base).ok())
            .unwrap_or_else(|| base.clone())
    }

    /// Writes its options.
    ///
    /// # Errors
    /// Why not, in a person's words.
    pub fn save_options(&self, o: &PhoneOptions) -> Result<(), String> {
        plainly(&self.options_path(), &o.to_toml())
    }

    /// Its source image's record, if it has one that reads.
    #[must_use]
    pub fn stamp(&self) -> Option<ImageStamp> {
        std::fs::read_to_string(self.stamp_path())
            .ok()
            .and_then(|t| ImageStamp::from_toml(&t))
    }

    /// Writes its source image's record.
    ///
    /// # Errors
    /// Why not, in a person's words.
    pub fn save_stamp(&self, s: &ImageStamp) -> Result<(), String> {
        plainly(&self.stamp_path(), &s.to_toml())
    }

    /// Finishes a write of the kept state that was cut short (the computer went off, another program had a file open), so
    /// its files are of one moment. Before any of them is read; never while the phone runs.
    ///
    /// # Errors
    /// Why not, in a person's words: the files must not be read yet.
    pub fn finish(&self) -> Result<(), String> {
        files::finish_together(&self.path, folder::COMMIT_FILE).map_err(|e| files::refusal(&e.error).to_owned())?;
        self.settle_cards()
    }

    /// Forgets the kept state (*Reset*: the die, what is kept beside it (the SIM card's contents, a 6230's NAND), the
    /// RTC and the phone's mailbox; snapshots, screenshots and the memory card stay).
    ///
    /// # Errors
    /// The host's.
    pub fn reset(&self) -> Result<(), String> {
        // a write of it cut short goes with it
        let commit = self.path.join(folder::COMMIT_FILE);
        let named = |p: &PathBuf| {
            p.file_name()
                .is_some_and(|n| folder::reset_beside(&n.to_string_lossy()))
        };
        let beside = self.media_beside().into_iter().filter(named);
        for p in [commit, self.die(), self.rtc()].into_iter().chain(beside) {
            match std::fs::remove_file(&p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("cannot remove {}: {e}", p.display())),
            }
        }
        let mailbox = self.path.join(folder::MAILBOX_DIR);
        match std::fs::remove_dir_all(&mailbox) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("cannot remove {}: {e}", mailbox.display()))
            }
            _ => Ok(()),
        }
    }

    /// The memory card in the phone's slot.
    #[must_use]
    pub fn card(&self) -> PathBuf {
        self.path.join(MEDIA_DIR).join(folder::CARD_FILE)
    }

    /// The memory card taken out last.
    #[must_use]
    pub fn card_out(&self) -> PathBuf {
        self.path.join(MEDIA_DIR).join(folder::CARD_OUT_FILE)
    }

    /// The sizes of both, read off their files' first bytes.
    #[must_use]
    pub fn card_slot(&self) -> CardSlot {
        let size = |p: PathBuf| {
            use std::io::Read as _;
            let f = std::fs::File::open(p).ok()?;
            let len = f.metadata().ok()?.len();
            let mut head = Vec::new();
            f.take(24).read_to_end(&mut head).ok()?;
            ngfxe_card::Image::size_in(&head, len)
        };
        CardSlot {
            card: size(self.card()),
            out: size(self.card_out()),
            drive: None,
        }
    }

    /// A memory card that a move left on its way put where it belongs (`ngfxe_app_model::folder::card_left`).
    fn settle_cards(&self) -> Result<(), String> {
        let aside = self.card().with_file_name(folder::CARD_MOVING_FILE);
        if !aside.exists() {
            return Ok(());
        }
        let r = match folder::card_left(self.card().exists(), self.card_out().exists()) {
            Some(to) => std::fs::rename(&aside, aside.with_file_name(to)),
            None => std::fs::remove_file(&aside),
        };
        r.map_err(|e| files::refusal(&e).to_owned())
    }

    /// Puts a memory card in the slot, or takes it out, by `steps` (`ngfxe_app_model::folder::card_steps`); `new`: the one that
    /// goes in. Its file is whole beside its place before any card moves.
    ///
    /// # Errors
    /// Why not, in a person's words: the cards are as they were, or the one that was in is the one taken out.
    pub fn move_cards(&self, steps: &[CardStep], new: Option<&[u8]>) -> Result<(), String> {
        self.settle_cards()?;
        let (card, out) = (self.card(), self.card_out());
        let aside = card.with_file_name(folder::CARD_MOVING_FILE);
        let said = |e: std::io::Error| files::refusal(&e).to_owned();
        if let Some(b) = new {
            write_atomic(&aside, b)?;
        }
        let moved = |from: &Path, to: &Path| std::fs::rename(from, to).map_err(said);
        for s in steps {
            match s {
                CardStep::DropOut => std::fs::remove_file(&out).map_err(said)?,
                CardStep::TakeOut => moved(&card, &out)?,
                CardStep::PutNew => moved(&aside, &card)?,
                CardStep::PutBack => moved(&out, &card)?,
                CardStep::Swap => {
                    moved(&out, &aside)?;
                    moved(&card, &out)?;
                    moved(&aside, &card)?;
                }
            }
        }
        Ok(())
    }

    /// What is kept beside the die (`ngfxe_app_model::folder::beside_die`): the SIM card's contents (`upp.sim`), a
    /// 6230's NAND (`upp.nand`) and memory card (`upp.mmc`).
    #[must_use]
    pub fn media_beside(&self) -> Vec<PathBuf> {
        let Some(media) = self.die().parent().map(Path::to_path_buf) else {
            return Vec::new();
        };
        let mut v: Vec<PathBuf> = std::fs::read_dir(&media)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| folder::beside_die(&e.file_name().to_string_lossy()))
            .map(|e| e.path())
            .collect();
        v.sort();
        v
    }
}

/// The kept phones under the phones' root: each folder with its record (none for a folder without one).
#[must_use]
pub fn kept_phones(roots: &Roots) -> Vec<(PhoneDir, Option<ImageStamp>)> {
    let Ok(rd) = std::fs::read_dir(roots.phones()) else {
        return Vec::new();
    };
    let mut v: Vec<(PhoneDir, Option<ImageStamp>)> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| {
            let d = PhoneDir::new(e.path());
            let s = d.stamp();
            (d, s)
        })
        .collect();
    v.sort_by(|a, b| a.0.path.cmp(&b.0.path));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    #[test]
    fn atomic_writes_leave_whole_files() {
        let scratch = TempDir::new("core-folders-atomic").unwrap();
        let d = scratch.path();
        let p = d.join("a").join("b.bin");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two!").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two!");
        assert!(!d.join("a").join("b.bin.tmp").exists());
        // a copy the same way: whole, over what was there, no temporary left
        let c = d.join("c").join("copy.bin");
        write_atomic(&c, b"old").unwrap();
        copy_atomic(&p, &c).unwrap();
        assert_eq!(std::fs::read(&c).unwrap(), b"two!");
        assert!(!d.join("c").join("copy.bin.tmp").exists());
        assert!(copy_atomic(&d.join("absent"), &c).is_err());
        assert_eq!(
            std::fs::read(&c).unwrap(),
            b"two!",
            "a copy that fails leaves the file as it was"
        );
    }

    #[test]
    fn a_copy_of_a_read_only_file_can_be_written() {
        let scratch = TempDir::new("core-folders-read-only").unwrap();
        let d = scratch.path();
        let (from, to) = (d.join("from.bin"), d.join("to.bin"));
        write_atomic(&from, b"one").unwrap();
        let was = std::fs::metadata(&from).unwrap().permissions();
        let mut only_read = was.clone();
        only_read.set_readonly(true);
        std::fs::set_permissions(&from, only_read).unwrap();
        // to a new file, and over one that is there
        for _ in 0..2 {
            copy_atomic(&from, &to).unwrap();
            assert_eq!(std::fs::read(&to).unwrap(), b"one");
            let copy = std::fs::OpenOptions::new().write(true).open(&to).unwrap();
            copy.set_len(1).unwrap();
        }
        assert!(!d.join("to.bin.tmp").exists());
        assert!(
            std::fs::metadata(&from).unwrap().permissions().readonly(),
            "the file copied stays as it was"
        );
        std::fs::set_permissions(&from, was).unwrap();
    }

    #[test]
    fn a_folder_is_walked_sorted_under_its_top_and_up_to_its_cap() {
        let scratch = TempDir::new("core-folders-walk").unwrap();
        let d = scratch.path();
        std::fs::create_dir_all(d.join("media").join("deep")).unwrap();
        for f in ["b.txt", "a.txt", "media/die.nor", "media/deep/x"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let names = |top: &str, max| -> Vec<String> { walk(d, top, max).into_iter().map(|(r, _)| r).collect() };
        assert_eq!(
            names("", usize::MAX),
            ["a.txt", "b.txt", "media/deep/x", "media/die.nor"]
        );
        assert_eq!(
            names("phone", usize::MAX),
            [
                "phone/a.txt",
                "phone/b.txt",
                "phone/media/deep/x",
                "phone/media/die.nor"
            ]
        );
        assert_eq!(walk(d, "", usize::MAX)[3].1, d.join("media").join("die.nor"));
        assert_eq!(names("", 2).len(), 2, "no more than the cap");
        assert!(
            walk(&d.join("absent"), "", usize::MAX).is_empty(),
            "a folder that does not read holds none"
        );
    }

    /// All of a folder, or why not: one inside that does not read is an error, which [`walk`] takes for an empty one.
    #[cfg(unix)]
    #[test]
    fn a_folder_is_walked_whole_or_not_at_all() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = TempDir::new("core-folders-whole").unwrap();
        let d = scratch.path();
        let shut = d.join("media");
        std::fs::create_dir_all(&shut).unwrap();
        write_atomic(&shut.join("die.nor"), b"x").unwrap();
        write_atomic(&d.join("a.txt"), b"x").unwrap();
        assert_eq!(walk_all(d, "").unwrap(), walk(d, "", usize::MAX));
        assert!(walk_all(&d.join("absent"), "").unwrap().is_empty());
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
        // the superuser reads it all the same
        if std::fs::read_dir(&shut).is_err() {
            let why = walk_all(d, "").unwrap_err();
            assert!(why.starts_with(&shut.display().to_string()), "{why}");
            assert_eq!(walk(d, "", usize::MAX).len(), 1);
        }
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    /// A link at `link` to the folder `to`: a symbolic link.
    #[cfg(unix)]
    fn link_dir(to: &Path, link: &Path) -> Option<()> {
        std::os::unix::fs::symlink(to, link).ok()
    }

    /// A link at `link` to the folder `to`: a symbolic link, else a junction (which needs no privilege).
    #[cfg(windows)]
    fn link_dir(to: &Path, link: &Path) -> Option<()> {
        std::os::windows::fs::symlink_dir(to, link).ok().or_else(|| {
            std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(to)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|_| ())
        })
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn a_linked_folder_inside_is_not_followed_and_a_loop_ends() {
        let scratch = TempDir::new("core-folders-links").unwrap();
        let d = scratch.path();
        let (top, other) = (d.join("top"), d.join("other"));
        std::fs::create_dir_all(top.join("a")).unwrap();
        std::fs::create_dir_all(top.join("b")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::File::create(top.join("a").join("x")).unwrap();
        std::fs::File::create(other.join("y")).unwrap();
        // two links back to the top and one out of it
        for (at, to) in [("a/up", &top), ("b/up", &top), ("out", &other)] {
            link_dir(to, &files::under(&top, at)).unwrap_or_else(|| panic!("a folder link at {at}"));
        }
        let names: Vec<String> = walk(&top, "", usize::MAX).into_iter().map(|(r, _)| r).collect();
        assert_eq!(names, ["a/x"]);
        // the walked folder itself may be a link
        assert_eq!(walk(&top.join("out"), "", usize::MAX).len(), 1);
    }

    #[test]
    fn folders_entered_count_toward_the_cap() {
        let scratch = TempDir::new("core-folders-deep").unwrap();
        let d = scratch.path();
        let deep = files::under(d, "a/b/c/d");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::File::create(deep.join("f")).unwrap();
        assert_eq!(walk(d, "", 5).len(), 1);
        assert!(
            walk(d, "", 4).is_empty(),
            "four folders entered: the fifth, which holds the file, is not"
        );
    }

    #[test]
    fn a_portable_copy_keeps_every_root_in_its_data_folder() {
        use ngfxe_host::portable::Home;
        let d = PathBuf::from("copy").join("data");
        let r = Roots::of_home(&Home::Beside(d.clone())).unwrap();
        assert_eq!(r, Roots::portable(&d));
        assert_eq!(r.phones(), d.join("phones"));
        for p in [r.gui_toml(), r.keymap(), r.skins(), r.program_profile("x")] {
            assert!(p.starts_with(&d), "{} in the data folder", p.display());
        }
        assert!(r.caches.iter().all(|c| c.starts_with(&d)));
        assert_eq!(Roots::of_home(&Home::Given(d.clone())).unwrap(), Roots::under(&d));
    }

    /// The window's web view profile where the home is a folder: beside the roots under `--data`, in a portable copy's
    /// data folder where every copy has kept it (its page's own settings in it); none in the user's folders, where the
    /// web view keeps its own.
    #[test]
    fn the_web_view_keeps_its_profile_in_the_home_where_the_home_is_a_folder() {
        use ngfxe_host::portable::Home;
        let d = PathBuf::from("home");
        let given = Roots::of_home(&Home::Given(d.clone())).unwrap();
        let profile = d.join("webview");
        assert_eq!(given.webview.as_ref(), Some(&profile));
        let roots = [&given.data, &given.config].into_iter().chain(&given.caches);
        assert!(roots.into_iter().all(|r| !profile.starts_with(r)), "outside every root");
        let copy = d.join("data");
        assert_eq!(
            Roots::of_home(&Home::Beside(copy.clone())).unwrap().webview,
            Some(copy.join("webview"))
        );
        if let Ok(user) = Roots::of_home(&Home::User) {
            assert_eq!(user.webview, None);
        }
    }

    #[test]
    fn a_phone_folder_keeps_and_resets() {
        let scratch = TempDir::new("core-folders-phone").unwrap();
        let d = scratch.path();
        let roots = Roots::under(d);
        let p = PhoneDir::of(&roots, "AB-12-v1.00-01020304");
        assert_eq!(p.slug(), "AB-12-v1.00-01020304");
        assert!(!p.has_die() && !p.die_is_empty());
        // no backup domain file yet: a new cell
        assert!(matches!(
            ngfxe_host::rtc::load(&files::Native, &p.rtc().display().to_string(), 0),
            Ok(None)
        ));
        // an empty die is no memory
        write_atomic(&p.die(), &[]).unwrap();
        assert!(!p.has_die() && p.die_is_empty());
        write_atomic(&p.die(), &[1, 2, 3]).unwrap();
        write_atomic(&p.rtc(), b"the backup domain").unwrap();
        assert!(p.has_die() && p.rtc().exists());
        // a 6230's NAND and the SIM card's contents beside its die
        let (nand, sim) = (p.die().with_extension("nand"), p.die().with_extension("sim"));
        write_atomic(&nand, &[4, 5]).unwrap();
        write_atomic(&sim, &[6]).unwrap();
        let card = p.die().with_extension("mmc");
        write_atomic(&card, &[7]).unwrap();
        assert_eq!(p.media_beside(), [card.clone(), nand.clone(), sim.clone()]);
        let o = PhoneOptions {
            scale: 4,
            ..PhoneOptions::default()
        };
        p.save_options(&o).unwrap();
        assert_eq!(p.options(&PhoneOptions::default()).scale, 4);
        p.reset().unwrap();
        assert!(!p.has_die() && !p.rtc().exists() && !nand.exists() && !sim.exists());
        assert!(card.exists(), "the memory card stays in");
        // put in, taken out, changed for the other, and a move that was cut short
        let there = || [p.card(), p.card_out()].map(|f| std::fs::read(f).ok());
        p.move_cards(&[CardStep::TakeOut, CardStep::PutNew], Some(&[8]))
            .unwrap();
        assert_eq!(there(), [Some(vec![8]), Some(vec![7])]);
        p.move_cards(&[CardStep::Swap], None).unwrap();
        assert_eq!(there(), [Some(vec![7]), Some(vec![8])]);
        std::fs::rename(p.card_out(), p.card().with_file_name(folder::CARD_MOVING_FILE)).unwrap();
        std::fs::rename(p.card(), p.card_out()).unwrap();
        p.finish().unwrap();
        assert_eq!(
            there(),
            [Some(vec![8]), Some(vec![7])],
            "the change that was cut short is finished"
        );
        p.move_cards(&[CardStep::DropOut, CardStep::TakeOut], None).unwrap();
        assert_eq!(there(), [None, Some(vec![8])]);
        assert_eq!(p.card_slot(), CardSlot::default(), "neither is a card's file");
        let image = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap();
        p.move_cards(&[CardStep::PutNew], Some(&image.to_file())).unwrap();
        assert_eq!((p.card_slot().card, p.card_slot().out), (Some(32_112_640), None));
        assert!(p.options_path().exists(), "a reset keeps the options");
        assert_eq!(kept_phones(&roots).len(), 1);
    }
}
