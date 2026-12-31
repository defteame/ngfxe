// SPDX-License-Identifier: MPL-2.0

//! The desktop app end to end: the shell (`ngfxe-desktop` with its `test-host` feature) driven in WebView2 over the
//! DevTools Protocol by `src/emulator/apps/ngfxe-app-ui/test/desktop-e2e.mjs`; each test names the scenes it runs. The
//! data folder is scratch, its die cache holding a family A die (RH-20 04.08) and a family B die (RM-37 03.10). The
//! shell's `test_host` answers dialogs, drags and the window's close for the page; every file a test hands it is made
//! here, outside the repository.
//!
//! Nobody at the computer notices a run, so it needs no quiet hour: node and all it starts are on a Windows desktop of
//! their own (`ngfxe_testkit::own_desktop`: no window on the screen, no focus taken), and the test host's phones and its
//! web view play silence. On that desktop the page has the focus and draws at the rate it does on the shown one.
//!
//! Each test skips loudly without its inputs: the shell (`NGFXE_DESKTOP_EXE`, built by `cargo xtask validate`'s
//! desktop step or by `cargo build -p ngfxe-desktop --features test-host` with `NGFXE_DESKTOP_APP`), WebView2
//! (Windows), Node (`NGFXE_NODE`), the dies (`ngfxe_testkit::corpus::die_or_why`; the editor tests need none) and, for
//! the installer build, the firmware roots (`NGFXE_FIRMWARES`). `NGFXE_CONTENT_KEEP` names a folder to keep screens in.

use std::path::{Path, PathBuf};

use ngfxe_testkit::own_desktop;
use ngfxe_testkit::trial::say;
use ngfxe_tests::skip::skip;

use ngfxe_host::wav;
use ngfxe_testkit::corpus::repo_root;
use ngfxe_tests::library;
use ngfxe_tests::premade;
use ngfxe_tests::skin_views;
use ngfxe_tests::web::exe_or_skip;
use ngfxe_tests::web::free_port;
use ngfxe_tests::web::game_jar;
use ngfxe_tests::web::node_or_skip;
use ngfxe_tests::web::webview2_or_skip;

/// The family A (RH-20) and family B (RM-37) builds.
const A: &str = "rh20-0408";
const B: &str = "rm37-0310";

/// What a test's shell runs over.
struct Inputs {
    exe: PathBuf,
    node: String,
    /// The scratch folder (removed after).
    root: PathBuf,
    /// The shell's `--data`.
    data: PathBuf,
    /// The family A die in the cache (none for a test of no die).
    die_a: Option<PathBuf>,
}

/// Copies a die into `cache` as a die cache holds it: `<build>/r<N>/final.nor`, with its stamp beside.
fn cache_copy(cache: &Path, build: &str, die: &Path) {
    let rev = die
        .parent()
        .and_then(Path::file_name)
        .map_or_else(|| "r1".to_owned(), |n| n.to_string_lossy().into_owned());
    let to = cache.join(build).join(rev);
    std::fs::create_dir_all(&to).expect("the cache's folder");
    std::fs::copy(die, to.join("final.nor")).expect("the die copied");
    if let Some(stamp) = die.parent().map(|d| d.join("stamp.json"))
        && stamp.is_file()
    {
        std::fs::copy(&stamp, to.join("stamp.json")).expect("the stamp copied");
    }
}

/// A test's inputs, its data folder made and both dies copied into its die cache, or a loud skip.
fn inputs(test: &str, name: &str) -> Option<Inputs> {
    inputs_with(test, name, true)
}

/// [`inputs`], with the dies only when `dies`.
fn inputs_with(test: &str, name: &str, dies: bool) -> Option<Inputs> {
    let exe = exe_or_skip(test, "NGFXE_DESKTOP_EXE", "desktop shell")?;
    let webview = webview2_or_skip(test)?;
    let node = node_or_skip(test)?;
    let both = if dies {
        Some((ngfxe_tests::die_or_skip(test, A)?, ngfxe_tests::die_or_skip(test, B)?))
    } else {
        None
    };
    // removed by `remove`, which waits for the web view's helpers to let go of it
    let root = ngfxe_testkit::scratch::fresh_dir(&format!("desktop-{name}")).expect("a scratch folder");
    let data = root.join("desk");
    std::fs::create_dir_all(&data).expect("the data folder");
    if let Some((die_a, die_b)) = &both {
        for (build, die) in [(A, die_a), (B, die_b)] {
            cache_copy(&data.join("dies"), build, die);
        }
    }
    say(&format!("{test}: WebView2 {webview}, the shell {}", exe.display()));
    Some(Inputs {
        exe,
        node,
        root,
        data,
        die_a: both.map(|(a, _)| a),
    })
}

