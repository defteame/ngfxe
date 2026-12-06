// SPDX-License-Identifier: MPL-2.0

//! The laid dies' builds, inputs, variants and golden, for `corpus.rs`.
//!
//! The builds are the golden's six (the reference set). A build's inputs (never in git):
//!
//! | part | what | where |
//! |---|---|---|
//! | `mcu` | the decrypted MCU image | the corpus's image of the digest the golden's `mcu` row pins, where the firmware library index (`ngfxe library index`, beside the data roots) locates one under `NGFXE_CORPUS`; else the image the factory decrypted (`<dies>/<build>/r3/work/mcu.bin`) |
//! | `ppm`, `ucp` | the language pack's and the content package's window images | `<dies>/<build>/r3/work/{ppm,ucp}.win` |
//! | `pmm` | the flat PMM (`--sw-type` as the build's recipe says) | `<dies>/<build>/r3/work/pmm.flat` |
//! | `stagea` | the factory's die after the content extraction | `<dies>/<build>/r3/work/stageA.nor` |
//! | `final` | the factory's die, the goldens' (the `_dies` of the scenario golden's shards, `tests/golden/scenarios/upp/`) | `<dies>/<build>/r3/final.nor` |
//!
//! `<dies>` is the cache's `dies/` (`NGFXE_CACHE`, else the user's cache directory: `%LOCALAPPDATA%\ngfxe`,
//! `~/Library/Caches/ngfxe`, `$XDG_CACHE_HOME/ngfxe`), where `ngfxe factory build` keeps each die and its stages'
//! media. `tests/tests/dct4_chain.rs` makes the static parts (`mcu`, `ppm`, `ucp`, `pmm`) in process, from the
//! installer to the PMM writer, and holds them to this golden's input digests and dies; `stagea` and `final` are the
//! factory's output. The golden pins every input by its SHA-256 prefix; a missing input is a loud skip.
//!
//! The golden (`golden/laid-dies-ref.tsv`) holds hashes only: per build and variant, the SHA-256 of the NOR the
//! reference implementation laid with `<args> --steps 0 --nor-out`, and the SHA-256 prefix of every input it laid.

#![allow(dead_code, unreachable_pub, reason = "each includer uses its part")]
#![allow(clippy::disallowed_methods, reason = "test support: it finds and reads the inputs")]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ngfxe_digest::sha256_hex;
use ngfxe_fw_write::lay::{Content, DieBoard, ImageFlag, Input, Spec};
use ngfxe_fw_write::layout::{Nor, PMM_BASE};
use ngfxe_testkit::corpus::CacheError;
/// ngfxe's dies (`ngfxe_testkit::corpus::dies_root`: the cache's `dies/`, `NGFXE_CACHE` else the user's cache
/// directory, where it exists).
pub use ngfxe_testkit::corpus::dies_root;
use ngfxe_testkit::golden;
use ngfxe_testkit::sums::sha16;
use ngfxe_testkit::{Corpus, Root};

/// The golden (its rows: `ngfxe_testkit::golden::layings`; a row's flags are [`Variant::args`], its inputs
/// [`Files::fingerprint`]).
pub const GOLDEN: &str = include_str!("../golden/laid-dies-ref.tsv");

/// The factory revision the goldens' dies were built at (`FACTORY_REV`).
pub const FACTORY_REV: &str = "r3";

/// A target build: its name and what the laying's inputs are found by.
#[derive(Clone, Debug, Default)]
pub struct Build {
    /// Its name (`rh20-0408`).
    pub name: String,
    /// The first sixteen hex digits of its decrypted MCU image's SHA-256, as the golden's `mcu` row pins them: the
    /// corpus's image of that digest where the firmware library index locates one.
    pub mcu: Option<String>,
}

