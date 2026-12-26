// SPDX-License-Identifier: MPL-2.0

//! The desktop app's launcher model over its folders, headless (`ngfxe_app_shell::native::{images, launch, folders}`,
//! `ngfxe_app_model::{options, recent}`). The phone runs in the same process, so no command line is quoted.

use std::path::Path;

use ngfxe_app_model::options::{BatteryChoice, CameraChoice, PhoneOptions, SimChoice};
use ngfxe_app_model::recent::{RECENT_MAX, Recent};
use ngfxe_app_shell::native::folders::{PhoneDir, Roots, write_atomic};
use ngfxe_app_shell::native::images::{identify, scan_cache};
use ngfxe_app_shell::native::launch::plan;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::factory::rev_number;
use ngfxe_emu_proto::options::ImageSource;
use ngfxe_emu_spec::spec::parse_listen;
use ngfxe_testkit::scratch::TempDir;

/// Writes a synthetic MCU image (the header's end pointer, the entry branch, the identity block).
fn write_image(path: &Path, ident: Option<&str>, size: u32) {
    let img = ngfxe_tests::premade::mcu_image(size, ident.as_slice());
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(path, img).unwrap();
}

/// A synthetic MCU image with an identity block resolves to the catalogue's board for its product; one without, one
/// nothing pairs with, and a file that is not an image are refused with the runner's reason. A die cache's current die
/// is each build's newest revision's.
#[test]
fn images_are_identified_as_the_machine_identifies_them() {
    let scratch = TempDir::new("desktop-folders-identify").expect("a scratch directory");
    let d = scratch.path();
    let p = d.join("image.bin");
    write_image(&p, Some("V t0.01\n23-09-26\nRH-20\n(test)"), 0x2000);
    let img = identify(&p);
    assert!(img.ok, "{}", img.why);
    assert!(!img.whole_die, "an MCU image: --firmware");
    assert_eq!(
        (img.product.as_str(), img.version.as_str(), img.date.as_str()),
        ("RH-20", "t0.01", "23-09-26")
    );
    let m = img.machine.as_ref().unwrap();
    assert_eq!(m.board_id, "rh20-0901");
    assert!(!m.silicon.is_empty() && !m.companion.is_empty());
    assert!(m.face.names.len() >= 20);

    write_image(&p, None, 0x2000); // no identity block
    let img = identify(&p);
    assert!(!img.ok && img.why.contains("no identity block"), "{}", img.why);

    write_image(&p, Some("V 1.00\n01-01-05\nXX-99\n(test)"), 0x2000); // nothing pairs with it
    let img = identify(&p);
    assert!(!img.ok && !img.why.is_empty());

    std::fs::write(&p, "hello").unwrap(); // not an image at all
    let img = identify(&p);
    assert!(!img.ok && img.why.contains("not a phone image"), "{}", img.why);
    std::fs::remove_file(&p).unwrap();
    assert_eq!(identify(&p).why, "cannot be read");

    // the cache's shape: <dir>/<build>/final.nor, named by the build
    let cache = d.join("cache");
    let b = cache.join("zz-build");
    let n = b.join("final.nor");
    write_image(&n, Some("V t0.02\n24-09-26\nRM-37\n(test)"), 0x3000);
    let found = scan_cache(&cache);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "zz-build");
    assert!(found[0].from_cache && found[0].ok, "{}", found[0].why);
    assert_eq!(found[0].machine.as_ref().unwrap().board_id, "rm37");
    assert!(in_cache(&cache, &n));

    // from factory revision 3 on, <dir>/<build>/r<N>/final.nor: the newest revision's die is the build's, named by
    // the build, and the older die beside it is not
    let r3n = b.join("r3").join("final.nor");
    let r12n = b.join("r12").join("final.nor");
    std::fs::create_dir_all(b.join("r12")).unwrap();
    write_image(&r3n, Some("V t0.03\n24-09-26\nRM-37\n(test)"), 0x3000);
    let found = scan_cache(&cache);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, r3n, "not the older one");
    assert_eq!(found[0].name, "zz-build", "not r3");
    assert_eq!(found[0].version, "t0.03");
    assert!(found[0].from_cache && found[0].ok);
    assert!(in_cache(&cache, &r3n));
    // the highest revision wins, by number: r12 over r3
    write_image(&r12n, Some("V t0.12\n24-09-26\nRM-37\n(test)"), 0x3000);
    let found = scan_cache(&cache);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, r12n);
    assert_eq!(found[0].name, "zz-build");
    // a die outside the cache, and a file not named final.nor
    assert!(!in_cache(&cache, &d.join("final.nor")));
    assert!(!in_cache(&cache, &p));
}

