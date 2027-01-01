// SPDX-License-Identifier: MPL-2.0

//! The factory module's portable half: a person's files identified, and a build over a die cache in memory, its image
//! and stamp returned for the page's storage (the worker imports them through the core's `import`, with its `origin`).

use std::collections::BTreeMap;
use std::sync::Mutex;

use ngfxe_emu_factory::personal;
use ngfxe_emu_factory::{FactoryError, FileError, Host};
use serde_json::{Value, json};

/// The stages a build's progress counts (the factory's).
const STAGES: u32 = ngfxe_emu_factory::Progress::STAGES;

/// What a file given for a build is: the protocol's `FirmwareFile`, through the mapping the desktop's core uses too
/// (`ngfxe_app_factory::firmware_file`). Its path and name are the name it was given.
#[must_use]
pub fn identify(name: &str, bytes: &[u8]) -> Value {
    let x = personal::identify(name, bytes);
    file(name, bytes.len() as u64, x)
}

/// What a folder `name` given whole is (an unpacked or installed package): its files, by their paths under it,
/// identified as one set ([`identify`]'s JSON; the size is the files' total).
#[must_use]
pub fn identify_files(name: &str, files: Vec<(String, Vec<u8>)>) -> Value {
    let size = files.iter().map(|(_, b)| b.len() as u64).sum();
    file(name, size, personal::identify_files(name, files))
}

/// An identification as the protocol's `FirmwareFile`.
fn file(name: &str, size: u64, x: personal::Identified) -> Value {
    let f = ngfxe_app_factory::firmware_file(name.to_owned(), name.to_owned(), size, x);
    serde_json::to_value(f).unwrap_or(Value::Null)
}

/// The variants that `build` from the given files offers (`ngfxe_emu_factory::personal::offers`): the protocol's
/// `firmware_variants` event `{ build, entries, why? }`, from an installer's table or the packs among loose files, the
/// reference variant marked.
#[must_use]
pub fn variants(build: &str, files: &[(String, Vec<u8>)]) -> Value {
    match personal::offers(build, files) {
        Ok(o) => json!({"build": build, "entries": o.into_iter().map(offer).collect::<Vec<_>>()}),
        Err(why) => json!({"build": build, "entries": [], "why": why}),
    }
}

/// A variant offered: the protocol's `VariantOffer` (`ngfxe_app_factory::offer`, as the desktop's core sends it).
fn offer(o: personal::Offer) -> Value {
    serde_json::to_value(ngfxe_app_factory::offer(o)).unwrap_or(Value::Null)
}

/// Why this module does not build `build`: its factory boots the DSP's own code, which this module leaves out when
/// built without LLE mode (`ngfxe_emu_factory::runs_here`; for a version no build registers,
/// `ngfxe_emu_factory::unlisted::refusal`). `None` where it does, or where no such build exists ([`build`] says so).
/// The worker loads the factory's LLE module for a refused build.
#[must_use]
pub fn refusal(build: &str) -> Option<String> {
    match ngfxe_emu_factory::find(build) {
        Some(r) => ngfxe_emu_factory::runs_here(&r).err(),
        None => ngfxe_emu_factory::unlisted::refusal(build),
    }
}

/// A build's progress: the stage's name, the stages done, the stages in all.
pub type Progress<'a> = &'a (dyn Fn(&str, u32, u32) + Sync);

/// The die cache in memory: what the build writes.
struct MemCache<'a> {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    progress: Progress<'a>,
}

impl Host for MemCache<'_> {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        Err(FileError::Absent(format!("{rel}: the person's files only")))
    }

    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        Err(FileError::Absent(format!("{rel}: the person's files only")))
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        self.files.lock().ok()?.get(rel).cloned()
    }

    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        self.files
            .lock()
            .map_err(|_| "the cache is poisoned".to_owned())?
            .insert(rel.to_owned(), bytes.to_vec());
        Ok(())
    }

    fn remove(&self, rel: &str) {
        if let Ok(mut f) = self.files.lock() {
            f.remove(rel);
        }
    }

    fn progress(&self, reached: ngfxe_emu_factory::Progress) {
        // a build told by the phone's steps has its parts told in place of the stage counts
        #[cfg(feature = "watch")]
        if ngfxe_emu_factory::watch::watching() {
            return;
        }
        (self.progress)(reached.words(), reached.done(), STAGES);
    }

    /// In the browser, the module's own progress callback (`crate::web`), so a first boot is told by the phone's steps
    /// (`ngfxe_emu_factory::watch`); the worker ends a build it cancels, so the build never stops itself.
    #[cfg(all(feature = "watch", target_arch = "wasm32"))]
    fn teller(&self) -> Option<ngfxe_emu_factory::watch::Teller> {
        Some(Box::new(|words: &str, done, of| {
            crate::web::tell(words, done, of);
            true
        }))
    }
}

