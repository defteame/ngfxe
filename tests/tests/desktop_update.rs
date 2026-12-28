// SPDX-License-Identifier: MPL-2.0

//! The desktop app's own update end to end (`docs/architecture/apps.md#the-desktop-app`): the portable zip of one
//! release unpacked as a person has it and updated to the next by its notice, driven in WebView2 over the DevTools
//! Protocol by `src/emulator/apps/ngfxe-app-ui/test/desktop-update.mjs`, with a fake GitHub on the loopback. It runs on
//! a Windows desktop of its own, with no phone started: nothing on the person's screen, no sound.
//!
//! Skips loudly without the two releases (`NGFXE_UPDATE_ZIPS`: `OLD.zip,NEW.zip`, each named by its version, made by
//! `cargo xtask validate`'s step; any two of `cargo xtask desktop --bundle --version V`'s, renamed, serve too), WebView2
//! (Windows) or Node (`NGFXE_NODE`).

use std::path::Path;

use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::own_desktop;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::knob;
use ngfxe_tests::skip::skip;
use ngfxe_tests::web::free_port;
use ngfxe_tests::web::node_or_skip;
use ngfxe_tests::web::webview2_or_skip;

/// The notice, *Update* with its progress, *Restart now*: the program ends and starts again as the newer one, whose
/// notice says so once. In its folder every file is the newer release's, no renamed or staged one is left, and the
/// person's data and their portable marker are as they were; the requests name the program's version and nobody. The
/// Settings menu has the update check, on.
#[test]
#[ignore = "gate: the desktop app of two releases and WebView2 (cargo xtask validate --tier default)"]
fn the_desktop_app_updates_itself_to_the_next_release() {
    let test = "desktop_update::the_desktop_app_updates_itself_to_the_next_release";
    let Some(zips) = knob::list("NGFXE_UPDATE_ZIPS") else {
        return skip(
            test,
            "NGFXE_UPDATE_ZIPS (the desktop app's portable zips of two releases)",
        );
    };
    let Some(webview) = webview2_or_skip(test) else { return };
    let Some(node) = node_or_skip(test) else { return };
    let [old, new] = zips.as_slice() else {
        panic!("{test}: NGFXE_UPDATE_ZIPS names two zips, not {zips:?}");
    };
    let version = |zip: &str| {
        let stem = Path::new(zip).file_stem().expect("a zip named by its version");
        stem.to_string_lossy().into_owned()
    };
    let (old_version, new_version) = (version(old), version(new));
    say(&format!("{test}: WebView2 {webview}, {old_version} to {new_version}"));
    let tmp = TempDir::new("desktop-update").expect("a temporary folder outside the tree");
    let mut c = own_desktop::command(&repo_root(), &node);
    c.arg(repo_root().join("src/emulator/apps/ngfxe-app-ui/test/desktop-update.mjs"))
        .args([
            "--program",
            "app",
            "--old-version",
            &old_version,
            "--new-version",
            &new_version,
            "--old",
            old,
            "--new",
            new,
        ])
        .arg("--work")
        .arg(tmp.path().join("work"))
        .arg("--shots")
        .arg(tmp.path().join("shots"))
        .args(["--port", &free_port().to_string()]);
    let o = c.output().expect("the script runs");
    let text = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    let line = text
        .lines()
        .rev()
        .find(|l| l.starts_with('{'))
        .unwrap_or_else(|| panic!("{test}: no findings from desktop-update.mjs; stderr {err}"));
    say(&format!("{test}: {line}"));
    let findings: serde_json::Value = serde_json::from_str(line).expect("json");
    assert!(o.status.success() && findings["failed"] == 0, "{test}: {err}");
}
