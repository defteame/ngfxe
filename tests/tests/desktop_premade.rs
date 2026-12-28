// SPDX-License-Identifier: MPL-2.0

//! The desktop app's pre-built images natively (`ngfxe_app_shell::native::premade`), without firmware, against a
//! published folder on disk and served on the loopback by a test-only static server (`ngfxe_testkit::http`). The
//! page's section is the web app's, tested by its unit tests and by `desktop_app`'s `images` scene.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ngfxe_app_proto::premade::{ImageOfferAction, RegistryChange};
use ngfxe_app_shell::native::folders::Roots;
use ngfxe_app_shell::native::library;
use ngfxe_app_shell::native::premade::{Defaults, Lay, Notify, Ours, Premade, Settings, This};
use ngfxe_app_shell::native::registries;
use ngfxe_emu_factory::{FACTORY_REV, MACHINE_BEHAVIOUR};
use ngfxe_images::offer::{self, Local, Transfer};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_tests::premade::{self, PublishedAs};

/// A synthetic MCU image (`premade::mcu_image`) with an identity block the catalogue resolves.
fn synthetic_die() -> Vec<u8> {
    premade::mcu_image(0x4000, &["V t0.07\n25-09-26\nRH-20\n(test)"])
}

/// Publishes `die` into `dir` as `build`'s, `t0.07`, with the factory's stamp (`premade::publish_as`); returns its id.
fn published(dir: &Path, build: &str, die: &[u8]) -> String {
    let release = PublishedAs {
        firmware: "t0.07",
        ..PublishedAs::default()
    };
    premade::publish_as(dir, build, &release, die)
}

/// Signs a published folder's index with `seed`, naming the key in `signing` when `named`.
fn sign(dir: &Path, seed: &ngfxe_signing::Seed, named: bool) {
    let path = dir.join("registry.json");
    let mut index: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    if named {
        index["signing"] = serde_json::json!({"scheme": "ed25519", "key": seed.public().hex()});
    }
    let bytes = format!("{}\n", serde_json::to_string_pretty(&index).unwrap());
    std::fs::write(&path, &bytes).unwrap();
    std::fs::write(dir.join("registry.json.sig"), seed.sign(bytes.as_bytes()).to_json()).unwrap();
}

fn serve(dir: &Path) -> String {
    format!("http://{}/images/", ngfxe_testkit::http::serve_folder(dir, "/images/"))
}

/// What a pre-built image is judged by: the factory's revision and the machine behaviour.
const THIS: This = This {
    factory: FACTORY_REV,
    machine_behaviour: MACHINE_BEHAVIOUR,
};

/// One change of the registries' list, as a page makes it, then the lists loaded ([`Premade::settle`]).
fn change(p: &mut Premade, change: &RegistryChange) {
    p.settle(Settings {
        change: Some(change),
        ..Settings::default()
    });
}

/// The registries as the configuration folder of `roots` keeps them: its `registries.toml`.
fn registries_toml(roots: &Roots) -> String {
    std::fs::read_to_string(roots.config.join(registries::FILE)).unwrap()
}

/// The rows `ngfxe_images::offer` makes from the server's manifest, nothing in the die cache.
fn groups_of(server: &str) -> Vec<offer::Group> {
    let source = ngfxe_images::source::Source::parse(server).unwrap();
    let m = ngfxe_images::store::fetch_listing(
        &ngfxe_images::net::Client::new(),
        &source,
        ngfxe_images::listing::Reads::ONE,
    )
    .map(|g| g.listing.manifest)
    .unwrap();
    offer::offer(&m, &THIS.into(), &|_| Local::Absent)
}

