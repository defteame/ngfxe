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
//! | `xlat/<phone>+<version>+<time>.store` | the translators' stores, one for each phone (`ngfxe-app-shell`'s `xlat_store`) |
//! | `config/keymap.ini`, `config/gui.toml` | the key map, the launcher's memory |
//! | `skins/<id>/` | the imported skins (the desktop keeps them in its configuration) |
//!
//! What an import makes of picked or dropped files ([`classify`]): a dropped folder keeps its shape, so a die cache's
//! `<build>/r<N>/final.nor` (with its `stamp.json` and the factory's translator profile, `dsp-xlat.xlp`) is a die of
//! the cache, an ngfxe phone folder (`media/upp.nor`) a kept phone, a loose image an image; the rest of a die cache's
//! build folder (`work/`, `starts/`, logs) is left. A single file is an image whatever its name (flash files have many
//! names), and each image and die is judged from its bytes before a host keeps it (`ngfxe_app_shell::intake`). A medium
//! that lies beside a die or an image (the 6230's NAND, `final.nand` beside `final.nor`) goes with it, picked or
//! dropped, never judged on its own.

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
/// The key map that an earlier version wrote, kept beside today's once a person saves that
/// (`crate::keymap::is_earlier`).
pub const KEYMAP_BEFORE_FILE: &str = "keymap-before.ini";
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

    /// The phone's folder a stored file lies in; none for one elsewhere (a cache's, the configuration's).
    #[must_use]
    pub fn holding(path: &str) -> Option<PhoneDir> {
        let (slug, file) = path.strip_prefix(PHONES)?.strip_prefix('/')?.split_once('/')?;
        (!slug.is_empty() && !file.is_empty()).then(|| PhoneDir::of(slug))
    }

    /// Its name.
    #[must_use]
    pub fn slug(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The name of its lock across a browser's tabs: held by the one that runs its phone (the page's own copy of the name:
    /// `core/owner.ts`, `lockOfKey`).
    #[must_use]
    pub fn lock(&self) -> String {
        format!("ngfxe-phone:{}", self.path)
    }

    /// The name of the lock held while its folder is changed with its phone off.
    #[must_use]
    pub fn change_lock(&self) -> String {
        format!("ngfxe-change:{}", self.path)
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

    /// The phone's record.
    #[must_use]
    pub fn record_path(&self) -> String {
        format!("{}/{}", self.path, folder::RECORD_FILE)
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
    /// A medium beside the import's image at this index ([`medium_beside_image`]: the 6230's NAND picked or dropped
    /// with its NOR): taken in beside it, under the name it is kept by, never judged on its own; where the image is left
    /// out, left out with it, unsaid.
    Beside(usize),
}

/// Image-like names a dropped folder's loose files are taken by (a die, an MCU image, a flash file).
const IMAGE_EXTS: [&str; 4] = ["nor", "bin", "fls", "img"];

/// The media that go beside an image picked or dropped with it, by their names' extensions: the 6230's NAND, as the
/// session reads it beside its image (`ngfxe_emu_session::open::media::beside`). A SIM card's contents or a memory
/// card are a phone's own, and come in with its folder.
pub const MEDIA_BESIDE_IMAGE: [&str; 1] = ["nand"];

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
    let places = cleaned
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
            // and a medium beside the die (the 6230's NAND), in every build: a die a build cannot run is left out
            // whole, with what lies beside it, and a build that can takes it all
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
        .collect::<Vec<Place>>();
    // a medium beside an image of the same folder (the 6230's NAND beside its NOR, picked or dropped together) goes
    // with that image, never judged on its own
    let images: Vec<(usize, &str)> = places
        .iter()
        .zip(&cleaned)
        .enumerate()
        .filter_map(|(i, (place, c))| match (place, c) {
            (Place::Image(_), Some(p)) => Some((i, p.as_str())),
            _ => None,
        })
        .collect();
    let beside: Vec<(usize, usize)> = places
        .iter()
        .zip(&cleaned)
        .enumerate()
        .filter_map(|(j, (place, c))| {
            let p = c
                .as_deref()
                .filter(|_| matches!(place, Place::Image(_) | Place::Skip(_)))?;
            // an image-like name first (`final.nor` before a `final.txt` picked with it)
            let image_like = |q: &str| IMAGE_EXTS.contains(&crate::content::ext_of(name_of(q)).as_str());
            images
                .iter()
                .filter(|(i, q)| *i != j && parent_of(q) == parent_of(p) && medium_beside_image(name_of(p), name_of(q)))
                .min_by_key(|(_, q)| !image_like(q))
                .map(|(i, _)| (j, *i))
        })
        .collect();
    let mut places = places;
    for (j, i) in beside {
        if let Some(place) = places.get_mut(j) {
            *place = Place::Beside(i);
        }
    }
    places
}

/// The files of an import [`classify`] left out ([`Place::Skip`]'s words, each a file's path and why), in a line of the
/// import's report: one by its path ("r3/factory.log left out: the factory's own file, not a flash image"), more by
/// their count and the first ("2 files left out, e.g. …"); none, no line.
#[must_use]
pub fn skipped_note(skipped: &[String]) -> Option<String> {
    match skipped {
        [] => None,
        [one] => Some(match one.split_once(": ") {
            Some((path, why)) => format!("{path} left out: {why}"),
            None => format!("1 file left out: {one}"),
        }),
        [first, ..] => Some(format!("{} files left out, e.g. {first}", skipped.len())),
    }
}

/// Whether `name` is a medium beside the image `image` of the same folder: one of [`MEDIA_BESIDE_IMAGE`] sharing the
/// image's stem (`final.nand` beside `final.nor`, `mine.nand` beside `mine.bin`), as the session reads it beside the
/// image. Neither name is the other.
#[must_use]
pub fn medium_beside_image(name: &str, image: &str) -> bool {
    let split = |n: &str| {
        n.rsplit_once('.')
            .map(|(s, e)| (s.to_ascii_lowercase(), e.to_ascii_lowercase()))
    };
    match (split(name), split(image)) {
        (Some((stem, ext)), Some((image_stem, image_ext))) => {
            stem == image_stem && ext != image_ext && MEDIA_BESIDE_IMAGE.contains(&ext.as_str())
        }
        _ => false,
    }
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

    /// The name the page asks for too (`core/owner.test.ts` holds its form): by the phone's folder, never its slug alone.
    #[test]
    fn a_phones_locks_are_named_by_its_folder() {
        let dir = PhoneDir::of("my-phone-v-a4-08");
        assert_eq!(dir.lock(), "ngfxe-phone:phones/my-phone-v-a4-08");
        assert_eq!(dir.change_lock(), "ngfxe-change:phones/my-phone-v-a4-08");
    }

    #[test]
    fn a_files_phone_is_the_folder_it_lies_in() {
        let dir = |p: &str| PhoneDir::holding(p).map(|d| d.path);
        assert_eq!(dir("phones/mine/session.log").as_deref(), Some("phones/mine"));
        assert_eq!(dir("phones/mine/snapshots/a.snap").as_deref(), Some("phones/mine"));
        for p in [
            "phones/mine",
            "phones/mine/",
            "phones//a",
            "phonesx/mine/a",
            "config/gui.toml",
            "",
        ] {
            assert_eq!(dir(p), None, "{p}");
        }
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

    /// A die's other medium shares its stem (the 6230's NAND); a dropped die cache takes it beside its die, whatever the
    /// build, and a file of that name in a folder with no die stays the factory's.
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
        assert_eq!(got[1], taken);
        assert!(matches!(got[2], Place::Skip(_)), "{:?}", got[2]);
    }

    /// The files an import leaves out are said in one line of its report: one by its path, more by their count and
    /// the first, never "file(s)".
    #[test]
    fn the_files_left_out_are_said_in_a_line_one_by_its_path_more_by_their_count() {
        assert_eq!(skipped_note(&[]), None);
        let factory = "r3/factory.log: the factory's own file, not a flash image".to_owned();
        assert_eq!(
            skipped_note(std::slice::from_ref(&factory)).as_deref(),
            Some("r3/factory.log left out: the factory's own file, not a flash image")
        );
        let other = "mine/six.txt: not a flash image or a phone".to_owned();
        assert_eq!(
            skipped_note(&[factory, other]).as_deref(),
            Some("2 files left out, e.g. r3/factory.log: the factory's own file, not a flash image")
        );
        assert_eq!(
            skipped_note(&["not a path this import can use".to_owned()]).as_deref(),
            Some("1 file left out: not a path this import can use")
        );
    }

    /// A NAND picked or dropped with its image goes beside it, loose or in a folder, in either order, never judged on
    /// its own; one with no image of its stem in its folder is judged as any file is.
    #[test]
    fn a_nand_picked_with_its_image_goes_beside_it() {
        assert_eq!(
            classify(&p(&["final.nor", "final.nand"])),
            [Place::Image("images/final.nor".into()), Place::Beside(0)]
        );
        assert_eq!(
            classify(&p(&["final.nand", "final.nor"])),
            [Place::Beside(1), Place::Image("images/final.nor".into())]
        );
        assert_eq!(
            classify(&p(&["mine/six.nand", "mine/six.txt", "mine/six.nor"])),
            [
                Place::Beside(2),
                Place::Skip("mine/six.txt: not a flash image or a phone".into()),
                Place::Image("images/six.nor".into()),
            ]
        );
        assert_eq!(
            classify(&p(&["final.nand"])),
            [Place::Image("images/final.nand".into())]
        );
        assert_eq!(
            classify(&p(&["mine/six.nor", "other/six.nand"]))[1],
            Place::Skip("other/six.nand: not a flash image or a phone".into())
        );
        assert!(medium_beside_image("FINAL.NAND", "final.nor") && medium_beside_image("mine.nand", "mine.bin"));
        for (n, i) in [
            ("final.nor", "final.nand"),
            ("final.sim", "final.nor"),
            ("other.nand", "final.nor"),
        ] {
            assert!(!medium_beside_image(n, i), "{n} beside {i}");
        }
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