/// A build's result: the files for the page's die cache (paths under `dies/`: the image and its stamp), the image's
/// SHA-256 and whether it is the recipe's reference image (or, built from the installer alone, the `<build>-bare` image
/// the build pins), which the same tests run.
#[derive(Debug)]
pub struct Output {
    /// The image's path (`<die id>/r<N>/final.nor`; the id `<build>`, or `<build>-bare` without a product file).
    pub die_rel: String,
    /// The image.
    pub die: Vec<u8>,
    /// The stamp's path (`<die id>/r<N>/stamp.json`).
    pub stamp_rel: String,
    /// The stamp.
    pub stamp: Vec<u8>,
    /// The image's SHA-256.
    pub sha256: String,
    /// It is the recipe's reference image, byte for byte.
    pub reference: bool,
    /// Its phone asks its person the questions of its first start (`personal::Built::asks`).
    #[cfg(any(feature = "wd2", feature = "upp-omap1"))]
    pub asks: bool,
    /// The image's other media, each by its path beside it (`<die id>/r<N>/final.nand`, the 6230's NAND or the
    /// 9500's disk); none for a die of one medium.
    #[cfg(any(feature = "tiku", feature = "upp-omap1"))]
    pub media: Vec<(String, Vec<u8>)>,
}

/// Builds the image of `build` from the files a person gave (`ngfxe_emu_factory::personal::build_given`), each
/// `(name, bytes)`, a folder's by their paths under it, reporting progress. The product file is found by its content;
/// then an installer that holds the build, else the rest as one set (loose flash files, a folder's). Without a product
/// file the image is `<build>-bare` where the product's package rule allows it; otherwise the refusal asks for the file.
///
/// # Errors
/// A build this ngfxe does not make, a needed product file not given, files that do not hold the build, or the stage
/// that failed and why.
pub fn build(
    build: &str,
    variant: Option<&str>,
    files: Vec<(String, Vec<u8>)>,
    progress: Progress<'_>,
) -> Result<Output, String> {
    // a registered build, or a version no build registers (taken by its id)
    if ngfxe_emu_factory::find(build).is_none() && ngfxe_emu_factory::unlisted::Unlisted::by_id(build).is_none() {
        return Err(format!("{build}: not a firmware this ngfxe builds"));
    }
    // a variant other than the reference: its image's id, which the factory reads the files for
    let wanted = ngfxe_emu_factory::variant::die_id_of(build, variant);
    let cache = MemCache {
        files: Mutex::new(BTreeMap::new()),
        progress,
    };
    progress("starting", 0, STAGES);
    let built = personal::build_given(&wanted, files, &cache).map_err(|e| match e {
        FactoryError::Absent(w) => w,
        FactoryError::Failed { stage, why } => format!("{} failed: {why}", stage.name()),
    })?;
    // the stamp beside the image built (its id is `<build>-bare` from the installer alone)
    let die_id = built.die.split('/').next().unwrap_or(build);
    let stamp_rel = ngfxe_emu_factory::stamp_path(die_id);
    let mut files = cache
        .files
        .into_inner()
        .map_err(|_| "the cache is poisoned".to_owned())?;
    let die = files
        .remove(&built.die)
        .ok_or_else(|| format!("{}: the build left no die", built.die))?;
    let stamp = files
        .remove(&stamp_rel)
        .ok_or_else(|| format!("{stamp_rel}: the build left no stamp"))?;
    #[cfg(any(feature = "tiku", feature = "upp-omap1"))]
    let media = beside(&built.die, files);
    Ok(Output {
        die_rel: built.die,
        die,
        stamp_rel,
        stamp,
        sha256: built.sha256,
        reference: built.reference,
        #[cfg(any(feature = "wd2", feature = "upp-omap1"))]
        asks: built.asks,
        #[cfg(any(feature = "tiku", feature = "upp-omap1"))]
        media,
    })
}