/// The registry setting is kept in `registries.toml` and the environment's server wins over it; a synthetic die
/// downloads byte for byte where the factory puts it, reported once (`take_installed`), and the launcher's scan lists
/// it, its row offering Power on.
#[test]
fn the_core_loads_downloads_and_finds_the_die() {
    let scratch = TempDir::new("desktop-premade-native").expect("a scratch directory");
    let d = scratch.path();
    let die = synthetic_die();
    let build = "zz-premade";
    let id = published(&d.join("pub"), build, &die);
    let url = serve(&d.join("pub"));
    let roots = Roots::under(&d.join("home"));

    let mut p = Premade::with(&roots, THIS, None, None);
    assert_eq!(p.server(), (String::new(), false));
    p.settle(Settings {
        server: Some(&url),
        ..Settings::default()
    });
    p.wait();
    let kept = registries_toml(&roots);
    assert!(kept.contains(&url), "{kept}");
    assert_eq!(Premade::with(&roots, THIS, None, None).server(), (url.clone(), false));
    assert_eq!(
        Premade::with(&roots, THIS, Some("D:/elsewhere".into()), None).server(),
        ("D:/elsewhere".to_owned(), true)
    );
    let c = p.protocol_offer(&|_| None);
    assert_eq!(c.error, None, "{c:?}");
    assert_eq!(c.groups.len(), 1, "{c:?}");
    assert_eq!(c.groups[0].rows[0].action, ImageOfferAction::Download);

    let mut p = Premade::with(&roots, THIS, Some(url.clone()), None);
    p.reload();
    p.wait();
    p.download(&id, false);
    p.wait();
    assert_eq!(p.transfers().get(&id), Some(&Transfer::Done));
    assert!(p.take_installed());
    assert!(!p.take_installed(), "said once");
    let path = roots.caches[0]
        .join(build)
        .join(format!("r{FACTORY_REV}"))
        .join("final.nor");
    assert_eq!(std::fs::read(&path).unwrap(), die, "where the factory puts it");
    assert_eq!(p.die_of(&id), Some(path.clone()));

    let found = library::scan(&roots, &[]);
    let key = path.display().to_string();
    assert!(found.keys().contains(&key), "listed by its path");
    let e = found.image(&key, cfg!(windows)).expect("its image");
    assert!(e.ok, "{e:?}");
    assert_eq!(e.name, build);
    let c = p.protocol_offer(&|p| Some(p.display().to_string()));
    let row = &c.groups[0].rows[0];
    assert_eq!((row.action, row.key.clone()), (ImageOfferAction::PowerOn, Some(key)));
}

/// The offer the protocol carries is `ngfxe_images::offer`'s rows in the web's words, each keyed once the die cache
/// holds its die; the notifier is called on each change; a folder server reads as an HTTP one.
#[test]
fn the_protocols_offer_is_the_offers_rows() {
    let scratch = TempDir::new("desktop-premade-protocol").expect("a scratch directory");
    let d = scratch.path();
    let die = synthetic_die();
    let build = "zz-premade-u2";
    let id = published(&d.join("pub"), build, &die);
    let roots = Roots::under(&d.join("home"));
    let told = Arc::new(AtomicUsize::new(0));
    let t = Arc::clone(&told);
    let notify: Notify = Arc::new(move || {
        t.fetch_add(1, Ordering::Relaxed);
    });

    // nothing chosen: off, no rows, no error
    let mut none = Premade::with(&roots, THIS, None, Some(Arc::clone(&notify)));
    let c = none.protocol_offer(&|_| None);
    assert!(c.off && c.error.is_none() && c.groups.is_empty(), "{c:?}");
    // on with no server: an error, no rows
    none.settle(Settings {
        enabled: Some(true),
        ..Settings::default()
    });
    none.wait();
    let c = none.protocol_offer(&|_| None);
    assert!(!c.off && c.error.is_some() && c.groups.is_empty(), "{c:?}");
    assert!(!c.fixed);

    // the published folder as the server (the environment's: fixed)
    let server = d.join("pub").display().to_string();
    let mut p = Premade::with(&roots, THIS, Some(server.clone()), Some(notify));
    p.reload();
    p.wait();
    assert!(
        told.load(Ordering::Relaxed) >= 1,
        "the notifier is called when the offer loaded"
    );
    let c = p.protocol_offer(&|path| Some(path.display().to_string()));
    assert_eq!(
        (c.server.as_str(), c.fixed, c.error.as_deref()),
        (server.as_str(), true, None),
        "{c:?}"
    );
    let groups = groups_of(&server);
    assert_eq!(c.groups.len(), groups.len());
    let (row, grow) = (&c.groups[0].rows[0], &groups[0].rows[0]);
    assert_eq!(c.groups[0].title, groups[0].title());
    assert_eq!((row.id.as_str(), row.state.as_str()), (id.as_str(), grow.state()));
    assert_eq!(
        (row.firmware.clone(), row.revision.clone()),
        (grow.firmware_text(), grow.revision())
    );
    assert_eq!(
        (row.action, row.key.clone(), row.fits),
        (ImageOfferAction::Download, None, true)
    );
    assert_eq!(c.summary, offer::summary(&groups));

    let before = told.load(Ordering::Relaxed);
    p.download(&id, false);
    p.wait();
    assert!(
        told.load(Ordering::Relaxed) > before,
        "the notifier is called as it comes down"
    );
    assert_eq!(p.transfers().get(&id), Some(&Transfer::Done));
    let c = p.protocol_offer(&|path| Some(path.display().to_string()));
    let row = &c.groups[0].rows[0];
    let path = roots.caches[0]
        .join(build)
        .join(format!("r{FACTORY_REV}"))
        .join("final.nor");
    assert_eq!(
        (row.action, row.key.clone()),
        (ImageOfferAction::PowerOn, Some(path.display().to_string()))
    );
}

