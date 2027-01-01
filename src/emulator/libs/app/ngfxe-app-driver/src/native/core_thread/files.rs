// SPDX-License-Identifier: MPL-2.0

//! Files by path (`Capability::HostDialogs`, `Capability::HostFiles`): the page's pickers as the shell's own dialogs
//! and what is dropped onto its window, each taken in by the host, never copied through the page.
//!
//! - Images (the image picker, a dropped file that is neither content nor a skin) are listed by path in the recent
//!   list, each first judged from its bytes on its own thread as the web's import judges one
//!   (`ngfxe_app_shell::intake`): only an image a phone ngfxe runs takes is listed, and the report says why any other
//!   was left out. Entries already on the list that no phone runs are taken off at a scan, once, with a notice (the
//!   files untouched). A skin picked as an image is imported as a skin.
//! - A folder (*Import phone instance folder…*, a dropped folder) is read as the web's import reads one
//!   (`ngfxe_app_model::store::layout::classify`): a die cache's dies listed by path, an ngfxe phone folder kept
//!   (copied into the data folder's `phones/`, never over an existing one), loose images listed; images and dies judged
//!   as above.
//! - An exported instance's zip (*Import phone instance…*, a dropped zip that holds no package) is recognised as the
//!   web's import does (`crate::exported`) and read with `ngfxe_app_shell::zip::instance`: its one phone folder written
//!   into `phones/`, never over an existing one, as an import takes a phone in (`ngfxe_app_model::travel`: no port of its
//!   PC tools open); a `.zip` of no instance or of several is refused; a file of another
//!   name that holds none is judged like any other.
//! - A drop goes by what it holds, as the web's does (`src/emulator/apps/ngfxe-app-ui/src/model/input/dropRoute.ts`): a
//!   skin (a `.ngfxe-skin`, a folder with its `skin.json`; a `skin.toml` is refused with the reason) is imported;
//!   content (by name, else by first bytes: `ngfxe_content::sniff`) is installed on the running phone; a firmware
//!   package's file is offered for a build (answered as the build picker's are, `Event::FirmwareFiles`); anything else
//!   goes to the list of phones. A package's file goes by its content (a Phoenix flash file, a manifest, an installer,
//!   by first bytes whatever its name: `ngfxe_emu_factory::personal::looks_like_package`), as does a folder holding
//!   one; an installer `.exe` or product file `.pm` by name; an archive (a `.zip`, `.7z` or `.rar` by signature) by
//!   what it holds, read off the core's thread: an installer or a package's files make it the build's, else (an
//!   exported instance) the list's.
//! - Skins are imported into the configuration folder's `skins/` (`ngfxe_app_shell::native::skins`); the page asks for
//!   an imported skin's picture (a TIFF sent as a PNG of its pixels, which a web view shows).
//! - Content is read by the shell's rules (`ngfxe_app_shell::native::content`) and queued on the running phone's
//!   virtual PC module, which the driver lends the phone's cable once a slice.
//! - *Export phone instance* writes the folder's zip (`ngfxe_app_shell::zip`, its files under the folder's name) where
//!   the save dialog says, off the core thread; *Export flash image…* copies an image's file there, whole or not at
//!   all.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use ngfxe_app_model::command::{Notice, PhoneState};
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::content::{self, QueueCmd, Via};
use ngfxe_app_model::files::{FileHeld, FilesDeleted, FolderHeld, FolderMade, words as deletes};
use ngfxe_app_model::folder;
use ngfxe_app_model::personal::{PersonalList, PersonalView, words};
use ngfxe_app_model::store::layout::{self, Place};
use ngfxe_app_model::sync::{PcSync, words as syncs};
use ngfxe_app_model::travel;
use ngfxe_app_proto::protocol::envelope::event_json;
use ngfxe_app_proto::protocol::{
    DragGuess, Event, ImportFor, ImportReport, LeftOut, PickFor, SkinFileBytes, SkinFileCopy,
};
use ngfxe_app_shell::intake;
use ngfxe_app_shell::native::content::read_content;
use ngfxe_app_shell::native::folders;
use ngfxe_app_shell::native::launch::start_die;
use ngfxe_app_shell::native::skins;
use ngfxe_app_shell::skinedit::{self, Refusal};
use ngfxe_app_shell::startdie::NO_START_DIE;
use ngfxe_emu_proto::factory;
use ngfxe_emu_session::snapshot;

use super::{Core, In, Pace};
use crate::exported::{self, Taken};
use crate::image_export;
use crate::native::blob_message;
use crate::native::copies::Copies;
use ngfxe_app_shell::native::dialogs::{Ask, Pick, written_by};

/// What a dialog was asked for.
pub(in crate::native) enum Asked {
    /// A page's picker; content may go into a folder of the phone's.
    For(PickFor, Option<FolderHeld>),
    /// *Export phone instance*: the zip's name and the folder it holds.
    Export {
        /// The zip's name.
        name: String,
        /// The phone's folder.
        dir: PathBuf,
        /// Its snapshots and replay logs too.
        history: bool,
    },
    /// A skin package's *Export*: the file's name and the package's id.
    ExportSkin {
        /// The file's name.
        name: String,
        /// The package's id.
        package: String,
    },
    /// *Export flash image…*: the file's name and where the image is.
    ExportImage {
        /// The file's name.
        name: String,
        /// Where the image is.
        from: ImageFrom,
    },
    /// A copy the person keeps (a captured sound's *Save*, *Export outlines as SVG…*): the file's name and what it
    /// holds.
    SaveCopy {
        /// The file's name proposed.
        name: String,
        /// What is written.
        from: CopyFrom,
    },
    /// What a memory card is made of (*Insert card…*).
    Card(folder::CardFrom, u32),
    /// Files for a card there is (*Add files…* into one of its folders).
    CardFiles,
    /// *Save card image…*: the file's name and where the card is.
    SaveCard {
        /// The file's name.
        name: String,
        /// The card's file.
        card: PathBuf,
    },
    /// A save of files the running phone sent: their ids.
    Received(Vec<String>),
    /// A save of a phone's own files: the key they were opened with, what it takes, whether it is one file, and whether
    /// it is a zip.
    PhoneFiles {
        /// The key.
        key: String,
        /// What it takes.
        what: crate::native::files_helper::What,
        /// One file.
        one: bool,
        /// A zip.
        zip: bool,
    },
}

/// What a copy the person keeps holds.
#[derive(Clone, Debug)]
pub(in crate::native) enum CopyFrom {
    /// A file of the phone's folder, copied whole.
    File(PathBuf),
    /// Text the page made.
    Text(String),
}

/// Where a flash image to export is.
#[derive(Clone, Debug)]
pub(in crate::native) enum ImageFrom {
    /// A file of its own.
    File(PathBuf),
    /// In a snapshot.
    Snapshot {
        /// The snapshot's file.
        file: PathBuf,
        /// The phone's replays, whose start dies it may have been taken on.
        replays: PathBuf,
        /// The phone's image, which it may have been taken on too.
        image: PathBuf,
    },
}

impl ImageFrom {
    /// Writes the image to `to` and each medium kept beside it (the 6230's NAND) beside that, under the same name with
    /// its own extension (`crate::image_export`): each file whole or not at all, the image's own last, so a failed
    /// export leaves none (a medium written before a failure is taken away again). Returns the files written beside it.
    fn write(&self, to: &Path) -> Result<Vec<PathBuf>, String> {
        let name = to.display().to_string();
        let mut beside = Vec::new();
        let r = match self {
            ImageFrom::File(from) => {
                let at = from.display().to_string();
                let mut media = image_export::beside_files(&at, &name)
                    .map(|(from, to)| (PathBuf::from(from), PathBuf::from(to)))
                    .filter(|(from, _)| from.is_file());
                media
                    .try_for_each(|(from, out)| {
                        folders::copy_atomic(&from, &out)?;
                        beside.push(out);
                        Ok::<(), String>(())
                    })
                    .and_then(|()| folders::copy_atomic(from, to))
            }
            ImageFrom::Snapshot { file, replays, image } => {
                let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
                let die = bytes.get(..snapshot::HEAD).and_then(snapshot::die_of);
                let (start, laid) = die
                    .and_then(|die| start_die(replays, image, die, |_| true))
                    .ok_or_else(|| NO_START_DIE.to_owned())?;
                // the file beside it that the snapshot is read over, where it has one
                let mut disk = snapshot::read_over(&bytes).and_then(|slot| {
                    let at = ngfxe_emu_session::open::media::beside(&start.display().to_string(), slot);
                    ngfxe_app_shell::native::launch::read_upto(Path::new(&at), ngfxe_card::disk::FILE_MAX).ok()
                });
                let media = snapshot::media(&bytes, &laid, &mut |_| disk.take())?;
                let mut files = image_export::of_media(&name, media).into_iter();
                let nor = files.next().map(|(_, b)| b).unwrap_or_default();
                files
                    .try_for_each(|(out, b)| {
                        let out = PathBuf::from(out);
                        folders::write_atomic(&out, &b)?;
                        beside.push(out);
                        Ok::<(), String>(())
                    })
                    .and_then(|()| folders::write_atomic(to, &nor))
            }
        };
        match r {
            Ok(()) => Ok(beside),
            Err(e) => {
                for out in &beside {
                    let _ = std::fs::remove_file(out);
                }
                Err(e)
            }
        }
    }
}

/// What a dropped thing is (the web's routing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::native) enum Routed {
    /// A skin package.
    Skin,
    /// Content for the running phone.
    Content,
    /// A firmware package's file (an installer, a product file, a flash file, a folder of them): offered for a build.
    Package,
    /// An archive (by its signature): a package's or an exported instance's, told by what it holds, off the core's
    /// thread (`Core::offer`).
    Archive,
    /// An image, a die cache, a phone folder, anything else: the list of phones.
    Firmware,
}

/// An import's work while its files are judged ([`Core::import`], on its own thread): the report so far, the files to
/// judge (each with its folder, by index), each folder with the files it left (none for an image or a phone), and the
/// media picked beside images.
#[derive(Default)]
pub(in crate::native) struct Import {
    /// The report so far.
    report: ImportReport,
    /// The files to judge, each with its name in the report (a folder's by its path in what was dropped or picked) and
    /// its folder.
    judge: Vec<(PathBuf, String, Option<usize>)>,
    /// The folders, each with how many of its files it left.
    folders: Vec<(PathBuf, usize)>,
    /// Each medium picked beside an image (the 6230's NAND beside its NOR), and that image: left out with it, for its
    /// reason, where it is.
    beside: Vec<(PathBuf, PathBuf)>,
    /// The copies made for the app among them.
    copies: Copies,
}

