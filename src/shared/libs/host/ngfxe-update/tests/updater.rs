// SPDX-License-Identifier: MPL-2.0

//! The update end to end against a fake GitHub on the loopback (a small server: the newest release's answer, a
//! release's by its tag, the files), over a program's folder in a scratch directory with a fake old and new program:
//! the check, the release's signed update manifest, the notice's states, the download and its check, the staging, the
//! swap at a restart and at a start, the person's data, and every failure leaving the folder as it was. The fake's
//! manifests are signed with a key of the test's, which the updater is given in place of the keys built in.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_testkit::scratch::TempDir;
use ngfxe_update::net::Api;
use ngfxe_update::{
    Answer, Ask, ByBrowser, Install, Manual, Phase, Program, Start, Status, Timing, Trust, Updater, Version,
    swap_staged,
};

const ZIP: &str = "ngfxe-windows-x64-portable.zip";
const EXE: &str = "ngfxe-desktop.exe";

/// The test's signing key (the fake's releases' manifests are signed with it).
fn key() -> ngfxe_signing::Seed {
    ngfxe_signing::Seed::from_bytes([7; 32])
}

/// The update manifest of `tag`'s release for its one file `zip`, signed with `seed`: the manifest and its signature.
fn manifest_of(tag: &str, zip: &[u8], seed: &ngfxe_signing::Seed) -> (Vec<u8>, Vec<u8>) {
    let m = ngfxe_update::manifest::Manifest::new(
        &Version::parse(tag.trim_start_matches('v')).unwrap(),
        vec![ngfxe_update::manifest::File {
            name: ZIP.to_owned(),
            size: zip.len() as u64,
            sha256: ngfxe_digest::sha256_hex(zip).to_string(),
        }],
    );
    let text = m.to_json().into_bytes();
    let sig = seed.sign(&text).to_json().into_bytes();
    (text, sig)
}

/// The fake's routes for `tag`'s update manifest of `zip`, signed with `seed`.
fn route_manifest(fake: &Fake, tag: &str, zip: &[u8], seed: &ngfxe_signing::Seed) {
    let (m, sig) = manifest_of(tag, zip, seed);
    fake.route(&format!("/files/{tag}/{}", ngfxe_update::manifest::NAME), 200, m);
    fake.route(&format!("/files/{tag}/{}.sig", ngfxe_update::manifest::NAME), 200, sig);
}

/// A request the fake GitHub saw: its path and headers (lower-cased names).
#[derive(Clone, Debug)]
struct Seen {
    path: String,
    headers: Vec<(String, String)>,
}

/// The fake GitHub: its routes' answers (path → status and body), what it saw, a pause between a file's chunks.
#[derive(Default)]
struct Fake {
    routes: Mutex<Vec<(String, u16, Vec<u8>)>>,
    seen: Mutex<Vec<Seen>>,
    slow: Mutex<Duration>,
}

impl Fake {
    fn route(&self, path: &str, status: u16, body: Vec<u8>) {
        let mut r = self.routes.lock().unwrap();
        r.retain(|(p, _, _)| p != path);
        r.push((path.to_owned(), status, body));
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

/// The fake GitHub started on an ephemeral loopback port: its origin.
fn serve(fake: &Arc<Fake>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let f = Arc::clone(fake);
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let f = Arc::clone(&f);
            std::thread::spawn(move || answer(&f, s));
        }
    });
    origin
}

fn answer(fake: &Fake, s: TcpStream) {
    let (mut reader, mut w) = (BufReader::new(&s), &s);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let path = line.split_whitespace().nth(1).unwrap_or_default().to_owned();
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).is_err() || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.trim().split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_owned()));
        }
    }
    fake.seen.lock().unwrap().push(Seen {
        path: path.clone(),
        headers,
    });
    let found = fake.routes.lock().unwrap().iter().find(|(p, _, _)| *p == path).cloned();
    let (status, body) = found.map_or((404, b"{\"message\":\"Not Found\"}".to_vec()), |(_, st, b)| (st, b));
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n",
        body.len()
    );
    let _ = w.write_all(head.as_bytes());
    let slow = *fake.slow.lock().unwrap();
    for chunk in body.chunks(16 * 1024) {
        if w.write_all(chunk).is_err() {
            return;
        }
        if !slow.is_zero() {
            std::thread::sleep(slow);
        }
    }
    let _ = w.flush();
    let mut rest = Vec::new();
    let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
    let _ = w.read_to_end(&mut rest);
}