/// The golden's builds, in its order, each with its MCU image's digest prefix (its `mcu` row's input).
pub fn builds() -> Vec<Build> {
    let mut out: Vec<Build> = Vec::new();
    for r in golden::layings(GOLDEN) {
        if !out.iter().any(|b| b.name == r.build) {
            out.push(Build {
                name: r.build.clone(),
                mcu: None,
            });
        }
        if r.variant == "mcu"
            && let (Some(b), Some(p)) = (out.iter_mut().find(|b| b.name == r.build), r.input("mcu"))
        {
            b.mcu = Some(p.to_owned());
        }
    }
    out
}

/// The board each build pairs with, as the laying needs it: `rh20-0901` for the RH-20 builds and `rm37` for the RM-37
/// ones, both a 16 MiB NOR at `0x01000000` (the boards the golden's dies were laid for).
pub fn board(build: &str) -> DieBoard<'static> {
    DieBoard {
        id: if build.starts_with("rh20-") {
            "rh20-0901"
        } else {
            "rm37"
        },
        nor: Nor::DCT4,
    }
}

/// An input of the laying.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// The decrypted MCU image.
    Mcu,
    /// The language pack's window image.
    Ppm,
    /// The content package's window image.
    Ucp,
    /// The flat PMM.
    Pmm,
    /// The factory's stage-A die.
    StageA,
    /// The factory's die.
    Final,
}

impl Part {
    /// Its name in the golden and in [`Variant::args`].
    pub fn key(self) -> &'static str {
        match self {
            Part::Mcu => "mcu",
            Part::Ppm => "ppm",
            Part::Ucp => "ucp",
            Part::Pmm => "pmm",
            Part::StageA => "stagea",
            Part::Final => "final",
        }
    }
}

/// A laying: the flags, with inputs named by part.
#[derive(Clone, Copy, Debug)]
pub struct Variant {
    /// Its name.
    pub name: &'static str,
    /// `--firmware` or `--flash`.
    pub flag: ImageFlag,
    /// The image.
    pub image: Part,
    /// `--ppm <part>`.
    pub ppm: Option<Part>,
    /// `--pmm pmm`.
    pub pmm: bool,
    /// What it stands for.
    pub what: &'static str,
}

const fn v(
    name: &'static str,
    flag: ImageFlag,
    image: Part,
    ppm: Option<Part>,
    pmm: bool,
    what: &'static str,
) -> Variant {
    Variant {
        name,
        flag,
        image,
        ppm,
        pmm,
        what,
    }
}

/// The layings the golden holds on every build. On all six the language pack is longer than the content package, so
/// only `final+ucp` shows the window's erase on real inputs (a shorter window over a longer one); the synthetic cases
/// in `tests/lay.rs` show it too.
pub const VARIANTS: [Variant; 10] = [
    v("mcu", ImageFlag::Firmware, Part::Mcu, None, false, "the bare image"),
    v("mcu+pmm", ImageFlag::Firmware, Part::Mcu, None, true, "no PPM"),
    v(
        "mcu+ppm",
        ImageFlag::Firmware,
        Part::Mcu,
        Some(Part::Ppm),
        false,
        "no PMM",
    ),
    v(
        "mcu+ppm+pmm",
        ImageFlag::Firmware,
        Part::Mcu,
        Some(Part::Ppm),
        true,
        "the full laying",
    ),
    v(
        "mcu+ucp+pmm",
        ImageFlag::Firmware,
        Part::Mcu,
        Some(Part::Ucp),
        true,
        "the factory's stage A laying",
    ),
    v(
        "stagea+ppm",
        ImageFlag::Flash,
        Part::StageA,
        Some(Part::Ppm),
        false,
        "the factory's --steps 0 PPM lay",
    ),
    v(
        "final",
        ImageFlag::Flash,
        Part::Final,
        None,
        false,
        "a whole die, round trip",
    ),
    v(
        "final-as-firmware",
        ImageFlag::Firmware,
        Part::Final,
        None,
        false,
        "a whole die through --firmware",
    ),
    v(
        "final+ppm+pmm",
        ImageFlag::Flash,
        Part::Final,
        Some(Part::Ppm),
        true,
        "a whole die, laid over",
    ),
    v(
        "final+ucp",
        ImageFlag::Flash,
        Part::Final,
        Some(Part::Ucp),
        false,
        "a shorter window over a longer one",
    ),
];

