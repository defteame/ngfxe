// SPDX-License-Identifier: MPL-2.0

//! The host's own file dialogs (`Capability::HostDialogs`): what the core asks its shell when the page asks for a
//! picker (`Command::Pick`) or *Export phone instance* asks where to write its zip. The shell shows the system's dialog
//! (`ngfxe-desktop`: `rfd`, its window the parent); a test answers from a script. The core asks on its own thread, so a
//! dialog left open never holds the phone.
//!
//! The dialogs' titles and filters are the desktop app's words for its files.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ngfxe_app_proto::protocol::PickFor;

/// What a dialog picks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// One file.
    File,
    /// Files, one or more.
    Files,
    /// A folder, for what it holds.
    Folder,
    /// A folder files are written into.
    Into,
    /// Where to write a file, this name proposed.
    Save(String),
}

/// A dialog the core asks its shell for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// Its title.
    pub title: String,
    /// What it picks.
    pub pick: Pick,
    /// Its filters, the first shown first: a name and the extensions (`*`: any file).
    pub filters: Vec<(String, Vec<String>)>,
    /// The folder it starts in, when there is one to suggest.
    pub dir: Option<PathBuf>,
}

impl Ask {
    fn new(title: &str, pick: Pick) -> Ask {
        Ask {
            title: title.to_owned(),
            pick,
            filters: Vec::new(),
            dir: None,
        }
    }

    fn filter(mut self, name: &str, exts: &[&str]) -> Ask {
        self.filters
            .push((name.to_owned(), exts.iter().map(|e| (*e).to_owned()).collect()));
        self
    }

    /// With "All files" last.
    fn any(self) -> Ask {
        self.filter("All files", &["*"])
    }

    /// The dialog for a page's picker (its words and filters).
    #[must_use]
    pub fn of(what: PickFor, dir: Option<PathBuf>) -> Ask {
        let a = match what {
            // a NAND beside its image (the 6230's `.nand`, as *Export flash image…* writes it) is picked with it
            PickFor::Images => Ask::new("Import flash images", Pick::Files)
                .filter("Flash images", &["nor", "nand", "fls", "bin", "img"])
                .any(),
            PickFor::Folder => Ask::new("Import a folder", Pick::Folder),
            PickFor::Instance => Ask::new("Import phone instance", Pick::File)
                .filter("Zip archives", &["zip"])
                .any(),
            PickFor::Camera => Ask::new("Camera input: a picture file", Pick::File)
                .filter("Pictures", &["png", "jpg", "jpeg", "bmp", "ppm"])
                .any(),
            PickFor::Mic => Ask::new("Microphone input: a WAV file", Pick::File)
                .filter("Mono 16-bit PCM WAV", &["wav"])
                .any(),
            PickFor::Snapshot => Ask::new("Load a snapshot", Pick::File)
                .filter("Snapshots", &["snap"])
                .any(),
            PickFor::Content => Ask::new("Install on the phone", Pick::Files)
                .filter(
                    "Phone content",
                    &ngfxe_app_model::content::offered().collect::<Vec<_>>(),
                )
                .any(),
            PickFor::Skin => Ask::new("Import skin", Pick::File)
                .filter("Skin files", &["ngfxe-skin", "json"])
                .any(),
            PickFor::SkinFolder => Ask::new("Import skin folder", Pick::Folder),
            // *New phone › Build from your firmware*: the forms a build takes (the factory's table,
            // `ngfxe_catalogue::support::FORMS`: the installer, or a .zip, .7z or .rar of it or of its files); a
            // package's flash files have no fixed name, so every file is shown first
            PickFor::Firmware => Ask::new("Firmware files", Pick::Files)
                .any()
                .filter("Firmware files", &["exe", "zip", "7z", "rar", "pm"]),
            PickFor::FirmwareFolder => Ask::new("Firmware folder", Pick::Folder),
        };
        Ask { dir, ..a }
    }

    /// The dialog for *Export flash image…*: where its file goes, `name` proposed.
    #[must_use]
    pub fn export_image(name: &str) -> Ask {
        Ask::new("Export flash image", Pick::Save(name.to_owned()))
            .filter("Flash images", &["nor"])
            .any()
    }

