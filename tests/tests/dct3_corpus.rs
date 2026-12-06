// SPDX-License-Identifier: MPL-2.0

//! The DCT-3 firmware packages at `NGFXE_DCT3_FIRMWARES` (default `../_firmware/Nokia_DCT3_firmwares`; set but missing
//! is an error), walked through the facade:
//!
//! - every file is held to its size and MD5 in `_meta.sqlite` (read by `archive.ia-meta`'s carver, which never keeps
//!   the credential header);
//! - every node is probed, opened and read whole, each member held to its format's checksum (zip and Freeman CRC-32,
//!   InstallShield MD5); a read the key gate refuses (an NFP member without the key) is counted, not failed;
//! - every FIASCO file (assembled at `address − 0x200000`) and raw image is identified by `ngfxe-fw-mcu::dct3` and held
//!   to the package: the designator in the file's name, the package's MCU image, the market INI's product;
//! - NFP packages are listed without the key; with it, every member is decrypted and its CRC-32 checked.
//!
//! The goldens (`tests/golden/dct3-*.tsv`) hold hashes, sizes, offsets and counts; nothing extracted is written. One
//! file per family runs in the fast tier, the rest in the archive tier.
//!
//! `NGFXE_NFP_KEY_FILE`: a file holding the user's NFP key (secret: kept in memory, never printed, logged or written);
//! unset, the keyed trial is skipped. `NGFXE_TRIAL_RECORD` re-records the goldens. `NGFXE_DCT3_NOTES` (set, not `0`)
//! prints each file's first failures to stderr.

#![allow(
    // the walk table's report and `NGFXE_DCT3_NOTES` print (repo-policy.toml's `print` lift)
    clippy::print_stdout,
    clippy::print_stderr
)]

#[path = "dct3_corpus/goldens.rs"]
mod goldens;

use goldens::{goldens, hold, rows_of};
use keys::{user_key, with_ctx};
use meta::{listing, meta, metadata};
use rows::{file_row, image_rows, map_text, nfp_rows};
use trials::{file_trial, nfp_keyed, table};
use walk::{leaf, walk, within};
#[path = "dct3_corpus/keys.rs"]
mod keys;
#[path = "dct3_corpus/meta.rs"]
mod meta;
#[path = "dct3_corpus/rows.rs"]
mod rows;
#[path = "dct3_corpus/trials.rs"]
mod trials;
#[path = "dct3_corpus/walk.rs"]
mod walk;

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use ngfxe_bytes::{IoError, Memory, Source};
use ngfxe_digest::{Hex, md5};
use ngfxe_fmt_archive::ia_meta::{IaMeta, item};
use ngfxe_fmt_archive::nfp::{KeyVerdict, MemberKind, MemberState, NfpContainer};
use ngfxe_fmt_archive::zip::ZipContainer;
use ngfxe_fmt_dp::dct3::MarketIni;
use ngfxe_fmt_dp::ini::Ini;
use ngfxe_fmt_dp::nfp::{NfpHeader, index};
use ngfxe_fmt_installer::freeman::{Flavour, FreemanContainer, detect};
use ngfxe_fmt_installer::isc::IsCabinet;
use ngfxe_fmt_phoenix::fiasco::Fiasco;
use ngfxe_fw_codec::{CodecError, is_chunk};
use ngfxe_fw_core::ctx::{DefaultCtx, DiagSink, NoKeys, NoProgress};
use ngfxe_fw_core::{
    Check, CheckKind, CipherId, CodecId, Diagnostic, Error, KeyMaterial, KeyProvider, KeySubject, NodeId, OpCtx,
    Outcome, Privacy, PrivacyPolicy, Verdict,
};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_fw_kb::dct3::{FileRole, file_role, normalise};
use ngfxe_fw_mcu::dct3::{Found, Identity, identify};
use ngfxe_testkit::fw::{Listed, Reader};
use ngfxe_testkit::golden::{self, record_line};
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, require_inputs};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::sha16;