impl Variant {
    /// The parts it lays, in the command line's order.
    pub fn parts(&self) -> Vec<Part> {
        let mut p = vec![self.image];
        p.extend(self.ppm);
        if self.pmm {
            p.push(Part::Pmm);
        }
        p
    }

    /// Its flags with parts for paths (the golden's `args`).
    pub fn args(&self) -> String {
        let flag = match self.flag {
            ImageFlag::Firmware => "--firmware",
            ImageFlag::Flash => "--flash",
        };
        let mut a = format!("{flag} {}", self.image.key());
        if let Some(p) = self.ppm {
            a.push_str(&format!(" --ppm {}", p.key()));
        }
        if self.pmm {
            a.push_str(" --pmm pmm");
        }
        a
    }

    /// Its command line over `files`' paths (no `--steps`, no `--nor-out`).
    pub fn command(&self, files: &Files) -> Vec<OsString> {
        let flag = match self.flag {
            ImageFlag::Firmware => "--firmware",
            ImageFlag::Flash => "--flash",
        };
        let mut a = vec![OsString::from(flag), files.name(self.image).into()];
        if let Some(p) = self.ppm {
            a.push("--ppm".into());
            a.push(files.name(p).into());
        }
        if self.pmm {
            a.push("--pmm".into());
            a.push(files.name(Part::Pmm).into());
        }
        a
    }

    /// The same laying for [`ngfxe_fw_write::lay::lay`], each input named by its path as the command line gives it.
    pub fn spec<'a>(&self, files: &'a Files) -> Spec<'a> {
        let input = |p: Part| Input {
            name: files.name(p),
            content: Content::Bytes(files.bytes(p)),
        };
        Spec {
            flag: self.flag,
            image: input(self.image),
            pmm: self.pmm.then(|| input(Part::Pmm)),
            pmm_base: PMM_BASE,
            ppm: self.ppm.map(input),
            content: None,
            layout: None,
        }
    }
}

/// Where a build's inputs are: a path per part, or why it is absent.
#[derive(Clone, Debug)]
pub struct Inputs {
    /// The build.
    pub build: String,
    /// Per part.
    pub parts: BTreeMap<Part, Result<PathBuf, String>>,
    /// The factory's own output of the `--steps 0` PPM lay (`r3/work/laid.nor`), when present.
    pub factory_laid: Option<PathBuf>,
}

impl Inputs {
    /// The paths of `parts`, or the first reason one is absent.
    pub fn paths(&self, parts: &[Part]) -> Result<BTreeMap<Part, PathBuf>, String> {
        parts
            .iter()
            .map(|p| match self.parts.get(p) {
                Some(Ok(path)) => Ok((*p, path.clone())),
                Some(Err(why)) => Err(why.clone()),
                None => Err(format!("no {} input", p.key())),
            })
            .collect()
    }
}

/// A file, or why not.
fn file(p: PathBuf, what: &str) -> Result<PathBuf, String> {
    if p.is_file() {
        Ok(p)
    } else {
        Err(format!("no {what} at {}", p.display()))
    }
}