/// Whether `path` is a die of the cache `cache`, in either of its layouts: `<cache>/<build>/final.nor`, or
/// `<cache>/<build>/r<N>/final.nor` from factory revision 3 on.
fn in_cache(cache: &Path, path: &Path) -> bool {
    let is_final = path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("final.nor"));
    let dir = path.parent();
    let build = match dir.and_then(Path::file_name) {
        Some(n) if rev_number(&n.to_string_lossy()).is_some() => dir.and_then(Path::parent),
        _ => dir,
    };
    is_final && build.and_then(Path::parent) == Some(cache)
}

fn image(path: &Path) -> HostPath {
    HostPath(path.display().to_string())
}

/// The chosen image is only ever read (with its state kept, the session starts from the phone's own die once there is
/// one); every option becomes the field its flag fills; a board without a camera, IrDA or a battery pack gets those
/// options left out with a note each; options that do not check are refused before a session sees them.
#[test]
fn the_session_options_a_phone_runs_with() {
    let scratch = TempDir::new("desktop-folders-args").expect("a scratch directory");
    let d = scratch.path();
    let p = d.join("my build").join("final.nor");
    write_image(&p, Some("V a4.08\n23-09-26\nRH-20\n(test)"), 0x2000);
    let mut img = identify(&p);
    assert!(img.ok, "{}", img.why);
    img.whole_die = true; // as the board's whole die
    let roots = Roots::under(d);
    let slug = img.slug();
    assert!(slug.starts_with("RH-20-a4.08-") && slug.len() == 20, "{slug}");
    let dir = PhoneDir::of(&roots, &slug);
    let mut o = PhoneOptions::default();

    // state kept, no die yet: the image is read, the phone's own backup domain kept
    let l = plan(&img, &o, &dir).unwrap();
    assert_eq!(l.options.media.image, Some(ImageSource::Flash(image(&p))));
    assert_eq!(l.options.rtc.file, Some(image(&dir.rtc())));
    assert!(l.keeps() && !l.from_kept_die);
    assert!(l.options.run.interactive);
    assert!(l.options.net.cell.on && l.options.sim.spec == "full" && !l.options.outputs.mute);
    assert_eq!(l.options.battery.cell, None);
    assert_eq!(l.options.camera.scene, None);
    assert!(l.options.media.nor_out.is_none(), "the image is never an output");

    // with a die kept: the session starts from it
    write_atomic(&dir.die(), b"die").unwrap();
    let l = plan(&img, &o, &dir).unwrap();
    assert_eq!(l.options.media.image, Some(ImageSource::Flash(image(&dir.die()))));
    assert!(l.from_kept_die);

    // not kept: the image alone, nothing written
    o.keep_state = false;
    o.network = false;
    o.sim = SimChoice::Pin;
    o.pin = "4321".into();
    o.battery = BatteryChoice::Cell;
    o.battery_percent = 35;
    o.camera = CameraChoice::None;
    o.sound = false;
    let l = plan(&img, &o, &dir).unwrap();
    assert_eq!(l.options.media.image, Some(ImageSource::Flash(image(&p))));
    assert!(l.options.rtc.file.is_none() && l.options.keep.is_none() && !l.keeps());
    assert!(!l.options.net.cell.on);
    assert_eq!(l.options.sim.spec, "full:4321");
    assert_eq!(l.options.battery.cell.as_deref(), Some("35"));
    assert_eq!(l.options.camera.scene.as_deref(), Some("none"), "RH-20 has a camera");
    assert!(l.options.outputs.mute);
    o.network = true;
    o.network_name = "My Cell".into();
    o.sim = SimChoice::None;
    let l = plan(&img, &o, &dir).unwrap();
    assert_eq!(l.options.net.cell.name, "My Cell");
    assert_eq!(l.options.sim.spec, "none");

    // an MCU image goes to --firmware
    img.whole_die = false;
    let l = plan(&img, &o, &dir).unwrap();
    assert_eq!(l.options.media.image, Some(ImageSource::Firmware(image(&p))));

    o.sim = SimChoice::Pin;
    o.pin = "12a".into();
    assert!(o.check(|_| true).unwrap().contains("PIN"));
    assert!(plan(&img, &o, &dir).is_err());
    o.pin = "1234".into();
    o.network_name = "a,b".into();
    assert!(o.check(|_| true).unwrap().contains("comma"));
    o.network_name.clear();
    o.camera = CameraChoice::File;
    o.camera_file = d.join("no-such-picture.png").display().to_string();
    assert!(o.check(|p| Path::new(p).is_file()).unwrap().contains("does not exist"));
    o.camera = CameraChoice::Pattern;
    assert_eq!(o.check(|_| true), None);

    // this board has a camera, IrDA and a pack; a board without them gets each option left out with a note
    o.ir_tcp = "5001".into();
    let l = plan(&img, &o, &dir).unwrap();
    assert!(l.notes.is_empty(), "{:?}", l.notes);
    assert_eq!(l.options.links.ir_tcp.as_deref(), Some("5001"));
    let mut bare = img.clone();
    let m = bare.machine.as_mut().unwrap();
    m.traits.camera = false;
    m.traits.ir = false;
    m.traits.battery_pack = false;
    o.camera = CameraChoice::File;
    o.camera_file = d.join("no-such-picture.png").display().to_string();
    let l = plan(&bare, &o, &dir).unwrap();
    assert_eq!(l.notes.len(), 3, "{:?}", l.notes);
    assert!(l.notes[0].contains("no camera") && l.notes[1].contains("no IrDA"));
    assert!(l.options.links.ir_tcp.is_none() && l.options.camera.scene.is_none() && l.options.battery.cell.is_none());
}