/// A release's answer: its tag, its one file's digest, the file served by the fake.
fn release(origin: &str, tag: &str, digest: Option<&str>) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "tag_name": tag,
        "html_url": format!("{origin}/releases/tag/{tag}"),
        "draft": false,
        "prerelease": false,
        "assets": [{
            "name": ZIP,
            "state": "uploaded",
            "size": 0,
            "digest": digest.map(|d| format!("sha256:{d}")),
            "browser_download_url": format!("{origin}/files/{tag}/{ZIP}"),
        }, {
            "name": ngfxe_update::manifest::NAME,
            "state": "uploaded",
            "size": 1,
            "browser_download_url": format!("{origin}/files/{tag}/{}", ngfxe_update::manifest::NAME),
        }, {
            "name": format!("{}.sig", ngfxe_update::manifest::NAME),
            "state": "uploaded",
            "size": 1,
            "browser_download_url": format!("{origin}/files/{tag}/{}.sig", ngfxe_update::manifest::NAME),
        }],
    }))
    .unwrap()
}

/// The answer with the file's true size.
fn release_sized(origin: &str, tag: &str, zip: &[u8], digest: Option<&str>) -> Vec<u8> {
    let mut v: serde_json::Value = serde_json::from_slice(&release(origin, tag, digest)).unwrap();
    v["assets"][0]["size"] = serde_json::Value::from(zip.len());
    serde_json::to_vec(&v).unwrap()
}

/// A release's zip: the program and its files under one top folder, the marker, padding to make it large.
fn zip_of(exe: &[u8], readme: &[u8], pad: usize) -> Vec<u8> {
    let exe_name = format!("ngfxe/{EXE}");
    let pad: Vec<u8> = (0..pad).map(|i| (i % 251) as u8).collect();
    let members: [(&str, &[u8]); 4] = [
        (&exe_name, exe),
        ("ngfxe/README.txt", readme),
        ("ngfxe/portable.txt", b"data = beside\n"),
        ("ngfxe/sounds/pad.bin", &pad),
    ];
    let stored = ngfxe_zip::Options {
        method: ngfxe_zip::Method::Stored,
        utf8: true,
    };
    ngfxe_zip::write(&members, stored, ngfxe_zip::DosTime::EARLIEST).unwrap()
}

/// A portable copy at 0.1.2 in a scratch folder: the program, its readme, its marker (the person's choice), the
/// person's data.
fn copy(name: &str) -> (TempDir, Install) {
    let root = TempDir::new(&format!("update-e2e-{name}")).unwrap();
    let dir = root.path().join("ngfxe");
    std::fs::create_dir_all(dir.join("data").join("config")).unwrap();
    std::fs::write(dir.join(EXE), b"exe 0.1.2").unwrap();
    std::fs::write(dir.join("README.txt"), b"readme 0.1.2").unwrap();
    std::fs::write(dir.join("portable.txt"), b"data = beside\n# the person's own words\n").unwrap();
    std::fs::write(dir.join("data").join("phone.toml"), b"the person's phone").unwrap();
    let install = Install {
        config: dir.join("data").join("config"),
        dir,
        portable: true,
        keep: vec!["portable.txt".to_owned()],
    };
    (root, install)
}

fn program() -> Program {
    Program {
        asset: ZIP.to_owned(),
        exe: EXE.to_owned(),
    }
}

/// An updater on the fake (its checks by hand: the first one a day away), and what it told.
fn updater(origin: &str, install: &Install, current: &str) -> (Updater, Arc<Mutex<Vec<Status>>>) {
    let told = Arc::new(Mutex::new(Vec::new()));
    let t = Arc::clone(&told);
    let u = Updater::start(
        program(),
        install.clone(),
        Version::parse(current),
        Api::test(origin).unwrap().with_keys(vec![key().public()]),
        Timing {
            first: Duration::from_secs(24 * 3600),
            every: Duration::from_secs(24 * 3600),
        },
        Box::new(move |s| t.lock().unwrap().push(s.clone())),
    );
    (u, told)
}

