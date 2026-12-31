// SPDX-License-Identifier: MPL-2.0

//! The firmware studio's desktop program end to end (`docs/architecture/apps.md#the-firmware-tools-and-their-studio`):
//! `ngfxe-fw-studio` with its `test-host` feature, driven in WebView2 over the DevTools Protocol by
//! `src/firmware-tools/apps/ngfxe-fw-studio-ui/test/studio-desktop-e2e.mjs`, over synthesised fixtures (`synth_die`)
//! in scratch folders. The program's `test_host` answers dialogs and drops for the page. It all runs on a Windows desktop
//! of its own (`ngfxe_testkit::own_desktop`), so nobody at the computer notices it.
//!
//! Skips loudly without the program (`NGFXE_STUDIO_EXE`, built by `cargo xtask validate`'s desktop step or by
//! `cargo build -p ngfxe-fw-studio --features test-host` with `NGFXE_DESKTOP_APP`), WebView2 (Windows) or Node
//! (`NGFXE_NODE`).

use ngfxe_testkit::own_desktop;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;

use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::synth::album;
use ngfxe_tests::synth_die;
use ngfxe_tests::web::exe_or_skip;
use ngfxe_tests::web::node_or_skip;
use ngfxe_tests::web::webview2_or_skip;

/// The studio program explores and exports: a deep link selects the installer's `mcu.bin`; the window's title and
/// themes follow the page, minimum 640 × 560; a die opens by *Open…* and by a drop; *Dies* lists a scratch cache; an
/// export goes through the save dialog, byte for byte, and one inside the work tree is refused; a phone's files are listed,
/// a picture of them drawn and saved, then all of them; after Quit, a second program over the same `--data` reopens the die
/// from *Open recent*.
#[test]
#[ignore = "gate: the studio program and WebView2 (cargo xtask validate --tier default)"]
fn the_studio_program_explores_and_exports_on_the_desktop() {
    let test = "the_studio_program_explores_and_exports_on_the_desktop";
    let Some(exe) = exe_or_skip(test, "NGFXE_STUDIO_EXE", "studio program") else {
        return;
    };
    let Some(webview) = webview2_or_skip(test) else { return };
    let Some(node) = node_or_skip(test) else { return };
    say(&format!("{test}: WebView2 {webview}"));
    let tmp = TempDir::new("desktop-studio").expect("a temporary folder outside the tree");
    let die = tmp.write("synthetic.nor", &synth_die::die()).expect("the die written");
    let installer = tmp
        .write("synthetic.exe", &ngfxe_testkit::synth::die::installer())
        .expect("the installer written");
    let phone = tmp.write("phone.nor", &album::album()).expect("the phone written");
    let picture = tmp.write("sunset.png", &album::sunset()).expect("its picture written");
    // the die cache as `ngfxe factory build` leaves one: `dies/<build>/r<N>/final.nor`
    let cache = tmp.path().join("cache");
    let rev = cache.join("dies").join("synth").join("r1");
    std::fs::create_dir_all(&rev).expect("the cache's folder");
    std::fs::copy(&die, rev.join("final.nor")).expect("the cache's die");
    let (data, out) = (tmp.path().join("data"), tmp.path().join("out"));
    std::fs::create_dir_all(&out).expect("the exports' folder");
    let o = own_desktop::command(&repo_root(), &node)
        .arg(repo_root().join("src/firmware-tools/apps/ngfxe-fw-studio-ui/test/studio-desktop-e2e.mjs"))
        .arg("--exe")
        .arg(&exe)
        .arg("--data")
        .arg(&data)
        .arg("--die")
        .arg(&die)
        .arg("--installer")
        .arg(&installer)
        .arg("--phone")
        .arg(&phone)
        .arg("--picture")
        .arg(&picture)
        .arg("--cache")
        .arg(&cache)
        .arg("--out")
        .arg(&out)
        .arg("--repo")
        .arg(repo_root())
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&o.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "no result from studio-desktop-e2e.mjs; stderr {}",
            String::from_utf8_lossy(&o.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"));
    for s in r["steps"].as_array().into_iter().flatten() {
        say(&format!("{test}: {s}"));
    }
    assert_eq!(r["ok"], true, "{line}");
    let names: Vec<&str> = r["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s["step"].as_str())
        .collect();
    assert_eq!(
        names,
        [
            "start", "window", "open", "drop", "cache", "export", "phone", "quit", "recent"
        ],
        "every step ran"
    );
    assert!(
        !repo_root().join("studio-export-refused.nor").exists(),
        "nothing written in the work tree"
    );
}