/// A phone's options and the recent list (newest first, at most `RECENT_MAX`) survive a save and a load.
#[test]
fn options_and_the_recent_list_survive_a_save_and_a_load() {
    let scratch = TempDir::new("desktop-folders-persist").expect("a scratch directory");
    let d = scratch.path();
    let dir = PhoneDir::new(d.join("phone"));
    let o = PhoneOptions {
        keep_state: false,
        network: false,
        network_name: "Cell X".into(),
        sim: SimChoice::None,
        battery: BatteryChoice::Cell,
        battery_percent: 12,
        camera: CameraChoice::File,
        camera_file: r"C:\pics\a b.png".into(),
        sound: false,
        scale: 5,
        ..PhoneOptions::default()
    };
    dir.save_options(&o).unwrap();
    assert_eq!(dir.options(&PhoneOptions::default()), o);
    std::fs::remove_file(dir.options_path()).unwrap();
    assert_eq!(dir.options(&o), o, "none: kept as it was");

    let path = d.join("gui.toml");
    let mut r = Recent::from_toml("");
    assert!(r.recent.is_empty());
    for i in 0..RECENT_MAX + 3 {
        r.add(&format!(r"C:\img\{i}.nor"), true);
    }
    assert_eq!(r.recent.len(), RECENT_MAX);
    assert_eq!(r.recent[0], r"C:\img\12.nor", "newest first");
    r.add(r"C:\img\5.nor", true);
    assert_eq!(r.recent[0], r"C:\img\5.nor", "again: moves to the top");
    assert_eq!(r.recent.len(), RECENT_MAX);
    r.remove(r"C:\img\12.nor", true);
    assert_eq!(r.recent.len(), RECENT_MAX - 1);
    r.defaults = o;
    write_atomic(&path, r.to_toml().as_bytes()).unwrap();
    let back = Recent::from_toml(&std::fs::read_to_string(&path).unwrap());
    assert_eq!(back.recent.len(), r.recent.len());
    assert_eq!(back.recent[0], r.recent[0]);
    assert!(back.defaults.scale == 5 && !back.defaults.sound);
}

/// Every host link address the launcher's check takes (`PhoneOptions::check`) is one the session reads
/// (`parse_listen`). The launcher takes only canonical spellings, so it refuses some the session would read (white
/// space, a sign, an octet with a leading zero), never the other way round.
#[test]
fn a_link_address_the_launcher_takes_is_one_the_session_reads() {
    let corpus = [
        "0",
        "80",
        "5555",
        "05555",
        "65535",
        "65536",
        "70000",
        "999999",
        "-1",
        "+80",
        " 80",
        "80 ",
        "80x",
        "0x50",
        "1e3",
        "localhost:5555",
        "localhost:",
        "*:5556",
        "*:",
        "0.0.0.0:80",
        "127.0.0.1:1",
        "10.0.0.1:0",
        "1.2.3.4:80",
        "1.2.3.4: +80",
        " 1.2.3.4:80",
        "01.2.3.4:80",
        "1.2.3.4 :80",
        "1.2.3:80",
        "1.2.3.4.5:80",
        "1.2.3.256:80",
        "1.2.3.4x:80",
        "256.1.1.1:80",
        "a:80",
        "host:5555",
        ":80",
        "5555:",
        "::1",
        "[::1]:80",
        "x",
    ];
    // an empty address is no link at all, which the check takes and no session listens on
    let takes = |s: &str| {
        PhoneOptions {
            fbus_tcp: s.into(),
            ..PhoneOptions::default()
        }
        .check(|_| true)
        .is_none()
    };
    let taken: Vec<&str> = corpus.into_iter().filter(|s| takes(s)).collect();
    for s in &taken {
        assert!(
            parse_listen(s).is_some(),
            "the launcher takes {s:?} and the session refuses it"
        );
    }
    assert_eq!(
        taken,
        [
            "0",
            "80",
            "5555",
            "05555",
            "65535",
            "localhost:5555",
            "*:5556",
            "0.0.0.0:80",
            "127.0.0.1:1",
            "10.0.0.1:0",
            "1.2.3.4:80"
        ]
    );
    // the session's own spellings the launcher leaves out
    for s in ["+80", " 80", "1.2.3.4: +80", " 1.2.3.4:80", "01.2.3.4:80"] {
        assert!(parse_listen(s).is_some() && !takes(s), "{s:?}");
    }
}
