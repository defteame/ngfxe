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
//!   into `phones/`, never over an existing one; a `.zip` of no instance or of several is refused; a file of another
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

use std::path::{Path, PathBuf};

use ngfxe_app_model::command::{Notice, PhoneState};
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::content::{self, QueueCmd};
use ngfxe_app_model::store::layout::{self, Place};
use ngfxe_app_proto::protocol::envelope::event_json;
use ngfxe_app_proto::protocol::{
    DragGuess, Event, ImportFor, ImportReport, LeftOut, PickFor, SkinFileBytes, SkinFileCopy,
};
use ngfxe_app_shell::intake;
use ngfxe_app_shell::native::content::read_content;
use ngfxe_app_shell::native::folders;
use ngfxe_app_shell::native::skins;
use ngfxe_app_shell::skinedit::{self, Refusal};
use ngfxe_emu_proto::factory;

use super::{Core, In, Pace};
use crate::exported::{self, Taken};
use crate::native::blob_message;
use ngfxe_app_shell::native::dialogs::Ask;

/// What a dialog was asked for.
pub(in crate::native) enum Asked {
    /// A page's picker.
    For(PickFor),
    /// *Export phone instance*: the zip's name and the folder it holds.
    Export {
        /// The zip's name.
        name: String,
        /// The phone's folder.
        dir: PathBuf,
    },
    /// A skin package's *Export*: the file's name and the package's id.
    ExportSkin {
        /// The file's name.
        name: String,
        /// The package's id.
        package: String,
    },
    /// *Export image…*: the file's name and the image's file.
    ExportImage {
        /// The file's name.
        name: String,
        /// The image's file.
        from: PathBuf,
    },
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
/// judge (each with its folder, by index), and each folder with the files it left (none for an image or a phone).
#[derive(Default)]
pub(in crate::native) struct Import {
    /// The report so far.
    report: ImportReport,
    /// The files to judge, each with its name in the report (a folder's by its path in what was dropped or picked) and
    /// its folder.
    judge: Vec<(PathBuf, String, Option<usize>)>,
    /// The folders, each with how many of its files it left.
    folders: Vec<(PathBuf, usize)>,
}

/// A file an import would list, judged from its bytes (`ngfxe_app_shell::intake`; `models`: the models ngfxe runs, read
/// once per import): `Ok` for an image a phone ngfxe runs takes, else the file (`name`) left out and why (one larger
/// than any image is not read).
fn judge_file(models: &intake::Models, p: &Path, name: &str) -> Result<(), LeftOut> {
    let unread = |e: std::io::Error| LeftOut::new(p.display().to_string(), e.to_string());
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
    if ngfxe_content::sniff::sniff(&head, &name_of(p)) == ngfxe_content::sniff::Sniffed::Unknown {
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
    std::fs::create_dir_all(to).map_err(|e| format!("cannot create {}: {e}", to.display()))?;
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

/// A phone folder's zip (as the web's *Export phone instance* makes it: its files under the folder's name, leaving out
/// the partial files of an interrupted rename).
fn zip_folder(dir: &Path) -> Result<Vec<u8>, String> {
    let unix = folders::unix_now();
    let mut zip = ngfxe_app_shell::zip::Zip::new();
    for (rel, p) in walk(dir) {
        if rel.ends_with(".tmp") {
            continue;
        }
        let bytes = std::fs::read(&p).map_err(|e| format!("{rel} does not read: {e}"))?;
        zip.add(&rel, &bytes, unix)?;
    }
    zip.finish()
}

impl Core {
    /// The running phone's folder, when a phone runs.
    fn running_dir(&self) -> Option<PathBuf> {
        self.phone.as_ref().map(|p| PathBuf::from(p.dir()))
    }

    /// A row's phone folder (`""`: the running phone's).
    fn folder_of(&self, key: &str) -> Option<PathBuf> {
        if key.is_empty() {
            return self.running_dir();
        }
        self.dir_for(key).map(|d| d.path)
    }

    /// Asks the shell for a dialog on its own thread (one at a time); its answer comes back as [`In::Answered`].
    fn ask(&mut self, asked: Asked, ask: Ask) {
        if self.asking {
            self.failed("A dialog is open: answer it first");
            return;
        }
        self.asking = true;
        let (dialogs, me, req) = (std::sync::Arc::clone(&self.dialogs), self.me.clone(), self.serving);
        let spawned = std::thread::Builder::new()
            .name("ngfxe-dialog".to_owned())
            .spawn(move || {
                let paths = dialogs.ask(&ask);
                let _ = me.send(In::Answered(asked, paths, req));
            });
        if spawned.is_err() {
            self.asking = false;
            self.failed("The dialog did not open: no thread for it");
        }
    }

    /// A page's picker, as the shell's own dialog (`Command::Pick`).
    pub(super) fn pick(&mut self, what: PickFor) {
        let dir = match what {
            PickFor::Images => self.roots.caches.first().cloned(),
            PickFor::Snapshot => self
                .running_dir()
                .map(|d| d.join(ngfxe_app_model::folder::SNAPSHOTS_DIR)),
            _ => None,
        };
        if what == PickFor::Snapshot && self.phone.is_none() {
            self.notice(Notice::error(
                "A snapshot loads into a running phone: power one on first",
            ));
            return;
        }
        self.ask(Asked::For(what), Ask::of(what, dir));
    }

    /// A dialog's answer: what was picked taken in, or *Export phone instance*'s zip written.
    pub(super) fn answered(&mut self, asked: Asked, paths: Vec<PathBuf>) {
        match asked {
            Asked::Export { name, dir } => self.write_export(name, dir, paths.into_iter().next()),
            Asked::ExportImage { name, from } => self.write_image(name, from, paths.into_iter().next()),
            Asked::ExportSkin { name, package } => self.write_skin(name, &package, paths.into_iter().next()),
            // a dialog given up answers nothing
            Asked::For(_) if paths.is_empty() => {}
            Asked::For(PickFor::Images | PickFor::Folder | PickFor::Instance) => self.import(&paths),
            Asked::For(PickFor::Camera) => self.imported_file(ImportFor::Camera, &paths[0]),
            Asked::For(PickFor::Mic) => self.imported_file(ImportFor::Mic, &paths[0]),
            Asked::For(PickFor::Snapshot) => {
                let path = paths[0].display().to_string();
                if self.phone.is_some() {
                    self.load_snapshot(Some(path));
                } else {
                    self.notice(Notice::error(
                        "A snapshot loads into a running phone: power one on first",
                    ));
                }
            }
            Asked::For(PickFor::Content) => self.install_content(&paths),
            Asked::For(PickFor::Skin | PickFor::SkinFolder) => {
                let report = self.install_skins(&paths);
                self.skins_changed(report);
            }
            // a firmware package's files, or its folder, for a build: identified
            Asked::For(PickFor::Firmware | PickFor::FirmwareFolder) => self.firmware_files(paths),
        }
    }

    /// A picture or a sound for the phone's options, by its path (the page's `imported`: the options name it).
    fn imported_file(&self, purpose: ImportFor, p: &Path) {
        let path = p.display().to_string();
        self.post(&Event::Imported {
            purpose,
            path: path.clone(),
        });
        let what = if purpose == ImportFor::Camera {
            "camera"
        } else {
            "microphone"
        };
        self.post(&Event::ImportReport(Box::new(ImportReport::notes(vec![format!(
            "{what}: {path}"
        )]))));
    }

    /// Files and folders dropped onto the window (`Command::Drop`): each by what it holds.
    pub(super) fn drop_paths(&mut self, paths: Vec<PathBuf>) {
        let (mut skins, mut content, mut firmware, mut package, mut archives) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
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
            self.offer(package, archives);
        }
        if !skins.is_empty() {
            let report = self.install_skins(&skins);
            self.skins_changed(report);
        }
        if !firmware.is_empty() {
            self.import(&firmware);
        }
        if !content.is_empty() {
            self.install_content(&content);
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
    pub(super) fn import(&mut self, paths: &[PathBuf]) {
        let mut work = Import::default();
        let mut skins = false;
        for p in paths {
            if p.is_dir() {
                self.import_folder(p, &mut work);
            } else if !p.is_file() {
                work.report
                    .left_out
                    .push(LeftOut::new(p.display().to_string(), "not found"));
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
        } = work;
        for ((p, _, _), verdict) in judge.iter().zip(verdicts) {
            match verdict {
                Ok(()) => {
                    self.recent.add(&p.display().to_string(), self.windows);
                    report.images += 1;
                }
                Err(l) => report.left_out.push(l),
            }
        }
        for (dir, skipped) in &folders {
            if *skipped > 0 {
                report
                    .notes
                    .push(format!("{}: {skipped} other file(s) left", dir.display()));
            }
        }
        self.imported(report);
    }

    /// An exported instance's zip (`crate::exported`, the web's rule): its phone folder written into `phones/` file by
    /// file, each whole or not at all; or the file left out; or `None` for a file that is no phone's zip and not named
    /// a zip (listed like any other).
    fn import_zip(&self, p: &Path) -> Option<Result<(), LeftOut>> {
        let name = name_of(p);
        if !exported::worth_reading(&name, &head_of(p)) {
            return None;
        }
        let left = |why: String| Some(Err(LeftOut::new(p.display().to_string(), why)));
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
                to.display()
            ));
        }
        for (rel, bytes) in &i.files {
            let at = ngfxe_host::files::under(&to, rel);
            if let Err(e) = folders::write_atomic(&at, bytes) {
                return left(e.to_string());
            }
        }
        Some(Ok(()))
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
            }
        }
        let abs_of = |rel: &str| ngfxe_host::files::under(&base, rel);
        for root in phones {
            let from = abs_of(&root);
            let to = self.roots.phones().join(name_of(&from));
            let left = |why: String| LeftOut::new(from.display().to_string(), why);
            if from == to || from.starts_with(self.roots.phones()) {
                work.report.left_out.push(left("a phone kept here already".to_owned()));
            } else if to.exists() {
                work.report.left_out.push(left(format!(
                    "a phone of that name is kept already ({}): not replaced",
                    to.display()
                )));
            } else {
                match copy_dir(&from, &to) {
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
        skins::install(p, &self.roots.skins()).map_err(|why| LeftOut::new(p.display().to_string(), why))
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
        let written = self
            .copied_from(package)
            .and_then(|p| skinedit::export(&p))
            .and_then(|bytes| folders::write_atomic(&to, &bytes));
        match written {
            Ok(()) => {
                self.notice(Notice::info(format!("Exported: {} (the skin)", to.display())));
                self.post(&Event::Saved {
                    name,
                    path: Some(to.display().to_string()),
                });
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
            match self.page_file {
                Some(file) => skinedit::built_in_by(from, |p| file(p).map(<[u8]>::to_vec)),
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

    /// Content installed on the running phone, or why not.
    fn install_content(&mut self, paths: &[PathBuf]) {
        let names: Vec<String> = paths.iter().map(|p| name_of(p)).collect();
        let what = if names.len() == 1 {
            names[0].clone()
        } else {
            format!("{} files", names.len())
        };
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
        let pc = self.services.pc.get_or_insert_with(|| PcModule::new(&ident));
        // by the phone's Send by, where their kind has it
        pc.command(QueueCmd::Prefer {
            via: self.services.send_by,
        });
        let _ = pc.add(files);
        let view = pc.view_changed();
        // the driver told the PC's own module has work: the next slice lends it the cable
        p.pc_wake();
        if let Some(v) = view {
            self.post(&Event::Content(Box::new(v)));
        }
        self.pace = Pace::Run;
        self.notice(Notice::info(format!("Installing {what}…")));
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

    /// A phone folder opened in the file manager (`Command::OpenFolder`).
    pub(super) fn open_folder(&mut self, key: &str) {
        // *Storage…*'s: the data folder
        if key == ngfxe_app_proto::protocol::DATA_FOLDER {
            let dir = self.roots.data.clone();
            let _ = std::fs::create_dir_all(&dir);
            self.dialogs.open_folder(&dir);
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
    pub(super) fn export(&mut self, key: &str) {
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
        self.ask(Asked::Export { name, dir }, ask);
    }

    /// *Export flash image…* (`Command::ExportImage`): asks the save dialog where the image's file goes (`name`
    /// proposed).
    pub(super) fn export_image(&mut self, key: &str, name: &str) {
        let from = PathBuf::from(key);
        if !from.is_file() {
            self.failed(format!("Export flash image: {key} is not on this computer"));
            return;
        }
        let ask = Ask::export_image(name);
        self.ask(
            Asked::ExportImage {
                name: name.to_owned(),
                from,
            },
            ask,
        );
    }

    /// The image's file copied where the save dialog said, off the core thread: the file whole or not at all.
    fn write_image(&mut self, name: String, from: PathBuf, to: Option<PathBuf>) {
        let Some(to) = to else {
            self.post(&Event::Saved { name, path: None });
            return;
        };
        let (me, req) = (self.me.clone(), self.serving);
        let spawned = std::thread::Builder::new()
            .name("ngfxe-export-image".to_owned())
            .spawn(move || {
                let r = folders::copy_atomic(&from, &to).map(|()| to);
                let _ = me.send(In::ImageExported(name, r, req));
            });
        if spawned.is_err() {
            self.failed("Export flash image: no thread to write the file");
        }
    }

    /// *Export image…*'s file written, or why not.
    pub(super) fn image_exported(&mut self, name: String, r: Result<PathBuf, String>) {
        match r {
            Ok(p) => {
                self.notice(Notice::info(format!("Exported: {} (the flash image)", p.display())));
                self.post(&Event::Saved {
                    name,
                    path: Some(p.display().to_string()),
                });
            }
            Err(e) => self.failed(format!("Export flash image: {e}")),
        }
    }

    /// The zip written where the save dialog said, off the core thread (what the keeper held written first).
    fn write_export(&mut self, name: String, dir: PathBuf, to: Option<PathBuf>) {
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
            self.failed(words);
            return;
        }
        let (me, req) = (self.me.clone(), self.serving);
        let n = name.clone();
        let spawned = std::thread::Builder::new()
            .name("ngfxe-export".to_owned())
            .spawn(move || {
                let r = zip_folder(&dir)
                    .and_then(|b| folders::write_atomic(&to, &b))
                    .map(|()| to);
                let _ = me.send(In::Exported(n, r, req));
            });
        if spawned.is_err() {
            self.failed("Export: no thread to write the zip");
        }
    }

    /// *Export phone instance*'s zip written, or why not.
    pub(super) fn exported(&mut self, name: String, r: Result<PathBuf, String>) {
        match r {
            Ok(p) => {
                self.notice(Notice::info(format!(
                    "Exported: {} (the phone's folder as a zip)",
                    p.display()
                )));
                self.post(&Event::Saved {
                    name,
                    path: Some(p.display().to_string()),
                });
            }
            Err(e) => self.failed(format!("Export: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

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
        assert_eq!(left.name, gone.display().to_string());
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
        let zip = zip_folder(&p).unwrap();
        let text = String::from_utf8_lossy(&zip);
        assert!(text.contains("ab12-x/media/upp.nor") && text.contains("ab12-x/rtc.txt"));
        assert!(!text.contains("rtc.txt.tmp"), "a rename's partial file is left out");
    }
}
