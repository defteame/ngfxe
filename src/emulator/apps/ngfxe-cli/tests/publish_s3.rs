// SPDX-License-Identifier: MPL-2.0

//! `ngfxe factory publish --s3` and `ngfxe factory presign`, the program run as its own process with the environment
//! each case needs (the store's key comes from it, never from a flag). Without a store, the refusals: no key, a flag
//! without its partner, a build named with `--from`, a link's name or lifetime out of bounds. Against a local S3
//! stand-in (`NGFXE_S3_TRIAL`, `NGFXE_S3_TRIAL_KEY`, `NGFXE_S3_TRIAL_SECRET`; `cargo xtask images s3-trial --port
//! FIRST` starts one and runs this; else a loud skip): a synthetic cached image published (a dry run writing nothing,
//! the member and stamp under `files/` by their SHA-256, the index entry, the same again); a squatted key failing the
//! publish by name; a build server's way (links minted where the key is, the folder sent through them without it, the
//! staged folder read back where the key is and refused, not being its build's recorded image); and, where this
//! computer's cache holds a recorded image of this ngfxe, the whole way to the store, an image's other media with it:
//! one image without a translator's profile, and one with it, which is then read back from there.

use std::path::{Path, PathBuf};
use std::process::Command;

use ngfxe_cli::exit;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::{BuildRecipe, FACTORY_REV, MACHINE_BEHAVIOUR};
use ngfxe_images::manifest::{Profile, image_id};
use ngfxe_images_publish::objects::{index_key, member_key, profile_index_key, profile_key, stand_in};
use ngfxe_images_publish::s3::{Bucket, Credentials, Put};
use ngfxe_testkit::trial::say;

mod support;
use ngfxe_testkit::scratch::TempDir;
use support::{BUILD, cache_with, s, synthetic_die};

/// The store's key's variables (`ngfxe-cli`'s `store`).
const KEY_VARS: [&str; 4] = [
    "NGFXE_S3_ACCESS_KEY_ID",
    "NGFXE_S3_SECRET_ACCESS_KEY",
    "NGFXE_S3_SECRET_ACCESS_KEY_FILE",
    "NGFXE_S3_REGION",
];