    /// The dialog for *Save card image…*: where the raw image goes, `name` proposed.
    #[must_use]
    pub fn save_card(name: &str) -> Ask {
        Ask::new("Save card image", Pick::Save(name.to_owned()))
            .filter("Card images", &["img"])
            .any()
    }

    /// The dialog for a memory card's files, its folder or its image (*Insert card…*); `None` where nothing is asked for.
    #[must_use]
    pub fn card(from: ngfxe_app_model::folder::CardFrom) -> Option<Ask> {
        use ngfxe_app_model::folder::CardFrom;
        Some(match from {
            CardFrom::Files => Ask::new("Files for the memory card", Pick::Files).any(),
            CardFrom::Folder => Ask::new("A folder for the memory card", Pick::Folder),
            CardFrom::Image => Ask::new("A memory card's image", Pick::File)
                .filter("Card images", &["img", "ima", "bin", "dd", "mmc"])
                .any(),
            CardFrom::Empty | CardFrom::Out => return None,
        })
    }

    /// The dialog for a skin's *Export*: where its `.ngfxe-skin` goes, `name` proposed.
    #[must_use]
    pub fn export_skin(name: &str) -> Ask {
        Ask::new("Export skin", Pick::Save(name.to_owned())).filter("Skin files", &["ngfxe-skin"])
    }

    /// The dialog for one of a phone's own files (*Save…*): where it goes, `name` proposed.
    #[must_use]
    pub fn save_file(name: &str) -> Ask {
        let a = Ask::new("Save file", Pick::Save(name.to_owned()));
        match name.rsplit_once('.') {
            Some((_, ext)) => a.filter(&format!("{} files", ext.to_uppercase()), &[ext]).any(),
            None => a.any(),
        }
    }

    /// The dialog for a copy the person keeps (a captured sound's *Save*, *Export outlines as SVG…*): where it goes,
    /// `name` proposed, starting in `dir` (their Downloads folder).
    #[must_use]
    pub fn save_copy(name: &str, dir: Option<PathBuf>) -> Ask {
        Ask {
            dir,
            ..Ask::save_file(name)
        }
    }

    /// The dialog for `n` of a phone's own files (*Save 3 files…*): the folder they go into.
    #[must_use]
    pub fn save_files(n: usize) -> Ask {
        Ask::new(
            &format!("Save {n} {}", if n == 1 { "file" } else { "files" }),
            Pick::Into,
        )
    }

    /// The dialog for what a phone holds as files of several kinds (*Save all…* of its contacts), `name` in its title: the
    /// folder they go into.
    #[must_use]
    pub fn save_as_files(name: &str) -> Ask {
        Ask::new(&format!("Save {name}"), Pick::Into)
    }

    /// The dialog for *Export all content…*: the folder its own goes into.
    #[must_use]
    pub fn export_everything() -> Ask {
        Ask::new("Export all content", Pick::Into)
    }

    /// The dialog for *Export all content…* as a zip: where it goes, `name` proposed.
    #[must_use]
    pub fn export_zip(name: &str) -> Ask {
        Ask::new("Export all content", Pick::Save(name.to_owned())).filter("Zip archives", &["zip"])
    }

    /// The dialog for *Export phone instance…*: where its zip goes, `name` proposed.
    #[must_use]
    pub fn export(name: &str) -> Ask {
        Ask::new("Export phone instance", Pick::Save(name.to_owned())).filter("Zip archives", &["zip"])
    }
}

/// Told by [`Dialogs::bring`] how many files, and how many bytes of them, are where the person wants them; whether it goes
/// on.
pub type Brought = Arc<dyn Fn(u32, u64) -> bool + Send + Sync>;