/// Waits until the updater's phase satisfies `f` (10 s at most).
fn until(u: &Updater, what: &str, f: impl Fn(&Phase) -> bool) -> Phase {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let p = u.status().phase;
        if f(&p) {
            return p;
        }
        assert!(Instant::now() < end, "{what}: still {p:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn read(dir: &Path, rel: &str) -> Vec<u8> {
    std::fs::read(dir.join(rel)).unwrap()
}

/// The fake's two releases: the newest (v0.1.3, `new`), the program's own (v0.1.2, `old`).
fn releases(fake: &Fake, origin: &str, new: &[u8], old_digest: &str) {
    fake.route(
        "/repos/defteame/ngfxe/releases/latest",
        200,
        release_sized(origin, "v0.1.3", new, Some(ngfxe_digest::sha256_hex(new).as_str())),
    );
    fake.route(
        "/repos/defteame/ngfxe/releases/tags/v0.1.2",
        200,
        release(origin, "v0.1.2", Some(old_digest)),
    );
    fake.route(&format!("/files/v0.1.3/{ZIP}"), 200, new.to_vec());
    route_manifest(fake, "v0.1.3", new, &key());
}

#[test]
fn a_newer_release_is_offered_downloaded_checked_and_swapped_in_with_the_data_kept() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let new = zip_of(b"exe 0.1.3", b"readme 0.1.3", 200_000);
    releases(&fake, &origin, &new, &"0".repeat(64));
    let (_root, install) = copy("ok");
    let (u, told) = updater(&origin, &install, "0.1.2");
    assert_eq!(u.status().phase, Phase::Idle);
    assert_eq!(u.status().current.as_deref(), Some("0.1.2"));
    assert!(u.status().check, "on by default");

    u.check_now();
    let Phase::Available {
        version,
        page,
        size,
        manual,
    } = u.status().phase
    else {
        panic!("{:?}", u.status().phase)
    };
    assert_eq!((version.as_str(), size, manual), ("0.1.3", new.len() as u64, None));
    assert_eq!(u.page().as_deref(), Some(page.as_str()));
    // anonymous: the program's name and version, nothing of the person
    for s in fake.seen() {
        let ua = s
            .headers
            .iter()
            .find(|(k, _)| k == "user-agent")
            .map(|(_, v)| v.as_str());
        assert_eq!(ua, Some("ngfxe/0.1.2"), "{}", s.path);
        for (k, _) in &s.headers {
            assert!(
                !["authorization", "cookie", "from"].contains(&k.as_str()),
                "{} sent {k}",
                s.path
            );
        }
    }
    let paths: Vec<String> = fake.seen().into_iter().map(|s| s.path).collect();
    assert_eq!(
        paths,
        [
            "/repos/defteame/ngfxe/releases/latest",
            "/files/v0.1.3/ngfxe-update.json",
            "/files/v0.1.3/ngfxe-update.json.sig",
            "/repos/defteame/ngfxe/releases/tags/v0.1.2"
        ],
        "the newest release, its signed update manifest, the program's own release"
    );

    // the download: progress told, then staged
    *fake.slow.lock().unwrap() = Duration::from_millis(15);
    u.download();
    until(&u, "the download", |p| matches!(p, Phase::Ready { .. }));
    let progress: Vec<u64> = told
        .lock()
        .unwrap()
        .iter()
        .filter_map(|s| match s.phase {
            Phase::Downloading { done, .. } => Some(done),
            _ => None,
        })
        .collect();
    assert!(progress.len() >= 3, "progress told: {progress:?}");
    assert!(progress.windows(2).all(|w| w[0] <= w[1]));
    assert!(
        told.lock()
            .unwrap()
            .iter()
            .any(|s| matches!(s.phase, Phase::Verifying { .. }))
    );
    // nothing of the folder touched yet
    assert_eq!(read(&install.dir, EXE), b"exe 0.1.2");

    // the restart: swapped in, the program to start again under its old name
    let r = u.restart().unwrap();
    assert_eq!(r.exe, install.dir.join(EXE));
    assert_eq!(read(&install.dir, EXE), b"exe 0.1.3");
    assert_eq!(read(&install.dir, "README.txt"), b"readme 0.1.3");
    assert_eq!(read(&install.dir, &format!("{EXE}.old")), b"exe 0.1.2");
    assert_eq!(read(&install.dir, "data/phone.toml"), b"the person's phone");
    assert_eq!(
        read(&install.dir, "portable.txt"),
        b"data = beside\n# the person's own words\n"
    );

    // the new program's start: the old files deleted, the data still there, the update said once
    assert_eq!(
        swap_staged(&program(), &install, Version::parse("0.1.3").as_ref()),
        Start::Run
    );
    assert!(!install.dir.join(format!("{EXE}.old")).exists());
    assert!(!install.dir.join(".update").exists());
    assert_eq!(read(&install.dir, "data/phone.toml"), b"the person's phone");
    let (after, _) = updater(&origin, &install, "0.1.3");
    assert_eq!(after.status().updated.as_deref(), Some("0.1.3"));
    after.seen();
    assert_eq!(after.status().updated, None);
    // and now it is the newest
    after.check_now();
    assert_eq!(after.status().phase, Phase::Idle);
}