/// `ngfxe ARGS…` as its own process, the store's key given (or none): exit code, stdout, stderr.
fn ngfxe(args: &[&str], key: Option<&Credentials>) -> (u8, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ngfxe"));
    c.args(args);
    for v in KEY_VARS {
        c.env_remove(v);
    }
    if let Some(k) = key {
        c.env("NGFXE_S3_ACCESS_KEY_ID", &k.key_id)
            .env("NGFXE_S3_SECRET_ACCESS_KEY", &k.secret)
            .env("NGFXE_S3_REGION", "us-east-1");
    }
    let out = c.output().expect("the program runs");
    (
        out.status.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(255),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The roots that hold no inputs, and the dies' tree: `--no-build` from `dies` alone.
fn roots(d: &Path, dies: &Path) -> Vec<String> {
    let empty = d.join("no-inputs");
    std::fs::create_dir_all(&empty).expect("an empty root");
    [
        "--no-build",
        "--firmwares",
        &s(&empty),
        "--corpus",
        &s(&empty),
        "--dies",
        &s(dies),
    ]
    .iter()
    .map(|a| (*a).to_owned())
    .collect()
}

fn args<'a>(v: &'a [String], more: &[&'a str]) -> Vec<&'a str> {
    let mut a: Vec<&str> = more.to_vec();
    a.extend(v.iter().map(String::as_str));
    a
}

#[test]
fn what_publish_to_a_store_refuses() {
    let scratch = TempDir::new("publish-s3-refusals").expect("a scratch directory");
    let d = scratch.path();
    let dies = cache_with(d, &synthetic_die("t0.06"));
    let r = roots(d, &dies);
    let fake = Credentials {
        key_id: "AKIDEXAMPLE".into(),
        secret: "not-a-real-secret".into(),
    };
    let store = [
        "factory",
        "publish",
        "--s3",
        "http://127.0.0.1:9/f",
        "--index",
        "http://127.0.0.1:9/i/x",
    ];
    // no key: the variables named
    let (code, _, e) = ngfxe(&args(&r, &[&store[..], &[BUILD]].concat()), None);
    assert_eq!(code, exit::USAGE, "{e}");
    assert!(
        e.contains("NGFXE_S3_ACCESS_KEY_ID") && e.contains("NGFXE_S3_SECRET_ACCESS_KEY"),
        "{e}"
    );
    // not a store's URL
    let (code, _, e) = ngfxe(
        &args(
            &r,
            &[
                "factory",
                "publish",
                "--s3",
                "ftp://x/f",
                "--index",
                "http://127.0.0.1:9/i",
                BUILD,
            ],
        ),
        Some(&fake),
    );
    assert_eq!(code, exit::USAGE, "{e}");
    // neither --out nor --s3; a flag without its partner; --from with a build; --upload without --out (nothing
    // published: the roots hold nothing, and the store answers nowhere)
    for bad in [
        &["factory", "publish", BUILD][..],
        &["factory", "publish", "--index", "http://127.0.0.1:9/i", BUILD],
        &["factory", "publish", "--s3", "http://127.0.0.1:9/f", BUILD],
        &[
            "factory",
            "publish",
            "--s3",
            "http://127.0.0.1:9/f",
            "--index",
            "http://127.0.0.1:9/i",
            "--from",
            "x",
            BUILD,
        ],
        &[
            "factory",
            "publish",
            "--s3",
            "http://127.0.0.1:9/f",
            "--index",
            "http://127.0.0.1:9/i",
            "--upload",
            "x",
        ],
        // --dry-run without --s3 (the image service's --to is retired)
        &["factory", "publish", "--out", "x", "--dry-run", BUILD],
    ] {
        let (code, o, e) = ngfxe(&args(&r, bad), Some(&fake));
        assert_eq!(code, exit::USAGE, "{bad:?}: {o}{e}");
    }
    // presign: no key; a lifetime past a week; a name that is not a plain file name; never to stdout
    let links = d.join("links.json");
    let p = [
        "factory",
        "presign",
        "--s3",
        "http://127.0.0.1:9/ci/staging/r",
        "--out",
        &s(&links),
        BUILD,
    ];
    let (code, _, e) = ngfxe(&p, None);
    assert_eq!(code, exit::USAGE, "{e}");
    let (code, _, e) = ngfxe(&[&p[..], &["--expires", "604801"]].concat(), Some(&fake));
    assert_eq!(code, exit::USAGE, "{e}");
    let (code, _, e) = ngfxe(&[&p[..], &["--name", "../escape"]].concat(), Some(&fake));
    assert_eq!(code, exit::USAGE, "{e}");
    let (code, o, e) = ngfxe(&p, Some(&fake));
    assert_eq!(code, exit::OK, "{o}{e}");
    assert!(
        !o.contains("X-Amz-Signature") && !e.contains("X-Amz-Signature"),
        "no link printed: {o}{e}"
    );
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&links).unwrap()).unwrap();
    assert_eq!(doc["schema"], "ngfxe.links/1");
    let id = image_id(BUILD, FACTORY_REV, MACHINE_BEHAVIOUR);
    let names: Vec<&String> = doc["links"].as_object().unwrap().keys().collect();
    assert_eq!(
        names,
        [
            &String::from("manifest.json"),
            &format!("{id}.nor.gz"),
            &format!("{id}.stamp.json")
        ],
        "the build's member and stamp, and the manifest"
    );
    assert!(
        !std::fs::read_to_string(&links).unwrap().contains(&fake.secret),
        "the secret in no link"
    );
    // links that are not links: the folder made, nothing sent, a failure
    std::fs::write(d.join("not-links.json"), "{}").unwrap();
    let up = [
        "factory",
        "publish",
        "--out",
        &s(&d.join("out")),
        "--upload",
        &s(&d.join("not-links.json")),
        BUILD,
    ];
    let (code, o, e) = ngfxe(&args(&r, &up), None);
    assert_eq!(code, exit::FAILURE, "{o}{e}");
    assert!(e.contains("ngfxe.links/1"), "{e}");
}

/// The stand-in, its key, and a bucket there of this run's (made like the hosted ones), or a loud skip.
fn store() -> Option<(String, Credentials)> {
    let Some(url) = std::env::var("NGFXE_S3_TRIAL").ok().filter(|v| !v.is_empty()) else {
        say(
            "SKIP publish_s3: no S3 stand-in (NGFXE_S3_TRIAL, NGFXE_S3_TRIAL_KEY, NGFXE_S3_TRIAL_SECRET; `cargo xtask \
             images s3-trial --port FIRST` starts versitygw and runs this)",
        );
        return None;
    };
    let creds = Credentials {
        key_id: std::env::var("NGFXE_S3_TRIAL_KEY").unwrap_or_default(),
        secret: std::env::var("NGFXE_S3_TRIAL_SECRET").unwrap_or_default(),
    };
    Some((url.trim_end_matches('/').to_owned(), creds))
}

fn bucket(at: &str, creds: &Credentials) -> Bucket {
    let clock = Box::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    });
    Bucket::new(at, "us-east-1", creds.clone(), clock).expect("a store's URL")
}