/// Removes a test's scratch folder, retrying while WebView2's helpers still hold its profile after the shell exits.
fn remove(root: &Path) {
    for _ in 0..40 {
        if std::fs::remove_dir_all(root).is_ok() || !root.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

/// Runs `desktop-e2e.mjs TEST…` over `inp` and returns each test's JSON line, asserting that each passed and that the
/// window was closed as a person closes it.
fn e2e(test: &str, inp: &Inputs, extra: &[String], tests: &[&str]) -> Vec<serde_json::Value> {
    let script = repo_root().join("src/emulator/apps/ngfxe-app-ui/test/desktop-e2e.mjs");
    let port = free_port().to_string();
    let out = own_desktop::command(&repo_root(), &inp.node)
        .arg(&script)
        .args(["--exe", &inp.exe.display().to_string()])
        .args(["--data", &inp.data.display().to_string()])
        .args(["--port", &port, "--a", A, "--b", B])
        .args(extra)
        .args(tests)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<serde_json::Value> = text
        .lines()
        .filter(|l| l.starts_with('{'))
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect();
    for l in &lines {
        say(&format!("{test}: {l}"));
    }
    let results: Vec<serde_json::Value> = lines.iter().filter(|l| l.get("test").is_some()).cloned().collect();
    assert_eq!(
        results.len(),
        tests.len(),
        "{test}: a result per test from desktop-e2e.mjs; stdout {text}; stderr {}",
        String::from_utf8_lossy(&out.stderr)
    );
    for r in &results {
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
    let summary = lines.iter().find(|l| l.get("summary").is_some()).expect("a summary");
    assert_eq!(
        summary["summary"]["closed"], true,
        "{test}: the window closed as a person closes it: {summary}"
    );
    results
}

/// A PNG of `pixels`.
fn png_of(w: u32, h: u32, colour: png::ColorType, pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(colour);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()
            .expect("a PNG header")
            .write_image_data(pixels)
            .expect("a PNG");
    }
    out
}

/// A second of a 440 Hz tone as a mono 16-bit 16 kHz WAV (a microphone's file), synthesised here.
fn tone_wav() -> Vec<u8> {
    let n = 16_000u32;
    let mut w = Vec::with_capacity(wav::HEADER_LEN + n as usize * 2);
    w.extend_from_slice(&wav::header(16_000, u64::from(n)));
    for i in 0..n {
        // a sawtooth: integer arithmetic, no float functions (the machine's float rule holds in tests too)
        let v = i32::try_from((i * 440) % 16_000).unwrap_or(0) - 8_000;
        w.extend_from_slice(&i16::try_from(v).unwrap_or(0).to_le_bytes());
    }
    w
}

/// `--shots` into `NGFXE_CONTENT_KEEP`, or nothing when it is unset.
fn shots(name: &str) -> Vec<String> {
    std::env::var_os("NGFXE_CONTENT_KEEP").map_or_else(Vec::new, |k| {
        vec![
            "--shots".to_owned(),
            PathBuf::from(k).join(format!("desktop-{name}")).display().to_string(),
        ]
    })
}

/// A phone end to end (`launcher`, `window`, `phone`, `dialogs`, `skin`, `close`): Home with no privacy notice; a phone
/// made, configured, started and stopped with its memory; the window's title and themes, minimum 640 × 560; keys, a
/// held key, and the mouse and a finger holding two keys at once; the stage, the status bar and the menu's six
/// sections; a snapshot, a screenshot, the command palette; links out handed to the host's opener; each host dialog;
/// the test skin's views worn, kept across a restart and deleted. Closing while the phone runs opens Stop's dialog
/// (four choices, the recommended one first and focused): Cancel keeps both, Stop stops the phone and the shell exits.
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn the_desktop_app_runs_a_phone_end_to_end() {
    let test = "desktop_app::the_desktop_app_runs_a_phone_end_to_end";
    let Some(inp) = inputs(test, "phone") else { return };
    // the files the dialogs are answered with, outside the data folder
    let files = inp.root.join("files");
    std::fs::create_dir_all(&files).expect("a scratch folder");
    // a loose image and a second die cache, of synthetic dies so they are listed by path, not as cached builds
    let image = files.join("elsewhere.nor");
    std::fs::write(&image, premade::synthetic_die(1 << 20, 5)).expect("the image");
    let cache = files.join("another-cache");
    let cached = cache.join("zz-synthetic").join("r1");
    std::fs::create_dir_all(&cached).expect("the cache's folder");
    std::fs::write(cached.join("final.nor"), premade::synthetic_die(1 << 20, 9)).expect("the cache's die");
    let picture = files.join("scene.png");
    let mut rgb = Vec::with_capacity(160 * 120 * 3);
    for y in 0..120u32 {
        for x in 0..160u32 {
            rgb.extend_from_slice(&[(x * 255 / 159) as u8, (y * 255 / 119) as u8, 128]);
        }
    }
    std::fs::write(&picture, png_of(160, 120, png::ColorType::Rgb, &rgb)).expect("the picture");
    let wav = files.join("tone.wav");
    std::fs::write(&wav, tone_wav()).expect("the WAV");
    let skin = skin_views::four_views(&files, "desktop_app.rs");
    let out = inp.root.join("out");
    let s = |p: &Path| p.display().to_string();
    let extra = vec![
        "--image".to_owned(),
        s(&image),
        "--cache".to_owned(),
        s(&cache),
        "--picture".to_owned(),
        s(&picture),
        "--wav".to_owned(),
        s(&wav),
        "--out".to_owned(),
        s(&out),
        "--skin".to_owned(),
        s(&skin),
    ];
    let r = e2e(
        test,
        &inp,
        &extra,
        &["launcher", "window", "phone", "dialogs", "skin", "close"],
    );
    // Export phone's zip: the kept die and its clock
    assert!(
        r[3]["export"]
            .as_array()
            .is_some_and(|n| n.iter().any(|e| e.as_str().is_some_and(|e| e.ends_with("rtc.txt")))),
        "{test}: {}",
        r[3]
    );
    remove(&inp.root);
}

/// An exported phone's zip, taken back as a GUID with no extension or as `my phone backup.zip`, picked or dropped,
/// always comes back as A's phone with its memory, never as a flash image (`import-names`).
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn an_exported_phone_s_zip_comes_back_under_any_name_in_the_desktop_app() {
    let test = "desktop_app::an_exported_phone_s_zip_comes_back_under_any_name_in_the_desktop_app";
    let Some(inp) = inputs(test, "import-names") else {
        return;
    };
    let out = inp.root.join("out");
    let r = e2e(
        test,
        &inp,
        &["--out".to_owned(), out.display().to_string()],
        &["import-names"],
    );
    assert_eq!(
        r[0]["checks"]["each_back_with_its_memory"], true,
        "{test}: the zip under another name not taken in as the phone: {}",
        r[0]
    );
    remove(&inp.root);
}

/// *Export flash image…* on a model's page, written where the save dialog is answered (`export-image`): A's image one
/// file as kept. With the 6230's die and its NAND in the cache, copied in when the corpus holds them, and a shell that
/// runs it (built with `tiku`): two files with one name, each as kept, taken back together as one image with its NAND,
/// a phone of it running; a snapshot's flash image the same way.
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn an_image_goes_out_where_the_dialog_says_and_comes_back_in_the_desktop_app() {
    let test = "desktop_app::an_image_goes_out_where_the_dialog_says_and_comes_back_in_the_desktop_app";
    let Some(inp) = inputs(test, "export-image") else {
        return;
    };
    // the 6230's die with its NAND beside it, where the corpus has both
    if let Ok(die) = ngfxe_testkit::corpus::die_or_why("rh12-v0550")
        && die.with_extension("nand").is_file()
    {
        let cache = inp.data.join("dies");
        cache_copy(&cache, "rh12-v0550", &die);
        let rev = die.parent().and_then(Path::file_name).expect("the die's revision");
        let to = cache.join("rh12-v0550").join(rev).join("final.nand");
        std::fs::copy(die.with_extension("nand"), to).expect("the NAND copied");
    }
    let out = inp.root.join("out");
    let r = e2e(
        test,
        &inp,
        &["--out".to_owned(), out.display().to_string()],
        &["export-image"],
    );
    assert_eq!(r[0]["checks"]["one_file_as_kept"], true, "{test}: {}", r[0]);
    remove(&inp.root);
}

/// Content installs over the emulated cable by *Install content…* and runs; the drop overlay shows while files are
/// over the window. Drop a game on the running phone, then a phone folder on Home (`content`, `drag`).
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn content_installs_by_its_dialog_and_by_a_drag_in_the_desktop_app() {
    let test = "desktop_app::content_installs_by_its_dialog_and_by_a_drag_in_the_desktop_app";
    let Some(inp) = inputs(test, "content") else { return };
    let files = inp.root.join("files");
    std::fs::create_dir_all(&files).expect("a scratch folder");
    let jar = game_jar(&files, "NgDesk", 0x00FF_00FF);
    let jar2 = game_jar(&files, "NgDrag", 0x0000_FF00);
    // a phone folder (a copy of A's die and its `image.stamp`), dropped on Home after the second game
    let folder = files.join("drag-phone");
    std::fs::create_dir_all(folder.join("media")).expect("the phone folder");
    let die_a = inp.die_a.as_ref().expect("the family A die");
    std::fs::copy(die_a, folder.join("media").join("upp.nor")).expect("the die copied");
    std::fs::write(
        folder.join("image.stamp"),
        "imported_from = \"an earlier import (the test's)\"\n",
    )
    .expect("the record written");
    let s = |p: &Path| p.display().to_string();
    let mut extra = vec![
        "--jar".to_owned(),
        s(&jar),
        "--jar2".to_owned(),
        s(&jar2),
        "--folder".to_owned(),
        s(&folder),
    ];
    extra.extend(shots("content"));
    let r = e2e(test, &inp, &extra, &["content", "drag"]);
    assert_eq!(r[0]["cable"], true, "{test}: over the cable: {}", r[0]);
    remove(&inp.root);
}

/// Pre-built images from a local registry (`images`): in a new app ngfxe's registry is off, asks nothing and offers
/// its banner; a registry added in *Settings › Registries…* is kept in `registries.toml`; the banner's *Enable*
/// turns ngfxe's on; *Download and start* fetches an image into the die cache and opens the new phone's dialog.
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn premade_images_come_from_a_local_server_into_the_desktop_app() {
    let test = "desktop_app::premade_images_come_from_a_local_server_into_the_desktop_app";
    let Some(inp) = inputs(test, "images") else { return };
    // a synthetic die published (no firmware), served by a test-only static server at `/images/`
    let images = inp.root.join("images");
    let good = premade::publish(&images, "zz-premade-d", &premade::synthetic_die(1 << 20, 23));
    // beside it one of the lay the app runs its 6230 by, a NAND next to its NOR: an entry of the registry's part
    let (build, lay) = ("zz-premade-p", ("dct4-tiku", premade::pair_of_lay("dct4-tiku")));
    let (die, nand) = (premade::synthetic_die(1 << 18, 29), vec![0x5Au8; 0x4200]);
    let part = premade::publish_laid(&images, build, &premade::PublishedAs::default(), &die, &nand, lay);
    let url = format!("{}/images/", premade::serve(None, &images));
    let mut extra = vec!["--images".to_owned(), url, "--good".to_owned(), good];
    extra.extend(["--part".to_owned(), part]);
    extra.extend(shots("images"));
    let _ = e2e(test, &inp, &extra, &["images"]);
    // both files of the part's image, where the factory puts them
    let nor = inp.data.join("dies").join(ngfxe_emu_factory::die_path(build));
    for (at, bytes) in [(nor.with_file_name("final.nand"), nand), (nor, die)] {
        assert!(std::fs::read(&at).is_ok_and(|b| b == bytes), "{test}: {}", at.display());
    }
    remove(&inp.root);
}

/// A phone built from RH-20 04.08's installer alone, without a `.pm` (`build`): the desktop's core builds the pinned
/// image (`rh20-0408-bare`), shown as identical to the tested image, and a phone of it starts to the idle screen.
#[test]
#[ignore = "gate: the desktop shell, WebView2, the dies and the firmware roots (cargo xtask validate --tier default)"]
fn a_phone_is_built_from_the_installer_alone_in_the_desktop_app() {
    use ngfxe_testkit::{Corpus, Root};
    let test = "desktop_app::a_phone_is_built_from_the_installer_alone_in_the_desktop_app";
    if let Err(why) = library::held() {
        return skip(test, &why);
    }
    let r = library::recipes()
        .into_iter()
        .find(|r| r.build == A)
        .expect("the family A build's recipe");
    let Some(f) = Corpus::open(Root::Firmwares).ok().flatten() else {
        return skip(test, "NGFXE_FIRMWARES (a package's installer)");
    };
    if !f.has(&r.installer) {
        return skip(test, &format!("the roots lack {}", r.installer));
    }
    let Some(inp) = inputs(test, "build") else { return };
    // the installer as a person has it, outside the data folder
    let files = inp.root.join("files");
    std::fs::create_dir_all(&files).expect("a scratch folder");
    let from = f.path(&r.installer);
    let installer = files.join(from.file_name().expect("the installer's name"));
    std::fs::copy(&from, &installer).expect("the installer copied");
    let mut extra = vec!["--installer".to_owned(), installer.display().to_string()];
    extra.extend(shots("build"));
    let out = e2e(test, &inp, &extra, &["build"]);
    // the card's variants: as many as the factory lists of the installer
    let name = from
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let bytes = std::fs::read(&from).expect("the installer reads");
    let listed = ngfxe_emu_factory::personal::offers(A, &[(name, bytes)]).map_or(0, |o| o.len() as u64);
    assert_eq!(
        out[0]["variants"]["count"], listed,
        "{test}: the card's variants: {}",
        out[0]
    );
    let die = ngfxe_emu_factory::die_path(&ngfxe_catalogue::ids::die_id(A, ngfxe_desc::PmSource::Bare));
    let built = inp.data.join("dies").join(&die);
    assert!(built.is_file(), "{test}: {} built: {}", built.display(), out[0]);
    assert_eq!(
        std::fs::read_to_string(built.with_file_name("origin"))
            .map(|s| s.trim().to_owned())
            .ok(),
        Some("built".to_owned()),
        "{test}"
    );
    remove(&inp.root);
}

/// The camera is asked for only when the phone uses it (`media`, `close`): nothing at power-up or idle; the viewfinder
/// shows the app's prompt (Allow, Test card); Allow opens OBS Virtual Camera where the host has it, let go after the
/// red key, else the test card stays.
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn the_desktop_app_asks_for_the_camera_when_the_phone_uses_it() {
    let test = "desktop_app::the_desktop_app_asks_for_the_camera_when_the_phone_uses_it";
    let Some(inp) = inputs(test, "media") else { return };
    // the host's camera is held for the scene, as by every test that opens it
    let held = ngfxe_testkit::device::hold("obs-virtual-camera", ngfxe_testkit::device::WAIT)
        .unwrap_or_else(|e| panic!("{test}: {e}"));
    let r = e2e(test, &inp, &[], &["media", "close"]);
    drop(held);
    assert_eq!(
        r[0]["card"],
        serde_json::json!(["CAMERA", "WAITING FOR", "PERMISSION"]),
        "{test}: {}",
        r[0]
    );
    remove(&inp.root);
}

/// Both DSP modes on both families (`dsp`): each chosen in the configuration and kept in `dsp.toml`; each build starts,
/// draws, takes a key and plays sound.
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn both_dsp_modes_run_on_both_families_in_the_desktop_app() {
    let test = "desktop_app::both_dsp_modes_run_on_both_families_in_the_desktop_app";
    let Some(inp) = inputs(test, "dsp") else { return };
    let r = e2e(test, &inp, &[], &["dsp"]);
    assert_eq!(r[0]["runs"].as_array().map(Vec::len), Some(4), "{test}: {}", r[0]);
    remove(&inp.root);
}

/// A message Tauri's channel loses (its number taken, never delivered) holds nothing back (`lost`): the test host drops
/// the next skin picture, the page keeps hearing the core, asks for the picture again and shows it.
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn a_message_the_channel_loses_holds_nothing_back_in_the_desktop_app() {
    let test = "desktop_app::a_message_the_channel_loses_holds_nothing_back_in_the_desktop_app";
    let Some(inp) = inputs(test, "lost") else { return };
    let files = inp.root.join("files");
    std::fs::create_dir_all(&files).expect("a scratch folder");
    let skin = skin_views::four_views(&files, "desktop_app.rs");
    let _ = e2e(
        test,
        &inp,
        &["--skin".to_owned(), skin.display().to_string()],
        &["lost"],
    );
    remove(&inp.root);
}

/// The Skins page round-trips a skin byte for byte: imported, exported, deleted, the export imported and exported
/// again; a duplicated built-in skin (offered as `<id>-copy`) exports the pictures the page serves (`skin-library`).
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn the_skin_library_round_trips_a_package_byte_exact_in_the_desktop_app() {
    let test = "desktop_app::the_skin_library_round_trips_a_package_byte_exact_in_the_desktop_app";
    let Some(inp) = inputs(test, "skins") else { return };
    let files = inp.root.join("files");
    std::fs::create_dir_all(&files).expect("a scratch folder");
    let skin = skin_views::four_views(&files, "desktop_app.rs");
    let _ = e2e(
        test,
        &inp,
        &[
            "--skin".to_owned(),
            skin.display().to_string(),
            "--out".to_owned(),
            files.display().to_string(),
        ],
        &["skin-library"],
    );
    remove(&inp.root);
}

/// Runs skin editor scenes (`skin-editor-scenes.mjs`) in the app's window with no die, exports and imports through the
/// host's dialogs. Screens go to `NGFXE_CONTENT_KEEP` (`desktop-editor-<name>`), else to the scratch folder.
fn editor_scenes(test: &str, name: &str, scenes: &[&str]) {
    let Some(inp) = inputs_with(test, &format!("editor-{name}"), false) else {
        return;
    };
    let mut extra = shots(&format!("editor-{name}"));
    if extra.is_empty() {
        extra = vec!["--shots".to_owned(), inp.root.join("shots").display().to_string()];
    }
    let _ = e2e(test, &inp, &extra, scenes);
    remove(&inp.root);
}

/// The skin editor's drawing and editing tools on the 6220's built-in skin, one scene each.
#[test]
#[ignore = "gate: the desktop shell and WebView2 (cargo xtask validate --tier default)"]
fn the_skin_editors_tools_draw_and_edit_rings_in_the_desktop_app() {
    editor_scenes(
        "desktop_app::the_skin_editors_tools_draw_and_edit_rings_in_the_desktop_app",
        "tools",
        &[
            "skin-editor-pen-polygon",
            "skin-editor-pen-smooth",
            "skin-editor-pen-toggle",
            "skin-editor-point-drag",
            "skin-editor-handle-drag",
            "skin-editor-side-bend",
            "skin-editor-side-beside-round",
            "skin-editor-radius",
            "skin-editor-delete",
            "skin-editor-undo-all",
            "skin-editor-select",
            "skin-editor-place-chain",
            "skin-editor-place-chip",
            "skin-editor-snapping",
            "skin-editor-nudges",
            "skin-editor-zoom",
        ],
    );
}

/// The skin editor's mirror mode: each edit of a key moves its partner in the same step, Delete and undo included.
#[test]
#[ignore = "gate: the desktop shell and WebView2 (cargo xtask validate --tier default)"]
fn the_skin_editors_mirror_mode_edits_both_partners_in_the_desktop_app() {
    editor_scenes(
        "desktop_app::the_skin_editors_mirror_mode_edits_both_partners_in_the_desktop_app",
        "mirror",
        &["skin-editor-mirror-mode", "skin-editor-mirror-delete"],
    );
}

/// The skin editor saves a copy and reopens it unchanged, and imports outlines from an SVG drawing (named shapes
/// replaced, the others kept, refused ones named).
#[test]
#[ignore = "gate: the desktop shell and WebView2 (cargo xtask validate --tier default)"]
fn the_skin_editor_saves_reopens_and_imports_outlines_in_the_desktop_app() {
    editor_scenes(
        "desktop_app::the_skin_editor_saves_reopens_and_imports_outlines_in_the_desktop_app",
        "file",
        &["skin-editor-save-reopen", "skin-editor-import-svg"],
    );
}

/// The skin editor's marks read on every built-in skin's front on its three grounds, and a drag on the largest view
/// keeps every frame under 25 ms.
#[test]
#[ignore = "gate: the desktop shell and WebView2 (cargo xtask validate --tier default)"]
fn the_skin_editors_marks_read_on_every_ground_and_a_drag_keeps_its_frames_in_the_desktop_app() {
    editor_scenes(
        "desktop_app::the_skin_editors_marks_read_on_every_ground_and_a_drag_keeps_its_frames_in_the_desktop_app",
        "marks",
        &["skin-editor-marks", "skin-editor-frames"],
    );
}

/// The core's bytes arrive whole when Tauri falls back to `postMessage` (`fallback`: the scene fails the IPC
/// protocol's first call, so large byte messages come as arrays of numbers): the picture shows, the screen changes, no
/// array is malformed or lost.
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn the_core_s_bytes_come_whole_on_tauri_s_post_message_way_in_the_desktop_app() {
    let test = "desktop_app::the_core_s_bytes_come_whole_on_tauri_s_post_message_way_in_the_desktop_app";
    let Some(inp) = inputs(test, "fallback") else { return };
    let files = inp.root.join("files");
    std::fs::create_dir_all(&files).expect("a scratch folder");
    let skin = skin_views::four_views(&files, "desktop_app.rs");
    let _ = e2e(
        test,
        &inp,
        &["--skin".to_owned(), skin.display().to_string()],
        &["fallback"],
    );
    remove(&inp.root);
}

/// A Pop-Port car kit set in the configuration while A's phone runs shows its icon, is back on the line after a stop
/// and a start, and pulls out cleanly (`pop-port`, `close`).
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn the_pop_port_s_accessory_is_plugged_while_it_runs_and_kept_in_the_desktop_app() {
    let test = "desktop_app::the_pop_port_s_accessory_is_plugged_while_it_runs_and_kept_in_the_desktop_app";
    let Some(inp) = inputs(test, "pop-port") else { return };
    let _ = e2e(test, &inp, &[], &["pop-port", "close"]);
    remove(&inp.root);
}

/// The FBUS and IrDA ports in a phone's configuration reach a PC tool's TCP clients on this computer (`links`).
#[test]
#[ignore = "gate: the desktop shell, WebView2 and the dies (cargo xtask validate --tier default)"]
fn the_links_reach_a_pc_tool_on_this_computer_from_the_desktop_app() {
    let test = "desktop_app::the_links_reach_a_pc_tool_on_this_computer_from_the_desktop_app";
    let Some(inp) = inputs(test, "links") else { return };
    let _ = e2e(test, &inp, &[], &["links"]);
    remove(&inp.root);
}

/// One copy of the app for each data folder: a second start brings the open window up again, minimised too, and ends;
/// one with an IMAGE says it was not started; another data folder opens beside it. A copy busy for a moment, or just
/// closing, is waited for; one that hangs, or closes too long, ends the start in words; after a killed one the next
/// start opens at once (`desktop-one-copy.mjs`).
#[test]
#[ignore = "gate: the desktop shell and WebView2 (cargo xtask validate --tier default)"]
fn a_second_start_shows_the_window_already_open_or_says_why_not_in_the_desktop_app() {
    let test = "desktop_app::a_second_start_shows_the_window_already_open_or_says_why_not_in_the_desktop_app";
    let Some(inp) = inputs_with(test, "one-copy", false) else {
        return;
    };
    let image = inp.root.join("any.nor");
    std::fs::write(&image, premade::synthetic_die(1 << 16, 3)).expect("the image");
    let s = |p: &Path| p.display().to_string();
    let out = own_desktop::command(&repo_root(), &inp.node)
        .arg(repo_root().join("src/emulator/apps/ngfxe-app-ui/test/desktop-one-copy.mjs"))
        .args(["--exe", &s(&inp.exe), "--data", &s(&inp.data), "--image", &s(&image)])
        .args(["--other", &s(&inp.root.join("other"))])
        .args(["--port", &free_port().to_string()])
        .args(["--other-port", &free_port().to_string()])
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    say(&format!("{test}: {}", text.trim()));
    assert!(
        out.status.success(),
        "{test}: stdout {text}; stderr {}",
        String::from_utf8_lossy(&out.stderr)
    );
    remove(&inp.root);
}