#[test]
fn a_release_carrying_the_programs_own_file_again_is_no_update() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let same = zip_of(b"exe 0.1.2", b"readme", 10);
    releases(&fake, &origin, &same, &ngfxe_digest::sha256_hex(&same));
    let (_root, install) = copy("kept");
    let (u, _) = updater(&origin, &install, "0.1.2");
    u.check_now();
    assert_eq!(u.status().phase, Phase::Idle);
}

#[test]
fn a_private_repository_or_no_network_is_said_to_no_one_and_logged() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake); // no routes: GitHub's 404 for a private repository
    let (_root, install) = copy("private");
    let (u, told) = updater(&origin, &install, "0.1.2");
    u.check_now();
    assert_eq!(u.status().phase, Phase::Idle);
    assert!(
        told.lock()
            .unwrap()
            .iter()
            .all(|s| matches!(s.phase, Phase::Idle | Phase::Checking))
    );
    let log = ngfxe_update::settings::Settings::load(&install.config.join("update.json")).log;
    assert!(
        log.last()
            .unwrap()
            .contains("the check failed: the newest release: not found (404)"),
        "{log:?}"
    );
    // nothing listens there: the same
    let (gone, _) = updater("http://127.0.0.1:9", &install, "0.1.2");
    gone.check_now();
    assert_eq!(gone.status().phase, Phase::Idle);
}

#[test]
fn the_check_turned_off_asks_nothing_and_a_development_build_never_asks() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let new = zip_of(b"exe 0.1.3", b"r", 10);
    releases(&fake, &origin, &new, &"0".repeat(64));
    let (_root, install) = copy("off");
    let (u, _) = updater(&origin, &install, "0.1.2");
    u.set_check(false);
    u.check_now();
    assert_eq!(u.status().phase, Phase::Idle);
    assert!(!u.status().check);
    // kept: the next start does not ask either
    let (again, _) = updater(&origin, &install, "0.1.2");
    assert!(!again.status().check);
    again.check_now();
    assert!(fake.seen().is_empty(), "{:?}", fake.seen());
    // a build with no release's version
    let (dev, _) = updater(&origin, &install, "not a version");
    assert_eq!(dev.status().phase, Phase::Off);
    assert_eq!(dev.status().current, None);
    dev.set_check(true);
    dev.check_now();
    assert!(fake.seen().is_empty());
    assert_eq!(swap_staged(&program(), &install, None), Start::Run);
}

