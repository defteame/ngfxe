// SPDX-License-Identifier: MPL-2.0

//! Where both hosts keep things, the same layout under each: the web build in one tree in the page's origin-private
//! file system (OPFS; IndexedDB when OPFS's synchronous handles are missing), the desktop in its data folder.
//!
//! | Path | What |
//! |---|---|
//! | `images/<name>` | imported images: the recent list |
//! | `dies/<build>/r<N>/final.nor`, `stamp.json` | die caches dropped as folders: each build's current die (a 6230's NAND beside it, `final.nand`) |
//! | `phones/<product>-<version>-<hash>/` | kept phones, in `crate::folder`'s layout; in the browser also `die.j0`, `die.j1` (the kept die's journal: [`JOURNAL`]) |
//! | `media/<name>` | pictures for the camera, sounds for the microphone |
//! | `dsp-xlat/<program>.xlp` | the DSP translator's profiles by DSP program (`ngfxe-app-shell`'s `dsp`) |
//! | `config/keymap.ini`, `config/gui.toml` | the key map, the launcher's memory |
//! | `skins/<id>/` | the imported skins (the desktop keeps them in its configuration) |
//!
//! What an import makes of picked or dropped files ([`classify`]): a dropped folder keeps its shape, so a die cache's
//! `<build>/r<N>/final.nor` (with its `stamp.json` and the factory's translator profile, `dsp-xlat.xlp`) is a die of
//! the cache, an ngfxe phone folder (`media/upp.nor`) a kept phone, a loose image an image; the rest of a die cache's
//! build folder (`work/`, `starts/`, logs) is left. A single file is an image whatever its name (flash files have many
//! names), and each image and die is judged from its bytes before a host keeps it (`ngfxe_app_shell::intake`).

use ngfxe_emu_proto::factory::{self, rev_number};

use crate::folder;

/// The images opened.
pub const IMAGES: &str = "images";
/// The die caches.
pub const DIES: &str = "dies";
/// The kept phones.
pub const PHONES: &str = "phones";
/// Pictures and sounds.
pub const MEDIA: &str = "media";
/// The configuration.
pub const CONFIG: &str = "config";
/// The key map, in the configuration.
pub const KEYMAP_FILE: &str = "keymap.ini";
/// The launcher's memory, in the configuration (`gui.toml`).
pub const LAUNCHER_FILE: &str = "gui.toml";
/// The imported skins, a folder each (`skins/<id>/`): the web's at its storage's root, the desktop's in its
/// configuration.
pub const SKINS: &str = "skins";
/// A person's skin drafts, a folder each beside the imported skins (`skin-drafts/<id>/`: its [`SKIN_DRAFT_FILE`] and
/// the draft's new pictures): the web's at its storage's root, the desktop's in its configuration.
pub const SKIN_DRAFTS: &str = "skin-drafts";
/// A skin draft's record in its folder: the document, the package it edits, when it last changed, and the editor's own
/// block.
pub const SKIN_DRAFT_FILE: &str = "draft.json";
/// The file beside a die cache's die that says where the app got it (`origin`: `ready-made <server>` or `built`).
pub const ORIGIN_FILE: &str = "origin";

/// A configuration file's path: `config/<name>`.
#[must_use]
pub fn config_file(name: &str) -> String {
    format!("{CONFIG}/{name}")
}
/// The kept die's journal files in a phone's folder (`ngfxe_app_shell::journal`), in the browser only: the die is
/// written in place there, a running phone's changed blocks committed through them first. Never exported.
pub const JOURNAL: [&str; 2] = ["die.j0", "die.j1"];

/// A phone's folder.
#[must_use]
pub fn phone_dir(slug: &str) -> String {
    format!("{PHONES}/{slug}")
}

/// A phone folder's parts (`crate::folder`'s names under `dir`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneDir {
    /// The folder.
    pub path: String,
}

impl PhoneDir {
    /// The folder of a slug.
    #[must_use]
    pub fn of(slug: &str) -> PhoneDir {
        PhoneDir { path: phone_dir(slug) }
    }

    /// Its name.
    #[must_use]
    pub fn slug(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The kept die.
    #[must_use]
    pub fn die(&self) -> String {
        format!("{}/{}/{}", self.path, folder::MEDIA_DIR, folder::NOR_FILE)
    }

    /// The kept die's journal files ([`JOURNAL`]).
    #[must_use]
    pub fn journal(&self) -> [String; 2] {
        JOURNAL.map(|f| format!("{}/{f}", self.path))
    }

    /// The backup domain.
    #[must_use]
    pub fn rtc(&self) -> String {
        format!("{}/{}", self.path, folder::RTC_FILE)
    }

    /// The options.
    #[must_use]
    pub fn options_path(&self) -> String {
        format!("{}/{}", self.path, folder::OPTIONS_FILE)
    }

    /// The source image's record.
    #[must_use]
    pub fn stamp_path(&self) -> String {
        format!("{}/{}", self.path, folder::STAMP_FILE)
    }

    /// The snapshots.
    #[must_use]
    pub fn snapshots(&self) -> String {
        format!("{}/{}", self.path, folder::SNAPSHOTS_DIR)
    }

    /// The replay logs.
    #[must_use]
    pub fn replays(&self) -> String {
        format!("{}/{}", self.path, folder::REPLAYS_DIR)
    }
}

/// A path's name (its last part).
#[must_use]
pub fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A path's folder (all but its last part; empty for none).
#[must_use]
pub fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(p, _)| p)
}