#[test]
fn a_die_of_the_cache_published_to_a_store() {
    let Some((url, creds)) = store() else { return };
    let run = std::process::id();
    let scratch = TempDir::new("publish-s3-once").expect("a scratch directory");
    let d = scratch.path();
    let die = synthetic_die("t0.07");
    let dies = cache_with(d, &die);
    let r = roots(d, &dies);
    let (files_url, index_url) = (format!("{url}/clifiles-{run}"), format!("{url}/clici-{run}/index"));
    let (files, index) = (bucket(&files_url, &creds), bucket(&index_url, &creds));
    stand_in(&files, &index).unwrap();
    let to = ["factory", "publish", "--s3", &files_url, "--index", &index_url];
    let member = member_key(&sha256_hex(&ngfxe_images::gzip::gzip(&die)));
    let id = image_id(BUILD, FACTORY_REV, MACHINE_BEHAVIOUR);

    // a dry run: says, writes nothing
    let (code, o, e) = ngfxe(&args(&r, &[&to[..], &["--dry-run", BUILD]].concat()), Some(&creds));
    assert_eq!(code, exit::OK, "{o}{e}");
    assert!(o.contains("WOULD PUT") && o.contains("a dry run"), "{o}");
    assert!(files.head(&member).unwrap().is_none());

    // published: the member under its SHA-256, the index entry naming it
    let (code, o, e) = ngfxe(&args(&r, &[&to[..], &[BUILD]].concat()), Some(&creds));
    assert_eq!(code, exit::OK, "{o}{e}");
    assert!(
        o.contains("PUBLISHED") && o.contains("wrote the member, the stamp, the index entry"),
        "{o}"
    );
    assert!(files.head(&member).unwrap().is_some(), "{member}");
    let entry: serde_json::Value = serde_json::from_slice(&index.get(&index_key(&id)).unwrap().unwrap()).unwrap();
    assert_eq!(entry["file"]["url"], member.as_str());
    assert_eq!(entry["image"]["sha256"], sha256_hex(&die).to_string().as_str());

    // again: the same; as JSON
    let (code, o, e) = ngfxe(&args(&r, &[&to[..], &["--json", BUILD]].concat()), Some(&creds));
    assert_eq!(code, exit::OK, "{o}{e}");
    let doc: serde_json::Value = serde_json::from_str(o.trim()).unwrap();
    assert_eq!(
        (doc["same"].as_u64(), doc["s3"].as_str()),
        (Some(1), Some(format!("{files_url}/").as_str()))
    );
    assert_eq!(doc["images"][0]["status"], "same");

    // a squatted key: another die's member key already holding other bytes -- the publish fails, naming it
    let other = synthetic_die("t0.08");
    let d2 = d.join("other");
    let r2 = roots(&d2, &cache_with(&d2, &other));
    let squatted = member_key(&sha256_hex(&ngfxe_images::gzip::gzip(&other)));
    let how = Put {
        content_type: "application/gzip",
        cache_control: None,
        if_absent: true,
    };
    files.put(&squatted, b"not the member", how).unwrap();
    let index2 = format!("{url}/clici-{run}/index2");
    let (code, o, e) = ngfxe(
        &args(
            &r2,
            &["factory", "publish", "--s3", &files_url, "--index", &index2, BUILD],
        ),
        Some(&creds),
    );
    assert_eq!(code, exit::FAILURE, "{o}{e}");
    assert!(o.contains(&squatted) && o.contains("squatted"), "{o}");
    assert!(
        bucket(&index2, &creds).head(&index_key(&id)).unwrap().is_none(),
        "no index entry"
    );
}