#[test]
fn a_notice_put_off_is_kept_for_its_version() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let new = zip_of(b"exe 0.1.3", b"r", 10);
    releases(&fake, &origin, &new, &"0".repeat(64));
    let (_root, install) = copy("later");
    let (u, _) = updater(&origin, &install, "0.1.2");
    u.check_now();
    u.dismiss("0.1.3");
    let (again, _) = updater(&origin, &install, "0.1.2");
    assert_eq!(again.status().dismissed.as_deref(), Some("0.1.3"));
}

#[test]
fn a_download_that_does_not_match_the_release_is_never_used() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let new = zip_of(b"exe 0.1.3", b"r", 1000);
    releases(&fake, &origin, &new, &"0".repeat(64));
    // the file served is another (a byte changed)
    let mut bad = new.clone();
    let last = bad.len() - 30;
    bad[last] ^= 1;
    fake.route(&format!("/files/v0.1.3/{ZIP}"), 200, bad);
    let (_root, install) = copy("mismatch");
    let (u, _) = updater(&origin, &install, "0.1.2");
    u.check_now();
    u.download();
    let Phase::Failed { why, .. } = until(&u, "the check", |p| matches!(p, Phase::Failed { .. })) else {
        unreachable!()
    };
    assert_eq!(why, "the download did not match its checksum and was deleted");
    // the two SHA-256s in the update log alone
    let log = ngfxe_update::settings::Settings::load(&install.config.join("update.json")).log;
    assert!(log.iter().any(|l| l.contains("is not the release's")), "{log:?}");
    assert!(u.restart().is_err());
    assert_eq!(read(&install.dir, EXE), b"exe 0.1.2");
    let staging = install.dir.join(".update").join("ngfxe-desktop");
    assert!(!staging.join("staged.json").exists());
    assert!(!staging.join(format!("{ZIP}.part")).exists());
    // the file served right again: *Try again* works
    fake.route(&format!("/files/v0.1.3/{ZIP}"), 200, new);
    u.check_now();
    u.download();
    until(&u, "the download again", |p| matches!(p, Phase::Ready { .. }));
}

#[test]
fn a_download_cancelled_offers_the_update_again() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let new = zip_of(b"exe 0.1.3", b"r", 2_000_000);
    releases(&fake, &origin, &new, &"0".repeat(64));
    *fake.slow.lock().unwrap() = Duration::from_millis(20);
    let (_root, install) = copy("cancel");
    let (u, _) = updater(&origin, &install, "0.1.2");
    u.check_now();
    u.download();
    until(
        &u,
        "the download",
        |p| matches!(p, Phase::Downloading { done, .. } if *done > 0),
    );
    u.cancel();
    until(&u, "the cancel", |p| matches!(p, Phase::Available { .. }));
    let staging = install.dir.join(".update").join("ngfxe-desktop");
    assert!(!staging.join(format!("{ZIP}.part")).exists());
    assert_eq!(read(&install.dir, EXE), b"exe 0.1.2");
}

#[test]
fn an_installed_copy_or_a_folder_it_cannot_write_offers_the_page_alone() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let new = zip_of(b"exe 0.1.3", b"r", 10);
    releases(&fake, &origin, &new, &"0".repeat(64));
    let (_root, mut install) = copy("manual");
    install.portable = false;
    let (u, _) = updater(&origin, &install, "0.1.2");
    u.check_now();
    assert!(matches!(
        u.status().phase,
        Phase::Available {
            manual: Some(Manual::Installed),
            ..
        }
    ));
    u.download();
    assert!(matches!(u.status().phase, Phase::Available { .. }), "one click refused");
    assert!(u.page().is_some());
    // a folder it cannot write (its staging's place taken by a file)
    install.portable = true;
    std::fs::write(install.dir.join(".update"), b"").unwrap();
    let (ro, _) = updater(&origin, &install, "0.1.2");
    ro.check_now();
    assert!(matches!(
        ro.status().phase,
        Phase::Available {
            manual: Some(Manual::ReadOnly),
            ..
        }
    ));
    // a release whose file GitHub gives no SHA-256 for: its signed manifest's stands for it
    std::fs::remove_file(install.dir.join(".update")).unwrap();
    fake.route(
        "/repos/defteame/ngfxe/releases/latest",
        200,
        release_sized(&origin, "v0.1.3", &new, None),
    );
    let (bare, _) = updater(&origin, &install, "0.1.2");
    bare.check_now();
    assert!(
        matches!(bare.status().phase, Phase::Available { manual: None, .. }),
        "{:?}",
        bare.status().phase
    );
}