/// A person's own die where a download would go is kept: a download that does not ask to replace it is refused and
/// installs nothing, the row then offers *Replace*, and a download that asks replaces it.
#[test]
fn another_die_of_the_build_is_kept_until_replace_is_asked() {
    let scratch = TempDir::new("desktop-premade-kept").expect("a scratch directory");
    let d = scratch.path();
    let die = synthetic_die();
    let build = "zz-premade-k1";
    let id = published(&d.join("pub"), build, &die);
    let roots = Roots::under(&d.join("home"));
    let mut p = Premade::with(&roots, THIS, Some(d.join("pub").display().to_string()), None);
    p.reload();
    p.wait();
    let c = p.protocol_offer(&|_| None);
    assert_eq!(c.groups[0].rows[0].action, ImageOfferAction::Download, "{c:?}");

    // the person's own die, made after the offer was listed
    let path = roots.caches[0]
        .join(build)
        .join(format!("r{FACTORY_REV}"))
        .join("final.nor");
    let own = vec![0xA5u8; die.len()];
    std::fs::create_dir_all(path.parent().expect("its folder")).unwrap();
    std::fs::write(&path, &own).unwrap();

    // the row's Download, as the page still shows it: refused, nothing installed, the die kept
    p.download(&id, false);
    p.wait();
    assert_eq!(
        p.transfers().get(&id),
        Some(&Transfer::Failed {
            why: format!("the cache holds another flash image of {build}: replace it to download this one"),
        })
    );
    assert!(!p.take_installed(), "nothing installed");
    assert_eq!(std::fs::read(&path).unwrap(), own, "the person's die kept");
    let c = p.protocol_offer(&|_| None);
    assert_eq!(c.groups[0].rows[0].action, ImageOfferAction::Replace, "{c:?}");

    p.download(&id, true);
    p.wait();
    assert_eq!(p.transfers().get(&id), Some(&Transfer::Done));
    assert!(p.take_installed());
    assert_eq!(std::fs::read(&path).unwrap(), die);
}

/// The judge of a host that runs the two-media lay too ([`premade::TWO`]).
fn with_two() -> Ours {
    let (procedure, (factory, machine_behaviour)) = premade::TWO;
    Ours {
        this: THIS,
        lays: vec![Lay {
            procedure: procedure.to_owned(),
            by: This {
                factory,
                machine_behaviour,
            },
        }],
    }
}