/// A build server's way through the CLI: links minted, the folder sent without a key, the staged folder published.
/// `what` is the build and how many files its image is. The code of the last step and its output.
fn through_links(
    url: &str,
    creds: &Credentials,
    r: &[String],
    out: &Path,
    run: &str,
    what: (&str, usize),
) -> (u8, String) {
    let (build, files) = what;
    let staging = format!("{url}/{run}/staging/run-1");
    bucket(&format!("{url}/{run}"), creds).create().unwrap();
    let links = out.with_extension("links.json");
    let (code, o, e) = ngfxe(
        &["factory", "presign", "--s3", &staging, "--out", &s(&links), build],
        Some(creds),
    );
    assert_eq!(code, exit::OK, "{o}{e}");
    // the build server: no key at all
    let (code, o, e) = ngfxe(
        &args(
            r,
            &["factory", "publish", "--out", &s(out), "--upload", &s(&links), build],
        ),
        None,
    );
    assert_eq!(code, exit::OK, "{o}{e}");
    assert!(
        o.contains(&format!("upload: {files} files")) && o.contains("manifest.json last"),
        "{o}"
    );
    // where the key is: the staged folder, every byte checked, the die held to its build's die of record
    let (files_url, index_url) = (format!("{url}/{run}-files"), format!("{url}/{run}/index"));
    stand_in(&bucket(&files_url, creds), &bucket(&index_url, creds)).unwrap();
    let (code, o, e) = ngfxe(
        &[
            "factory", "publish", "--s3", &files_url, "--index", &index_url, "--from", &staging,
        ],
        Some(creds),
    );
    (code, format!("{o}{e}"))
}

