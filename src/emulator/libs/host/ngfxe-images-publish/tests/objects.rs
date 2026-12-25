// SPDX-License-Identifier: MPL-2.0

//! Dies published to a real S3 store: a local versitygw (xtask's `images::STAND_IN`, pinned by digest) at
//! `NGFXE_S3_TRIAL` (`http://127.0.0.1:PORT`), its root key in `NGFXE_S3_TRIAL_KEY` and `NGFXE_S3_TRIAL_SECRET`.
//! `cargo xtask images s3-trial --port FIRST` starts one and runs this; without one, each test skips loudly.
//!
//! Each test publishes synthetic dies (a pattern, no firmware) to a stand-in made like the hosted buckets.

#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::io::{Read, Write};
use std::sync::atomic::AtomicBool;

use ngfxe_digest::sha256_hex;
use ngfxe_images::listing::Reads;
use ngfxe_images::manifest::{Image, Manifest, Producer};
use ngfxe_images::net::Client;
use ngfxe_images::source::Source;
use ngfxe_images::store::{DieCache, Fetched, fetch, fetch_listing};
use ngfxe_images::verify::STAMP_SCHEMA;
use ngfxe_images_publish::objects::{
    Fate, Folder, IMMUTABLE, Links, index_key, indexed, load, member_key, profile_index_key, profile_key, publish,
    publish_profile, staged, stamp_key, stand_in, upload,
};
use ngfxe_images_publish::publish::{Facts, Publisher, add_profile, entry};
use ngfxe_images_publish::s3::{Bucket, Clock, Credentials, Put, Wrote, get_presigned, put_presigned};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;

/// A page's origin, reading the files' bucket from another.
const PAGE: &str = "http://127.0.0.1:8440";