/// `file`, the app's own copy of what was picked, and the files `with` it, taken into a new folder of `under`: where it is
/// now.
fn kept_apart(under: &Path, file: &Path, with: &[&Path]) -> Result<PathBuf, String> {
    let fresh = (1u32..)
        .map(|n| under.join(n.to_string()))
        .find(|d| !d.exists())
        .unwrap_or_else(|| under.to_owned());
    let taken = std::fs::create_dir_all(&fresh).and_then(|()| {
        std::iter::once(&file).chain(with).try_for_each(|f| {
            let to = fresh.join(name_of(f));
            // one disk as a rule: a new name. Else a copy, and the one picked goes with the others (`Copies`)
            std::fs::rename(f, &to).or_else(|_| std::fs::copy(f, &to).map(|_| ()))
        })
    });
    match taken {
        Ok(()) => Ok(fresh.join(name_of(file))),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&fresh);
            Err(e.to_string())
        }
    }
}

/// The image among those kept under `under` ([`kept_apart`]) that `file` is byte for byte, under its name.
fn same_image(under: &Path, file: &Path) -> Option<PathBuf> {
    let len = std::fs::metadata(file).ok()?.len();
    let name = name_of(file);
    let mut bytes = None;
    std::fs::read_dir(under).ok()?.flatten().find_map(|d| {
        let at = d.path().join(&name);
        if std::fs::metadata(&at).ok()?.len() != len {
            return None;
        }
        if bytes.is_none() {
            bytes = Some(std::fs::read(file).ok()?);
        }
        (std::fs::read(&at).ok() == bytes).then_some(at)
    })
}

/// A file an import would list, judged from its bytes (`ngfxe_app_shell::intake`; `models`: the models ngfxe runs, read
/// once per import): `Ok` for an image a phone ngfxe runs takes, else the file (`name`) left out and why (one larger
/// than any image is not read).
fn judge_file(models: &intake::Models, p: &Path, name: &str) -> Result<(), LeftOut> {
    let unread = |e: std::io::Error| LeftOut::new(name, e.to_string());
    let size = std::fs::metadata(p).map_err(unread)?.len();
    if let Some(l) = intake::too_large(name, size) {
        return Err(l);
    }
    let bytes = std::fs::read(p).map_err(unread)?;
    intake::judge(models, p, name, &bytes).map(|_| ())
}

/// The bytes the quick check reads of a file whose name says nothing (the web's `HEAD`).
const HEAD: usize = 4096;
/// The most files a dropped or picked folder is read for (a die cache's work folders hold many).
const WALK_MAX: usize = 20_000;
/// The most files of a dropped folder looked at for a package's (an installed package holds a few hundred).
const PACKAGE_LOOK: usize = 2_000;

/// The folder the program came in, where its licence and notices are beside it: the running program's, or on macOS
/// the one holding its bundle (`ngfxe.app/Contents/MacOS/…`: the zip's files are beside the bundle).
fn program_folder() -> Option<PathBuf> {
    let dir = ngfxe_host::portable::program_dir()?;
    let bundle = dir
        .ancestors()
        .find(|a| a.extension().is_some_and(|e| e == "app"))
        .and_then(Path::parent)
        .map(Path::to_path_buf);
    Some(bundle.unwrap_or(dir))
}

/// A file's extension by its name ([`content::ext_of`]).
fn ext_of(p: &Path) -> String {
    content::ext_of(&name_of(p))
}

/// A file's or a folder's name: the last part of its path (a path with none, whole).
pub(super) fn name_of(p: &Path) -> String {
    p.file_name()
        .map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// A file's first [`HEAD`] bytes (none where it does not read).
fn head_of(p: &Path) -> Vec<u8> {
    std::fs::File::open(p)
        .and_then(|f| {
            use std::io::Read as _;
            let mut b = Vec::with_capacity(HEAD);
            f.take(HEAD as u64).read_to_end(&mut b).map(|_| b)
        })
        .unwrap_or_default()
}

/// Whether a file's first bytes are an archive's signature (a `.zip`'s, `.7z`'s or `.rar`'s: RAR 4 and RAR 5 share
/// their first six bytes).
fn is_archive(head: &[u8]) -> bool {
    head.starts_with(b"PK\x03\x04")
        || head.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C])
        || head.starts_with(b"Rar!\x1A\x07")
}

/// Whether a folder holds a firmware package's file by its content (an unpacked or installed package; the first
/// [`PACKAGE_LOOK`] files are looked at).
fn holds_package(dir: &Path) -> bool {
    folders::walk(dir, "", PACKAGE_LOOK)
        .iter()
        .any(|(_, p)| ngfxe_emu_factory::personal::looks_like_package(&head_of(p)))
}

/// What a dropped path is: a folder with a `skin.json` (or a `skin.toml`, which the import then refuses with the
/// reason) or a `.ngfxe-skin` is a skin; a folder holding a package's file is a build's, another folder firmware; a
/// file that is a package's by content is a build's, an archive by signature goes by what it holds, else by extension,
/// else by first bytes.
pub(in crate::native) fn route(p: &Path) -> Routed {
    if p.is_dir() {
        return if p.join(ngfxe_skin::v5::MANIFEST).is_file() || p.join(ngfxe_skin::v5::OLD_MANIFEST).is_file() {
            Routed::Skin
        } else if holds_package(p) {
            Routed::Package
        } else {
            Routed::Firmware
        };
    }
    let ext = ext_of(p);
    if ext == ngfxe_skin::v5::EXTENSION {
        return Routed::Skin;
    }
    let head = head_of(p);
    if !content::is_content(&ext) && ngfxe_emu_factory::personal::looks_like_package(&head) {
        return Routed::Package;
    }
    if is_archive(&head) && !content::is_content(&ext) {
        return Routed::Archive;
    }
    if content::is_content(&ext) {
        return Routed::Content;
    }
    if content::FIRMWARE_EXTS.contains(&ext.as_str()) {
        return Routed::Firmware;
    }
    if content::PACKAGE_EXTS.contains(&ext.as_str()) {
        return Routed::Package;
    }
    if ngfxe_content::sniff(&head, &name_of(p)) == ngfxe_content::Kind::Unknown {
        Routed::Firmware
    } else {
        Routed::Content
    }
}

/// A drag's guess from its paths' routes (`dragging`): content when there is some and all of it is.
pub(in crate::native) fn drag_guess(routes: impl IntoIterator<Item = Routed>) -> DragGuess {
    let mut routes = routes.into_iter().peekable();
    if routes.peek().is_some() && routes.all(|r| r == Routed::Content) {
        DragGuess::Content
    } else {
        DragGuess::Unknown
    }
}

/// Every file under `dir` as paths below its parent (`<dir's name>/…`, `/`-separated), sorted, at most [`WALK_MAX`]:
/// the shell's walk ([`folders::walk`]) under the folder's name.
fn walk(dir: &Path) -> Vec<(String, PathBuf)> {
    folders::walk(dir, &name_of(dir), WALK_MAX)
}

/// Copies a folder and its contents to `to` (a new folder), each file whole or not at all (`folders::copy_atomic`: an
/// app closed mid-way leaves no truncated file, a phone's memory included). A linked folder inside is not followed; a
/// link to a file is copied as its file.
fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to)
        .map_err(|e| ngfxe_host::files::refused(&e, || format!("cannot create {}: {e}", to.display())))?;
    let entries = std::fs::read_dir(from).map_err(|e| format!("cannot read {}: {e}", from.display()))?;
    for e in entries.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        match e.file_type() {
            Ok(t) if t.is_dir() => copy_dir(&src, &dst)?,
            Ok(t) if t.is_symlink() && src.is_dir() => {}
            _ => folders::copy_atomic(&src, &dst)?,
        }
    }
    Ok(())
}

/// An imported phone's folder once it is all at `to`, each file an import decides about as `ngfxe_app_model::travel` settles
/// it: what this computer opens by the name, however the file was spelled.
fn took_in(to: &Path) -> Result<(), String> {
    for name in travel::CHECKED {
        let at = to.join(name);
        let refused = |e: std::io::Error| format!("{}: {e}", at.display());
        // a folder by that name is no file to read
        if at.is_dir() {
            std::fs::remove_dir_all(&at).map_err(refused)?;
        }
        match travel::settled(name, std::fs::read(&at).ok().as_deref()) {
            Some(b) => folders::write_atomic(&at, &b)?,
            None if at.exists() => std::fs::remove_file(&at).map_err(refused)?,
            None => {}
        }
    }
    Ok(())
}

/// A phone taken in to the new folder `to` by `fill`, a write of its state that was cut short finished, then settled
/// ([`took_in`]); what is not taken in whole is taken away again, so it can be tried once more.
fn take_phone(to: &Path, fill: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let finish = || folders::PhoneDir::new(to.to_path_buf()).finish();
    let r = fill().and_then(|()| finish()).and_then(|()| took_in(to));
    if r.is_err() {
        let _ = std::fs::remove_dir_all(to);
    }
    r
}