/// An image of two media (a NAND beside its NOR) in a registry's folder beside one of one medium. A host that does not
/// run its lay is offered the other alone, and its registry's row says nothing of it, as a host from before such images.
/// One that does is offered both, its own lay's pair judging it, and downloads both media into the factory's folder.
/// Where that folder holds the person's own build, the same question is asked as for any image and nothing is replaced
/// before its answer.
#[test]
fn an_image_of_two_media_is_offered_and_kept_whole() {
    let scratch = TempDir::new("desktop-premade-two").expect("a scratch directory");
    let d = scratch.path();
    let (one, die) = (synthetic_die(), premade::synthetic_die(0x4000, 3));
    let nand: Vec<u8> = (0..0x3000u32).map(|i| (i % 253) as u8).collect();
    let release = PublishedAs::default();
    let first = published(&d.join("pub"), "zz-premade-o1", &one);
    let build = "zz-premade-t2";
    let id = premade::publish_two(&d.join("pub"), build, &release, &die, &nand);
    // over HTTP, where the index's size of the part is the most that is read of it
    let server = serve(&d.join("pub"));
    let rows = |p: &Premade| -> Vec<ngfxe_app_proto::premade::ImageOfferRow> {
        let c = p.protocol_offer(&|_| None);
        assert_eq!(c.error, None, "{c:?}");
        c.groups.iter().flat_map(|g| g.rows.iter().cloned()).collect()
    };

    // a host without the lay
    let roots = Roots::under(&d.join("without"));
    let mut p = Premade::with(&roots, THIS, Some(server.clone()), None);
    p.reload();
    p.wait();
    assert_eq!(
        rows(&p).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        [first.as_str()]
    );
    let status = p.protocol_offer(&|_| None).registries[0].status.clone();
    assert!(
        status.contains("1 flash image") && !status.contains("skipped"),
        "{status}"
    );

    // a host with it
    let roots = Roots::under(&d.join("with"));
    let mut p = Premade::with(&roots, with_two(), Some(server.clone()), None);
    p.reload();
    p.wait();
    let row = |p: &Premade| rows(p).into_iter().find(|r| r.id == id).unwrap();
    let r = row(&p);
    assert!(r.fits && r.note.is_none(), "{r:?}");
    assert_eq!(r.size, (die.len() + nand.len()) as u64);
    assert_eq!(r.action, ImageOfferAction::Download);
    let folder = roots.caches[0].join(build).join(format!("r{FACTORY_REV}"));
    let held = |n: &str| std::fs::read(folder.join(n)).ok();

    // the person's own build, made after the offer was listed, its NAND beside it: both kept until asked
    let (own, own_nand) = (vec![0xA5u8; die.len()], vec![0x5Au8; nand.len()]);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("final.nor"), &own).unwrap();
    std::fs::write(folder.join("final.nand"), &own_nand).unwrap();
    p.download(&id, false);
    p.wait();
    assert_eq!(
        p.transfers().get(&id),
        Some(&Transfer::Failed {
            why: format!("the cache holds another flash image of {build}: replace it to download this one"),
        })
    );
    assert!(
        held("final.nor") == Some(own) && held("final.nand") == Some(own_nand),
        "their image kept"
    );
    assert_eq!(row(&p).action, ImageOfferAction::Replace);
    p.download(&id, true);
    p.wait();
    assert_eq!(p.transfers().get(&id), Some(&Transfer::Done));
    assert!(held("final.nor").as_ref() == Some(&die) && held("final.nand").as_ref() == Some(&nand));
    assert!(held("stamp.json").is_some());
    assert_eq!(row(&p).action, ImageOfferAction::PowerOn);
    assert!(
        !roots.caches[0]
            .join(build)
            .join(format!("r{}", premade::TWO.1.0))
            .exists(),
        "one image of the build"
    );

    // the registry gone, its last list kept: a host with the lay still lists both, one without it the other alone
    std::fs::rename(d.join("pub"), d.join("gone")).unwrap();
    for (ours, want) in [(with_two(), 2), (THIS.into(), 1)] {
        let mut p = Premade::with(&roots, ours, Some(server.clone()), None);
        p.reload();
        p.wait();
        let listed: usize = p.protocol_offer(&|_| None).groups.iter().map(|g| g.rows.len()).sum();
        assert_eq!(listed, want);
    }
}

