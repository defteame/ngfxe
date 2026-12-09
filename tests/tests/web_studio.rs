// SPDX-License-Identifier: MPL-2.0

//! The firmware studio's page in headless Chrome (`docs/architecture/apps.md#the-firmware-tools-and-their-studio`):
//! `studio/index.html` from the web build (`cargo xtask web`; `NGFXE_WEB_DIST`, else `target/web`), served by
//! `npm run preview` and driven by `src/firmware-tools/apps/ngfxe-fw-studio-ui/test/studio-e2e.mjs` over synthesised
//! fixtures (`synth_die`), never a firmware byte.
//!
//! Skips loudly without the web build, Node (`NGFXE_NODE`) or Chrome (`NGFXE_CHROME`, else Chrome for Testing in the
//! puppeteer cache, else an installed one; always a throw-away profile).

use std::process::Command;

use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;

use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::synth::album;
use ngfxe_tests::synth_die;
use ngfxe_tests::web::chrome_or_skip;
use ngfxe_tests::web::dist_or_skip;
use ngfxe_tests::web::node_or_skip;

/// The studio page explores a die and an installer: the die opens to its regions (MCU, hole, PPM window, PMM category
/// 0); the Die view's checks pass; at a phone's width (390 px) nothing scrolls across; the arrows walk the tree; the Hex
/// view shows the PMM's own bytes; the die exports byte for byte; a running export cancels (the worker restarted); a
/// phone's flash image shows its files, a picture drawn and saved, all of them in a zip; the installer opens down to
/// `mcu.bin`'s map.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_studio_page_explores_a_die_and_an_installer() {
    let test = "the_studio_page_explores_a_die_and_an_installer";
    let Some(dist) = dist_or_skip(test, &["studio/index.html"], "studio page") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    let tmp = TempDir::new("web-studio").expect("a temporary folder outside the tree");
    let die = tmp.write("synthetic.nor", &synth_die::die()).expect("the die written");
    let installer = tmp
        .write("synthetic.exe", &ngfxe_testkit::synth::die::installer())
        .expect("the installer written");
    let phone = tmp.write("phone.nor", &album::album()).expect("the phone written");
    let picture = tmp.write("sunset.png", &album::sunset()).expect("its picture written");
    let url = format!("{}/studio/index.html", ngfxe_tests::web::preview(&dist, None, None));
    let out = Command::new(&node)
        .arg(repo_root().join("src/firmware-tools/apps/ngfxe-fw-studio-ui/test/studio-e2e.mjs"))
        .args(["--url", &url])
        .arg("--die")
        .arg(&die)
        .arg("--installer")
        .arg(&installer)
        .arg("--phone")
        .arg(&phone)
        .arg("--picture")
        .arg(&picture)
        .env("NGFXE_TEST_TMP", tmp.path())
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no result from studio-e2e.mjs; stderr {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    for s in r["steps"].as_array().into_iter().flatten() {
        say(&format!("{test}: {s}"));
    }
    assert_eq!(r["ok"], true, "{test}: {line}");
    let names: Vec<&str> = r["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s["step"].as_str())
        .collect();
    assert_eq!(
        names,
        [
            "start",
            "open",
            "die",
            "narrow",
            "keys",
            "hex",
            "export",
            "cancel",
            "phone",
            "installer"
        ],
        "{test}: every step ran"
    );
}