/// A relative path as a picker or a drop names it, made safe: `\` as `/`, no empty, `.` or `..` part; `None` when
/// nothing is left.
#[must_use]
pub fn clean(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect();
    if parts.is_empty() || parts.contains(&"..") {
        return None;
    }
    Some(parts.join("/"))
}

/// Where an imported file goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// An image: its path in storage (`images/<name>`).
    Image(String),
    /// A file of a die cache: its path in storage (`dies/<build>/r<N>/final.nor`, `…/stamp.json`).
    Die(String),
    /// A file of an ngfxe phone folder: the folder's name and the file's path in it.
    Phone {
        /// The folder's name (its slug).
        folder: String,
        /// The file's path in the folder.
        rel: String,
    },
    /// Left out, and why.
    Skip(String),
}

/// Image-like names a dropped folder's loose files are taken by (a die, an MCU image, a flash file).
const IMAGE_EXTS: [&str; 4] = ["nor", "bin", "fls", "img"];

/// What an import makes of each of `paths`, in order.
#[must_use]
pub fn classify(paths: &[String]) -> Vec<Place> {
    let cleaned: Vec<Option<String>> = paths.iter().map(|p| clean(p)).collect();
    let all: Vec<&str> = cleaned.iter().flatten().map(String::as_str).collect();
    // the phone folders: each holds media/upp.nor
    let kept_die = format!("/{}/{}", folder::MEDIA_DIR, folder::NOR_FILE);
    let ngfxe_roots: Vec<String> = all
        .iter()
        .filter_map(|p| p.strip_suffix(kept_die.as_str()).map(str::to_owned))
        .collect();
    // the die caches' build folders: the folder of a final.nor, or the one above its r<N>
    let builds: Vec<(String, Option<String>)> = all
        .iter()
        .filter(|p| factory::is_die(name_of(p)) && p.contains('/'))
        .map(|p| {
            let dir = parent_of(p);
            match rev_number(name_of(dir)) {
                Some(_) if dir.contains('/') => (parent_of(dir).to_owned(), Some(name_of(dir).to_owned())),
                _ => (dir.to_owned(), None),
            }
        })
        .collect();
    let under = |p: &str, root: &str| root.is_empty() || p.strip_prefix(root).is_some_and(|r| r.starts_with('/'));
    cleaned
        .iter()
        .map(|c| {
            let Some(p) = c else {
                return Place::Skip("not a path this import can use".to_owned());
            };
            if let Some(root) = ngfxe_roots.iter().find(|r| under(p, r)) {
                let rel = p[root.len() + 1..].to_owned();
                return Place::Phone {
                    folder: name_of(root).to_owned(),
                    rel,
                };
            }
            let name = name_of(p);
            let dir = parent_of(p);
            let rev_dir = |b: &String, r: &Option<String>| r.as_ref().map_or_else(|| b.clone(), |r| format!("{b}/{r}"));
            // the die, its factory stamp, where the app got it (`origin`), and the translator profile its factory left
            let is_die_file =
                factory::is_die(name) || name == factory::STAMP || name == ORIGIN_FILE || name == factory::PROFILE;
            // and a medium beside the die (the 6230's NAND)
            #[cfg(feature = "tiku")]
            let is_die_file = is_die_file || medium_beside_die(name);
            if let Some((build, rev)) = builds.iter().find(|(b, r)| is_die_file && rev_dir(b, r) == dir) {
                let b = name_of(build);
                let b = if b.is_empty() { "die" } else { b };
                return Place::Die(match rev {
                    Some(r) => format!("{DIES}/{b}/{r}/{name}"),
                    None => format!("{DIES}/{b}/{name}"),
                });
            }
            if builds.iter().any(|(b, _)| under(p, b)) {
                return Place::Skip(format!("{p}: the factory's own file, not a flash image"));
            }
            if !p.contains('/') || IMAGE_EXTS.contains(&crate::content::ext_of(name).as_str()) {
                return Place::Image(format!("{IMAGES}/{name}"));
            }
            Place::Skip(format!("{p}: not a flash image or a phone"))
        })
        .collect()
}

/// A name in `taken`'s folder not taken yet: `name`, else `stem-2.ext`, `stem-3.ext` …
#[must_use]
pub fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_owned();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|n| format!("{stem}-{n}{ext}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| name.to_owned())
}