#[test]
fn a_release_without_an_update_manifest_its_keys_verify_offers_no_update() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let new = zip_of(b"exe 0.1.3", b"r", 10);
    releases(&fake, &origin, &new, &"0".repeat(64));
    let (_root, install) = copy("unsigned");
    let log_ends = |what: &str| {
        let log = ngfxe_update::settings::Settings::load(&install.config.join("update.json")).log;
        assert!(log.last().is_some_and(|l| l.contains(what)), "{what}: {log:?}");
    };
    // signed by another key
    route_manifest(&fake, "v0.1.3", &new, &ngfxe_signing::Seed::from_bytes([8; 32]));
    let (u, _) = updater(&origin, &install, "0.1.2");
    u.check_now();
    assert_eq!(u.status().phase, Phase::Idle);
    log_ends(
        "not signed for this program: the update manifest's signature: signed by a key this program does not trust",
    );
    // signed, but for another file
    route_manifest(&fake, "v0.1.3", b"another file", &key());
    u.check_now();
    assert_eq!(u.status().phase, Phase::Idle);
    log_ends("is not the file its update manifest names");
    // no manifest at all
    fake.route(
        &format!("/files/v0.1.3/{}", ngfxe_update::manifest::NAME),
        404,
        Vec::new(),
    );
    u.check_now();
    assert_eq!(u.status().phase, Phase::Idle);
    log_ends("its update manifest: not found (404)");
    // the keys built in (ngfxe's own, or none where a tree sets none): the test's key is not among them, so nothing
    // verifies
    let (built, _) = {
        let told = Arc::new(Mutex::new(Vec::new()));
        let t = Arc::clone(&told);
        (
            Updater::start(
                program(),
                install.clone(),
                Version::parse("0.1.2"),
                Api::test(&origin).unwrap().with_keys(ngfxe_signing::built_in()),
                Timing {
                    first: Duration::from_secs(24 * 3600),
                    every: Duration::from_secs(24 * 3600),
                },
                Box::new(move |s| t.lock().unwrap().push(s.clone())),
            ),
            told,
        )
    };
    route_manifest(&fake, "v0.1.3", &new, &key());
    built.check_now();
    assert_eq!(built.status().phase, Phase::Idle);
    assert_eq!(read(&install.dir, EXE), b"exe 0.1.2", "nothing taken");
}

#[test]
fn an_update_put_off_is_swapped_in_at_the_next_start_and_a_failed_swap_runs_the_old() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let new = zip_of(b"exe 0.1.3", b"readme 0.1.3", 10);
    releases(&fake, &origin, &new, &"0".repeat(64));
    let (_root, install) = copy("start");
    let (u, _) = updater(&origin, &install, "0.1.2");
    u.check_now();
    u.download();
    until(&u, "the download", |p| matches!(p, Phase::Ready { .. }));
    // *Later*, the program closed; at its next start a folder in the way of a file: the swap fails, the old runs
    std::fs::create_dir_all(install.dir.join("README.txt.old").join("x")).unwrap();
    assert_eq!(
        swap_staged(&program(), &install, Version::parse("0.1.2").as_ref()),
        Start::Run
    );
    assert_eq!(read(&install.dir, EXE), b"exe 0.1.2");
    assert_eq!(read(&install.dir, "README.txt"), b"readme 0.1.2");
    let (told, _) = updater(&origin, &install, "0.1.2");
    let why = told.status().failed.unwrap();
    assert!(why.contains("README.txt.old"), "{why}");
    told.seen();
    assert_eq!(told.status().failed, None);
    // the way cleared: the next start swaps it in and starts the new program
    std::fs::remove_dir_all(install.dir.join("README.txt.old")).unwrap();
    let Start::Relaunch(r) = swap_staged(&program(), &install, Version::parse("0.1.2").as_ref()) else {
        panic!("no relaunch")
    };
    assert_eq!(r.exe, install.dir.join(EXE));
    assert_eq!(read(&install.dir, EXE), b"exe 0.1.3");
    assert_eq!(read(&install.dir, "data/phone.toml"), b"the person's phone");
    // a staging for a version the program already is: dropped, not swapped
}