/// Where `build`'s inputs are (the module's table).
///
/// # Errors
/// A broken root (set but missing): a failure, never a skip.
pub fn inputs(build: &Build) -> Result<Inputs, String> {
    let corpus = Corpus::open(Root::Corpus).map_err(|e| e.to_string())?;
    let factory = match dies_root() {
        Ok(d) => Some(d.join(&build.name)),
        Err(CacheError::Usage(e)) => return Err(e),
        Err(CacheError::Unavailable(_)) => None,
    };
    let work = factory.as_ref().map(|d| d.join(FACTORY_REV).join("work"));
    let absent_factory = || "ngfxe's dies (NGFXE_CACHE's dies/, `ngfxe factory build`)".to_owned();
    // a window or the PMM: the factory's work directory
    let win = |name: &str| match &work {
        Some(w) => file(w.join(name), name),
        None => Err(format!("no {name}: {}", absent_factory())),
    };
    // the decrypted MCU image: the corpus's of the golden's digest where the library's index locates one, else the
    // factory's
    let in_corpus = match &build.mcu {
        Some(prefix) => ngfxe_testkit::corpus::library_located(Root::Corpus, prefix)?,
        None => None,
    };
    let mcu = match (in_corpus, &corpus) {
        (Some(rel), Some(c)) => file(c.path(&rel), &rel),
        (Some(rel), None) => Err(format!("NGFXE_CORPUS (for {rel})")),
        (None, _) => match &work {
            Some(w) => file(w.join("mcu.bin"), "mcu.bin"),
            None => Err(format!("no decrypted MCU image: {}", absent_factory())),
        },
    };
    let from_factory = |rel: &Path, what: &str| match &factory {
        Some(f) => file(f.join(FACTORY_REV).join(rel), what),
        None => Err(absent_factory()),
    };
    let mut parts = BTreeMap::new();
    parts.insert(Part::Mcu, mcu);
    parts.insert(Part::Ppm, win("ppm.win"));
    parts.insert(Part::Ucp, win("ucp.win"));
    parts.insert(Part::Pmm, win("pmm.flat"));
    parts.insert(Part::StageA, from_factory(Path::new("work/stageA.nor"), "stageA.nor"));
    parts.insert(Part::Final, from_factory(Path::new("final.nor"), "final.nor"));
    let factory_laid = work.map(|w| w.join("laid.nor")).filter(|p| p.is_file());
    Ok(Inputs {
        build: build.name.clone(),
        parts,
        factory_laid,
    })
}

/// A variant's files, read: each part's path (as the command line names it) and bytes.
pub struct Files {
    names: BTreeMap<Part, String>,
    bytes: BTreeMap<Part, Vec<u8>>,
}

impl Files {
    /// Reads `paths`.
    ///
    /// # Errors
    /// A path that is not UTF-8, or a read that failed.
    pub fn read(paths: &BTreeMap<Part, PathBuf>) -> Result<Files, String> {
        let mut names = BTreeMap::new();
        let mut bytes = BTreeMap::new();
        for (p, path) in paths {
            let name = path
                .to_str()
                .ok_or_else(|| format!("{} is not UTF-8", path.display()))?
                .to_owned();
            let b = std::fs::read(path).map_err(|e| format!("cannot read {name}: {e}"))?;
            names.insert(*p, name);
            bytes.insert(*p, b);
        }
        Ok(Files { names, bytes })
    }

    /// A part's name.
    pub fn name(&self, p: Part) -> &str {
        self.names.get(&p).map_or("", String::as_str)
    }

    /// A part's bytes.
    pub fn bytes(&self, p: Part) -> &[u8] {
        self.bytes.get(&p).map_or(&[], Vec::as_slice)
    }

    /// The golden's `inputs` column for `parts`: `key:<16 hex>` each, comma-separated.
    pub fn fingerprint(&self, parts: &[Part]) -> String {
        parts
            .iter()
            .map(|p| format!("{}:{}", p.key(), sha16(self.bytes(*p))))
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// The row a laying makes (the golden's format, one line).
pub fn row_line(build: &str, v: &Variant, files: &Files, laid: &[u8]) -> String {
    format!(
        "{build}\t{}\t{}\t{}\t{}",
        v.name,
        v.args(),
        files.fingerprint(&v.parts()),
        sha256_hex(laid)
    )
}