/// Whether `name`, a file of a die cache's revision folder, is a medium beside its die: one that shares the die's stem
/// (`final.nand` beside `final.nor`, the 6230's NAND), by the session's rule for a die's other media
/// (`ngfxe_emu_session::open::media::beside`). The die itself is not.
#[must_use]
pub fn medium_beside_die(name: &str) -> bool {
    let stem = |n: &str| n.rsplit_once('.').map(|(s, _)| s.to_ascii_lowercase());
    !factory::is_die(name) && stem(name).is_some() && stem(name) == stem(factory::DIE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_dropped_die_cache_keeps_its_dies_and_leaves_the_factory_files() {
        let got = classify(&p(&[
            "dies/ab12-0100/r3/final.nor",
            "dies/ab12-0100/r3/stamp.json",
            "dies/ab12-0100/r3/factory.log",
            "dies/ab12-0100/r3/work/laid.nor",
            "dies/ab12-0100/r3/origin",
            "dies/ab12-0100/r2/final.nor",
            "cd34/final.nor",
            "dies/ab12-0100/r3/dsp-xlat.xlp",
        ]));
        assert_eq!(got[0], Place::Die("dies/ab12-0100/r3/final.nor".into()));
        assert_eq!(got[1], Place::Die("dies/ab12-0100/r3/stamp.json".into()));
        assert!(matches!(got[2], Place::Skip(_)));
        assert!(matches!(got[3], Place::Skip(_)), "{:?}", got[3]);
        assert_eq!(got[4], Place::Die("dies/ab12-0100/r3/origin".into()));
        assert_eq!(got[5], Place::Die("dies/ab12-0100/r2/final.nor".into()));
        assert_eq!(got[6], Place::Die("dies/cd34/final.nor".into()));
        // the translator's profile its factory left
        assert_eq!(got[7], Place::Die("dies/ab12-0100/r3/dsp-xlat.xlp".into()));
    }

    /// A die's other medium shares its stem (the 6230's NAND); with the family, a dropped die cache takes it beside its
    /// die, and a file of that name in a folder with no die stays the factory's.
    #[test]
    fn a_die_s_nand_goes_with_it() {
        assert!(medium_beside_die("final.nand") && medium_beside_die("FINAL.NAND"));
        for n in ["final.nor", "stamp.json", "factory.log", "final", "start.nand"] {
            assert!(!medium_beside_die(n), "{n}");
        }
        let got = classify(&p(&[
            "d/ab12-0100/r3/final.nor",
            "d/ab12-0100/r3/final.nand",
            "d/ab12-0100/final.nand",
        ]));
        let taken = Place::Die("dies/ab12-0100/r3/final.nand".into());
        assert_eq!(got[1] == taken, cfg!(feature = "tiku"), "{:?}", got[1]);
        assert!(matches!(got[2], Place::Skip(_)), "{:?}", got[2]);
    }

    #[test]
    fn phone_folders_and_loose_images() {
        let got = classify(&p(&[
            "AB-12-v1.00-01020304/media/upp.nor",
            "AB-12-v1.00-01020304/rtc.txt",
            "AB-12-v1.00-01020304/snapshots/snap-1.snap",
            "old/phone.nor",
            "old/options.ini",
            "my.bin",
            "firmware/dec.bin",
            "notes/readme.txt",
            "../x.nor",
        ]));
        assert_eq!(
            got[0],
            Place::Phone {
                folder: "AB-12-v1.00-01020304".into(),
                rel: "media/upp.nor".into()
            }
        );
        assert_eq!(
            got[2],
            Place::Phone {
                folder: "AB-12-v1.00-01020304".into(),
                rel: "snapshots/snap-1.snap".into()
            }
        );
        assert_eq!(
            got[3],
            Place::Image("images/phone.nor".into()),
            "an old folder's die is a loose image"
        );
        assert!(matches!(got[4], Place::Skip(_)));
        assert_eq!(got[5], Place::Image("images/my.bin".into()));
        assert_eq!(got[6], Place::Image("images/dec.bin".into()));
        assert!(matches!(got[7], Place::Skip(_)));
        assert!(matches!(got[8], Place::Skip(_)));
    }

    #[test]
    fn names_are_made_free() {
        let taken = ["a.nor", "a-2.nor"];
        assert_eq!(free_name("a.nor", |n| taken.contains(&n)), "a-3.nor");
        assert_eq!(free_name("b.nor", |n| taken.contains(&n)), "b.nor");
        assert_eq!(clean(r"x\y/./z"), Some("x/y/z".into()));
        assert_eq!(PhoneDir::of("s").die(), "phones/s/media/upp.nor");
        assert_eq!(PhoneDir::of("s").slug(), "s");
        assert_eq!(PhoneDir::of("s").options_path(), "phones/s/options.toml");
        assert_eq!(PhoneDir::of("s").stamp_path(), "phones/s/image.stamp");
        assert_eq!(config_file(KEYMAP_FILE), "config/keymap.ini");
        assert_eq!(config_file(LAUNCHER_FILE), "config/gui.toml");
    }
}