const APK: &str = "ngfxe-android.apk";
const LIST: &str = "/repos/defteame/ngfxe/releases?per_page=30";

/// The fake's list of releases: each one's tag, and its app's digest (each digit), where it carries the app's file.
fn listed(fake: &Fake, origin: &str, all: &[(&str, Option<char>)]) {
    let of = |(tag, digest): &(&str, Option<char>)| {
        let mut r: serde_json::Value = serde_json::from_slice(&release(origin, tag, Some(&"0".repeat(64)))).unwrap();
        if let Some(d) = digest {
            r["assets"].as_array_mut().unwrap().push(serde_json::json!({
                "name": APK,
                "state": "uploaded",
                "size": 58,
                "digest": format!("sha256:{}", d.to_string().repeat(64)),
                "browser_download_url": format!("{origin}/files/{tag}/{APK}"),
            }));
        }
        r
    };
    let all: Vec<_> = all.iter().map(of).collect();
    fake.route(LIST, 200, serde_json::to_vec(&all).unwrap());
}

/// An app of version `current` that a browser updates, and the addresses it had opened.
fn app(origin: &str, config: &Path, current: &str) -> (Updater, Arc<Mutex<Vec<String>>>) {
    let opened = Arc::new(Mutex::new(Vec::new()));
    let o = Arc::clone(&opened);
    let day = Duration::from_secs(24 * 3600);
    let u = Updater::by_browser(
        ByBrowser {
            asset: APK.to_owned(),
            config: config.to_path_buf(),
            trust: Trust::System,
            open: Box::new(move |url| {
                o.lock().unwrap().push(url.to_owned());
                Ok(())
            }),
        },
        Version::parse(current),
        Api::test(origin).unwrap(),
        Timing { first: day, every: day },
        Box::new(|_| ()),
    );
    (u, opened)
}

#[test]
fn a_browser_downloads_the_newest_file_of_an_app_the_system_installs() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    // the newest release is the desktop's alone
    listed(
        &fake,
        &origin,
        &[("v0.5.2", None), ("v0.5.1", Some('b')), ("v0.5.0", Some('a'))],
    );
    let root = TempDir::new("update-by-browser").unwrap();
    let (u, opened) = app(&origin, root.path(), "0.5.0");
    u.check_now();
    assert_eq!(
        u.status().phase,
        Phase::Available {
            version: "0.5.1".to_owned(),
            page: format!("{origin}/releases/tag/v0.5.1"),
            size: 58,
            manual: Some(Manual::Browser),
        }
    );
    u.act(Ask::Download).unwrap();
    u.act(Ask::Page).unwrap();
    assert_eq!(
        *opened.lock().unwrap(),
        [
            format!("{origin}/files/v0.5.1/{APK}"),
            format!("{origin}/releases/tag/v0.5.1")
        ]
    );
    // the program itself asked for the list and nothing else, and laid nothing beside its settings
    let paths: Vec<String> = fake.seen().into_iter().map(|s| s.path).collect();
    assert_eq!(paths, [LIST]);
    let files: Vec<_> = std::fs::read_dir(root.path())
        .unwrap()
        .map(|f| f.unwrap().file_name())
        .collect();
    assert_eq!(files, ["update.json"]);
}