const GOLDEN: &str = include_str!("../golden/dct3-corpus.tsv");
const IMAGES: &str = include_str!("../golden/dct3-images.tsv");
const NFP: &str = include_str!("../golden/dct3-nfp.tsv");
/// The goldens' record files under `NGFXE_TRIAL_RECORD`.
const RECORD: &str = "dct3-corpus.tsv";
const RECORD_IMAGES: &str = "dct3-images.tsv";
const RECORD_NFP: &str = "dct3-nfp.tsv";

/// The collection's own metadata: the upload database and the item record.
const META_DB: &str = "Nokia_DCT3_firmwares_meta.sqlite";
const META_XML: &str = "Nokia_DCT3_firmwares_meta.xml";

/// The fast tier's sample: one file per family (every other file is the archive tier).
const SAMPLE: &[&str] = &[
    // NE zip self-extractors: a pre-DCT-3 stub build; market INI, MCU and language packs as FIASCO files; one cut
    // short before its central directory (an NE only)
    "nme2_5.14.exe",
    "nsm3_531.exe",
    "nsk1_571.exe",
    // Freeman installers: the NE build, the PE build, a download cut short
    "nhm9_525.exe",
    "NHM5_503.exe",
    "nse5_mcu_4.94.exe",
    // a WinZip PE (the zip in its `_winzip_` section) holding an InstallShield 5 set across two disks
    "5210_softwares_nsek13i-Dec26-074221.exe",
    // Wise installers: the DCT-3 GSM MCU package; one whose streams carry the zero byte before their CRC-32
    "3310_6.33.EXE",
    "npb1bb_330.exe",
    // plain zips: FIASCO files; raw images (`.fls`); three members whose CRC-32 fails
    "5190e671.zip",
    "nse2_553.zip",
    "nsm3_528.zip",
    // an enciphered TDMA image (`crypted V`)
    "Nhc1xn01.90c",
    // an InstallShield Data Package; a CDMA NFP package in an InstallShield set
    "HF-20_dp_v3.0_v3.360.exe",
    "67442642_YMT_JP190V0700_2255_01[1].NFP.exe",
    // an OLE compound file recognised by nothing; the collection's own metadata
    "2280YemenF175v0500r001.xls",
    META_DB,
    META_XML,
];

/// The largest node read whole (the largest measured: an InstallShield volume of ~50 MB).
const READ_MAX: u64 = 512 << 20;
/// The most nodes walked per file.
const NODES_MAX: usize = 200_000;

// ---------------------------------------------------------------------------------------------------------------
// The user's NFP key (secret)

/// The ZipCrypto password of the NFP packages, read from the file `NGFXE_NFP_KEY_FILE` names (one line; a trailing
/// line end dropped). Held in memory only, zeroed on drop, never printed.
struct UserKey(KeyMaterial);

const KEY_VAR: &str = "NGFXE_NFP_KEY_FILE";

/// Counts the diagnostics a walk emits, by code.
#[derive(Default)]
struct DiagCount(std::sync::Mutex<BTreeMap<String, usize>>);

// ---------------------------------------------------------------------------------------------------------------
// The collection's metadata

/// Each data file's `(size, md5)` from the upload database.
struct Meta(BTreeMap<String, (u64, [u8; 16])>);

// ---------------------------------------------------------------------------------------------------------------
// The walk

/// One DCT-3 image found in a package.
#[derive(Clone, Debug)]
struct Image {
    /// The node's path.
    path: String,
    /// `fiasco` or `raw`.
    source: &'static str,
    /// The role the file's name spells (`mcu`, `ppm:A`, `-`).
    name_role: String,
    /// FIASCO blocks and streams (0 for a raw image).
    blocks: usize,
    streams: usize,
    /// The flash offsets covered.
    extent: (u64, u64),
    /// SHA-256 of the assembled image (the `@flash` view; the raw bytes), first 16 hex digits.
    sha: String,
    /// What the image says it is.
    id: Option<Identity>,
}

/// One NFP package found.
#[derive(Clone, Debug)]
struct NfpRow {
    path: String,
    members: usize,
    encrypted: usize,
    kinds: BTreeMap<&'static str, usize>,
    names: String,
}