/// ngfxe's registry is off and asks nothing until turned on; its banner is offered until closed or a choice is made,
/// both kept in `registries.toml`. Once on, its index must carry the build's key (another's is refused, the last list
/// kept), and a failing extra registry is skipped. A folder in the data folder's `images/` is on by default; the
/// environment's server is on and fixed, with no banner.
#[test]
fn the_registry_is_off_until_turned_on_and_its_banner_closes_for_good() {
    let scratch = TempDir::new("desktop-premade-settings").expect("a scratch directory");
    let d = scratch.path();
    let die = synthetic_die();
    let build = "zz-premade-u3";
    let id = published(&d.join("pub"), build, &die);
    // the registry, each request counted
    let (addr, hits) = ngfxe_testkit::http::serve_folder_counted(&d.join("pub"), "/images/");
    let server = format!("http://{addr}/images/registry.json");
    // the build's key signs the registry's index
    let seed = ngfxe_signing::Seed::from_bytes([3; 32]);
    sign(&d.join("pub"), &seed, false);
    let roots = Roots::under(&d.join("home"));
    let defaults = Defaults {
        server: server.clone(),
        keys: vec![seed.public()],
    };
    let fresh = |roots: &Roots| {
        let mut p = Premade::with(roots, THIS, None, None);
        p.set_defaults(defaults.clone());
        p
    };

    // a new app: off, the banner offered, the build's server named but never asked
    let mut p = fresh(&roots);
    assert!(!p.enabled() && p.banner());
    assert_eq!(p.server(), (server.clone(), false));
    p.reload();
    p.wait();
    let c = p.protocol_offer(&|_| None);
    assert_eq!(
        (c.off, c.banner, c.error.as_deref(), c.groups.len()),
        (true, true, None, 0),
        "{c:?}"
    );
    assert_eq!(c.default_server, server);
    assert_eq!(hits.load(Ordering::Relaxed), 0, "off until turned on: no request");

    // the banner closed: kept across a start, the registry still off
    p.settle(Settings {
        banner: Some(false),
        ..Settings::default()
    });
    p.wait();
    assert!(!p.banner() && !p.enabled());
    let toml = registries_toml(&roots);
    assert!(
        toml.contains("banner = \"closed\"") && !toml.contains("enabled"),
        "{toml}"
    );
    let mut again = fresh(&roots);
    assert!(!again.banner() && !again.enabled());
    again.reload();
    again.wait();
    let c = again.protocol_offer(&|_| None);
    assert_eq!((c.off, c.banner), (true, false), "{c:?}");
    assert_eq!(hits.load(Ordering::Relaxed), 0, "closed: still no request");

    // turned on: the offer loads, signed by the build's key, and the image downloads
    again.settle(Settings {
        enabled: Some(true),
        ..Settings::default()
    });
    again.wait();
    let c = again.protocol_offer(&|_| None);
    assert_eq!((c.off, c.banner, c.error.as_deref()), (false, false, None), "{c:?}");
    assert!(hits.load(Ordering::Relaxed) > 0, "on: the registry asked");
    let ngfxe = &c.registries[0];
    assert!(ngfxe.ngfxe && ngfxe.enabled && !ngfxe.failed, "{ngfxe:?}");
    assert_eq!(
        ngfxe.signed,
        format!("signed by ngfxe's key {}", seed.public().fingerprint())
    );
    assert_eq!(ngfxe.status, "1 flash image");
    again.download(&id, false);
    again.wait();
    assert_eq!(again.transfers().get(&id), Some(&Transfer::Done));
    let toml = registries_toml(&roots);
    assert!(toml.contains("enabled = true"), "{toml}");
    // ngfxe's own is kept without its address (a later build's applies)
    assert!(toml.contains("ngfxe = true") && !toml.contains(&server), "{toml}");

    // its index signed by a key the build does not carry: refused, the last list kept, as its row says
    sign(&d.join("pub"), &ngfxe_signing::Seed::from_bytes([4; 32]), false);
    again.reload();
    again.wait();
    let c = again.protocol_offer(&|_| None);
    assert_eq!((c.error.as_deref(), c.groups.len()), (None, 1), "{c:?}");
    assert!(c.registries[0].failed, "{:?}", c.registries[0]);
    assert!(
        c.registries[0].status.contains("(last list kept)"),
        "{:?}",
        c.registries[0]
    );
    sign(&d.join("pub"), &seed, false);

    // off again: kept across a start, nothing asked, no banner (the choice is made)
    again.settle(Settings {
        enabled: Some(false),
        ..Settings::default()
    });
    again.wait();
    let asked = hits.load(Ordering::Relaxed);
    let mut off = fresh(&roots);
    assert!(!off.enabled() && !off.banner());
    off.reload();
    off.wait();
    let c = off.protocol_offer(&|_| None);
    assert_eq!(
        (c.off, c.banner, c.error.as_deref(), c.groups.len()),
        (true, false, None, 0),
        "{c:?}"
    );
    assert_eq!(hits.load(Ordering::Relaxed), asked, "off: no request");

    // on again; another registry named (added after it): it fails, and is skipped; then removed
    let elsewhere = "http://127.0.0.1:9/registry.json";
    off.settle(Settings {
        enabled: Some(true),
        server: Some(elsewhere),
        ..Settings::default()
    });
    assert_eq!(off.server().0, server);
    off.wait();
    let c = off.protocol_offer(&|_| None);
    assert_eq!(c.registries.len(), 2, "{c:?}");
    assert_eq!(c.registries[1].id, elsewhere);
    assert!(c.registries[1].failed, "{:?}", c.registries[1]);
    assert_eq!(c.error.as_deref(), None, "{c:?}");
    change(&mut off, &RegistryChange::Remove { id: elsewhere.into() });
    off.wait();
    assert!(!registries_toml(&roots).contains(elsewhere));

    // turned on from the banner on a new app: on and kept, the banner gone without being closed
    let other = Roots::under(&d.join("other"));
    let mut b = fresh(&other);
    b.settle(Settings {
        enabled: Some(true),
        ..Settings::default()
    });
    b.wait();
    assert!(b.enabled() && !b.banner());
    let toml = registries_toml(&other);
    assert!(toml.contains("enabled = true") && !toml.contains("banner = "), "{toml}");

    // a published folder copied into the data folder's images/: on, asked first
    let local = Roots::under(&d.join("local"));
    published(&local.data.join("images"), build, &die);
    let folder = fresh(&local);
    assert!(folder.enabled());
    assert_eq!(folder.server().0, local.data.join("images").display().to_string());

    // the environment's server: on, fixed, no banner, whatever the settings say
    let mut env = Premade::with(&roots, THIS, Some(server.clone()), None);
    env.set_defaults(defaults.clone());
    assert!(env.enabled() && !env.banner());
    assert_eq!(env.server(), (server.clone(), true));
}