/// The shell's dialogs.
pub trait Dialogs: Send + Sync + 'static {
    /// Shows `ask` and returns what the person chose: the paths picked, or the one to write (none: cancelled). Called
    /// on one of the core's threads; it may block until the dialog closes.
    fn ask(&self, ask: &Ask) -> Vec<PathBuf>;

    /// What the core has written whole where [`Dialogs::ask`] said: the file ([`Pick::Save`]), one more beside it, or the
    /// folder ([`Pick::Into`]) with its files in it. A shell whose answer was a place of its own takes it from there to
    /// where the person wants it now. Where it is, in the person's words: its path, unless the shell says otherwise.
    /// Called on one of the core's threads; it may take as long as the copy does.
    ///
    /// # Errors
    /// Why it did not get there, in the person's words.
    fn written(&self, path: &Path) -> Result<String, String> {
        Ok(path.display().to_string())
    }

    /// [`Dialogs::written`] of a save that may be long, or of many files: `brought` is asked after each file, and now and
    /// then within one. Stopped by it, only whole files are there: of a folder's it is still said where they are; one file
    /// alone is not there, which is an error.
    ///
    /// # Errors
    /// [`Dialogs::written`]'s.
    fn bring(&self, path: &Path, brought: Brought) -> Result<String, String> {
        let _ = brought;
        self.written(path)
    }

    /// Nothing is brought from `path`, which [`Dialogs::ask`] answered with: a shell that made a place for it, or an empty
    /// file, takes that away. It never waits: the core's thread may say it.
    fn dropped(&self, path: &Path) {
        let _ = path;
    }

    /// Opens a folder in the system's file manager (*Open folder*): the shell's to do, so a test's shell sees the
    /// request rather than a window opening.
    fn open_folder(&self, dir: &Path) {
        crate::native::folders::open_path(&dir.display().to_string());
    }

    /// Puts a screenshot among the device's pictures, for a host where a person looks for it there: where it is, in the
    /// person's words. Called on a thread of its own; it may take as long as the copy does.
    ///
    /// # Errors
    /// Why it is not there, in the person's words.
    fn picture(&self, _name: &str, _png: &[u8]) -> Result<String, String> {
        Err("this device has no place for pictures".to_owned())
    }
}

/// What `write` puts at `path`, which `dialogs` answered with, brought to where the person wants it
/// ([`Dialogs::written`]), or nothing left there ([`Dialogs::dropped`]).
///
/// # Errors
/// `write`'s, or [`Dialogs::written`]'s.
pub fn written_by(
    dialogs: &dyn Dialogs,
    path: &Path,
    write: impl FnOnce() -> Result<(), String>,
) -> Result<String, String> {
    match write() {
        Ok(()) => dialogs.written(path),
        Err(why) => {
            dialogs.dropped(path);
            Err(why)
        }
    }
}

/// No dialogs (a host without a window): every one given up at once, and no folder opened.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoDialogs;

impl Dialogs for NoDialogs {
    fn ask(&self, _ask: &Ask) -> Vec<PathBuf> {
        Vec::new()
    }

    fn open_folder(&self, _dir: &Path) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_picker_asks_for_its_kind_with_its_filters() {
        let a = Ask::of(PickFor::Images, None);
        assert_eq!(a.pick, Pick::Files);
        assert_eq!(a.filters[0].1, ["nor", "nand", "fls", "bin", "img"]);
        assert_eq!(a.filters.last().map(|f| f.0.as_str()), Some("All files"));
        assert_eq!(Ask::of(PickFor::Folder, None).pick, Pick::Folder);
        // an exported instance's zip: a file, the zips first
        let i = Ask::of(PickFor::Instance, None);
        assert_eq!(i.pick, Pick::File);
        assert_eq!(i.filters[0].1, ["zip"]);
        assert_eq!(Ask::of(PickFor::SkinFolder, None).pick, Pick::Folder);
        assert!(Ask::of(PickFor::Content, None).filters[0].1.iter().any(|e| e == "jar"));
        let s = Ask::of(PickFor::Snapshot, Some(PathBuf::from("p/snapshots")));
        assert_eq!(s.dir, Some(PathBuf::from("p/snapshots")));
        assert_eq!(Ask::export("p.zip").pick, Pick::Save("p.zip".to_owned()));
        let e = Ask::export_image("AB-12 V 04.08.nor");
        assert_eq!(e.pick, Pick::Save("AB-12 V 04.08.nor".to_owned()));
        assert_eq!(e.filters[0].1, ["nor"]);
        assert!(NoDialogs.ask(&a).is_empty());
        // a folder that is read is not one that is written into
        assert_eq!(Ask::save_files(3).pick, Pick::Into);
        assert_eq!(Ask::export_everything().pick, Pick::Into);
        // what was written is where it was written, for a shell that says nothing else
        assert_eq!(NoDialogs.written(Path::new("p.zip")), Ok("p.zip".to_owned()));
    }
}