/// A phone folder's zip written at `to`, a file at a time (as the web's *Export phone instance* makes it: its files under
/// the folder's name, each as it travels, `ngfxe_app_model::travel`; `history`: its snapshots and replay logs too), and
/// `first`, the files it adds (a phone's that never ran: [`first_memory`]; the flash image its snapshots need:
/// `super::kept_images::for_export`), through a temporary moved over it.
fn zip_folder(dir: &Path, to: &Path, history: bool, first: &[(String, Vec<u8>)]) -> Result<(), String> {
    let tmp = ngfxe_host::files::process_tmp(to);
    let r = zip_into(dir, &tmp, history, first)
        .and_then(|()| std::fs::rename(&tmp, to).map_err(|e| format!("{}: {e}", to.display())));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// [`zip_folder`]'s archive written into the new file `at`.
fn zip_into(dir: &Path, at: &Path, history: bool, first: &[(String, Vec<u8>)]) -> Result<(), String> {
    let refused = |e: std::io::Error| ngfxe_host::files::refused(&e, || format!("{}: {e}", at.display()));
    if let Some(parent) = at.parent() {
        std::fs::create_dir_all(parent).map_err(refused)?;
    }
    let mut out = std::fs::File::create(at).map_err(refused)?;
    let unix = folders::unix_now();
    let mut zip = ngfxe_app_shell::zip::Stream::new();
    let files = folders::walk_all(dir, &name_of(dir))?;
    let memory = format!("{}/{}", folder::MEDIA_DIR, folder::NOR_FILE);
    let own = files.iter().filter_map(|(rel, _)| Some(rel.split_once('/')?.1));
    if !own.chain(first.iter().map(|(f, _)| f.as_str())).any(|f| f == memory) {
        return Err(NO_MEMORY.to_owned());
    }
    for (rel, p) in files {
        let own = rel.split_once('/').map_or(rel.as_str(), |(_, own)| own);
        // a file `first` stands in for goes once, as `first` has it: never two of one name in the zip
        if !travel::goes(own, history) || first.iter().any(|(f, _)| f == own) {
            continue;
        }
        let bytes = match std::fs::read(&p) {
            Ok(b) => b,
            // gone since the walk (a replay pruned as the phone runs)
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && travel::past(own) => continue,
            Err(e) => return Err(format!("{rel} does not read: {e}")),
        };
        let Some(b) = travel::given_out(own, &bytes, history) else {
            continue;
        };
        out.write_all(&zip.file(&rel, &b, unix)?).map_err(refused)?;
        out.write_all(&b).map_err(refused)?;
    }
    for (rel, b) in first {
        out.write_all(&zip.file(&format!("{}/{rel}", name_of(dir)), b, unix)?)
            .map_err(refused)?;
        out.write_all(b).map_err(refused)?;
    }
    out.write_all(&zip.finish()?).map_err(refused)?;
    // on the disk before it is said to be: a full one, or a folder elsewhere, may refuse it only now
    out.sync_all().map_err(refused)
}

/// Why there is no zip of a phone's folder that holds no memory.
const NO_MEMORY: &str = "the phone's memory is not in its folder";

/// What the zip of a phone that never ran adds, by its path in the folder: the memory it would start with, its flash
/// image laid as its first die (`ngfxe_app_shell::startdie::first_die`), and each medium lying beside the image (a
/// 6230's NAND, `layout::MEDIA_BESIDE_IMAGE`) beside that die, where a session reads it, erased where the phone was made
/// of an image without it (`crate::kept::first_medium`), so the zip brings the phone back, whole, on a computer without
/// that image. Nothing for a phone with a memory of its own.
///
/// # Errors
/// A part of its own memory is gone, it has no memory and no image named, its image or a medium beside it does not read, or the image does not lay: an export
/// without it would not bring the phone back as it would start.
fn first_memory(dir: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let d = folders::PhoneDir::new(dir.to_path_buf());
    let record = super::phones::record_of(&d);
    if d.has_die() {
        super::phones::whole_memory(&d, &record.unwrap_or_default())?;
        return Ok(Vec::new());
    }
    let Some(record) = record.filter(|r| !r.image.is_empty()) else {
        return Err(NO_MEMORY.to_owned());
    };
    let image = Path::new(&record.image);
    let bytes = std::fs::read(image).map_err(|e| {
        format!(
            "it has never run and its flash image does not read ({}: {e})",
            image.display()
        )
    })?;
    let die = ngfxe_app_shell::startdie::first_die(&name_of(image), &bytes)?;
    let rel = d
        .die()
        .strip_prefix(dir)
        .map(|r| r.to_string_lossy().replace('\\', "/"))
        .map_err(|_| "its memory's place is outside its folder".to_owned())?;
    let mut first = vec![(rel.clone(), die)];
    let board = ngfxe_app_shell::phones::beside_image(&record);
    for slot in layout::MEDIA_BESIDE_IMAGE {
        let at = ngfxe_emu_session::open::media::beside(&record.image, slot);
        match std::fs::read(&at) {
            Ok(b) => first.push((ngfxe_emu_session::open::media::beside(&rel, slot), b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => first.extend(
                crate::kept::first_medium(&record, &board, slot)?
                    .map(|b| (ngfxe_emu_session::open::media::beside(&rel, slot), b)),
            ),
            Err(e) => {
                return Err(format!(
                    "it has never run and the {slot} beside its flash image does not read ({at}: {e})"
                ));
            }
        }
    }
    Ok(first)
}

impl Core {
    /// The running phone's folder, when a phone runs.
    fn running_dir(&self) -> Option<PathBuf> {
        self.phone.as_ref().map(|p| PathBuf::from(p.dir()))
    }

    /// The flash image the phone in the folder `dir` runs from, where the library has it.
    fn image_of(&self, dir: &Path) -> Option<PathBuf> {
        let slug = name_of(dir);
        let phone = self
            .phone_row(&ngfxe_app_shell::cards::phone_key(&slug))
            .map(|(i, _)| i.path);
        phone.or_else(|| {
            self.found
                .images
                .iter()
                .find(|i| i.slug() == slug)
                .map(|i| i.path.clone())
        })
    }

    /// A row's phone folder (`""`: the running phone's).
    fn folder_of(&self, key: &str) -> Option<PathBuf> {
        if key.is_empty() {
            return self.running_dir();
        }
        self.dir_for(key).map(|d| d.path)
    }

    /// Asks the shell for a dialog on its own thread (one at a time); its answer comes back as [`In::Answered`]. Whether
    /// it was asked; if not, the request failed.
    pub(super) fn ask(&mut self, asked: Asked, ask: Ask) -> bool {
        if self.asking {
            self.failed("A dialog is open: answer it first");
            return false;
        }
        self.asking = true;
        let (dialogs, me, req) = (std::sync::Arc::clone(&self.dialogs), self.me.clone(), self.serving);
        let owns = self.owns_picks;
        let spawned = std::thread::Builder::new()
            .name("ngfxe-dialog".to_owned())
            .spawn(move || {
                let paths = dialogs.ask(&ask);
                // a place to write is the dialogs' own to clear (`Dialogs::written`, `Dialogs::dropped`)
                let read = owns && matches!(ask.pick, Pick::File | Pick::Files | Pick::Folder);
                let copies = Copies::of(read, &paths);
                let _ = me.send(In::Answered(asked, paths, copies, req));
            });
        if spawned.is_err() {
            self.asking = false;
            self.failed("The dialog did not open: no thread for it");
            return false;
        }
        true
    }

    /// A page's picker, as the shell's own dialog (`Command::Pick`).
    pub(super) fn pick(&mut self, what: PickFor, folder: Option<FolderHeld>) {
        let dir = match what {
            PickFor::Images => self.roots.caches.first().cloned(),
            PickFor::Snapshot => self.running_dir().map(|d| d.join(folder::SNAPSHOTS_DIR)),
            _ => None,
        };
        if what == PickFor::Snapshot && self.phone.is_none() {
            self.notice(Notice::error(
                "A snapshot loads into a running phone: power one on first",
            ));
            return;
        }
        self.ask(Asked::For(what, folder), Ask::of(what, dir));
    }

    /// A dialog's answer: what was picked taken in, or *Export phone instance*'s zip written. Whoever reads a file later
    /// than now keeps `copies`.
    pub(super) fn answered(&mut self, asked: Asked, paths: Vec<PathBuf>, copies: &Copies) {
        match asked {
            Asked::Export { name, dir, history } => {
                self.write_export(name, dir, history, paths.into_iter().next());
            }
            Asked::ExportImage { name, from } => self.write_image(name, from, paths.into_iter().next()),
            Asked::Card(from, mb) => self.card_of(from, mb, paths, copies),
            Asked::CardFiles => self.card_files_picked(paths, copies),
            Asked::SaveCard { name, card } => self.write_card(name, card, paths.into_iter().next()),
            Asked::ExportSkin { name, package } => self.write_skin(name, &package, paths.into_iter().next()),
            Asked::SaveCopy { name, from } => self.write_copy(name, from, paths.into_iter().next()),
            Asked::Received(ids) => self.received_to(&ids, paths.into_iter().next()),
            Asked::PhoneFiles { key, what, one, zip } => {
                self.files_to(&key, what, (one, zip), paths.into_iter().next());
            }
            // a dialog given up answers nothing
            Asked::For(..) if paths.is_empty() => {}
            Asked::For(PickFor::Images | PickFor::Folder | PickFor::Instance, _) => self.import(&paths, copies),
            Asked::For(PickFor::Camera, _) => self.picked_input(ImportFor::Camera, &paths[0]),
            Asked::For(PickFor::Mic, _) => self.picked_input(ImportFor::Mic, &paths[0]),
            Asked::For(PickFor::Snapshot, _) => {
                let path = paths[0].display().to_string();
                if self.phone.is_some() {
                    self.load_snapshot(Some(path));
                } else {
                    self.notice(Notice::error(
                        "A snapshot loads into a running phone: power one on first",
                    ));
                }
            }
            Asked::For(PickFor::Content, folder) => self.install_content(&paths, folder.as_ref()),
            Asked::For(PickFor::Skin | PickFor::SkinFolder, _) => {
                let report = self.install_skins(&paths);
                self.skins_changed(report);
            }
            // a firmware package's files, or its folder, for a build: identified
            Asked::For(PickFor::Firmware | PickFor::FirmwareFolder, _) => self.firmware_files(paths, copies.clone()),
        }
    }

    /// A picture or a sound a dialog answered with, kept first where it is the app's own copy
    /// ([`super::super::Options::owns_picks`]).
    fn picked_input(&self, purpose: ImportFor, p: &Path) {
        if !self.owns_picks {
            return self.imported_file(purpose, p);
        }
        match kept_apart(&self.roots.media(), p, &[]) {
            Ok(at) => self.imported_file(purpose, &at),
            Err(e) => self.failed(format!("{}: {e}", name_of(p))),
        }
    }

    /// A picture or a sound for the phone's options, by its path (the page's `imported`: the options name it), and the
    /// note both hosts give of it (`crate::picked`).
    fn imported_file(&self, purpose: ImportFor, p: &Path) {
        let path = p.display().to_string();
        let note = crate::picked::note(purpose, &path);
        self.post(&Event::Imported { purpose, path });
        self.post(&Event::ImportReport(Box::new(ImportReport::notes(
            note.into_iter().collect(),
        ))));
    }

    /// On a phone that accepts content, drops go to its install queue, or onto its memory card where it takes them by it,
    /// including files in folders. Otherwise each file goes by its own type so firmware still reaches the library. Skins
    /// always go to the skin importer.
    pub(super) fn drop_paths(&mut self, paths: Vec<PathBuf>) {
        let copies = Copies::of(self.owns_picks, &paths);
        let (mut skins, mut content, mut firmware, mut package, mut archives) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        if self
            .phone
            .as_ref()
            .is_some_and(|p| self.drop_on_card || p.face().abilities.content)
        {
            for p in paths {
                match route(&p) {
                    Routed::Skin => skins.push(p),
                    _ if p.is_dir() => content.extend(walk(&p).into_iter().map(|(_, f)| f)),
                    _ => content.push(p),
                }
            }
            if !skins.is_empty() {
                let report = self.install_skins(&skins);
                self.skins_changed(report);
            }
            if !content.is_empty() {
                self.dropped_content(content, &copies);
            }
            return;
        }
        for p in paths {
            match route(&p) {
                Routed::Skin => skins.push(p),
                Routed::Content => content.push(p),
                Routed::Firmware => firmware.push(p),
                Routed::Package => package.push(p),
                Routed::Archive => archives.push(p),
            }
        }
        // a package's files for a build: identified off this thread and answered as the build picker's are; an archive
        // likewise told by what it holds, the list taking one that holds no package (an exported instance)
        if !package.is_empty() || !archives.is_empty() {
            self.offer(package, archives, copies.clone());
        }
        if !skins.is_empty() {
            let report = self.install_skins(&skins);
            self.skins_changed(report);
        }
        if !firmware.is_empty() {
            self.import(&firmware, &copies);
        }
        if !content.is_empty() {
            self.dropped_content(content, &copies);
        }
    }

    /// Content dropped onto the window: onto the memory card where a folder of it is shown, or where the phone takes content
    /// by its card (kept for the page's `Command::CardAdd`, which switches a running phone off and on again for it, the
    /// person asked), else installed, into the folder shown where there is one: a folder of the card too, where a link reaches
    /// the phone's drives.
    fn dropped_content(&mut self, content: Vec<PathBuf>, copies: &Copies) {
        let folder = self.drop_into.clone();
        let reached = self.phone.as_ref().is_some_and(|p| p.face().abilities.drives);
        match folder {
            f if self.drop_on_card || (!reached && f.as_ref().is_some_and(|f| f.card)) => {
                self.card_files = (content, copies.clone());
                self.post(&Event::CardFiles {
                    folder: f.filter(|f| f.card),
                });
            }
            f => self.install_content(&content, f.as_ref()),
        }
    }

    /// Files dragged over the window (`None`: they left, or were dropped): what their drop would do, sent to the page
    /// as for its own drags (`Event::Drag`, the drop overlay): content when every file is content by the drop's route,
    /// else unknown (firmware, a skin, a mix).
    pub(super) fn dragging(&mut self, paths: Option<&[PathBuf]>) {
        self.post(&Event::Drag {
            guess: paths.map(|ps| drag_guess(ps.iter().map(|p| route(p)))),
        });
    }

    /// Takes images and folders into the list of phones, reporting a line each. What would be an image (a lone file, a
    /// folder's image-named file, a die cache's die) is first judged from its bytes (`ngfxe_app_shell::intake`) on its
    /// own thread ([`In::Judged`]); the report follows ([`Core::judged`]). A skin picked as an image is imported as a
    /// skin.
    pub(super) fn import(&mut self, paths: &[PathBuf], copies: &Copies) {
        let mut work = Import {
            copies: copies.clone(),
            ..Import::default()
        };
        let mut skins = false;
        // a medium beside a file picked with it (the 6230's NAND beside its NOR, in the same folder): never judged on
        // its own; it stays beside its image, where a session reads it, or is left out with it
        let image_of = |p: &PathBuf| {
            paths
                .iter()
                .find(|o| *o != p && o.parent() == p.parent() && layout::medium_beside_image(&name_of(p), &name_of(o)))
        };
        for p in paths {
            if p.is_file()
                && let Some(image) = image_of(p)
            {
                work.beside.push((p.clone(), image.clone()));
                continue;
            }
            if p.is_dir() {
                self.import_folder(p, &mut work);
            } else if !p.is_file() {
                work.report.left_out.push(LeftOut::new(name_of(p), "not found"));
            } else if ext_of(p) == ngfxe_skin::v5::EXTENSION {
                // where a skin package goes, whatever picked it
                match self.install_skin(p) {
                    Ok(note) => work.report.notes.push(note),
                    Err(l) => work.report.left_out.push(l),
                }
                skins = true;
            } else if let Some(taken) = self.import_zip(p) {
                // an exported instance's zip, by its name or by what it holds (a zip is never a firmware image)
                match taken {
                    Ok(()) => work.report.phones += 1,
                    Err(l) => work.report.left_out.push(l),
                }
            } else {
                work.judge.push((p.clone(), name_of(p), None));
            }
        }
        if skins {
            self.skins = skins::load(&self.roots.skins());
            self.skin_library();
        }
        if work.judge.is_empty() {
            return self.judged(work, Vec::new());
        }
        let (me, req) = (self.me.clone(), self.serving);
        let candidates: Vec<(PathBuf, String)> = work.judge.iter().map(|(p, n, _)| (p.clone(), n.clone())).collect();
        let spawned = std::thread::Builder::new()
            .name("ngfxe-import".to_owned())
            .spawn(move || {
                let models = intake::Models::read();
                let verdicts = candidates.iter().map(|(p, n)| judge_file(&models, p, n)).collect();
                let _ = me.send(In::Judged(Box::new(work), verdicts, req));
            });
        if let Err(e) = spawned {
            self.failed(format!("Import: no thread to read the files ({e}): nothing taken in"));
        }
    }

    /// An import's files judged ([`Core::import`]): each that a phone ngfxe runs takes is listed by path, the others
    /// left out; then the folders' other files and the report.
    pub(super) fn judged(&mut self, work: Import, verdicts: Vec<Result<(), LeftOut>>) {
        let Import {
            mut report,
            judge,
            folders,
            beside,
            copies: _copies,
        } = work;
        let mut media = 0;
        for ((p, name, _), verdict) in judge.iter().zip(verdicts) {
            match verdict {
                Ok(()) => {
                    let path = match self.kept_image(p) {
                        Ok(at) => at.display().to_string(),
                        Err(e) => {
                            report.left_out.push(LeftOut::new(name.clone(), e));
                            continue;
                        }
                    };
                    // the same file listed already: said so, not counted as imported (an image is its file here)
                    if self.recent.has(&path, self.windows) {
                        report.notes.push(format!("{name} was already imported"));
                    } else {
                        report.images += 1;
                    }
                    self.recent.add(&path, self.windows);
                    // a NAND lying beside it, picked with it or not: a session reads it from there
                    let beside = |slot: &&str| ngfxe_emu_session::open::media::beside(&path, slot);
                    if layout::MEDIA_BESIDE_IMAGE
                        .iter()
                        .any(|s| Path::new(&beside(s)).is_file())
                    {
                        media += 1;
                    }
                }
                Err(l) => {
                    // what was picked beside it (its NAND) is left out with it, for its reason: both files named
                    let with: Vec<LeftOut> = beside
                        .iter()
                        .filter(|(_, image)| image == p)
                        .map(|(m, _)| LeftOut::new(name_of(m), l.why.clone()))
                        .collect();
                    report.left_out.push(l);
                    report.left_out.extend(with);
                }
            }
        }
        report.media = (media > 0).then_some(media);
        for (dir, skipped) in &folders {
            if *skipped > 0 {
                report.notes.push(format!(
                    "{}: {skipped} other {} left",
                    dir.display(),
                    if *skipped == 1 { "file" } else { "files" }
                ));
            }
        }
        self.imported(report);
    }

    /// Where an image taken in is from now on: where it lies, or, the app's own copy
    /// ([`super::super::Options::owns_picks`]), in a folder it keeps, with the media that lie beside it, picked with it or
    /// in its folder; the one before it where it was taken in already.
    fn kept_image(&self, p: &Path) -> Result<PathBuf, String> {
        if !self.owns_picks {
            return Ok(p.to_owned());
        }
        let own = self.roots.images();
        if let Some(at) = same_image(&own, p) {
            return Ok(at);
        }
        // a session reads them from there
        let at = p.display().to_string();
        let media: Vec<PathBuf> = layout::MEDIA_BESIDE_IMAGE
            .iter()
            .map(|slot| PathBuf::from(ngfxe_emu_session::open::media::beside(&at, slot)))
            .filter(|m| m.is_file())
            .collect();
        let with: Vec<&Path> = media.iter().map(PathBuf::as_path).collect();
        kept_apart(&own, p, &with)
    }

    /// An exported instance's zip (`crate::exported`, the web's rule): its phone folder written into `phones/` file by
    /// file, each whole or not at all; or the file left out; or `None` for a file that is no phone's zip and not named
    /// a zip (listed like any other).
    fn import_zip(&self, p: &Path) -> Option<Result<(), LeftOut>> {
        let name = name_of(p);
        if !exported::worth_reading(&name, &head_of(p)) {
            return None;
        }
        let left = |why: String| Some(Err(LeftOut::new(&name, why)));
        let bytes = match std::fs::read(p) {
            Ok(b) => b,
            Err(e) => return left(e.to_string()),
        };
        let i = match exported::take(&name, &bytes) {
            Taken::Phone(i) => i,
            Taken::Refused(e) => return left(e),
            Taken::Other => return None,
        };
        let to = self.roots.phones().join(&i.folder);
        if to.exists() {
            return left(format!(
                "its phone instance is kept already ({}): not replaced",
                i.folder
            ));
        }
        let fill = || {
            i.files
                .iter()
                .filter_map(|(rel, b)| Some((rel, travel::taken_in(rel, b)?)))
                .try_for_each(|(rel, b)| folders::write_atomic(&ngfxe_host::files::under(&to, rel), &b))
        };
        match take_phone(&to, fill) {
            Ok(()) => Some(Ok(())),
            Err(e) => left(e),
        }
    }

    /// A folder, read as the web's import reads one: its images and dies to be judged ([`Core::import`]), its phone
    /// folders copied.
    fn import_folder(&mut self, dir: &Path, work: &mut Import) {
        let files = walk(dir);
        if files.len() >= WALK_MAX {
            work.report.notes.push(format!(
                "{}: more than {WALK_MAX} files: only the first read",
                dir.display()
            ));
        }
        let base = dir.parent().map(Path::to_path_buf).unwrap_or_default();
        let rels: Vec<String> = files.iter().map(|(r, _)| r.clone()).collect();
        let places = layout::classify(&rels);
        let here = work.folders.len();
        let mut skipped = 0;
        let mut phones: Vec<String> = Vec::new();
        for ((rel, abs), place) in files.iter().zip(places) {
            match place {
                Place::Image(_) => work.judge.push((abs.clone(), rel.clone(), Some(here))),
                // a die judged; what its folder holds beside it (its stamp, its origin) is read there
                Place::Die(_) => {
                    if factory::is_die(&name_of(abs)) {
                        work.judge.push((abs.clone(), rel.clone(), Some(here)));
                    }
                }
                Place::Phone { folder, .. } => {
                    let root = rel
                        .rsplit_once(&format!("/{folder}/"))
                        .map_or(folder.clone(), |(pre, _)| format!("{pre}/{folder}"));
                    if !phones.contains(&root) {
                        phones.push(root);
                    }
                }
                Place::Skip(_) => skipped += 1,
                // beside its image in the folder, where a session reads it
                Place::Beside(_) => {}
            }
        }
        let abs_of = |rel: &str| ngfxe_host::files::under(&base, rel);
        for root in phones {
            let from = abs_of(&root);
            let to = self.roots.phones().join(name_of(&from));
            let left = |why: String| LeftOut::new(name_of(&from), why);
            if from == to || from.starts_with(self.roots.phones()) {
                work.report.left_out.push(left("a phone kept here already".to_owned()));
            } else if to.exists() {
                let why = "a phone of that name is kept already: not replaced";
                work.report.left_out.push(left(why.to_owned()));
            } else {
                match take_phone(&to, || copy_dir(&from, &to)) {
                    Ok(()) => work.report.phones += 1,
                    Err(e) => work.report.left_out.push(left(format!("not copied: {e}"))),
                }
            }
        }
        // its count said once its images are judged
        work.folders.push((dir.to_path_buf(), skipped));
    }

    /// The list of phones after an import: kept, identified again, the report said.
    pub(super) fn imported(&mut self, report: ImportReport) {
        self.save_recent();
        self.post(&Event::ImportReport(Box::new(report)));
        self.start_scan();
        self.library();
    }

    /// A skin package installed: what it became; or the file left out.
    fn install_skin(&mut self, p: &Path) -> Result<String, LeftOut> {
        skins::install(p, &self.roots.skins()).map_err(|why| {
            // the reader's words have the whole path, on a phone the one of the app's own copy
            let why = p
                .ancestors()
                .take(2)
                .fold(why, |why, at| why.replace(&at.display().to_string(), &name_of(at)));
            LeftOut::new(name_of(p), why)
        })
    }

    /// Skin packages installed ([`Core::install_skin`]), and the report of them.
    fn install_skins(&mut self, paths: &[PathBuf]) -> ImportReport {
        let mut report = ImportReport::default();
        for p in paths {
            match self.install_skin(p) {
                Ok(note) => report.notes.push(note),
                Err(l) => report.left_out.push(l),
            }
        }
        report
    }

    /// The installed packages read again: the library first (the faces list them), then the report.
    fn skins_changed(&mut self, report: ImportReport) {
        self.skins = skins::load(&self.roots.skins());
        self.library();
        self.post(&Event::ImportReport(Box::new(report)));
        self.skin_library();
    }

    /// An installed skin package removed with its draft (`Command::Remove` with `skin:<id>`).
    pub(super) fn remove_skin(&mut self, id: &str) {
        let line = match skins::delete(id, &self.roots.skins(), &self.roots.skin_drafts()) {
            Ok(w) => w,
            Err(e) => e,
        };
        self.skins_changed(ImportReport::notes(vec![line]));
    }

    /// The person's skin library (`Event::SkinLibrary`, by `ngfxe_app_shell::skinedit`'s rules for both hosts): the
    /// packages, the drafts, the bytes they take, and the running phone's looks fitted again to it.
    pub(super) fn skin_library(&self) {
        let (dir, drafts) = (self.roots.skins(), self.roots.skin_drafts());
        let mut l = skinedit::library(&self.skins, &skins::drafts(&drafts), skins::used(&dir, &drafts));
        l.running = self
            .running_board
            .as_deref()
            .and_then(|b| skinedit::running_skins(b, &self.skins.packages));
        self.post(&Event::SkinLibrary(Box::new(l)));
    }

    /// *Export* (`Command::SkinExport`): where the package's `.ngfxe-skin` goes, asked of the save dialog.
    pub(super) fn skin_export(&mut self, package: &str) {
        if let Err(e) = self.copied_from(package) {
            self.notice(Notice::error(format!("Export skin: {e}")));
            return;
        }
        let name = format!("{package}.ngfxe-skin");
        let ask = Ask::export_skin(&name);
        self.ask(
            Asked::ExportSkin {
                name,
                package: package.to_owned(),
            },
            ask,
        );
    }

    /// Writes *Export*'s file where the save dialog said (`ngfxe-skin`'s zip of the package as imported, or as a
    /// built-in one ships: the same bytes), or nothing if the dialog was cancelled.
    fn write_skin(&mut self, name: String, package: &str, to: Option<PathBuf>) {
        let Some(to) = to else {
            self.post(&Event::Saved { name, path: None });
            return;
        };
        let written = written_by(&*self.dialogs, &to, || {
            self.copied_from(package)
                .and_then(|p| skinedit::export(&p))
                .and_then(|bytes| folders::write_atomic(&to, &bytes))
        });
        match written {
            Ok(at) => {
                self.notice(Notice::info(format!("Exported: {at} (the skin)")));
                self.post(&Event::Saved { name, path: Some(at) });
            }
            Err(e) => self.notice(Notice::error(format!("Export skin: {e}"))),
        }
    }

    /// *Duplicate* (`Command::SkinDuplicate`): an imported skin read from its folder, a built-in one from the copy
    /// embedded with the page (the page's bytes never come here), copied under `id` and `title` and imported.
    pub(super) fn skin_duplicate(&mut self, from: &str, id: &str, title: &str, replace: bool) {
        let mine = self.skins.ids();
        let saved = self
            .copied_from(from)
            .map_err(|words| Refusal { words, mine: false })
            .and_then(|p| skinedit::duplicate(&p, id, title, &mine, replace))
            .and_then(|p| {
                skins::install_package(&p, &self.roots.skins())
                    .map(|_| ())
                    .map_err(|words| Refusal { words, mine: false })
            });
        self.skin_saved(id, saved);
    }

    /// *Rename…* (`Command::SkinRename`): an installed package's title changed, its id and files kept.
    pub(super) fn skin_rename(&mut self, package: &str, title: &str) {
        let dir = self.roots.skins();
        let saved = skins::read(&dir, package)
            .map(|p| skinedit::renamed(&p, title))
            .and_then(|p| skins::install_package(&p, &dir).map(|_| ()))
            .map_err(|words| Refusal { words, mine: false });
        self.skin_saved(package, saved);
    }

    /// A package saved, or why not (`Event::SkinSaved`); saved, the library and a running phone's skins follow.
    fn skin_saved(&mut self, package: &str, r: Result<(), Refusal>) {
        match r {
            Ok(()) => {
                self.skins = skins::load(&self.roots.skins());
                self.library();
                self.post(&Event::SkinSaved {
                    package: package.to_owned(),
                    error: None,
                    mine: false,
                    version: None,
                });
                self.skin_library();
            }
            Err(r) => self.post(&Event::SkinSaved {
                package: package.to_owned(),
                error: Some(r.words),
                mine: r.mine,
                version: None,
            }),
        }
    }

    /// Saves an imported skin with the manifest an editor kept and the files it brings (`Command::SkinSave`, both
    /// hosts' rule: `skinedit::saved_with`, the whole package checked before anything is written): written beside the
    /// old folder, then moved into place, its draft deleted, its new version the answer; or its failure, with nothing
    /// written. The library and a running phone's looks follow.
    pub(super) fn skin_save(
        &mut self,
        package: &str,
        manifest: &str,
        (files, copies): (&[SkinFileBytes], &[SkinFileCopy]),
    ) {
        let dir = self.roots.skins();
        let saved = skinedit::savable(package)
            .and_then(|()| skinedit::Brought::of(files, copies))
            .and_then(|brought| Ok((brought, skins::read(&dir, package)?)))
            .and_then(|(brought, p)| skinedit::saved_with(&p, manifest, &brought))
            .and_then(|p| skins::install_package(&p, &dir).map(|_| p.package.version));
        match saved {
            Ok(version) => {
                if let Err(e) = skins::discard(package, &self.roots.skin_drafts()) {
                    self.notice(Notice::error(e));
                }
                self.skins = skins::load(&dir);
                self.library();
                self.post(&Event::SkinSaved {
                    package: package.to_owned(),
                    error: None,
                    mine: false,
                    version: Some(version),
                });
                self.skin_library();
            }
            Err(message) => self.failed(message),
        }
    }

    /// Saves a skin as a copy with the manifest an editor kept and the files it brings (`Command::SkinSaveCopy`, both
    /// hosts' rule: `skinedit::saved_copy_with`, the whole package checked before anything is written): an imported
    /// skin read from its folder, a built-in one from the copy embedded with the page (only the files the save brings
    /// come in its message), imported under the copy's id, the draft under that id deleted; its id and version the
    /// answer, or its failure, with nothing written. The library and a running phone's looks follow.
    pub(super) fn skin_save_copy(
        &mut self,
        from: &str,
        manifest: &str,
        replace: bool,
        (files, copies): (&[SkinFileBytes], &[SkinFileCopy]),
    ) {
        let dir = self.roots.skins();
        let mine = self.skins.ids();
        let saved = skinedit::Brought::of(files, copies)
            .and_then(|brought| Ok((brought, self.copied_from(from)?)))
            .and_then(|(brought, p)| skinedit::saved_copy_with(&p, manifest, &mine, replace, &brought))
            .and_then(|p| skins::install_package(&p, &dir).map(|_| (p.package.id.clone(), p.package.version)));
        match saved {
            Ok((id, version)) => {
                // its draft (a built-in package's is kept under the id its copy is offered) gone with the save
                if let Err(e) = skins::discard(&id, &self.roots.skin_drafts()) {
                    self.notice(Notice::error(e));
                }
                self.skins = skins::load(&dir);
                self.library();
                self.post(&Event::SkinSaved {
                    package: id,
                    error: None,
                    mine: false,
                    version: Some(version),
                });
                self.skin_library();
            }
            Err(message) => self.failed(message),
        }
    }

    /// Makes a new skin of the person's own from the manifest a page made and the pictures it brings
    /// (`Command::SkinNew`, *New skin…*; both hosts' rule: `skinedit::made_new`, the whole package checked before
    /// anything is written), imported under its id; its id and version the answer, or its failure, with nothing
    /// written. The library and a running phone's looks follow.
    pub(super) fn skin_new(&mut self, manifest: &str, files: &[SkinFileBytes]) {
        let dir = self.roots.skins();
        let mine = self.skins.ids();
        let made = skinedit::Brought::of(files, &[])
            .and_then(|brought| skinedit::made_new(manifest, &mine, &brought))
            .and_then(|p| skins::install_package(&p, &dir).map(|_| (p.package.id.clone(), p.package.version)));
        match made {
            Ok((id, version)) => {
                self.skins = skins::load(&dir);
                self.library();
                self.post(&Event::SkinSaved {
                    package: id,
                    error: None,
                    mine: false,
                    version: Some(version),
                });
                self.skin_library();
            }
            Err(message) => self.failed(message),
        }
    }

    /// The package a copy is made of (*Duplicate*, *Save a copy…*) or exported: an imported one read from its folder,
    /// a built-in one from the copy embedded with the page (the page's bytes never come here).
    fn copied_from(&self, from: &str) -> Result<ngfxe_skin::v5::Folder, String> {
        if ngfxe_app_shell::skin::BUILTIN.iter().any(|b| b.id == from) {
            match &self.page_file {
                Some(file) => skinedit::built_in_by(from, |p| file(p)),
                None => Err(format!("{from}: the built-in skin's files are not at hand here")),
            }
        } else {
            skins::read(&self.roots.skins(), from)
        }
    }

    /// A draft kept (`Command::SkinDraft`'s `keep`, both hosts' rule: `skinedit::keep_record`, `skinedit::keepable`),
    /// its new pictures from the message (`skinedit::brought`), written whole into its folder, timed now; its id and
    /// time the answer (`Event::SkinDraftKept`), the library following; or its failure.
    pub(super) fn skin_keep(
        &mut self,
        id: &str,
        package: Option<&str>,
        manifest: Option<&str>,
        editor: Option<&str>,
        (files, copies): (&[SkinFileBytes], &[SkinFileCopy]),
    ) {
        let changed = folders::unix_now().saturating_mul(1000);
        let kept = skinedit::brought(files).and_then(|pictures| {
            skinedit::keep_record(package, manifest, editor, changed, copies)
                .and_then(|record| skins::keep_draft(&self.roots.skin_drafts(), id, &record, &pictures))
        });
        match kept {
            Ok(()) => {
                self.post(&Event::SkinDraftKept {
                    id: id.to_owned(),
                    changed,
                });
                self.skin_library();
            }
            Err(message) => self.failed(message),
        }
    }

    /// A draft read back for the page's editor (`Command::SkinDraft`'s `read`: `Event::SkinDraftRead`), or its failure.
    pub(super) fn skin_read_draft(&self, id: &str) {
        match skins::read_draft(&self.roots.skin_drafts(), id) {
            Ok(d) => self.post(&Event::SkinDraftRead(Box::new(d))),
            Err(message) => self.failed(message),
        }
    }

    /// A draft discarded (`Command::SkinDraft`), the library following.
    pub(super) fn skin_discard(&mut self, id: &str) {
        if let Err(e) = skins::discard(id, &self.roots.skin_drafts()) {
            self.notice(Notice::error(e));
        }
        self.skin_library();
    }

    /// An imported skin's picture (`Command::SkinFile`, a view's): read from the configuration folder, held to the
    /// picture the package was listed with (both hosts' rule: `ngfxe_app_shell::skin::served`) and sent as a blob
    /// message; with `draft`, a draft's new picture as kept.
    pub(super) fn skin_file(&self, id: String, file: String, draft: bool) {
        let got = (|| -> Result<Vec<u8>, String> {
            if draft {
                return skins::draft_picture(&self.roots.skin_drafts(), &id, &file);
            }
            let p = ngfxe_app_shell::skin::served_picture(&self.skins.packages, &id, &file)?;
            let path = self.roots.skins().join(&id).join(&file);
            let bytes = std::fs::read(&path).map_err(|e| format!("{file} is not in the skin {id}: {e}"))?;
            ngfxe_app_shell::skin::served(&id, p, &bytes)?;
            Ok(bytes)
        })();
        match got {
            Ok(bytes) => {
                let e = Event::SkinFile { id, file, error: None };
                self.services
                    .outlet
                    .frame(blob_message(&event_json(&e, self.serving), &bytes));
            }
            Err(why) => self.post(&Event::SkinFile {
                id,
                file,
                error: Some(why),
            }),
        }
    }

    /// Content installed on the running phone, into a folder of its own a person chose, or why not.
    fn install_content(&mut self, paths: &[PathBuf], folder: Option<&FolderHeld>) {
        let running = self
            .phone
            .as_ref()
            .is_some_and(|p| matches!(p.state(), PhoneState::Running));
        if !running {
            let why = if self.phone.is_some() {
                "drop again once the phone runs"
            } else {
                "start a phone first"
            };
            let names: Vec<String> = paths.iter().map(|p| name_of(p)).collect();
            self.notice(Notice::error(format!("{} not installed: {why}", names.join(", "))));
            return;
        }
        let files = match read_content(paths) {
            Ok(f) => f,
            Err(why) => {
                self.notice(Notice::error(why));
                return;
            }
        };
        let Some(p) = self.phone.as_mut() else { return };
        let ident = p.pc_ident();
        let pc = self.services.pc.get_or_insert_with(|| Box::new(PcModule::new(&ident)));
        // by the phone's Send by, where their kind has it
        pc.command(QueueCmd::Prefer {
            via: self.services.send_by,
        });
        let _ = pc.add_into(files, folder);
        let view = pc.view_changed();
        // the driver told the PC's own module has work: the next slice lends it the cable
        p.pc_wake();
        if let Some(v) = view {
            self.post(&Event::Content(Box::new(v)));
        }
        self.pace = Pace::Run;
    }

    /// A change to the install queue (`Command::Content`).
    pub(super) fn content_command(&mut self, cmd: QueueCmd) {
        // Send by changed: kept for the next items, whether or not anything was installed yet
        if let QueueCmd::Prefer { via } = cmd {
            self.services.send_by = via;
            if self.services.pc.is_none() {
                return;
            }
        }
        let Some(pc) = self.services.pc.as_mut() else {
            self.notice(Notice::error("Nothing is being installed on this phone"));
            return;
        };
        pc.command(cmd);
        let view = pc.view_changed();
        if let Some(p) = self.phone.as_mut() {
            p.pc_wake();
        }
        if let Some(v) = view {
            self.post(&Event::Content(Box::new(v)));
        }
        self.pace = Pace::Run;
    }

    /// Lists of the running phone's personal data read over its cable (`Command::ReadPersonal`).
    pub(super) fn read_personal(&mut self, lists: &[PersonalList]) {
        let running = self.phone.as_mut().filter(|p| matches!(p.state(), PhoneState::Running));
        let Some(p) = running else {
            self.post(&Event::Personal(Box::new(PersonalView::failed(lists, words::NO_PHONE))));
            return;
        };
        let ident = p.pc_ident();
        let pc = self.services.pc.get_or_insert_with(|| Box::new(PcModule::new(&ident)));
        pc.read_personal(lists);
        let view = pc.personal_changed();
        p.pc_wake();
        if let Some(v) = view {
            self.post(&Event::Personal(Box::new(v)));
        }
        self.pace = Pace::Run;
    }

    /// The person stopped those reads (`Command::StopPersonal`).
    pub(super) fn stop_personal(&mut self) {
        let Some(pc) = self.services.pc.as_mut() else { return };
        pc.stop_personal();
        if let Some(v) = pc.personal_changed() {
            self.post(&Event::Personal(Box::new(v)));
        }
    }

    /// The PC's module of the running phone, for a change to its files; `false`: no phone runs.
    fn changes(&mut self, change: impl FnOnce(&mut PcModule)) -> bool {
        let running = self.phone.as_mut().filter(|p| matches!(p.state(), PhoneState::Running));
        let Some(p) = running else { return false };
        let ident = p.pc_ident();
        change(self.services.pc.get_or_insert_with(|| Box::new(PcModule::new(&ident))));
        p.pc_wake();
        self.said_of_deletes();
        self.pace = Pace::Run;
        true
    }

    /// Files and folders of the running phone deleted over its cable (`Command::DeleteFiles`).
    pub(super) fn delete_files(&mut self, files: Vec<FileHeld>, folders: Vec<FolderHeld>) {
        if !self.changes(|pc| pc.delete_files(files, folders)) {
            let d = FilesDeleted::ended(deletes::NO_PHONE);
            self.post(&Event::FilesDeleted(Box::new(d)));
        }
    }

    /// A folder made on the running phone (`Command::MakeFolder`).
    pub(super) fn make_folder(&mut self, folder: FolderHeld, name: String) {
        if !self.changes(|pc| pc.make_folder(folder, name)) {
            let m = FolderMade::not(deletes::NO_PHONE);
            self.post(&Event::FolderMade(Box::new(m)));
        }
    }

    /// The person stopped the delete (`Command::StopDelete`).
    pub(super) fn stop_delete(&mut self) {
        if let Some(pc) = self.services.pc.as_mut() {
            pc.stop_delete();
        }
        self.said_of_deletes();
    }

    /// The running phone synchronised with the PC (`Command::Synchronise`).
    pub(super) fn synchronise(&mut self, restart: bool, air: bool, over: Option<Via>) {
        if self.changes(|pc| pc.synchronise(restart, air, over)) {
            self.said_of_sync();
        } else {
            self.post(&Event::PcSync(Box::new(PcSync::failed(syncs::NO_PHONE))));
        }
    }

    /// The person stopped that (`Command::StopSynchronise`).
    pub(super) fn stop_synchronise(&mut self) {
        if let Some(pc) = self.services.pc.as_mut() {
            pc.stop_synchronise();
        }
        self.said_of_sync();
    }

    /// What the PC's module has to say of the synchronisation, without waiting for the phone's next slice.
    fn said_of_sync(&mut self) {
        if let Some(v) = self.services.pc.as_mut().and_then(|pc| pc.synchronised()) {
            self.post(&Event::PcSync(Box::new(v)));
        }
    }

    /// What the PC's module has to say of the deletes, without waiting for the phone's next slice.
    fn said_of_deletes(&mut self) {
        let Some(pc) = self.services.pc.as_mut() else { return };
        let events = crate::native::host::deletes(pc);
        for e in &events {
            self.post(e);
        }
    }

    /// A phone folder opened in the file manager (`Command::OpenFolder`).
    pub(super) fn open_folder(&mut self, key: &str) {
        // *Storage…*'s: the data folder
        if key == ngfxe_app_proto::protocol::DATA_FOLDER {
            let dir = self.roots.data.clone();
            let _ = std::fs::create_dir_all(&dir);
            self.dialogs.open_folder(&dir);
            return;
        }
        // *Credits and notices*': the folder the program came in, its licence and notices beside it
        if key == ngfxe_app_proto::protocol::PROGRAM_FOLDER {
            match program_folder() {
                Some(dir) => self.dialogs.open_folder(&dir),
                None => self.notice(Notice::error("The program's folder was not found".to_owned())),
            }
            return;
        }
        match self.folder_of(key) {
            Some(dir) => {
                let _ = std::fs::create_dir_all(&dir);
                self.dialogs.open_folder(&dir);
            }
            None => self.notice(Notice::error(if key.is_empty() {
                "No phone is running".to_owned()
            } else {
                format!("{key} is no longer in the list")
            })),
        }
    }

    /// *Export phone instance* (`Command::Export`): where its zip goes asked of the save dialog.
    pub(super) fn export(&mut self, key: &str, history: bool) {
        let Some(dir) = self.folder_of(key) else {
            self.failed(if key.is_empty() {
                "Export: no phone runs".to_owned()
            } else {
                format!("Export: {key} is no longer in the list")
            });
            return;
        };
        if !dir.is_dir() {
            self.failed(format!(
                "Export: {} has no folder yet (power it on once)",
                name_of(&dir)
            ));
            return;
        }
        let name = format!("{}.zip", name_of(&dir));
        let ask = Ask::export(&name);
        self.ask(Asked::Export { name, dir, history }, ask);
    }

    /// *Export flash image…* (`Command::ExportImage`): asks the save dialog where the image's file goes (`name`
    /// proposed); with `snapshot`, the image of the phone `key` as that snapshot of it holds it.
    pub(super) fn export_image(&mut self, key: &str, name: &str, snapshot: Option<&str>) {
        let from = match snapshot {
            Some(file) => self.image_in(key, file),
            None => Some(PathBuf::from(key)).filter(|p| p.is_file()).map(ImageFrom::File),
        };
        let Some(from) = from else {
            self.failed(match snapshot {
                Some(file) => format!("Export flash image: {file} is not a snapshot of that phone"),
                None => format!("Export flash image: {key} is not on {}", self.host.device),
            });
            return;
        };
        let ask = Ask::export_image(name);
        self.ask(
            Asked::ExportImage {
                name: name.to_owned(),
                from,
            },
            ask,
        );
    }

    /// *Captured sounds*' Save (`Command::SaveSound`): where a copy of the running phone's sound goes, asked of the save
    /// dialog in the person's Downloads folder, its own name proposed.
    pub(super) fn save_sound(&mut self, name: String) {
        let from = self
            .running_dir()
            .filter(|_| crate::driver::takes::is_take(&name))
            .map(|dir| dir.join(crate::driver::takes::DIR).join(&name))
            .filter(|p| p.is_file());
        let Some(from) = from else {
            self.failed(format!("Save: {name} is not among the running phone's sounds"));
            return;
        };
        let ask = Ask::save_copy(&name, folders::downloads());
        self.ask(
            Asked::SaveCopy {
                name,
                from: CopyFrom::File(from),
            },
            ask,
        );
    }

    /// *Export outlines as SVG…* and any text the page made to keep (`Command::SaveText`): where it goes, asked of the
    /// save dialog in the person's Downloads folder, `name` proposed.
    pub(super) fn save_text(&mut self, name: String, text: String) {
        if name.is_empty() || name.contains(['/', '\\']) {
            self.failed(format!("Save: {name:?} is no file's name"));
            return;
        }
        let ask = Ask::save_copy(&name, folders::downloads());
        self.ask(
            Asked::SaveCopy {
                name,
                from: CopyFrom::Text(text),
            },
            ask,
        );
    }

    /// A copy written where the save dialog said, whole or not at all, or nothing if the dialog was cancelled: where it
    /// went said to the page ([`Event::Saved`]), else why not.
    fn write_copy(&mut self, name: String, from: CopyFrom, to: Option<PathBuf>) {
        let Some(to) = to else {
            self.post(&Event::Saved { name, path: None });
            return;
        };
        let written = written_by(&*self.dialogs, &to, || match &from {
            CopyFrom::File(file) => folders::copy_atomic(file, &to),
            CopyFrom::Text(text) => folders::write_atomic(&to, text.as_bytes()),
        });
        match written {
            Ok(at) => self.post(&Event::Saved { name, path: Some(at) }),
            Err(e) => self.failed(format!("Save: {e}")),
        }
    }

    /// The image's file written where the save dialog said, off the core thread: the file whole or not at all.
    fn write_image(&mut self, name: String, from: ImageFrom, to: Option<PathBuf>) {
        let Some(to) = to else {
            self.post(&Event::Saved { name, path: None });
            return;
        };
        let (me, req) = (self.me.clone(), self.serving);
        let dialogs = std::sync::Arc::clone(&self.dialogs);
        let spawned = std::thread::Builder::new()
            .name("ngfxe-export-image".to_owned())
            .spawn(move || {
                let mut beside = Vec::new();
                let r = written_by(&*dialogs, &to, || {
                    beside = from.write(&to)?;
                    Ok(())
                })
                .and_then(|at| {
                    beside.iter().try_for_each(|b| dialogs.written(b).map(|_| ()))?;
                    Ok((at, beside))
                });
                let _ = me.send(In::ImageExported(name, r, req));
            });
        if spawned.is_err() {
            self.failed("Export flash image: no thread to write the file");
        }
    }

    /// *Export flash image…*'s files written (the image's, and those beside it), or why not.
    pub(super) fn image_exported(&mut self, name: String, r: Result<(String, Vec<PathBuf>), String>) {
        match r {
            Ok((at, beside)) => {
                self.notice(Notice::info(image_words(&at, &beside)));
                self.post(&Event::Saved { name, path: Some(at) });
            }
            Err(e) => self.failed(format!("Export flash image: {e}")),
        }
    }

    /// The zip written where the save dialog said, off the core thread (what the keeper held written first).
    fn write_export(&mut self, name: String, dir: PathBuf, history: bool, to: Option<PathBuf>) {
        let Some(to) = to else {
            self.post(&Event::Saved { name, path: None });
            return;
        };
        if self.running_dir().as_deref() == Some(dir.as_path()) {
            let _ = self.with_phone(|p, host| p.command(ngfxe_app_model::command::PhoneCmd::Persist, host));
        }
        // what the keeper was given before now (a snapshot or screenshot just taken) goes into the zip too: waited for
        // as both hosts wait (`crate::keeper_wait`), never a zip without it
        if let Some(words) = crate::keeper_wait::given_up(self.services.keeper.wait_written()) {
            self.dialogs.dropped(&to);
            self.failed(words);
            return;
        }
        if let Err(why) = folders::PhoneDir::new(dir.clone()).finish() {
            self.dialogs.dropped(&to);
            self.failed(format!(
                "Export: the phone's state cannot be read now ({why}): nothing exported"
            ));
            return;
        }
        // a running phone whose last changes were refused: the zip holds it as kept before them
        self.look_kept();
        let since = self
            .phone
            .as_ref()
            .filter(|p| super::slash(&dir) == p.dir())
            .and_then(|p| Some((p.unkept_since()?, p.finds_no_room())));
        if let Some((since, full)) = since {
            let now = i64::try_from(folders::unix_now()).unwrap_or(0);
            self.notice(Notice::error(crate::refusals::exported_older(now - since, full)));
        }
        let (me, req) = (self.me.clone(), self.serving);
        let dialogs = std::sync::Arc::clone(&self.dialogs);
        let n = name.clone();
        let image = history.then(|| self.image_of(&dir)).flatten();
        let spawned = std::thread::Builder::new()
            .name("ngfxe-export".to_owned())
            .spawn(move || {
                // a phone that never ran carries the memory it would start with, and one with its history the flash
                // image its snapshots were taken on, where only the library has it
                let r = written_by(&*dialogs, &to, || {
                    let mut first = first_memory(&dir)?;
                    if let Some(image) = &image {
                        first.extend(super::kept_images::for_export(
                            &folders::PhoneDir::new(dir.clone()),
                            image,
                        )?);
                    }
                    zip_folder(&dir, &to, history, &first)
                });
                let _ = me.send(In::Exported(n, r, req));
            });
        if spawned.is_err() {
            self.failed("Export: no thread to write the zip");
        }
    }

    /// *Export phone instance*'s zip written, or why not.
    pub(super) fn exported(&mut self, name: String, r: Result<String, String>) {
        match r {
            Ok(at) => {
                self.notice(Notice::info(format!("Exported: {at} (the phone's folder as a zip)")));
                self.post(&Event::Saved { name, path: Some(at) });
            }
            Err(e) => self.failed(format!("Export: {e}")),
        }
    }
}

/// What *Export flash image…* wrote, said: the image's file, then the files beside it by name (the NAND, in the same
/// folder).
fn image_words(at: &str, beside: &[PathBuf]) -> String {
    let at = format!("Exported: {at} (the flash image)");
    if beside.is_empty() {
        return at;
    }
    let names: Vec<String> = beside.iter().map(|b| name_of(b)).collect();
    format!("{at} and {} beside it", names.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    /// A picked file that is the app's own copy is kept in a folder of its own with what was picked beside it, two of one
    /// name apart; the same image picked again is found.
    #[test]
    fn a_picked_copy_is_kept_apart_and_found_again() {
        let scratch = TempDir::new("kept-apart").unwrap();
        let (own, picked) = (scratch.path().join("images"), scratch.path().join("in"));
        std::fs::create_dir_all(&picked).unwrap();
        let lay = |name: &str, bytes: &[u8]| {
            folders::write_atomic(&picked.join(name), bytes).unwrap();
            picked.join(name)
        };
        let (nor, nand) = (lay("a.nor", b"one"), lay("a.nand", b"beside"));
        assert_eq!(same_image(&own, &nor), None);
        let first = kept_apart(&own, &nor, &[&nand]).unwrap();
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        assert_eq!(std::fs::read(first.with_extension("nand")).unwrap(), b"beside");
        assert!(!nor.exists() && !nand.exists());
        // the same again, and another of its name
        assert_eq!(same_image(&own, &lay("a.nor", b"one")), Some(first.clone()));
        let other = lay("a.nor", b"two");
        assert_eq!(same_image(&own, &other), None);
        let second = kept_apart(&own, &other, &[]).unwrap();
        assert_ne!(first.parent(), second.parent());
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        // one that cannot be taken leaves no folder behind
        assert!(kept_apart(&own, &picked.join("none.nor"), &[]).is_err());
        assert_eq!(std::fs::read_dir(&own).unwrap().count(), 2);
    }

    /// *Export flash image…* of an image with a NAND beside it (the 6230's): both files where the save dialog said, the
    /// NAND beside the image's under its name, each as kept, and said; one with none, its one file; a failed export leaves
    /// neither.
    #[test]
    fn an_image_goes_out_with_its_nand_beside_it_or_not_at_all() {
        let scratch = TempDir::new("native-export-image").unwrap();
        let d = scratch.path();
        let (dies, out) = (d.join("dies").join("r3"), d.join("out"));
        std::fs::create_dir_all(&dies).unwrap();
        folders::write_atomic(&dies.join("final.nor"), b"nor").unwrap();
        folders::write_atomic(&dies.join("final.nand"), b"nand").unwrap();
        let to = out.join("Phone V 01.00.nor");
        let beside = ImageFrom::File(dies.join("final.nor")).write(&to).unwrap();
        assert_eq!(beside, [out.join("Phone V 01.00.nand")]);
        assert_eq!(std::fs::read(&to).unwrap(), b"nor");
        assert_eq!(std::fs::read(&beside[0]).unwrap(), b"nand");
        assert_eq!(
            image_words(&to.display().to_string(), &beside),
            format!(
                "Exported: {} (the flash image) and Phone V 01.00.nand beside it",
                to.display()
            )
        );
        // one of one flash memory: its file alone, said as before
        folders::write_atomic(&d.join("one.nor"), b"one").unwrap();
        let one = out.join("Other V 02.00.nor");
        let beside = ImageFrom::File(d.join("one.nor")).write(&one).unwrap();
        assert!(beside.is_empty());
        assert!(!out.join("Other V 02.00.nand").exists());
        assert_eq!(
            image_words(&one.display().to_string(), &beside),
            format!("Exported: {} (the flash image)", one.display())
        );
        // the image's file cannot be written (a folder of that name is there): its NAND not left behind
        let blocked = out.join("Blocked.nor");
        std::fs::create_dir_all(blocked.join("inside")).unwrap();
        assert!(ImageFrom::File(dies.join("final.nor")).write(&blocked).is_err());
        assert!(!out.join("Blocked.nand").exists());
    }

    #[test]
    fn a_drop_goes_by_what_it_holds() {
        let scratch = TempDir::new("native-files-route").unwrap();
        let d = scratch.path();
        std::fs::create_dir_all(d.join("skin")).unwrap();
        std::fs::write(d.join("skin").join("skin.json"), "x").unwrap();
        std::fs::create_dir_all(d.join("old-skin")).unwrap();
        std::fs::write(d.join("old-skin").join("skin.toml"), "x").unwrap();
        std::fs::create_dir_all(d.join("cache")).unwrap();
        for (name, bytes) in [
            ("a.ngfxe-skin", &b"PK\x03\x04"[..]),
            ("game.jar", b"PK\x03\x04"),
            ("die.nor", b"\x00\x01"),
            ("export.zip", b"PK\x03\x04"),
            ("flash.rar", b"Rar!\x1A\x07\x00"),
            ("card.txt", b"BEGIN:VCARD\r\nVERSION:2.1\r\nEND:VCARD\r\n"),
            ("image", b"\x00\x00\x00\x00"),
        ] {
            std::fs::write(d.join(name), bytes).unwrap();
        }
        assert_eq!(route(&d.join("skin")), Routed::Skin);
        assert_eq!(
            route(&d.join("old-skin")),
            Routed::Skin,
            "the retired skin.toml: the install says why not"
        );
        assert_eq!(route(&d.join("cache")), Routed::Firmware);
        assert_eq!(route(&d.join("a.ngfxe-skin")), Routed::Skin);
        assert_eq!(route(&d.join("game.jar")), Routed::Content);
        assert_eq!(route(&d.join("die.nor")), Routed::Firmware);
        // an archive by its signature: told by what it holds off the core's thread (an exported instance: the list's)
        assert_eq!(route(&d.join("export.zip")), Routed::Archive);
        assert_eq!(route(&d.join("flash.rar")), Routed::Archive);
        // a firmware package's files by their names: a build's
        assert_eq!(route(&d.join("installer.exe")), Routed::Package);
        assert_eq!(route(&d.join("product.PM")), Routed::Package);
        // a name that says nothing: the bytes decide
        assert_eq!(route(&d.join("card.txt")), Routed::Content);
        assert_eq!(route(&d.join("image")), Routed::Firmware);
        // a package's files by content, whatever their names (a language pack's window, a product-code file), or a
        // folder holding one; a folder of none of them goes to the list
        let pack = {
            let mut w = b"PPM\0".to_vec();
            w.extend_from_slice(&[0; 0x40]);
            w
        };
        std::fs::create_dir_all(d.join("unpacked").join("XX-1")).unwrap();
        for (name, bytes) in [
            ("pack.34e", pack.as_slice()),
            (
                "unpacked/XX-1/0510966.bin",
                b"[ProductInfo]\r\nProductType=XX-1\r\nPpmId=g\r\nDescription=Euro G\r\n",
            ),
        ] {
            std::fs::write(d.join(name), bytes).unwrap();
        }
        assert_eq!(route(&d.join("pack.34e")), Routed::Package);
        assert_eq!(
            route(&d.join("unpacked").join("XX-1").join("0510966.bin")),
            Routed::Package
        );
        assert_eq!(route(&d.join("unpacked")), Routed::Package);
    }

    /// A file the list is to take is first judged from its bytes (`ngfxe_app_shell::intake`): a Java app picked as an
    /// image is left out with the way to install it, a missing file with what the system said.
    #[test]
    fn a_file_is_judged_before_the_list_takes_it() {
        let models = intake::Models::read();
        let scratch = TempDir::new("native-files-judge").unwrap();
        let jar = scratch.path().join("Poly3D.jar");
        let mut bytes = b"PK\x03\x04".to_vec();
        bytes.resize(27_000, 0x5A);
        std::fs::write(&jar, &bytes).unwrap();
        assert_eq!(
            judge_file(&models, &jar, "Poly3D.jar").unwrap_err(),
            LeftOut::new(
                "Poly3D.jar",
                "a Java app: install it on a running phone (Phone › Install content…)"
            )
        );
        let gone = scratch.path().join("gone.nor");
        let left = judge_file(&models, &gone, "gone.nor").unwrap_err();
        assert_eq!(left.name, "gone.nor");
        assert!(!left.why.is_empty());
    }

    #[test]
    fn a_drag_is_content_only_when_all_of_it_is() {
        assert_eq!(drag_guess([Routed::Content, Routed::Content]), DragGuess::Content);
        assert_eq!(drag_guess([Routed::Content, Routed::Firmware]), DragGuess::Unknown);
        assert_eq!(drag_guess([Routed::Skin]), DragGuess::Unknown);
        assert_eq!(drag_guess([Routed::Firmware]), DragGuess::Unknown);
        assert_eq!(drag_guess([Routed::Package]), DragGuess::Unknown);
        assert_eq!(drag_guess([Routed::Archive]), DragGuess::Unknown);
        assert_eq!(drag_guess([]), DragGuess::Unknown);
    }

    #[test]
    fn a_folder_walks_below_its_name_and_zips_so() {
        let scratch = TempDir::new("native-files-walk").unwrap();
        let d = scratch.path();
        let p = d.join("ab12-x");
        std::fs::create_dir_all(p.join("media")).unwrap();
        std::fs::write(p.join("media").join("upp.nor"), b"die").unwrap();
        std::fs::write(p.join("rtc.txt"), b"rtc").unwrap();
        std::fs::write(p.join("rtc.txt.tmp"), b"partial").unwrap();
        let names: Vec<String> = walk(&p).into_iter().map(|(r, _)| r).collect();
        assert_eq!(names, ["ab12-x/media/upp.nor", "ab12-x/rtc.txt", "ab12-x/rtc.txt.tmp"]);
        std::fs::create_dir_all(p.join("snapshots")).unwrap();
        folders::write_atomic(&p.join("snapshots").join("snap-1.snap"), b"then").unwrap();
        let to = d.join("out").join("x.zip");
        let held = |history| {
            zip_folder(&p, &to, history, &[]).unwrap();
            let files = ngfxe_app_shell::zip::read(&std::fs::read(&to).unwrap()).unwrap();
            files.into_iter().map(|(n, _)| n).collect::<Vec<String>>()
        };
        assert_eq!(
            held(false),
            ["ab12-x/media/upp.nor", "ab12-x/rtc.txt"],
            "no partial file of a rename"
        );
        assert_eq!(
            held(true).last().map(String::as_str),
            Some("ab12-x/snapshots/snap-1.snap")
        );
        assert_eq!(
            std::fs::read_dir(d.join("out")).unwrap().count(),
            1,
            "no temporary left"
        );
        // without its memory it would bring no phone back: no zip, and the one there stays
        let was = std::fs::read(&to).unwrap();
        std::fs::remove_file(p.join(folder::MEDIA_DIR).join(folder::NOR_FILE)).unwrap();
        assert_eq!(first_memory(&p).unwrap_err(), NO_MEMORY);
        assert_eq!(zip_folder(&p, &to, true, &[]).unwrap_err(), NO_MEMORY);
        assert_eq!(std::fs::read(&to).unwrap(), was);
        assert_eq!(std::fs::read_dir(d.join("out")).unwrap().count(), 1);
    }

    /// No room for an export: said in words, without a path of the app's own or the system's number.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_export_that_finds_no_room_says_just_that() {
        let scratch = TempDir::new("native-files-full").unwrap();
        let p = scratch.path().join("ab12-x");
        std::fs::create_dir_all(p.join(folder::MEDIA_DIR)).unwrap();
        folders::write_atomic(&p.join(folder::MEDIA_DIR).join(folder::NOR_FILE), b"die").unwrap();
        // a file that is always full
        let r = zip_into(&p, Path::new("/dev/full"), false, &[]);
        assert_eq!(r, Err("the disk is full".to_owned()));
    }
}