/// Several registries merge, one row a die, its sources each registry offering it. A key is pinned on first use and a
/// later index signed by another key refused, its last list kept (also across a start); a download falls back to the
/// next registry; registries are turned off, moved and removed, but ngfxe's is never removed.
#[test]
fn several_registries_merge_pin_their_keys_keep_their_last_lists_and_fall_back() {
    use ngfxe_signing::Seed;
    let scratch = TempDir::new("desktop-premade-several").expect("a scratch directory");
    let d = scratch.path();
    let one = synthetic_die();
    let two = premade::mcu_image(0x4000, &["V t0.08\n25-09-27\nRH-20\n(test)"]);
    let three = premade::mcu_image(0x4000, &["V t0.09\n25-09-28\nRH-20\n(test)"]);
    // ngfxe's offers the first die; the second the same die and another; the third (a folder) a third die by
    // the first one's id
    let a = published(&d.join("ngfxe"), "zz-reg-a", &one);
    published(&d.join("second"), "zz-reg-a", &one);
    let b = published(&d.join("second"), "zz-reg-b", &two);
    published(&d.join("third"), "zz-reg-a", &three);
    let (build_key, their_key) = (Seed::from_bytes([5; 32]), Seed::from_bytes([6; 32]));
    sign(&d.join("ngfxe"), &build_key, false);
    sign(&d.join("second"), &their_key, true);
    let ngfxe = format!("{}registry.json", serve(&d.join("ngfxe")));
    let second = format!("{}registry.json", serve(&d.join("second")));
    let third = d.join("third").display().to_string();
    let roots = Roots::under(&d.join("home"));
    let fresh = || {
        let mut p = Premade::with(&roots, THIS, None, None);
        p.set_defaults(Defaults {
            server: ngfxe.clone(),
            keys: vec![build_key.public()],
        });
        p
    };
    let rows = |c: &ngfxe_app_proto::premade::ImageOffer| -> Vec<ngfxe_app_proto::premade::ImageOfferRow> {
        c.groups.iter().flat_map(|g| g.rows.iter().cloned()).collect()
    };
    let names = |r: &ngfxe_app_proto::premade::ImageOfferRow| -> Vec<String> {
        r.sources.iter().map(|s| s.name.clone()).collect()
    };

    let mut p = fresh();
    p.settle(Settings {
        enabled: Some(true),
        ..Settings::default()
    });
    p.wait();
    change(
        &mut p,
        &RegistryChange::Add {
            url: second.clone(),
            key: String::new(),
        },
    );
    p.wait();
    let c = p.protocol_offer(&|_| None);
    let fp = their_key.public().fingerprint();
    assert_eq!(
        c.registries[1].signed,
        format!("signed by its key {fp}, pinned"),
        "{c:?}"
    );
    // pinned in registries.toml
    let toml = registries_toml(&roots);
    assert!(toml.contains(&their_key.public().hex()), "{toml}");
    change(
        &mut p,
        &RegistryChange::Add {
            url: third.clone(),
            key: String::new(),
        },
    );
    p.wait();
    let c = p.protocol_offer(&|_| None);
    assert_eq!(c.error, None, "{c:?}");
    let r = &c.registries;
    assert_eq!(
        r.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
        ["ngfxe", second.as_str(), third.as_str()]
    );
    assert_eq!(
        r[0].signed,
        format!("signed by ngfxe's key {}", build_key.public().fingerprint())
    );
    assert_eq!(
        (r[1].signed.as_str(), r[1].key.as_str()),
        (format!("signed by its key {fp}").as_str(), fp.as_str())
    );
    assert_eq!(r[2].signed, "unsigned");
    assert!(r[2].status.contains("1 skipped"), "{:?}", r[2]);
    // the same die one row, its sources both; the third's image by the first's id skipped
    let listed = rows(&c);
    assert_eq!(listed.len(), 2, "{listed:?}");
    let row_a = listed.iter().find(|x| x.id == a).unwrap();
    assert_eq!(names(row_a), ["ngfxe", "second"]);
    assert_eq!(names(listed.iter().find(|x| x.id == b).unwrap()), ["second"]);

    // the first registry's file gone: the download comes from the next one offering the same die
    let m =
        ngfxe_images::manifest::Manifest::read(&std::fs::read(d.join("ngfxe").join("manifest.json")).unwrap()).unwrap();
    std::fs::remove_file(d.join("ngfxe").join(&m.find(&a).unwrap().file.url)).unwrap();
    p.download(&a, false);
    p.wait();
    assert_eq!(p.transfers().get(&a), Some(&Transfer::Done));
    assert_eq!(p.origin_of(&a).as_deref(), Some(second.as_str()));

    // the second's index signed by another key, which it names: refused (its key is pinned), its last list kept
    sign(&d.join("second"), &Seed::from_bytes([7; 32]), true);
    p.reload();
    p.wait();
    let c = p.protocol_offer(&|_| None);
    assert!(
        c.registries[1].failed && c.registries[1].status.contains("(last list kept)"),
        "{:?}",
        c.registries[1]
    );
    assert_eq!(rows(&c).len(), 2);
    assert!(registries_toml(&roots).contains(&their_key.public().hex()));
    // and across a start: the list kept beside the die cache, its status without the read time
    let mut again = fresh();
    again.reload();
    again.wait();
    let c = again.protocol_offer(&|_| None);
    let s = &c.registries[1].status;
    assert!(
        c.registries[1].failed && s.ends_with(" (last list kept)") && !s.contains(" UTC"),
        "{s}"
    );
    assert_eq!(rows(&c).len(), 2);

    // turned off: nothing of it listed
    change(
        &mut again,
        &RegistryChange::Enable {
            id: second.clone(),
            enabled: false,
        },
    );
    again.wait();
    let c = again.protocol_offer(&|_| None);
    assert_eq!(c.registries[1].status, "off");
    assert_eq!(rows(&c).iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), [a.as_str()]);
    // moved first: its image by that id is the one listed, ngfxe's skipped
    change(
        &mut again,
        &RegistryChange::Move {
            id: third.clone(),
            to: 0,
        },
    );
    again.wait();
    let c = again.protocol_offer(&|_| None);
    assert_eq!(c.registries[0].id, third);
    assert_eq!(names(&rows(&c)[0]), ["third"]);
    assert!(c.registries[1].status.contains("1 skipped"), "{:?}", c.registries[1]);
    // removed; ngfxe's own is not
    change(&mut again, &RegistryChange::Remove { id: third.clone() });
    again.wait();
    assert_eq!(again.protocol_offer(&|_| None).registries.len(), 2);
    change(&mut again, &RegistryChange::Remove { id: "ngfxe".into() });
    again.wait();
    let c = again.protocol_offer(&|_| None);
    assert!(
        c.error
            .as_deref()
            .is_some_and(|e| e.contains("turned off, not removed")),
        "{c:?}"
    );
}