#[test]
fn a_build_server_publishes_through_links() {
    let Some((url, creds)) = store() else { return };
    let run = std::process::id();
    let scratch = TempDir::new("publish-s3-links").expect("a scratch directory");
    let d = scratch.path();
    let dies = cache_with(d, &synthetic_die("t0.09"));
    let r = roots(d, &dies);
    // a synthetic die is no build's die of record: staged and sent, then refused where the key is
    let (code, o) = through_links(&url, &creds, &r, &d.join("out"), &format!("synth-{run}"), (BUILD, 3));
    assert_eq!(code, exit::FAILURE, "{o}");
    assert!(o.contains("die of record") && o.contains("1 failed"), "{o}");
    // the folder on disk is held to the same
    let (code, o, e) = ngfxe(
        &[
            "factory",
            "publish",
            "--s3",
            &format!("{url}/synth-{run}-files"),
            "--index",
            &format!("{url}/synth-{run}/index"),
            "--from",
            &s(&d.join("out")),
        ],
        Some(&creds),
    );
    assert_eq!(code, exit::FAILURE, "{o}{e}");

    // the whole way through, where this machine's die cache holds a die of record of this ngfxe: an image alone, and one
    // that brings a translator's profile (a WD2 image, with the family's feature)
    let cache = std::env::var("NGFXE_CACHE").ok().filter(|v| !v.is_empty());
    let real = cache.map(|c| PathBuf::from(c).join("dies"));
    for brings in [false, true] {
        let Some((dies, rec)) = real.as_ref().and_then(|d| Some((d, of_record(d, brings)?))) else {
            let with = if brings { " with a translator's profile" } else { "" };
            say(&format!(
                "SKIP publish_s3: the whole way through{with}: NGFXE_CACHE's dies hold no die of record of this ngfxe's \
                 factory revision and machine behaviour{with}"
            ));
            continue;
        };
        let (build, at) = (&rec.build, format!("real{}-{run}", u8::from(brings)));
        // the die, its stamp and the manifest, each other medium, and the profile
        let media: Vec<&str> = ngfxe_desc::media::laid_on(rec.board).collect();
        let files = 3 + media.len() + usize::from(brings);
        let more = if brings { ", the translator's profile" } else { "" };
        let (code, o) = through_links(&url, &creds, &roots(d, dies), &d.join(&at), &at, (build, files));
        assert_eq!(code, exit::OK, "{o}");
        // a medium by its name, never by its file's address: a workflow prints this line
        let others: String = media.iter().map(|slot| format!("final.{slot}, ")).collect();
        let wrote = format!("(wrote the member, {others}the stamp, the index entry{more})");
        assert!(o.contains("PUBLISHED") && o.contains(&wrote), "{o}");
        if brings {
            let (factory, machine) = ngfxe_emu_factory::pair_of(&rec).expect("this ngfxe makes it");
            let entry = profile_index_key(&image_id(build, factory, machine));
            let entry = bucket(&format!("{url}/{at}/index"), &creds).get(&entry).unwrap();
            let p: Profile = serde_json::from_slice(&entry.expect("the profile's entry")).expect("json");
            let file = bucket(&format!("{url}/{at}-files"), &creds).get(&profile_key(&p.file.sha256));
            let got = ngfxe_images::verify::open_profile(&p, &file.unwrap().expect("its file")).expect("whole");
            let own = std::fs::read(dies.join(ngfxe_emu_factory::profile_path(build))).expect("the cache's");
            assert!(got == own, "{build}: the profile in the store is not the cache's");
        }
    }
}

/// The first registered build of whose die `dies` holds this ngfxe's die of record: of a procedure whose images bring a
/// translator's profile, and with one beside it (`brings`), or of another.
fn of_record(dies: &Path, brings: bool) -> Option<BuildRecipe> {
    let held = |rec: &BuildRecipe| {
        let stamp = std::fs::read(dies.join(ngfxe_emu_factory::stamp_path(&rec.build))).ok()?;
        let stamp = ngfxe_emu_factory::Stamp::from_json(&stamp)?;
        let ours = ngfxe_emu_factory::pair_of(rec) == Some((stamp.key.factory, stamp.key.machine));
        Some(ours && rec.die() == Some(stamp.die.image.sha256.as_str()))
    };
    let beside = |rec: &BuildRecipe| dies.join(ngfxe_emu_factory::profile_path(&rec.build)).exists();
    ngfxe_catalogue::CATALOGUE
        .builds()
        .filter_map(|(_, b)| ngfxe_emu_factory::find(b.id))
        .filter(|rec| ngfxe_emu_proto::factory::brings_profile(rec.procedure.0) == brings)
        .find(|rec| held(rec) == Some(true) && (!brings || beside(rec)))
}