/// The die `die_rel`'s other media among the files a build left: those that share its stem in its folder
/// (`final.nand` beside `final.nor`), by the session's rule for a die's other media
/// (`ngfxe_emu_session::open::media::beside`; the factory writes each there, `ngfxe_emu_factory::medium_path`).
#[cfg(any(feature = "tiku", feature = "upp-omap1"))]
fn beside(die_rel: &str, files: BTreeMap<String, Vec<u8>>) -> Vec<(String, Vec<u8>)> {
    let (dir, name) = die_rel.rsplit_once('/').unwrap_or(("", die_rel));
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    files
        .into_iter()
        .filter(|(p, _)| {
            let (d, n) = p.rsplit_once('/').unwrap_or(("", p));
            d == dir && n != name && n.rsplit_once('.').is_some_and(|(s, _)| s == stem)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The module answers in the protocol's JSON, through the mapping the desktop's core uses (`ngfxe_app_factory`): a
    /// file identified, a folder given whole, a variant offered.
    #[test]
    fn the_answers_are_the_protocol_s_own() {
        let o = personal::Offer {
            slug: Some("pack-e".to_owned()),
            code: None,
            rows: Vec::new(),
            letter: Some("E".to_owned()),
            languages: Vec::new(),
            reference: true,
            die: "a-die".to_owned(),
            complete: true,
            lacks: None,
            kind: personal::OfferKind::Standard,
        };
        assert_eq!(
            offer(o.clone()),
            serde_json::to_value(ngfxe_app_factory::offer(o)).unwrap()
        );
        let pm = b"[1]\n0=0001\n";
        let want = ngfxe_app_factory::firmware_file(
            "mine.pm".to_owned(),
            "mine.pm".to_owned(),
            pm.len() as u64,
            personal::identify("mine.pm", pm),
        );
        assert_eq!(identify("mine.pm", pm), serde_json::to_value(want).unwrap());
        let files = vec![("pkg/readme.txt".to_owned(), b"x".to_vec())];
        let want = ngfxe_app_factory::firmware_file(
            "pkg".to_owned(),
            "pkg".to_owned(),
            1,
            personal::identify_files("pkg", files.clone()),
        );
        assert_eq!(identify_files("pkg", files), serde_json::to_value(want).unwrap());
    }

    /// Files that hold neither a build's table nor its packs offer no variants, and say why.
    #[test]
    fn variants_are_offered_in_the_protocol_s_spelling() {
        let v = variants("nosuch", &[]);
        assert_eq!(
            (v["build"].as_str(), v["entries"].as_array().map(Vec::len)),
            (Some("nosuch"), Some(0))
        );
        assert!(v["why"].as_str().is_some_and(|w| w.contains("not a firmware")), "{v}");
        let first = ngfxe_emu_factory::recipes(&ngfxe_emu_factory::NoLibrary)[0]
            .build
            .clone();
        let v = variants(&first, &[("notes.txt".to_owned(), b"x".to_vec())]);
        assert_eq!(v["entries"].as_array().map(Vec::len), Some(0), "{v}");
        assert!(v["why"].is_string(), "{v}");
    }

    #[test]
    fn a_file_is_identified_in_the_protocol_s_spelling() {
        assert_eq!(
            identify("notes.txt", b"x"),
            json!({
                "path": "notes.txt",
                "name": "notes.txt",
                "size": 1,
                "what": "neither a data package installer nor a Phoenix product file",
                "role": null,
                "builds": [],
                "kind": "unknown"
            })
        );
        let pm = identify("mine.pm", b"[1]\n0=0001\n");
        assert_eq!(pm["role"], "product_file");
        assert_eq!(pm["kind"], "product_file");
        assert!(pm["builds"].as_array().is_some_and(|b| !b.is_empty()));
    }

    #[test]
    fn a_build_says_why_it_does_not_run() {
        let said = Mutex::new(Vec::new());
        let progress = |stage: &str, done: u32, of: u32| {
            if let Ok(mut s) = said.lock() {
                s.push((stage.to_owned(), done, of));
            }
        };
        assert_eq!(
            build("nosuch", None, Vec::new(), &progress).err(),
            Some("nosuch: not a firmware this ngfxe builds".to_owned())
        );
        let first = ngfxe_emu_factory::recipes(&ngfxe_emu_factory::NoLibrary)[0]
            .build
            .clone();
        let files = vec![
            ("setup.exe".to_owned(), b"not an installer".to_vec()),
            ("phone.pm".to_owned(), b"[4]\n".to_vec()),
        ];
        let e = build(&first, None, files, &progress).err();
        assert!(e.as_deref().is_some_and(|e| e.starts_with("inputs failed: ")), "{e:?}");
        let s = said.lock().map(|s| s.clone()).unwrap_or_default();
        assert_eq!(s.first().map(|x| (x.1, x.2)), Some((0, STAGES)));
    }

    /// Files that hold neither the build's installer nor its main image are refused as missing the phone's software; a
    /// file of no package is never taken for an installer.
    #[test]
    fn files_that_hold_no_build_say_what_is_missing() {
        let progress = |_: &str, _: u32, _: u32| {};
        for r in &ngfxe_emu_factory::recipes(&ngfxe_emu_factory::NoLibrary) {
            let e = build(
                &r.build,
                None,
                vec![("setup.exe".to_owned(), b"not an installer".to_vec())],
                &progress,
            )
            .err();
            let e = e.as_deref().unwrap_or_default();
            assert!(
                e.starts_with("inputs failed: ") && e.contains("is not among these files"),
                "{}: {e}",
                r.build
            );
        }
    }

    /// A version no build registers: the module takes its id (files that do not hold it say its software is missing)
    /// and refuses it as the factory does where this module leaves the DSP's own code out. An id of no modelled product
    /// is not a firmware this ngfxe builds.
    #[test]
    fn a_version_no_build_registers_is_taken() {
        let progress = |_: &str, _: u32, _: u32| {};
        // a model of the factory's table at version 99.98, which no build registers
        let id = ngfxe_emu_factory::support::table()
            .models
            .iter()
            .map(|m| {
                let slug: String = m
                    .product
                    .chars()
                    .filter(|c| !matches!(c, '-' | '_'))
                    .map(|c| c.to_ascii_lowercase())
                    .collect();
                format!("{slug}-v9998")
            })
            .find(|id| ngfxe_emu_factory::unlisted::Unlisted::by_id(id).is_some())
            .expect("a modelled product a person's package is built of");
        assert_eq!(refusal(&id), ngfxe_emu_factory::unlisted::refusal(&id));
        let e = build(&id, None, vec![("x.bin".to_owned(), b"x".to_vec())], &progress).err();
        let e = e.unwrap_or_default();
        assert!(e.contains("is not among these files"), "{id}: {e}");
        assert_eq!(
            build("zz99-v0100", None, Vec::new(), &progress).err(),
            Some("zz99-v0100: not a firmware this ngfxe builds".to_owned())
        );
    }

    /// A file of no package has no members; a folder of no package's files says so.
    #[test]
    fn a_folder_is_identified_in_the_protocol_s_spelling() {
        assert_eq!(identify("readme.txt", b"x").get("members"), None);
        let v = identify_files("pkg", vec![("pkg/readme.txt".to_owned(), b"x".to_vec())]);
        assert_eq!((v["role"].clone(), v["builds"].clone()), (Value::Null, json!([])));
        assert!(
            v["what"].as_str().is_some_and(|w| w.contains("no firmware files")),
            "{v}"
        );
    }

    /// The module never asks a session for a mode it leaves out. A recipe whose factory boots the DSP's own code (the
    /// 7250i's two, without LLE mode) is refused at the inputs, naming where it is made, before any stage runs; every
    /// other recipe goes on. [`refusal`] says the same, and the worker then loads the factory's LLE module. An
    /// unregistered build is not refused there; its build says so. (In a workspace test the features are unified and
    /// LLE mode is in, so every recipe runs.)
    #[test]
    fn a_build_the_module_cannot_boot_is_refused_before_its_stages() {
        let all: Vec<_> = ngfxe_emu_factory::recipes(&ngfxe_emu_factory::NoLibrary)
            .into_iter()
            .chain(ngfxe_emu_factory::recipes_bare(&ngfxe_emu_factory::NoLibrary))
            .collect();
        for r in &all {
            assert_eq!(refusal(&r.build), ngfxe_emu_factory::runs_here(r).err(), "{}", r.build);
            if let Err(why) = ngfxe_emu_factory::runs_here(r) {
                assert!(
                    why.starts_with(&format!("{}: its factory boots ", r.build))
                        && why.contains("the factory's LLE module")
                        && why.contains(&format!("`ngfxe factory build {}`", r.build)),
                    "{}: {why}",
                    r.build
                );
                assert_eq!(r.dsp.name(), "lle", "{}: {why}", r.build);
            }
        }
        assert_eq!(refusal("nosuch"), None);
        // the tests that build in the browser need a recipe it makes
        assert!(
            all.iter().any(|r| ngfxe_emu_factory::runs_here(r).is_ok()),
            "the module makes no registered build"
        );
    }
}