/// The stand-in and its key, or a loud skip.
fn store() -> Option<(String, Credentials)> {
    let Some(url) = std::env::var("NGFXE_S3_TRIAL").ok().filter(|v| !v.is_empty()) else {
        say(
            "SKIP objects: no S3 stand-in (NGFXE_S3_TRIAL, NGFXE_S3_TRIAL_KEY, NGFXE_S3_TRIAL_SECRET; `cargo xtask \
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

fn clock() -> Clock {
    Box::new(now)
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn bucket(at: &str, creds: &Credentials) -> Bucket {
    Bucket::new(at, "us-east-1", creds.clone(), clock()).expect("a store's URL")
}

/// A synthetic die's facts.
fn facts(build: &str) -> Facts {
    Facts {
        build: build.to_owned(),
        product: String::from("RH-0"),
        model: String::from("A test phone"),
        firmware: String::from("V 0.01"),
        firmware_date: String::from("01-01-26"),
        board: String::from("test-board"),
        board_title: String::from("A test board"),
        hwid: None,
        factory: 3,
        machine_behaviour: 14,
        made: String::from("2026-10-25T00:00:00Z"),
    }
}

/// A synthetic die (a pattern, no firmware) and its factory stamp.
fn die_and_stamp(build: &str, seed: u8) -> (Vec<u8>, Vec<u8>) {
    let die: Vec<u8> = (0..300_000u32).map(|k| (k.wrapping_mul(31) as u8) ^ seed).collect();
    let stamp = serde_json::json!({
        "schema": STAMP_SCHEMA,
        "build": build,
        "key": {"factory": 3, "machine": 14},
        "die": {"image": {"size": die.len(), "sha256": sha256_hex(&die).to_string()}},
        "made": "2026-10-25T00:00:00Z",
    })
    .to_string()
    .into_bytes();
    (die, stamp)
}

/// Its entry and member, made and checked as `factory publish` makes them.
fn synthetic(build: &str, seed: u8) -> (Image, Vec<u8>, Vec<u8>) {
    let (die, stamp) = die_and_stamp(build, seed);
    let (img, gz) = entry(&facts(build), &die, Some(&stamp)).expect("the entry checks");
    (img, gz, stamp)
}

/// One request on its own connection: the answer's status line and headers, lower-cased.
fn raw(url: &str, req: &str) -> String {
    let host = url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap();
    let mut s = std::net::TcpStream::connect(host).unwrap();
    s.write_all(req.replace("{host}", host).as_bytes()).unwrap();
    let mut got = Vec::new();
    let _ = s.read_to_end(&mut got);
    let text = String::from_utf8_lossy(&got).into_owned();
    text.split("\r\n\r\n").next().unwrap_or_default().to_ascii_lowercase()
}

fn header<'a>(h: &'a [(String, String)], name: &str) -> Option<&'a str> {
    h.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

#[test]
fn a_die_goes_to_the_store_content_addressed_and_a_squatted_key_fails() {
    let Some((url, creds)) = store() else { return };
    let run = std::process::id();
    let files = bucket(&format!("{url}/files-{run}"), &creds);
    let index = bucket(&format!("{url}/ci-{run}/index"), &creds);
    stand_in(&files, &index).expect("the stand-in made like the hosted buckets");
    let (img, gz, stamp) = synthetic("tst0-0001", 1);

    // a dry run writes nothing
    let dry = publish(&files, &index, &img, &gz, Some(&stamp), true).unwrap();
    assert_eq!((dry.member.1, dry.index.1), (Fate::Wanted, Fate::Wanted));
    assert!(files.head(&member_key(&img.file.sha256)).unwrap().is_none());

    // published: the files content-addressed, the index entry naming them
    let p = publish(&files, &index, &img, &gz, Some(&stamp), false).unwrap();
    assert_eq!(p.member, (member_key(&img.file.sha256), Fate::Written));
    assert_eq!(p.stamp, Some((stamp_key(&sha256_hex(&stamp)), Fate::Written)));
    assert_eq!(p.index, (index_key(&img.id), Fate::Written));
    let head = files.head(&p.member.0).unwrap().expect("the member is there");
    assert_eq!(
        (head.size, head.sha256.as_deref()),
        (gz.len() as u64, Some(img.file.sha256.as_str()))
    );
    let entry: Image = serde_json::from_slice(&index.get(&p.index.0).unwrap().unwrap()).unwrap();
    assert_eq!(
        entry,
        indexed(&img),
        "the index entry is the image, its files named by their keys"
    );
    assert_eq!(entry.file.url, p.member.0);

    // published again: the same, nothing rewritten
    let again = publish(&files, &index, &img, &gz, Some(&stamp), false).unwrap();
    assert_eq!(
        (again.member.1, again.stamp.unwrap().1, again.index.1),
        (Fate::Same, Fate::Same, Fate::Same)
    );

    // a squatted key: other bytes at another die's member key are refused by name, with no index entry
    let (other, other_gz, other_stamp) = synthetic("tst0-0002", 2);
    let squat = Put {
        content_type: "application/gzip",
        cache_control: None,
        if_absent: true,
    };
    assert_eq!(
        files
            .put(&member_key(&other.file.sha256), b"not the member", squat)
            .unwrap(),
        Wrote::Written
    );
    let e = publish(&files, &index, &other, &other_gz, Some(&other_stamp), false).unwrap_err();
    assert!(
        e.contains(&member_key(&other.file.sha256)) && e.contains("squatted"),
        "{e}"
    );
    assert!(
        index.head(&index_key(&other.id)).unwrap().is_none(),
        "no index entry for a refused image"
    );

    // an image id is one die: another die under the same id is refused at the index
    let (twin, twin_gz, twin_stamp) = synthetic("tst0-0001", 3);
    assert_eq!(twin.id, img.id);
    let e = publish(&files, &index, &twin, &twin_gz, Some(&twin_stamp), false).unwrap_err();
    assert!(e.contains("another die"), "{e}");

    // a signature made with another secret is refused by the store
    let wrong = Credentials {
        key_id: creds.key_id.clone(),
        secret: String::from("not the secret"),
    };
    assert!(bucket(&format!("{url}/files-{run}"), &wrong).head(&p.member.0).is_err());
    // and the index is private
    assert!(
        get_presigned(&index.url_of(&p.index.0), &[]).is_err(),
        "the index is not public"
    );
}

/// A profile goes up after its image, once: its file by its hash, its entry beside the image's, which stays as it was.
/// Another one takes its entry's place; the first one's file stays, for those who read the older entry.
#[test]
fn a_profile_goes_beside_its_image_and_a_later_one_takes_its_place() {
    let Some((url, creds)) = store() else { return };
    let at = |p: &str| bucket(&format!("{url}/profiles-{p}"), &creds);
    let (files, index) = (at("files"), at("index"));
    stand_in(&files, &index).expect("a stand-in");
    let (mut img, gz, stamp) = synthetic("ab12-0100", 9);
    publish(&files, &index, &img, &gz, Some(&stamp), false).expect("published");
    let entry = index.get(&index_key(&img.id)).expect("the index").expect("its entry");
    let mut gone = Vec::new();
    for (list, dry_run, want) in [
        ([1u8; 400], true, Fate::Wanted),
        ([1; 400], false, Fate::Written),
        ([1; 400], false, Fate::Same),
        ([2; 400], false, Fate::Written),
    ] {
        let packed = add_profile(&mut img, &list).expect("a profile");
        let sha = img.profile.as_ref().expect("named").file.sha256.clone();
        let got = publish_profile(&files, &index, &img, &packed, dry_run).expect("published");
        assert_eq!(got, [(profile_key(&sha), want), (profile_index_key(&img.id), want)]);
        if !dry_run {
            assert_eq!(files.get(&profile_key(&sha)).expect("the files"), Some(packed));
            gone.push(sha);
        }
    }
    gone.dedup();
    assert_eq!(gone.len(), 2);
    assert!(files.head(&profile_key(&gone[0])).expect("the files").is_some());
    let named = index
        .get(&profile_index_key(&img.id))
        .expect("the index")
        .expect("its entry");
    assert!(String::from_utf8_lossy(&named).contains(&gone[1]));
    assert_eq!(index.get(&index_key(&img.id)).expect("the index"), Some(entry));
}

#[test]
fn the_files_read_back_cross_origin() {
    let Some((url, creds)) = store() else { return };
    let run = std::process::id();
    let files = bucket(&format!("{url}/pub-{run}"), &creds);
    let index = bucket(&format!("{url}/pubci-{run}/index"), &creds);
    stand_in(&files, &index).unwrap();
    let (img, gz, stamp) = synthetic("tst0-0003", 4);
    let p = publish(&files, &index, &img, &gz, Some(&stamp), false).unwrap();

    // a page of another origin: anonymously, any origin allowed, the member as served
    let origin = vec![(String::from("origin"), PAGE.to_owned())];
    let (got, h) = get_presigned(&files.url_of(&p.member.0), &origin).unwrap();
    assert_eq!(got, gz, "byte for byte");
    assert_eq!(header(&h, "access-control-allow-origin"), Some("*"));
    assert_eq!(header(&h, "content-type"), Some("application/gzip"));
    assert_eq!(header(&h, "content-encoding"), None, "never a Content-Encoding");
    assert_eq!(header(&h, "cache-control"), Some(IMMUTABLE));
    let (_, h) = get_presigned(&files.url_of(&p.stamp.clone().unwrap().0), &origin).unwrap();
    assert_eq!(header(&h, "access-control-allow-origin"), Some("*"));

    // a resumed download: a Range, 206, Content-Range exposed to the page
    let member = files.url_of(&p.member.0);
    let path = member
        .split_once("://")
        .and_then(|(_, r)| r.split_once('/'))
        .map(|(_, p)| p)
        .unwrap();
    let ranged = raw(
        &url,
        &format!(
            "GET /{path} HTTP/1.1\r\nHost: {{host}}\r\nOrigin: {PAGE}\r\nRange: bytes=100-\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(ranged.starts_with("http/1.1 206"), "{ranged}");
    assert!(
        ranged.contains(&format!("content-range: bytes 100-{}/{}", gz.len() - 1, gz.len())),
        "{ranged}"
    );
    assert!(ranged.contains("access-control-allow-origin: *"), "{ranged}");
    assert!(
        ranged.contains("access-control-expose-headers:") && ranged.contains("content-range"),
        "{ranged}"
    );
    // a browser that preflights the Range
    let pre = raw(
        &url,
        &format!(
            "OPTIONS /{path} HTTP/1.1\r\nHost: {{host}}\r\nOrigin: {PAGE}\r\nAccess-Control-Request-Method: GET\r\n\
             Access-Control-Request-Headers: range\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(
        pre.starts_with("http/1.1 200") || pre.starts_with("http/1.1 204"),
        "{pre}"
    );
    assert!(
        pre.contains("access-control-allow-origin: *") && pre.contains("range"),
        "{pre}"
    );
    // nothing lists the bucket, nothing outside the public names is read
    assert!(
        get_presigned(&format!("{url}/pub-{run}/"), &origin).is_err(),
        "the bucket is not listed"
    );
    put_presigned(&files.presigned("PUT", "private.json", 60), b"{}", "application/json").unwrap();
    assert!(
        get_presigned(&files.url_of("private.json"), &origin).is_err(),
        "only the public names are public"
    );

    // as a frontend reads it: an offer beside files/ naming the entry, fetched into a die cache
    let producer = Producer {
        name: "ngfxe".into(),
        version: "0".into(),
    };
    let mut m = Manifest::new("2026-10-25T00:00:00Z", producer);
    m.upsert(serde_json::from_slice(&index.get(&p.index.0).unwrap().unwrap()).unwrap());
    let json = m.to_json();
    let key = format!("offer-{}.json", sha256_hex(json.as_bytes()));
    let how = Put {
        content_type: "application/json",
        cache_control: Some(IMMUTABLE),
        if_absent: true,
    };
    files.put(&key, json.as_bytes(), how).unwrap();
    let source = Source::parse(&files.url_of(&key)).unwrap();
    let client = Client::new();
    let read = fetch_listing(&client, &source, Reads::ONE)
        .map(|g| g.listing.manifest)
        .unwrap();
    let cache_dir = TempDir::new("objects").expect("a scratch directory");
    let cache = DieCache::new(cache_dir.path().to_path_buf());
    let fetched = fetch(
        &client,
        &source,
        &cache,
        &read.images[0],
        false,
        &mut |_| {},
        &AtomicBool::new(false),
    );
    let die = std::fs::read(cache.die(&read.images[0])).unwrap_or_default();
    drop(cache_dir);
    assert!(matches!(fetched, Ok(Fetched::Installed { .. })), "{fetched:?}");
    assert_eq!(
        sha256_hex(&die).to_string(),
        img.image.sha256,
        "the die the factory made"
    );
}

#[test]
fn a_build_server_uploads_through_links_and_its_folder_is_checked() {
    let Some((url, creds)) = store() else { return };
    let run = std::process::id();
    let ci = bucket(&format!("{url}/stage-{run}"), &creds);
    ci.create().unwrap();
    let scratch = TempDir::new("staging").expect("a scratch directory");
    let dir = scratch.path();
    let producer = Producer {
        name: "ngfxe".into(),
        version: "0".into(),
    };
    let (mut publisher, _) = Publisher::open(dir, "2026-10-25T00:00:00Z", producer).unwrap();
    let mut names = vec![String::from("manifest.json")];
    for (build, seed) in [("tst0-0004", 5), ("tst0-0005", 6)] {
        let (die, stamp) = die_and_stamp(build, seed);
        let img = publisher.add(&facts(build), &die, Some(&stamp)).unwrap();
        names.push(img.file.url.clone());
        names.extend(img.stamp.map(|s| s.url));
    }
    let made = publisher.finish().unwrap();

    // where the key is: an hour's PUT links into a staging prefix
    let staging = bucket(&format!("{url}/stage-{run}/staging/run-1"), &creds);
    let links = Links::new(&staging, "PUT", &names, now(), 3600).unwrap();
    let links = Links::read(serde_json::to_string(&links).unwrap().as_bytes()).unwrap();
    assert!(
        links.links.values().all(|l| !l.contains(&creds.secret)),
        "no secret in a link"
    );
    // a missing link is refused before anything is sent
    let mut short = links.clone();
    short.links.remove(&names[1]);
    assert!(upload(dir, &short).unwrap_err().contains("no link for"));
    // the build server, without the key, uploads the folder, the manifest last
    let sent = upload(dir, &links).unwrap();
    assert_eq!(sent.last().map(|(n, _)| n.as_str()), Some("manifest.json"));
    assert_eq!(sent.len(), names.len());

    // with the key: the staged folder read back and every byte checked
    let from = Folder::Store(Box::new(staging));
    let m = staged(&from).unwrap();
    assert_eq!(m, made);
    for img in &m.images {
        let (die, stamp) = load(&from, img).unwrap();
        assert_eq!(sha256_hex(&die).to_string(), img.image.sha256);
        assert!(stamp.is_some());
    }
    // a member changed in staging is refused
    let first = &m.images[0];
    put_presigned(&links.links[&first.file.url], b"not the member", "application/gzip").unwrap();
    let e = load(&from, first).unwrap_err();
    assert!(e.contains(&first.id), "{e}");
    // a local folder reads the same
    let local = Folder::Dir(dir.to_path_buf());
    assert!(load(&local, &m.images[1]).is_ok());
}