#[derive(Default)]
struct Walk {
    /// The root's format.
    root: Option<String>,
    nodes: usize,
    read: usize,
    key_required: usize,
    formats: BTreeMap<String, usize>,
    outcomes: BTreeMap<&'static str, usize>,
    /// check kind -> (pass, fail)
    checks: BTreeMap<String, (usize, usize)>,
    /// reason -> count
    failures: BTreeMap<String, usize>,
    /// diagnostic code -> count
    diags: BTreeMap<String, usize>,
    /// The first failures in detail, for the trial's message.
    notes: Vec<String>,
    images: Vec<Image>,
    markets: Vec<(String, MarketIni)>,
    nfp: Vec<NfpRow>,
}

// ---------------------------------------------------------------------------------------------------------------
// The goldens

struct Goldens {
    files: BTreeMap<String, Vec<String>>,
    images: BTreeMap<String, Vec<String>>,
    nfp: BTreeMap<String, Vec<String>>,
}

fn main() {
    let g = Arc::new(goldens());
    let mut trials = Vec::new();

    trials.push(trial::root_trial(
        "dct3 corpus: the collection's metadata (sizes, MD5s, the item record)",
        Root::Dct3Firmwares,
        &[META_DB, META_XML],
        metadata,
    ));
    trials.push(Trial::test("dct3 corpus: the walk table of the golden", || {
        let mut k = Checks::new("the walk table");
        table(&mut k)?;
        k.finish()
    }));

    // every file: the sample in the fast tier, the rest in the archive tier
    match Corpus::open(Root::Dct3Firmwares) {
        Err(e) => {
            let msg = e.to_string();
            trials.push(Trial::test("dct3 corpus: the root", move || Err(Failed::from(msg))));
        }
        Ok(None) => {
            for f in SAMPLE {
                trials.push(trial::absent(
                    &format!("dct3 corpus: {f}"),
                    Root::Dct3Firmwares.canonical(),
                ));
            }
        }
        Ok(Some(c)) => {
            let files = listing(&c).unwrap_or_default();
            let heavy = !require_inputs();
            for f in files {
                let sample = SAMPLE.contains(&f.as_str());
                let ignored = !sample && heavy;
                let label = if ignored {
                    format!("dct3 corpus: {f} [archive tier: NGFXE_REQUIRE_CORPUS or --include-ignored]")
                } else {
                    format!("dct3 corpus: {f}")
                };
                let (g, c2, name) = (Arc::clone(&g), c.clone(), f.clone());
                trials.push(
                    Trial::test(label, move || {
                        let mut k = Checks::new(&name);
                        file_trial(&mut k, &c2, &name, &g)?;
                        k.finish()
                    })
                    .with_kind(Root::Dct3Firmwares.canonical())
                    .with_ignored_flag(ignored),
                );
            }
        }
    }

    let nfp_files: Vec<String> = g.nfp.keys().cloned().collect();
    match user_key() {
        Err(e) => trials.push(Trial::test(
            "dct3 corpus: NFP packages with the user's key",
            move || Err(Failed::from(e)),
        )),
        // the key is the user's secret, not a corpus input: skipped without it in every tier, failed when forced
        Ok(None) => trials.push(
            Trial::test(
                format!("dct3 corpus: NFP packages decrypted and verified with the user's key [absent: {KEY_VAR}]"),
                || Err(Failed::from("no user key, but the trial was forced to run")),
            )
            .with_ignored_flag(true),
        ),
        Ok(Some(key)) => {
            for f in nfp_files {
                let key = Arc::clone(&key);
                let name = format!("dct3 corpus: {f}: NFP decrypted and verified with the user's key");
                let rel = f.clone();
                trials.push(trial::root_trial(
                    &name,
                    Root::Dct3Firmwares,
                    &[f.as_str()],
                    move |c, k| nfp_keyed(k, c, &rel, &key),
                ));
            }
        }
    }
    trial::run(trials);
}