#[test]
fn an_app_is_told_of_no_file_that_is_not_newer() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let root = TempDir::new("update-not-newer").unwrap();
    // 0.5.2 carries 0.5.0's file again
    let again: &[(&str, Option<char>)] = &[("v0.5.2", Some('a')), ("v0.5.1", None), ("v0.5.0", Some('a'))];
    // the app's own releases, and then one with the desktop's files
    let one: &[(&str, Option<char>)] = &[
        ("v0.5.2", Some('c')),
        ("android-v0.5.1", Some('b')),
        ("android-v0.5.0", Some('a')),
        ("v0.5.0", None),
    ];
    for (current, all, newer) in [
        ("0.5.0", again, None),
        ("0.5.1-3", again, None),
        ("0.5.0-3", again, Some("0.5.0")),
        ("0.4.9", again, Some("0.5.0")),
        ("0.6.0", again, None),
        ("0.5.0", &[("v0.6.0", None), ("v0.5.1", None)], None),
        (
            "0.5.0",
            &[("v0.6.0", None), ("android-v0.5.1", Some('b'))],
            Some("0.5.1"),
        ),
        ("0.5.0", one, Some("0.5.2")),
        ("0.5.1", one, Some("0.5.2")),
        ("0.5.2", one, None),
        ("0.5.0", &[], None),
    ] {
        listed(&fake, &origin, all);
        let (u, opened) = app(&origin, root.path(), current);
        u.check_now();
        let found = match u.status().phase {
            Phase::Available { version, .. } => Some(version),
            Phase::Idle => None,
            other => panic!("{other:?}"),
        };
        assert_eq!(found.as_deref(), newer, "{current} beside {all:?}");
        assert_eq!(u.act(Ask::Download).is_ok(), newer.is_some());
        assert_eq!(opened.lock().unwrap().len(), usize::from(newer.is_some()));
    }
}

#[test]
fn a_check_the_person_asks_for_is_made_and_answered_whatever_the_settings() {
    let fake = Arc::new(Fake::default());
    let origin = serve(&fake);
    let root = TempDir::new("update-asked").unwrap();
    let (u, _) = app(&origin, root.path(), "0.5.0");
    let answered = |what: &str| {
        u.act(Ask::Now).unwrap();
        assert_eq!(u.status().phase, Phase::Checking, "{what}");
        until(&u, what, |p| *p != Phase::Checking);
        u.status()
    };
    // no list there: said to the person who asked, and to nobody after the daily check
    assert_eq!(answered("no answer").answer, Some(Answer::None));
    u.check_now();
    assert_eq!(u.status().answer, None);
    listed(&fake, &origin, &[("v0.5.0", Some('a'))]);
    assert_eq!(answered("the newest").answer, Some(Answer::Newest));
    // a notice put off, the check off: both stay so, and yet the newer version is said
    listed(&fake, &origin, &[("v0.5.1", Some('b')), ("v0.5.0", Some('a'))]);
    u.dismiss("0.5.1");
    u.set_check(false);
    let s = answered("newer");
    assert!(matches!(s.phase, Phase::Available { .. }), "{:?}", s.phase);
    assert_eq!((s.check, s.dismissed, s.answer), (false, None, None));
}

#[test]
fn the_pages_asks_read_as_it_sends_them() {
    let ask = |j: &str| serde_json::from_str::<Ask>(j).unwrap();
    assert_eq!(ask(r#"{"do":"check","on":false}"#), Ask::Check { on: false });
    assert_eq!(
        ask(r#"{"do":"dismiss","version":"0.1.3"}"#),
        Ask::Dismiss {
            version: "0.1.3".to_owned()
        }
    );
    for (j, a) in [
        (r#"{"do":"now"}"#, Ask::Now),
        (r#"{"do":"download"}"#, Ask::Download),
        (r#"{"do":"cancel"}"#, Ask::Cancel),
        (r#"{"do":"seen"}"#, Ask::Seen),
        (r#"{"do":"page"}"#, Ask::Page),
        (r#"{"do":"restart"}"#, Ask::Restart),
    ] {
        assert_eq!(ask(j), a);
    }
    assert!(serde_json::from_str::<Ask>(r#"{"do":"format_disk"}"#).is_err());
    // the state as the page reads it
    let s = serde_json::to_value(Phase::Available {
        version: "0.1.3".to_owned(),
        page: "p".to_owned(),
        size: 9,
        manual: Some(Manual::ReadOnly),
    })
    .unwrap();
    assert_eq!(
        s,
        serde_json::json!({"state": "available", "version": "0.1.3", "page": "p", "size": 9, "manual": "read_only"})
    );
}
