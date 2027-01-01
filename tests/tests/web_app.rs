// SPDX-License-Identifier: MPL-2.0

//! The web app (`src/emulator/apps/ngfxe-app-ui`, React over the wasm core's client `@ngfxe/core`) end to end in a real
//! browser. The web build from `cargo xtask web` (`NGFXE_WEB_DIST`, else `target/web`) is served by `npm run preview`
//! as the site serves it: under its CSP (`script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; frame-ancestors
//! 'none'`) and cross-origin isolated, so an LLE phone's translator uses shared memory as on the hosted app.
//! `src/emulator/apps/ngfxe-app-ui/test/e2e.mjs` and its scene files drive it in headless Chrome as a person does. The
//! core's own checks (the boot natively, under Node and in Chrome, and `@ngfxe/core`'s demo) are in `web_core.rs`.
//!
//! Each test skips loudly without its inputs: the web build, the die (`ngfxe_testkit::corpus::die_or_why`), Node
//! (`NGFXE_NODE`) and Chrome (`NGFXE_CHROME`, else Chrome for Testing in the puppeteer cache, else an installed one);
//! where a test needs them, Firefox (`NGFXE_FIREFOX`, found likewise), the gateway (`NGFXE_GATEWAY_EXE`), the firmware
//! data roots (`NGFXE_FIRMWARES`, `NGFXE_CORPUS`) and openssl. Every browser runs with a throw-away profile, without a
//! window and muted, so nobody at the computer notices it. The scenes that count frames or milliseconds (the skin editor's
//! drag, the design system, the buzz) want a computer with processors to spare, not one nobody is at.

use std::path::{Path, PathBuf};
use std::process::Command;

use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::skip::skip;

use ngfxe_content::fixture as synth;
use ngfxe_scenarios::shards;
use ngfxe_testkit::corpus::repo_root;
use ngfxe_tests::library;
use ngfxe_tests::premade;
use ngfxe_tests::skin_views;
use ngfxe_tests::web::chrome_or_skip;
use ngfxe_tests::web::dist_or_skip;
use ngfxe_tests::web::firefox_or_skip;
use ngfxe_tests::web::game_jar;
use ngfxe_tests::web::node_or_skip;

/// Serves the web build with `npm run preview` on a free port: the app's URL (`…/app/`).
fn serve(dist: &Path) -> String {
    format!("{}/app/", ngfxe_tests::web::serve(dist).trim_end_matches('/'))
}

/// `e2e.mjs TEST…` against the served app, with `extra` arguments: each test's JSON line.
fn e2e(node: &str, url: &str, extra: &[&str], tests: &[&str]) -> Vec<serde_json::Value> {
    let script = repo_root().join("src/emulator/apps/ngfxe-app-ui/test/e2e.mjs");
    let out = Command::new(node)
        .arg(&script)
        .args(["--url", url])
        .args(extra)
        .args(tests)
        .env("NGFXE_TEST_TMP", std::env::temp_dir())
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<serde_json::Value> = text
        .lines()
        .filter(|l| l.starts_with('{'))
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect();
    assert_eq!(
        lines.len(),
        tests.len(),
        "a result per test from e2e.mjs; stdout {text}; stderr {}",
        String::from_utf8_lossy(&out.stderr)
    );
    lines
}

/// A die test's inputs (the web build, the die, Node and Chrome), or a loud skip.
fn die_inputs(test: &str) -> Option<(PathBuf, PathBuf, String)> {
    let die = ngfxe_tests::die_or_skip(test, "rh20-0408")?;
    let dist = dist_or_skip(test, &["app/index.html"], "web app")?;
    let node = node_or_skip(test)?;
    chrome_or_skip(test).then_some((dist, die, node))
}

/// Runs `tests` on the die at the served app (`query` after its URL) and asserts each passed: their results.
fn on_die(test: &str, query: &str, extra: &[&str], tests: &[&str]) -> Option<Vec<serde_json::Value>> {
    let (dist, die, node) = die_inputs(test)?;
    on_this_die(test, &dist, &die, &node, query, extra, tests)
}

/// [`on_die`] on a given die.
fn on_this_die(
    test: &str,
    dist: &Path,
    die: &Path,
    node: &str,
    query: &str,
    extra: &[&str],
    tests: &[&str],
) -> Option<Vec<serde_json::Value>> {
    let url = format!("{}{query}", serve(dist));
    let die_s = die.display().to_string();
    let mut args = vec!["--die", die_s.as_str()];
    args.extend_from_slice(extra);
    let results = e2e(node, &url, &args, tests);
    for r in &results {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
    Some(results)
}

/// The app on `@ngfxe/core`'s mock (`?core=mock`): it starts with no exception and a phone made on a model's page
/// starts; `NumpadMultiply` is the phone's `*`, Alt+Shift+P pauses, the text message dialog sends, *Export phone
/// instance* downloads a zip, a blur releases every key and Stop goes Home. In a phone's viewport (390 × 844 at 3 dppx,
/// touch) the screen at *Fit* is a whole number of device pixels and fingers press, hold and pinch; in both windows the
/// browser and the Generic presenter agree on every key (its box within half a pixel, the same key at every point of a
/// grid). Also: Stop's choice that keeps nothing (`discard`), the new phone's dialog from an image's *Start* (`start`),
/// and a setting changed in a closed section (`configure`).
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_app_runs_on_the_mock_core_in_the_browser() {
    let test = "web_app::the_app_runs_on_the_mock_core_in_the_browser";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    let url = format!("{}?core=mock", serve(&dist));
    for r in e2e(
        &node,
        &url,
        &[],
        &[
            "load",
            "ui",
            "phone-size",
            "phone-size-control",
            "immersive",
            "discard",
            "start",
            "configure",
        ],
    ) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The demo core at full speed, 500 log lines a tick (`?core=demo&logs=500`): for 10 s no exception, ticks at ≥ 50 % of
/// their rate, the log's tail the latest tick's and bounded to 500 distinct lines. First, on a desktop window: the
/// phone alone on the stage, and the status bar one line whose network, speed, light and DSP items each open their menu
/// section.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_page_keeps_up_with_a_burst_of_log_lines_at_full_speed() {
    let test = "web_app::the_page_keeps_up_with_a_burst_of_log_lines_at_full_speed";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // e2e.mjs sets the query
    for r in e2e(&node, &serve(&dist), &[], &["log-burst"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The Logs section on the demo core printing hardware model checks (`?core=demo&checks=1`): from a fresh profile,
/// *Show developer details* is off and one muted line counts the hidden lines; switched on, each kind shows once with
/// its repeat count and values on demand, and the switch is kept in this browser. *Save* writes every line as printed.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_logs_section_hides_the_developers_lines_and_collapses_repeats() {
    let test = "web_app::the_logs_section_hides_the_developers_lines_and_collapses_repeats";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // e2e.mjs sets the query
    for r in e2e(&node, &serve(&dist), &[], &["quiet-logs"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// Touch on the demo core in an iPhone's window (390 × 844 at 3 dppx) and an Android's (412 × 915) (`touch-app`): a
/// scroll started on a control changes nothing, a tap acts once, a held finger holds its key; controls in Actions and
/// Configuration are at least 44 × 44 px; a tap outside closes a sheet, dialog or menu; a pinch scales the screen
/// within 2 % of the fingers' distance ratio and settles at a step with no key pressed; no text is selectable and a
/// double tap never zooms.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn every_touch_on_the_app_does_what_the_finger_meant() {
    let test = "web_app::every_touch_on_the_app_does_what_the_finger_meant";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // e2e.mjs sets the query
    for r in e2e(&node, &serve(&dist), &["--devices", "iphone,android"], &["touch-app"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// Pre-built images on the machine's core, from `/images/` beside the app and from another origin the environment names
/// (e2e.mjs's `filesStandIn`: cookie-gated, CORS with credentials), through a proxy that breaks and paces transfers:
/// each model's page lists its pre-built firmware; a broken download resumes (`Range`), a paced one is cancelled and
/// resumed, a changed one is refused; the image's *Start* opens a phone. Across origins the page stays cross-origin
/// isolated and nothing is preflighted. `remove`: *Remove* frees the storage and offers the download again; an imported
/// copy goes by *Delete*.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn premade_images_come_into_the_app() {
    let test = "web_app::premade_images_come_into_the_app";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // three synthetic dies (pseudo-random bytes, members as large as a die's), one changed after publishing
    let scratch = TempDir::new("web-app-images").expect("a scratch directory");
    let images = scratch.path().join("images");
    let good = premade::publish(&images, "zz-premade-a", &premade::synthetic_die(1 << 20, 7));
    let paced = premade::publish(&images, "zz-premade-c", &premade::synthetic_die(2 << 20, 11));
    let bad = premade::publish(&images, "zz-premade-b", &premade::synthetic_die(1 << 20, 13));
    premade::tamper(&images, &bad);
    let url = format!("{}/app/", premade::serve(Some(&dist), &images));
    let args = [
        "--good",
        good.as_str(),
        "--paced",
        paced.as_str(),
        "--bad",
        bad.as_str(),
    ];
    for r in e2e(&node, &url, &args, &["images", "remove"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
    // the folder on another origin (e2e.mjs's stand-in for the hosted files' host, on this port), named in the
    // environment as on dev and prod
    let port = ngfxe_tests::web::free_port();
    let files = format!("http://127.0.0.1:{port}");
    let across = ngfxe_tests::web::serve_with_env(&dist, |_| {
        let text = format!(r#"{{"schema": "ngfxe.env/1", "env": "local", "registry": "{files}/manifest.json"}}"#);
        let env = ngfxe_app_model::env::EnvFile::parse(&text).expect("a good environment");
        (text, env.connect_origins())
    });
    let dir = images.display().to_string();
    let port = port.to_string();
    let mut args = args.to_vec();
    args.extend(["--files-dir", dir.as_str(), "--files-port", port.as_str()]);
    for r in e2e(&node, &across, &args, &["images"]) {
        say(&format!("{test}: on another origin: {r}"));
        assert_eq!(r["ok"], true, "{test}: on another origin: {r}");
        assert_eq!(r["checks"]["isolated"], true, "{test}: cross-origin isolated: {r}");
        assert_eq!(r["files"]["preflights"], 0, "{test}: no preflight: {r}");
    }
}

/// *Try it* on the machine's core with a synthetic 6220 build at `/images/`: without the image, `try/6220` says the
/// 6220 is not ready and offers *All phones*. With it, a first visit from a fresh profile shows the progress, makes and
/// opens the phone and shows the privacy notice once; a second visit (the same tab while the phone runs, or a new tab
/// after the first closed within seconds) opens the same phone, with nothing made or downloaded and no notice.
/// `NGFXE_CONTENT_KEEP=DIR` keeps the screens in `DIR/web-try/`.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn try_it_opens_one_phone_made_from_a_ready_made_image_and_opens_it_again() {
    let test = "web_app::try_it_opens_one_phone_made_from_a_ready_made_image_and_opens_it_again";
    let Some(dist) = dist_or_skip(test, &["app/index.html", "app/try/6220/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // a synthetic die (an identity the catalogue resolves, no firmware) published as the build Try it opens for `6220`
    // (`src/emulator/apps/ngfxe-app-ui/src/model/library/tryPhones.ts`), and the same app with no image
    let scratch = TempDir::new("web-app-try").expect("a scratch directory");
    let images = scratch.path().join("images");
    let good = premade::publish(&images, "rh20-0634", &premade::synthetic_die(2 << 20, 17));
    let url = format!("{}/app/", premade::serve(Some(&dist), &images));
    // a registry with no image: the site's own `/images/` (a bare build reads ngfxe's public registry)
    let bare = ngfxe_tests::web::serve_with_env(&dist, |_| {
        (
            r#"{"schema": "ngfxe.env/1", "env": "local", "registry": "/images/"}"#.to_owned(),
            Vec::new(),
        )
    });
    let shots = std::env::var_os("NGFXE_CONTENT_KEEP").map(|k| PathBuf::from(k).join("web-try").display().to_string());
    let mut args = vec!["--good", good.as_str(), "--bare", bare.as_str()];
    if let Some(s) = &shots {
        args.extend(["--shots", s.as_str()]);
    }
    for r in e2e(&node, &url, &args, &["try"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The RH-20 04.08 die as a pre-built image at `/images/`, from a fresh profile: *Download and start*, configured,
/// started; a Live change applies at once and an On-restart one after *Restart now*; a named snapshot is saved, then
/// restored after Stop and Start. No request but the page's own files, the catalogue and the image.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_fresh_profile_makes_a_phone_from_a_ready_made_image_and_keeps_it_on_this_machine() {
    let test = "web_app::a_fresh_profile_makes_a_phone_from_a_ready_made_image_and_keeps_it_on_this_machine";
    let Some((dist, die, node)) = die_inputs(test) else {
        return;
    };
    // the die published as a pre-built image beside the app (outside the repository)
    let scratch = TempDir::new("web-app-first-run").expect("a scratch directory");
    let images = scratch.path().join("images");
    let bytes = std::fs::read(&die).expect("the die");
    let good = premade::publish(&images, "rh20-0408", &bytes);
    let url = format!("{}/app/", premade::serve(Some(&dist), &images));
    for r in e2e(&node, &url, &["--good", good.as_str()], &["first-run"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
        assert_eq!(
            r["requests"]["other"],
            serde_json::json!([]),
            "{test}: no other request: {r}"
        );
    }
}

/// The journey of `a_fresh_profile_makes_a_phone_from_a_ready_made_image_and_keeps_it_on_this_machine` with *DSP ›
/// LLE*: the LLE module runs the phone's own DSP code, translated in the browser; the card marks LLE, each session's
/// translator report is in its log (from the exported zip), and no other request is made.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_same_journey_with_the_phones_own_dsp_code_translated() {
    let test = "web_app::the_same_journey_with_the_phones_own_dsp_code_translated";
    let Some((dist, die, node)) = die_inputs(test) else {
        return;
    };
    ngfxe_tests::web::has_or_fail(
        test,
        &dist,
        &["ngfxe_web_core_lle_bg.wasm"],
        "web build's LLE module (the DSP's own code)",
    );
    let scratch = TempDir::new("web-app-first-run-lle").expect("a scratch directory");
    let images = scratch.path().join("images");
    let bytes = std::fs::read(&die).expect("the die");
    let good = premade::publish(&images, "rh20-0408", &bytes);
    let url = format!("{}/app/", premade::serve(Some(&dist), &images));
    for r in e2e(&node, &url, &["--good", good.as_str(), "--dsp", "lle"], &["first-run"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
        assert_eq!(r["checks"]["emulated"], true, "{test}: {r}");
        assert_eq!(
            r["requests"]["other"],
            serde_json::json!([]),
            "{test}: no other request: {r}"
        );
    }
}

/// The design system on the demo core (`e2e-ui.mjs`), under a mouse on a desktop and a finger on a phone: the gallery
/// (`?view=kit`) and every page (the flagged skin editor too, its known findings listed by their words in a list that
/// may only shrink) keep text and heights to tokens, targets at 44 px, no tooltip-only names and no hover-only
/// affordances; with the CPU four times slower, no layout shift or long frame while Home scrolls; no toast over a key
/// or the screen, but an error in the immersive view with no clear lane at the page's top, never over the phone's bar,
/// and a press at View is View's under a toast across the bar; bars and panels hide and show with every frame
/// continuous; dark unless a mode is chosen, from the first frame; a key held on a photo darkens translucently with a
/// light edge.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_design_system_holds_on_both_devices() {
    let test = "web_app::the_design_system_holds_on_both_devices";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(
        &node,
        &serve(&dist),
        &[],
        &[
            "kit",
            "audit",
            "touch-ui",
            "jank",
            "toasts",
            "motion",
            "scheme",
            "press-fill",
        ],
    ) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// A control at a scrolling area's foot (a model's page's V 03.00 Start at 430 px, Home's last model card at 390 px),
/// reached by Tab, has the focus and its whole ring in view (`e2e-ui.mjs`'s `ring-room`). Chrome only: headless Firefox
/// (128.14.0) gives its window no focus; the kit's `focus-room.test.tsx` covers the rest.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_control_focused_at_a_scrolling_area_s_foot_shows_its_whole_ring() {
    let test = "web_app::a_control_focused_at_a_scrolling_area_s_foot_shows_its_whole_ring";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["ring-room"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// With an install offer over Home's foot on a phone's window (390 × 844, touch; iOS Safari's hint and Android's
/// card), the last row's Start reached by Tab shows its whole focus ring, and scrolled to the foot it is clear of the
/// offer and a tap starts the phone (`e2e-ui.mjs`'s `offer-room`). Android's card has the app and the Home Screen, on
/// Home and on every model's page, and its × closes it for good (`offer-android`). Chrome only, for the DevTools' touch.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn homes_last_row_stands_clear_of_the_install_offer() {
    let test = "web_app::homes_last_row_stands_clear_of_the_install_offer";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["offer-room", "offer-android"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The status line of Home, a model's page and the Skins page (*Loading…*, the core's news) stands over the page's foot:
/// as it comes and goes nothing on the page moves, at its top or its end, and at its end the last control is clear of
/// it, on a phone's window and a desktop's (`e2e-ui.mjs`'s `line-room`). Chrome only, for the DevTools' viewport.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_status_line_moves_nothing_and_hides_nothing() {
    let test = "web_app::the_status_line_moves_nothing_and_hides_nothing";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["line-room"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// A phone's window made narrower (393 px to 360) under a dialog open over Home (*Phone content…*): the page says no
/// error meanwhile, the dialog ends as wide as the window, and it still answers (`e2e-ui.mjs`'s `narrower`). Chrome
/// only, for the DevTools' viewport.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_dialog_over_home_follows_a_window_made_narrower() {
    let test = "web_app::a_dialog_over_home_follows_a_window_made_narrower";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["narrower"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The top bar at every width of a page from 320 to 1600 px (`test/bar-widths.mjs`), at pixel ratios from 1 to 1.75, on
/// Home, on a model's page with the names of the phones the app draws, and over a running phone; a visitor's under the
/// mouse and under a finger, and the bar at its fullest, with the environment's badges: what gives way settles in one
/// round at each width, before the first frame there, and is the same from either side; nothing runs past the bar's
/// end, the running phone's state is whole, the page takes no scrollbar for it, and is never empty. On the demo core.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_top_bar_settles_at_every_width_with_every_phones_name() {
    let test = "web_app::the_top_bar_settles_at_every_width_with_every_phones_name";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["bar-widths"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The bar round a running phone is even (`test/bar-even.mjs`): over each of the demo core's phones, in phones' windows
/// upright and on their sides and in computers', its lid closed and open, with a development build's diagnostics mark and
/// without, the camera and the microphone in use, its state not saved and the gateway down: from what one item draws to
/// what the next does one gap, a line in the middle of it, every sign on one line, nothing outside the bar or under its
/// arrow, and nothing moved by the speed's figure.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_bar_round_a_phone_is_even_in_every_window() {
    let test = "web_app::the_bar_round_a_phone_is_even_in_every_window";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["bar-even"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// One page for every phone (`test/one-page.mjs`): a drawn one, one with a photo, one of two positions, a communicator
/// and one of a single wide display, in a phone's window, upright and on its side, and a computer's (by hand the scene
/// has more), in every way View shows them. The bar holds the same items in the same order, none cut, over another or
/// on a ground of its own; View's rows and App's tabs have one order and one name each; no part of the app is over a
/// display or a key; the phone stands in the middle of its room; the lid's button keeps its box and the keyboard as the
/// phone opens and closes, and stands out until its first use alone; a key shown twice lights once; what is said of the
/// phone has one place. On the demo core.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn every_phone_has_the_same_page_round_it() {
    let test = "web_app::every_phone_has_the_same_page_round_it";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(
        &node,
        &serve(&dist),
        &["--windows", "393x700,852x393,1440x900"],
        &["one-page"],
    ) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// *Try other projects* (`e2e-ui.mjs`'s `other-emulators`): on Home under a mouse, the top bar's link opens its
/// dialog by a click and by the keyboard, the DCT-3 emulator's card with its site and its source, each a new tab named
/// whole for a screen reader; Escape closes it and the keyboard is back on the link. On phones' windows under a finger
/// the link, or the Settings menu's item where the bar has no room, opens it too and Close at its foot closes it.
/// Nothing is fetched from the sites. On the demo core.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn try_other_emulators_opens_a_dialog_of_their_links() {
    let test = "web_app::try_other_emulators_opens_a_dialog_of_their_links";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["other-emulators"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The card beside the phone at a phone's width (`card-still.mjs`): the emulated phone keeps its place and size in every
/// state of the files that go to it and come from it, since the person presses its keys meanwhile. On the demo core.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_phone_keeps_its_size_while_files_go_either_way() {
    let test = "web_app::the_phone_keeps_its_size_while_files_go_either_way";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["card-still"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// An old configuration link's redirect (`/c/…` to `?notice=link-retired`) shows a dismissible notice on Home that the
/// link no longer works.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn an_old_configuration_link_says_the_links_are_retired() {
    let test = "web_app::an_old_configuration_link_says_the_links_are_retired";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["retired"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// A model's page › *New from firmware files* with an installer and its `.pm` (RH-20 04.08; NHL-4JX 5.41 by the
/// factory's LLE module): the files are identified in a worker and the reference image built byte for byte; the build
/// card lists as many variants as the factory; a phone made from it runs.
#[test]
#[ignore = "gate: the firmware tier's data roots and the web build (cargo xtask validate --tier default)"]
fn a_firmware_image_is_built_in_the_browser_from_a_persons_package() {
    use ngfxe_testkit::{Corpus, Root};
    let test = "web_app::a_firmware_image_is_built_in_the_browser_from_a_persons_package";
    let open = |root: Root| Corpus::open(root).ok().flatten();
    let (Some(f), Some(c)) = (open(Root::Firmwares), open(Root::Corpus)) else {
        return skip(
            test,
            "NGFXE_FIRMWARES and NGFXE_CORPUS (a person's package: the installer and the .pm)",
        );
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the first build the factory module makes and the first the factory's LLE module makes
    if let Err(why) = library::held() {
        return skip(test, &why);
    }
    for r in &library::recipes_for_the_web() {
        let pm = r.pm.as_deref().unwrap_or_default();
        if !f.has(&r.installer) || !c.has(pm) {
            skip(test, &format!("{}: the roots lack {} or {pm}", r.build, r.installer));
            continue;
        }
        let (installer, pm) = (
            f.path(&r.installer).display().to_string(),
            c.path(pm).display().to_string(),
        );
        let args = [
            "--installer",
            installer.as_str(),
            "--pm",
            pm.as_str(),
            "--build",
            r.build.as_str(),
            "--steps",
            "30000000",
        ];
        let listed = variants_listed(&r.build, &f.path(&r.installer));
        for x in e2e(&node, &serve(&dist), &args, &["build"]) {
            say(&format!("{test}: {x}"));
            assert_eq!(x["ok"], true, "{test}: {x}");
            assert_eq!(x["build"], r.build.as_str(), "{test}: {x}");
            assert_eq!(x["variants"]["count"], listed, "{test}: the card's variants: {x}");
        }
    }
}

/// The number of variants the factory lists for `build` from `installer`, which the build card in the browser must
/// match (0 without a product-type file).
fn variants_listed(build: &str, installer: &Path) -> u64 {
    let name = installer
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let bytes = std::fs::read(installer).expect("the installer reads");
    ngfxe_emu_factory::personal::offers(build, &[(name, bytes)]).map_or(0, |o| o.len() as u64)
}

/// A phone built in the browser from a package's three flash files (laid from the library's installer): given loose, as
/// their folder picked whole, and in a `.rar`. Each build is the die the build pins without a product file, with one
/// variant on its card.
#[test]
#[ignore = "gate: the firmware tier's data roots and the web build (cargo xtask validate --tier default)"]
fn a_phone_is_built_in_the_browser_from_loose_files_and_a_folder() {
    use ngfxe_testkit::{Corpus, Root};
    let test = "web_app::a_phone_is_built_in_the_browser_from_loose_files_and_a_folder";
    let Some(f) = Corpus::open(Root::Firmwares).ok().flatten() else {
        return skip(
            test,
            "NGFXE_FIRMWARES (a person's package: its installer's members laid loose)",
        );
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    if let Err(why) = library::held() {
        return skip(test, &why);
    }
    for r in &library::recipes_for_the_web() {
        if !f.has(&r.installer) {
            skip(test, &format!("{}: the roots lack {}", r.build, r.installer));
            continue;
        }
        let installer = std::fs::read(f.path(&r.installer)).expect("the installer reads");
        let scratch = TempDir::new(&format!("web-loose-{}", r.build)).expect("a scratch directory");
        let dir = scratch.path();
        let (_, folder) = ngfxe_tests::loose::lay(r, &installer, dir).expect("the package laid loose");
        let one = ngfxe_catalogue::CATALOGUE
            .build(&r.build)
            .is_some_and(|(_, b)| b.laid_without_product_file());
        let id = if one {
            r.build.clone()
        } else {
            ngfxe_catalogue::ids::die_id(&r.build, ngfxe_desc::PmSource::Bare)
        };
        let die = ngfxe_emu_factory::die_path(&id);
        // the .rar: the three in a RAR 4 archive, the main image stored and the packs as literal-only streams (the
        // testkit's builder has no compressor)
        let rar = dir.join("package.rar");
        let members: Vec<ngfxe_testkit::synth::rar::Member> = ngfxe_tests::loose::flash_files(r, &installer)
            .expect("the flash files")
            .iter()
            .map(|(n, b)| {
                use ngfxe_testkit::synth::rar::{Lay, Member};
                Member::file(n, b, if *n == r.mcu { Lay::Stored } else { Lay::Literal })
            })
            .collect();
        std::fs::write(
            &rar,
            ngfxe_testkit::synth::rar::rar4(&members, ngfxe_testkit::synth::rar::Archive::default()),
        )
        .expect("the .rar written");
        for (journey, flag, path) in [
            ("build-loose", "--loose", dir.join("loose")),
            ("build-folder", "--folder", folder.clone()),
            ("build-rar", "--rar", rar.clone()),
        ] {
            let path = path.display().to_string();
            let args = [flag, path.as_str(), "--build", r.build.as_str()];
            for x in e2e(&node, &serve(&dist), &args, &[journey]) {
                say(&format!("{test}: {journey}: {x}"));
                assert_eq!(x["ok"], true, "{test}: {journey}: {x}");
                assert_eq!(x["end"]["key"], format!("dies/{die}"), "{test}: {journey}: {x}");
                // the packs among the files: the reference variant's, one entry
                assert_eq!(x["variants"]["count"], 1, "{test}: {journey}: the card's variants: {x}");
            }
        }
    }
}

/// A phone built from the installer alone (RH-20 04.08; NHL-4JX 5.41 by the factory's LLE module): *Build* is enabled
/// without a product file, the result is the die the build pins without one (`rh20-0408-bare`), marked identical to the
/// tested image, and a phone made from it reaches idle and a key changes the screen.
#[test]
#[ignore = "gate: the firmware tier's data roots and the web build (cargo xtask validate --tier default)"]
fn a_phone_is_built_in_the_browser_from_the_installer_alone() {
    use ngfxe_testkit::{Corpus, Root};
    let test = "web_app::a_phone_is_built_in_the_browser_from_the_installer_alone";
    let Some(f) = Corpus::open(Root::Firmwares).ok().flatten() else {
        return skip(test, "NGFXE_FIRMWARES (a person's package: its installer)");
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the first build the factory module makes and the first the factory's LLE module makes
    if let Err(why) = library::held() {
        return skip(test, &why);
    }
    for r in &library::recipes_for_the_web() {
        if !f.has(&r.installer) {
            skip(test, &format!("{}: the roots lack {}", r.build, r.installer));
            continue;
        }
        let installer = f.path(&r.installer).display().to_string();
        let args = ["--installer", installer.as_str(), "--build", r.build.as_str()];
        let listed = variants_listed(&r.build, &f.path(&r.installer));
        for x in e2e(&node, &serve(&dist), &args, &["build-bare"]) {
            say(&format!("{test}: {x}"));
            assert_eq!(x["ok"], true, "{test}: {x}");
            assert_eq!(x["variants"]["count"], listed, "{test}: the card's variants: {x}");
            // the die without a product file (`Build::die_without_product_file`): `<build>-bare`, or the build's own
            // where its one die is laid without one
            let one = ngfxe_catalogue::CATALOGUE
                .build(&r.build)
                .is_some_and(|(_, b)| b.laid_without_product_file());
            let id = if one {
                r.build.clone()
            } else {
                ngfxe_catalogue::ids::die_id(&r.build, ngfxe_desc::PmSource::Bare)
            };
            let die = ngfxe_emu_factory::die_path(&id);
            assert_eq!(x["end"]["key"], format!("dies/{die}"), "{test}: {x}");
        }
    }
}

/// RH-20 05.15's installer alone, a version no build registers, built by the factory's LLE module as
/// `a_phone_is_built_in_the_browser_from_the_installer_alone` builds a registered one: its card and its image
/// `rh20-v0515-bare` are marked not tested, and a phone made from it reaches the idle screen. Long tier: a factory
/// build under LLE in the browser.
#[test]
#[ignore = "gate: the firmware tier's data roots and the web build (cargo xtask validate --tier long)"]
fn a_version_no_build_registers_is_built_in_the_browser() {
    use ngfxe_testkit::{Corpus, Root};
    let test = "web_app::a_version_no_build_registers_is_built_in_the_browser";
    let installer = "6220 RH-20/RH-20_DP_ver_10_0_mcusw_05_15.exe";
    let Some(f) = Corpus::open(Root::Firmwares).ok().flatten() else {
        return skip(test, "NGFXE_FIRMWARES (a person's package: its installer)");
    };
    if !f.has(installer) {
        return skip(test, &format!("the roots lack {installer}"));
    }
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    let path = f.path(installer).display().to_string();
    let args = ["--installer", path.as_str(), "--build", "rh20-v0515"];
    for x in e2e(&node, &serve(&dist), &args, &["build-bare"]) {
        say(&format!("{test}: {x}"));
        assert_eq!(x["ok"], true, "{test}: {x}");
        assert_eq!(x["trial"], "not_tested", "{test}: {x}");
        assert_eq!(x["card"]["trial"], "not_tested", "{test}: the card's mark: {x}");
        let die = ngfxe_emu_factory::die_path("rh20-v0515-bare");
        assert_eq!(x["end"]["key"], format!("dies/{die}"), "{test}: {x}");
    }
}

/// The key map editor (*Edit keyboard map…*) on the machine's core, no die: a typed error is reported before any save
/// (the core's check; nothing written or used); the built-in map has none.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_key_map_editor_checks_as_it_is_typed() {
    let test = "web_app::the_key_map_editor_checks_as_it_is_typed";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["keymap"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// With the origin's quota spent (the DevTools' override), a skin picture on Home that the service worker has not
/// cached still loads, its caching is refused and the page shows no error (machine's core, no die).
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_picture_not_kept_yet_shows_under_a_full_storage() {
    let test = "web_app::a_picture_not_kept_yet_shows_under_a_full_storage";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    for r in e2e(&node, &serve(&dist), &[], &["full-storage"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The RH-20 04.08 die imported by the flash image picker, made into a phone on its model's page and started from its
/// card, runs to the idle screen (300 M steps); the left soft key (Enter) changes the screen.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_app_boots_the_die_to_idle_and_a_key_changes_the_screen() {
    on_die(
        "web_app::the_app_boots_the_die_to_idle_and_a_key_changes_the_screen",
        "",
        &[],
        &["boot"],
    );
}

/// A key held for the machine's time whatever the host's load: on the 04.08 die at idle, the star key pressed twelve
/// times by `pressFor` (the machine stopped, key down, `runFor` 200 ms, key up) is held exactly 200 ms each time.
/// Page-time holds are measured beside it and their overshoot printed, not asserted.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_phones_keys_are_held_for_the_machines_time() {
    on_die(
        "web_app::the_phones_keys_are_held_for_the_machines_time",
        "",
        &[],
        &["key-hold"],
    );
}

/// On each first-release phone, the 3100, the 8310, the 6020, the 1600, the 2300 and the 1100, with every picture look
/// it offers, in an iPhone's viewport and a desktop window: after running, after every key is scrolled into view, and
/// after a resize and a size step, the hotspots keep the picture's box, unscrolled, and the presenter's hit test at each
/// key's hotspot finds that key.
#[test]
#[ignore = "gate: real dies and the web build (cargo xtask validate --tier default)"]
fn the_photos_hotspots_stay_on_its_picture_on_every_phone() {
    let test = "web_app::the_photos_hotspots_stay_on_its_picture_on_every_phone";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for build in [
        "rh20-0408",
        "rm37-0310",
        "nhl4jx-v0541",
        "npl5-v0317",
        "rh37-v0622",
        "rh19-v0631",
        "nhm7-v0620",
        "rm30-v0522",
        "rh64-v0702",
        "rm4-v0811",
        "rh18-v0811",
    ] {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test}: {build}"), build) else {
            continue;
        };
        let _ = on_this_die(
            &format!("{test} {build}"),
            &dist,
            &die,
            &node,
            "",
            &[],
            &["photo-boxes"],
        );
    }
}

/// The 3220's RH-37 06.22 die on an iPhone's window (430 × 932 at 3 dppx), blue and NFC-shell photos, a melody playing
/// and the stage lit, from the compositor's layer tree (`test/stage-layers.mjs`): settled at *Fit* at most 10 layers
/// and 20 device megapixels, at size 8 at most 12 and 40; a size step's ease at most a tenth over the settled trees
/// either side, a pinch hint, typing glow or bar slide at most two fifths over.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_3220s_stage_keeps_its_layers_small_lit_and_easing() {
    let test = "web_app::the_3220s_stage_keeps_its_layers_small_lit_and_easing";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh37-v0622") else {
        return;
    };
    let _ = on_this_die(test, &dist, &die, &node, "", &[], &["stage-layers"]);
}

/// The 7710's RM-12 2.30.0 die on an iPhone's window (430 × 932 at 3 dppx; `test/size-memory.mjs`): twenty steps of its
/// size between *Fit* and the largest there is. The photo, what is drawn of it through a filter and the canvases together
/// at most 26 MB at *Fit* and 105 at the largest, the display there no larger than the glass; back at *Fit* the same as
/// before, the core's memory grown by at most 2 MB.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_wide_phones_sizes_keep_the_page_small() {
    let test = "web_app::a_wide_phones_sizes_keep_the_page_small";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    let Some(die) = ngfxe_tests::die_or_skip(test, "rm12-v02300") else {
        return;
    };
    let _ = on_this_die(test, &dist, &die, &node, "", &[], &["size-memory"]);
}

/// The RH-20 04.08 die's photos on an iPhone's window (430 × 932 at 3 dppx; `test/photo-held.mjs`): while the picture's
/// bytes are held (the DevTools' Fetch) until the screen is lit, nothing of the photo is drawn; let through, the face
/// settles at ≥ 0.85 of its unheld lightness. `NGFXE_PHOTO_HELD_SKINS` (default `rh-20/grey,rh-20/pink`) and
/// `NGFXE_PHOTO_HELD_DSP` (default `hle`) choose others.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_photo_whose_picture_comes_late_is_drawn_once_it_comes() {
    let test = "web_app::a_photo_whose_picture_comes_late_is_drawn_once_it_comes";
    let _ = on_die(test, "", &[], &["photo-held"]);
}

/// The RH-20 04.08 die in a page without OffscreenCanvas (removed by a script, as in Safari before 16.4;
/// `test/browser-needs.mjs`): its card's Start names the missing feature and the browser versions that have it and
/// starts nothing, and the rest of the app keeps working with no exception.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_started_where_the_browser_lacks_offscreencanvas_says_so_and_the_page_stays() {
    let test = "web_app::a_phone_started_where_the_browser_lacks_offscreencanvas_says_so_and_the_page_stays";
    let _ = on_die(test, "", &[], &["browser-needs"]);
}

/// The RH-20 04.08 die in a browser whose files have `move` and refuse it (replaced in each worker, as in Android's web
/// view 124; `test/browser-needs.mjs`): the die becomes a phone, which runs, stops and is there after the page is
/// loaded again.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_is_made_and_kept_where_the_browser_refuses_to_move_a_file() {
    let test = "web_app::a_phone_is_made_and_kept_where_the_browser_refuses_to_move_a_file";
    let _ = on_die(test, "", &[], &["moves-refused"]);
}

/// The RH-20 06.34 die's photo in dark mode (`test/key-highlight.mjs`): key 5 hovered and held by the mouse, and the
/// five-way key's down part held by a finger on a phone's window. The luminance spread inside each outline (3 px in
/// from its edge), against the key at rest: hovered at least 0.6 of it, held 0.4.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_photo_key_under_the_pointer_shows_its_figures_through_its_highlight() {
    let test = "web_app::a_photo_key_under_the_pointer_shows_its_figures_through_its_highlight";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0634") else {
        return;
    };
    let _ = on_this_die(test, &dist, &die, &node, "", &[], &["key-highlight"]);
}

/// A development build (`cargo xtask web --themes all`) on the demo core with a local gateway (`NGFXE_GW_DIAG=on`;
/// `test/diag.mjs`): the collector's mark is in Home's bottom bar; the start and a beat are sent; after `Page.crash`
/// and a reopen the unclean end is sent once with its last beat, a clean end none; the gateway logs each as one line,
/// none naming an address.
#[test]
#[ignore = "gate: the web build in the development shape and the gateway (cargo xtask web --themes all)"]
fn a_development_build_sends_its_diagnostics_and_an_unclean_end_once() {
    let test = "web_app::a_development_build_sends_its_diagnostics_and_an_unclean_end_once";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    // only the development shape carries the collector (`build/diag.ts`); `a_release_build_carries_no_diagnostics`
    // checks a release build. Passed over with a line, not skipped: no input is missing, and a skip fails
    // `cargo xtask validate` unless `NGFXE_ALLOW_SKIPS` names it
    if !dist.join("app/diag").is_dir() {
        say(&format!(
            "{test}: not run: {} is a release build; a development build (`cargo xtask web --themes all`) carries \
             the collector",
            dist.display()
        ));
        return;
    }
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    let mut relay = None;
    let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
        let r =
            ngfxe_tests::web::LocalRelay::start_with(test, page, None, "ngfxe_code_local", &[("NGFXE_GW_DIAG", "on")]);
        let text = r.as_ref().map_or_else(String::new, |r| {
            format!(
                r#"{{"schema": "ngfxe.env/1", "env": "local", "diag": {{"note": "This development build sends diagnostics."}}, "internet": {{"relay": "{}/api/internet/v1", "wire": 1, "cookie": null}}}}"#,
                r.origin
            )
        });
        let connect = r.as_ref().map(|r| vec![r.origin.clone()]).unwrap_or_default();
        relay = r;
        (text, connect)
    });
    let Some(relay) = relay else { return };
    let results = e2e(&node, &format!("{url}?core=demo"), &[], &["diag"]);
    for r in &results {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
    // the gateway's log: each event the page sent one line (its time, then its JSON), its kind and session; the ended
    // visit's report once
    let events: Vec<serde_json::Value> = relay
        .lines()
        .iter()
        .filter_map(|l| {
            l.find('{')
                .and_then(|i| serde_json::from_str::<serde_json::Value>(&l[i..]).ok())
        })
        .filter(|v| v["event"] == "diag")
        .collect();
    let first = &results[0]["sessions"]["first"];
    let kinds = |session: &serde_json::Value, kind: &str| {
        events
            .iter()
            .filter(|e| &e["session"] == session && e["kind"] == kind)
            .count()
    };
    say(&format!("{test}: the gateway kept {} diag lines", events.len()));
    assert!(
        kinds(first, "start") == 1 && kinds(first, "beat") >= 1,
        "{test}: the first visit's start and beat: {events:?}"
    );
    let unclean: Vec<&serde_json::Value> = events.iter().filter(|e| e["kind"] == "unclean").collect();
    assert_eq!(unclean.len(), 1, "{test}: one unclean end: {unclean:?}");
    assert_eq!(
        &unclean[0]["prev_session"], first,
        "{test}: the ended visit's: {unclean:?}"
    );
    assert!(
        !events.iter().any(|e| e.to_string().contains("127.0.0.1")),
        "{test}: no line names an address"
    );
}

/// A release build (`cargo xtask web`) serves no `diag/` and no file holding the collector's path, its mark, its beat's
/// storage key or the diagnostics API. On a development build it is passed over with a line.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_release_build_carries_no_diagnostics() {
    // `@ngfxe/ui-tokens`'s shapes check compares the page's files with the development shape's except `diag/` and its
    // tag; this reads the whole build
    let test = "web_app::a_release_build_carries_no_diagnostics";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    // passed over, not skipped: the run built the other shape
    if dist.join("app/diag").is_dir() {
        say(&format!(
            "{test}: not run: {} is a development build; a_development_build_sends_its_diagnostics_and_an_unclean_end_once \
             covers it",
            dist.display()
        ));
        return;
    }
    let words = ["diag/collector", "ngfxe-diag-mark", "ngfxe.diag.live", "/api/diag/v1"];
    let mut found = Vec::new();
    let mut dirs = vec![dist.clone()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).expect("the build's folder").flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if matches!(
                p.extension().and_then(|x| x.to_str()),
                Some("html" | "js" | "json" | "css" | "webmanifest")
            ) {
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                for w in words {
                    if text.contains(w) {
                        found.push(format!("{}: {w}", p.display()));
                    }
                }
            }
        }
    }
    assert!(found.is_empty(), "{test}: a release carries the diagnostics: {found:?}");
}

/// A finger's touch areas on each first-release phone (6220, 6610i, 7250i, 5140, 3220), the 3100, the 8310, the 6020,
/// the 1600, the 2300, the 1100, the 6230 (its NAND beside its die), the 7610 and the 6600, photo and drawn, in an
/// iPhone's viewport (and an Android's on the 6220): no point 1.5 mm outside a key is dead, a 3 mm finger beside each
/// key presses it, a double tap never zooms. On the 6220, taps of 30 and 60 ms, also with the CPU four times slower,
/// register once each.
#[test]
#[ignore = "gate: real dies and the web build (cargo xtask validate --tier default)"]
fn a_finger_presses_the_key_it_reaches_on_every_phone() {
    let test = "web_app::a_finger_presses_the_key_it_reaches_on_every_phone";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for (build, query, extra) in [
        ("rh20-0408", "", &["--devices", "iphone,android", "--taps", "30,60"][..]),
        ("rm37-0310", "", &[][..]),
        ("nhl4jx-v0541", "", &[][..]),
        ("npl5-v0317", "", &[][..]),
        ("rh37-v0622", "", &[][..]),
        ("rh19-v0631", "", &[][..]),
        ("nhm7-v0620", "", &[][..]),
        ("rm30-v0522", "", &[][..]),
        ("rh64-v0702", "", &[][..]),
        ("rm4-v0811", "", &[][..]),
        ("rh18-v0811", "", &[][..]),
        ("rh12-v0550", "", &[][..]),
        ("rh51-v4.0421.4", "", &[][..]),
        ("nhl10-v5.53.0", "", &[][..]),
    ] {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test}: {build}"), build) else {
            continue;
        };
        let _ = on_this_die(
            &format!("{test} {build}"),
            &dist,
            &die,
            &node,
            query,
            extra,
            &["touch-keys"],
        );
    }
}

/// The phone drawn without a picture (`test/drawn-keys.mjs`) has every key of the phone, once: on the 5140 (a middle key,
/// push-to-talk at the edge), the 2300 (C and the power key on its front), the 1100 (no arrow on its Menu key, up and
/// down beside it), the 7610 and the 6600 (the Menu, Edit and C keys), each key
/// pressed by the mouse, by a finger and by its PC keys has the machine hold that key alone. The 5140 first has its
/// camera open where there is none: what the page says of it leaves every key reachable and the display free.
#[test]
#[ignore = "gate: real dies and the web build (cargo xtask validate --tier default)"]
fn the_drawn_phone_has_every_key_and_each_presses_its_own() {
    let test = "web_app::the_drawn_phone_has_every_key_and_each_presses_its_own";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for (build, query, extra) in [
        ("npl5-v0317", "", &["--camera", "up"][..]),
        ("rm4-v0811", "", &[][..]),
        ("rh18-v0811", "", &[][..]),
        ("rh51-v4.0421.4", "", &[][..]),
        ("nhl10-v5.53.0", "", &[][..]),
    ] {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test}: {build}"), build) else {
            continue;
        };
        let _ = on_this_die(
            &format!("{test} {build}"),
            &dist,
            &die,
            &node,
            query,
            extra,
            &["drawn-keys"],
        );
    }
}

/// Two fingers on the 2 and the 9 (the 6610i at idle, touch) hold both in the machine's `keys_down` and on screen
/// through 300 ms of machine time, sliding apart without a pinch; each lift releases its own key. The 6220 reads one key
/// at a time: the 9 lets go of the 2 there, whose finger's lift then does nothing. Two fingers on one key hold it until
/// the last lifts; a mouse and a finger on two keys do as two fingers.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn two_fingers_hold_two_keys_in_the_app() {
    let test = "web_app::two_fingers_hold_two_keys_in_the_app";
    let Some((dist, die, node)) = die_inputs(test) else {
        return;
    };
    let _ = on_this_die(test, &dist, &die, &node, "", &[], &["two-fingers"]);
    if let Some(die) = ngfxe_tests::die_or_skip(&format!("{test}: rm37-0310"), "rm37-0310") {
        let _ = on_this_die(test, &dist, &die, &node, "", &[], &["two-fingers"]);
    }
}

/// The navigation key rocked by one pointer without lifting, on the demo core (`rock`): by the DevTools' touch in an
/// iPhone's window (390 × 844 at 3 dppx), an Android's (412 × 915) and a tablet's (820 × 1180), and by the mouse in a
/// desktop's (1440 × 900). Each direction from the middle, all four in a circle, a finger off the phone and back, a tap
/// and a hold of the middle, a phone larger than the stage (which doesn't scroll) and the smallest one: one key at a
/// time, each with one press and one release. A touch the browser takes and a pinch let go. Switched off in
/// Configuration, the middle key is held at once and nothing rocks.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn one_finger_rocks_the_navigation_key() {
    let test = "web_app::one_finger_rocks_the_navigation_key";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the scene sets the query
    for r in e2e(&node, &serve(&dist), &[], &["rock"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The same on real phones (`rock-phone`), photo and drawn, in an iPhone's window: each direction from the middle of the
/// key; up, right and down in one gesture while the machine stands still, which then takes them one by one in that
/// order, each at least 50 ms of its time. A finger that lands beside the middle of the 6600's small stick rocks across
/// it. On the 6220 (no middle key) and the 6230 the phone itself is watched too: a tap on each direction, and on the
/// 6230 a tap and a long hold of the middle key and a walk through its menu by both, do the same with the choice on and
/// off; down moves the bar of a list one line. Each phone then opens its camera where there is none: what the page says
/// of it lies over no key and no display, at a phone's (390 and 320 px), a tablet's and a desktop's width. The 6230's
/// Volume up, on its edge, is held as that comes: it stays down, and is up as the finger or the mouse's button lifts,
/// from the key or from the strip's place; what the page says is seen only then.
#[test]
#[ignore = "gate: real dies and the web build (cargo xtask validate --tier default)"]
fn one_finger_rocks_the_navigation_key_of_real_phones() {
    let test = "web_app::one_finger_rocks_the_navigation_key_of_real_phones";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for (build, query, camera, extra) in [
        ("rh20-0408", "", "up", &["--walk", "yes"][..]),
        ("rh12-v0550", "", "up", &["--walk", "yes", "--held", "volup"][..]),
        ("rh51-v4.0421.4", "", "lsk", &[][..]),
        ("nhl10-v5.53.0", "", "lsk", &[][..]),
    ] {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test}: {build}"), build) else {
            continue;
        };
        let _ = on_this_die(
            &format!("{test} {build}"),
            &dist,
            &die,
            &node,
            query,
            &[&["--notice", camera], extra].concat(),
            &["rock-phone"],
        );
    }
}

/// Restore in the running phone's Snapshots list (`restore`), on the demo core, by a finger in a phone's window and by
/// the mouse and the keyboard alone in a desktop's: it asks first, giving up changes nothing, a yes starts the phone once
/// from that snapshot.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn restore_in_the_snapshots_list_asks_first() {
    let test = "web_app::restore_in_the_snapshots_list_asks_first";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the scene sets the query
    for r in e2e(&node, &serve(&dist), &[], &["restore"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// Close and Open of a phone that opens (`opens`), on the demo core's communicator, in a phone's window upright and
/// sideways, a tablet's and a desktop's: the other display and keys, the phone whole on its stage, the bar standing still;
/// paused, it says to resume the phone first.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_phone_that_opens_is_closed_and_opened_from_the_bar() {
    let test = "web_app::a_phone_that_opens_is_closed_and_opened_from_the_bar";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the scene sets the query
    for r in e2e(&node, &serve(&dist), &[], &["opens"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The pen on a display that takes touch (`pen`), on the demo core's phone of one wide display, in a phone's window
/// upright and sideways, a tablet's and a desktop's: a tap at its own pixel, a line that leaves the display, no key, size
/// or scroll moved by it.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_finger_draws_on_a_display_that_takes_touch() {
    let test = "web_app::a_finger_draws_on_a_display_that_takes_touch";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the scene sets the query
    for r in e2e(&node, &serve(&dist), &[], &["pen"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// Two fingers on the phone (`pinch`), on the demo core's phone of one wide display, in a phone's window: the phone
/// follows them, eases on to a step as the first lifts and is laid out there once, without a jump; a third finger, the
/// window turned, the page hidden or left and a touch taken end it cleanly, and the pen then touches its own pixel.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn two_fingers_size_the_phone_and_leave_nothing_behind() {
    let test = "web_app::two_fingers_size_the_phone_and_leave_nothing_behind";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the scene sets the query
    for r in e2e(&node, &serve(&dist), &[], &["pinch"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The display alone made larger and smaller between its keys (`display-zoom`), on the demo core's two phones held on
/// their side, in a phone's window upright and sideways and a desktop's: the keys stand still, the display is cut off
/// clear of them, a tap is the pen at the pixel under it or presses the word there, and two fingers do neither.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_display_between_its_keys_has_a_size_of_its_own() {
    let test = "web_app::the_display_between_its_keys_has_a_size_of_its_own";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the scene sets the query
    let args = ["--windows", "430x739,932x366,1440x900"];
    for r in e2e(&node, &serve(&dist), &args, &["display-zoom"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// What the phone wants (`asks`), on the demo core with the camera and the microphone in use and the compass
/// calibrating, in an old small phone's window (320 px), a newer one's, a tablet's and a desktop's: one at a time in
/// the strip at the stage's foot, what the browser asks about first and the next as that is answered or folds into its
/// sign on the phone's bar, whose press says it again; none over a key or a display, none moving the phone under a
/// finger.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_phones_asks_come_one_after_another_over_no_key() {
    let test = "web_app::the_phones_asks_come_one_after_another_over_no_key";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the scene sets the query
    for r in e2e(&node, &serve(&dist), &[], &["asks"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// Haptics on the demo core (`haptics`), by the DevTools' touch in an iPhone's window (390 × 844 at 3 dppx, no
/// Vibration API), an Android's (412 × 915, `navigator.vibrate` recorded) and a desktop's: a key's tap presses and is
/// felt once (Android: 10 ms of vibration; iPhone: a click on the stage's hidden switch; desktop: nothing), and a tap
/// off the keys does neither. A call's vibrating alert is followed: on Android by vibration each run, on the iPhone and
/// the desktop by the phone's edges buzzing (still under reduced motion), silent between runs, all stopped by the red
/// key. The buzz rendered offline (`renderBuzz`, three 0.6 s runs) rises to 150–170 Hz over 200 ms, with an RMS within
/// 1 dB of 0.0176 and a peak of at most 0.15.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_key_press_is_felt_and_the_phones_vibra_followed() {
    let test = "web_app::a_key_press_is_felt_and_the_phones_vibra_followed";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the scene sets the query
    for r in e2e(
        &node,
        &serve(&dist),
        &["--devices", "iphone,android,desktop"],
        &["haptics"],
    ) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// The buzz against the phone's sound, queued 1.5 s after a silence, on the 6610i's 04.40 (`rm37-0440`), whose start
/// plays its tune with two vibra runs (`vibra-heard`), run as the host leaves it and again paused before the tune: each
/// buzz onset, paired by rhythm with its melody segment, lands where the machine spaced them (the scene's bounds) and
/// just after the sink reported it heard (`onVibraHeard`), with no dropout of 15 ms or more inside a run. With the
/// queue off, the buzz comes 0-30 ms after the motor. Knobs, passed to e2e.mjs through the environment:
/// `NGFXE_E2E_BUZZ_LEVEL` (whole dB, -30..0; default the app's level), `NGFXE_E2E_LATENCY_HINT` (the audio context's
/// output latency hint), `NGFXE_E2E_NO_PROBE=1` (the queue-off phase without its timing probe).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_buzz_lands_with_the_phones_sound_behind_its_queue() {
    let test = "web_app::the_buzz_lands_with_the_phones_sound_behind_its_queue";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    let Some(die) = ngfxe_tests::die_or_skip(test, "rm37-0440") else {
        return;
    };
    let _ = on_this_die(test, &dist, &die, &node, "", &[], &["vibra-heard"]);
}

/// The same page in a stock Firefox over WebDriver BiDi (`tools/browser/bidi.mjs`): the app starts with no exception
/// and asks nothing while loading; storage persistence is asked once, at the first phone made, and the phone runs with
/// the prompt unanswered. The 04.08 die boots to idle and the left soft key changes the screen, as in
/// `the_app_boots_the_die_to_idle_and_a_key_changes_the_screen`.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_app_starts_and_boots_the_die_to_idle_in_firefox() {
    let test = "web_app::the_app_starts_and_boots_the_die_to_idle_in_firefox";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !firefox_or_skip(test) {
        return;
    }
    let Some(r) = on_this_die(
        test,
        &dist,
        &die,
        &node,
        "",
        &["--browser", "firefox"],
        &["load", "boot"],
    ) else {
        return;
    };
    for one in &r {
        let browser = one["browser"].as_str().unwrap_or_default();
        assert!(browser.starts_with("Firefox/"), "{test}: in Firefox: {one}");
    }
    assert_eq!(r[0]["storage_asks"], 0, "{test}: no ask at load: {}", r[0]);
    assert_eq!(
        r[1]["storage_asks"],
        serde_json::json!({ "at_load": 0, "at_first_phone": 1, "at_end": 1 }),
        "{test}: one ask, at the first phone made: {}",
        r[1]
    );
}

/// On the booting die, `NumpadMultiply` presses the phone's `*` (the core's `keys_down`) with the browser's default
/// prevented; Alt+Shift+P pauses; a blur releases every key.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn numpad_multiply_presses_star_in_the_app() {
    let test = "web_app::numpad_multiply_presses_star_in_the_app";
    let Some(r) = on_die(test, "", &[], &["keys"]) else {
        return;
    };
    assert_eq!(r[0]["keydown"]["route"], "phone", "{test}: {}", r[0]);
    assert_eq!(
        r[0]["keydown"]["prevented"], true,
        "{test}: the browser's default kept: {}",
        r[0]
    );
}

/// The computer's keyboard on a phone with number keys (`test/computer-keys.mjs`): a kept key map's one changed line,
/// each line of the built-in one, the digits, `*`, `#` and `+` by the sign on three layouts, and no letter by itself.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_computers_keyboard_presses_the_phones_keys() {
    let test = "web_app::the_computers_keyboard_presses_the_phones_keys";
    on_die(test, "", &[], &["computer-keys"]);
}

/// A stopped phone survives a reload, listed with its memory and started from it, in OPFS and in IndexedDB
/// (`?store=idb`, the fallback without synchronous access handles).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_app_keeps_the_phone_through_a_reload() {
    let test = "web_app::the_app_keeps_the_phone_through_a_reload";
    for (query, store) in [("", "OPFS"), ("?store=idb", "IndexedDB")] {
        let Some(r) = on_die(test, query, &[], &["persist"]) else {
            return;
        };
        assert!(
            r[0]["storage"].as_str().is_some_and(|s| s.contains(store)),
            "{test}: kept in {store}: {}",
            r[0]
        );
    }
}

/// A phone stopped the moment it says it has a picture, and started again at once, in OPFS and IndexedDB
/// (`test/stopped-save.mjs`): the picture is on it whole, the bytes that were sent, and has no mark.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_stopped_as_it_saves_a_file_keeps_it_whole() {
    let test = "web_app::a_phone_stopped_as_it_saves_a_file_keeps_it_whole";
    for query in ["", "?store=idb"] {
        checked(
            test,
            query,
            "stopped-save",
            &["started_again", "not_marked", "same_bytes", "no_errors"],
        );
    }
}

/// A phone started with *Fast start* ticked (`test/fast-start.mjs`): its first forty seconds take less of the clock, its
/// sounds are as long as ever, and it goes on at its own speed, after a key at once. Long tier: four starts followed.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier long)"]
fn a_phone_starts_fast_where_that_is_chosen() {
    checked(
        "web_app::a_phone_starts_fast_where_that_is_chosen",
        "",
        "fast-start",
        &[
            "played",
            "lasted",
            "one_piece",
            "all_looked_at",
            "sooner",
            "own_speed_after",
            "own_speed_after_a_key",
            "not_unlimited",
            "no_errors",
        ],
    );
}

/// A phone's own files in the page (`test/phone-files.mjs`): listed by kind beside the running phone, a picture's thumbnail
/// and preview drawn, a file saved alone the same bytes as in *Export all content*, which holds them all with a README; a
/// text from the network read from the phone, its conversation saved and exported; the Java apps by their names and icons, one
/// deleted whole where the phone can; pictures added from the first screen and in a folder, and deleted; and as many files
/// again from the stopped phone's window over Home.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phones_own_files_are_listed_shown_and_saved() {
    checked(
        "web_app::a_phones_own_files_are_listed_shown_and_saved",
        "",
        "phone-files",
        &[
            "lists_files",
            "says_when",
            "prebuilt_told",
            "preview_drawn",
            "saved_by_its_name",
            "same_bytes_in_the_export",
            "export_is_everything",
            "readme_names_no_path",
            "text_read_from_the_phone",
            "conversation_saved",
            "text_in_the_export",
            "apps_by_name",
            "app_deleted_whole",
            "added_and_deleted",
            "install_queue_in_sight",
            "the_next_row_after_a_delete",
            "stopped_as_many",
            "stopped_says_when",
            "no_errors",
        ],
    );
}

/// The lists of a phone in *Phone content* (`test/phone-lists.mjs`), on the 1100, the 1600 and the 2300, which give a
/// computer their contacts alone, and on the 3100, which gives all: each list its description states has a row, is read
/// right after the start and exported, and the others are named under the rows, never asked for.
#[test]
#[ignore = "gate: real dies and the web build (cargo xtask validate --tier default)"]
fn a_phone_offers_the_lists_it_gives_a_computer_and_names_the_others() {
    let test = "web_app::a_phone_offers_the_lists_it_gives_a_computer_and_names_the_others";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for build in ["rh18-v0811", "rh64-v0702", "rm4-v0811", "rh19-v0631"] {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test}: {build}"), build) else {
            continue;
        };
        let (product, _) = ngfxe_catalogue::CATALOGUE.build(build).expect("a registered build");
        let l = product.abilities.lists.value().expect("its lists are stated");
        let stated: Vec<&str> = [
            ("contacts", l.contacts),
            ("messages", l.messages),
            ("calendar", l.calendar),
            ("calls", l.calls),
        ]
        .into_iter()
        .filter_map(|(name, given)| given.then_some(name))
        .collect();
        let r = on_this_die(
            &format!("{test} {build}"),
            &dist,
            &die,
            &node,
            "",
            &[],
            &["phone-lists"],
        );
        for r in r.iter().flatten() {
            assert_eq!(r["lists"], serde_json::json!(stated), "{test} {build}: {r}");
        }
    }
}

/// What a person asks of a phone's cable while something else waits (`test/cable-turns.mjs`): the contacts read while cards
/// wait for infrared; the messages, and an export, asked for as the phone starts, with the text on its SIM card; the
/// templates apart from the messages.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn what_waits_holds_up_nothing_on_the_cable() {
    checked(
        "web_app::what_waits_holds_up_nothing_on_the_cable",
        "",
        "cable-turns",
        &[
            "contacts_read_while_cards_wait",
            "nothing_says_an_install_has_the_cable",
            "the_cards_still_wait",
            "says_the_phone_is_starting",
            "the_text_on_the_card_is_there",
            "nothing_said_of_the_card",
            "templates_apart",
            "none_without_a_number",
            "export_has_the_text",
            "export_has_the_templates_last",
            "export_misses_nothing",
            "no_errors",
        ],
    );
}

/// The running phone's tab closed (`Target.closeTarget`) between two commits, then the app reopened: the folder holds
/// the last committed state (never older, never a mix), *Export phone instance* holds it with no journal file, the
/// phone powers on from it, and a clean stop leaves no journal.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_kept_state_holds_through_its_page_closed_mid_run() {
    let test = "web_app::the_kept_state_holds_through_its_page_closed_mid_run";
    let Some(r) = on_die(test, "", &[], &["kept-cut"]) else {
        return;
    };
    for check in [
        "committed_before",
        "never_older",
        "export_holds_it",
        "export_has_no_journal",
        "one_page",
        "powered_on",
        "closed_without_journal",
        "no_errors",
    ] {
        assert_eq!(r[0]["checks"][check], true, "{test}: {check}: {}", r[0]);
    }
}

/// The core gone under a running 6220 (`rh20-0408`), its module panicked or its worker ended by an error (`core-gone`):
/// the page says so, and the phone starts again in another core, by *Start again* twice in a row and by *Back to all
/// phones* and *Start*. Each time it is heard, this device's camera and microphone reach it, and its folder holds the
/// state it had kept, byte for byte.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_starts_again_after_its_core_was_gone() {
    core_gone("web_app::a_phone_starts_again_after_its_core_was_gone", "rh20-0408", "");
}

/// The same with a 6230 (`rh12-v0550`), whose NAND is kept beside its die.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_6230_starts_again_after_its_core_was_gone() {
    core_gone("web_app::a_6230_starts_again_after_its_core_was_gone", "rh12-v0550", "");
}

/// The same with a 7610 (`rh51-v4.0421.4`).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_7610_starts_again_after_its_core_was_gone() {
    core_gone(
        "web_app::a_7610_starts_again_after_its_core_was_gone",
        "rh51-v4.0421.4",
        "",
    );
}

/// The scene `core-gone` with the die of `build`, the app at `query`.
fn core_gone(test: &str, build: &str, query: &str) {
    let Some(die) = ngfxe_tests::die_or_skip(test, build) else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    on_this_die(test, &dist, &die, &node, query, &[], &["core-gone"]);
}

/// [`on_die`] for one `scene`, asserting each of its `checks`.
fn checked(test: &str, query: &str, scene: &str, checks: &[&str]) -> Option<Vec<serde_json::Value>> {
    let r = on_die(test, query, &[], &[scene])?;
    for check in checks {
        assert_eq!(r[0]["checks"][check], true, "{test}: {check}: {}", r[0]);
    }
    Some(r)
}

/// Two pages on one phone, in OPFS and IndexedDB (`?store=idb`): page B's Start asks (*This phone is open in another
/// tab*) and takes it over from page A, which stops at once, is told, and writes nothing more (the folder's files as B
/// left them, and A's workers' own log of their writes); A's *Export phone instance* holds the committed state and no
/// journal.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn one_tab_takes_a_phone_over_from_another_and_the_first_writes_nothing_after() {
    let test = "web_app::one_tab_takes_a_phone_over_from_another_and_the_first_writes_nothing_after";
    for query in ["", "?store=idb"] {
        checked(
            test,
            query,
            "owner-take-over",
            &[
                "asked",
                "a_stopped",
                "a_told",
                "b_runs",
                "a_writes_nothing",
                "a_logged_no_write",
                "a_export_committed",
                "export_has_no_journal",
                "plain_words",
                "no_errors",
            ],
        );
    }
}

/// Page B takes a phone over while page A's list of the files that came with it (`prebuilt.tsv`) is on its way into the
/// folder, in OPFS and IndexedDB: A's storage answers only once B has the phone, and A writes nothing there. B makes the
/// list itself, the same byte for byte.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_list_on_its_way_is_not_written_once_another_tab_has_the_phone() {
    let test = "web_app::a_list_on_its_way_is_not_written_once_another_tab_has_the_phone";
    for query in ["", "?store=idb"] {
        checked(
            test,
            query,
            "owner-late-list",
            &[
                "held_until_taken",
                "a_logged_no_write",
                "b_runs",
                "b_makes_the_list",
                "same_list",
                "no_errors",
            ],
        );
    }
}

/// The browser deletes the site's files while a 6230 (`rh12-v0550`), a 7610 (`rh51-v4.0421.4`) or an 8310
/// (`nhm7-v0620`), which has no memory card, runs from them, as Chrome does on a full disk or when a person clears the
/// site's data: the phone goes on, its page says that its state is not kept, and *Stop* brings Home and is done with the
/// phone, or another page takes the phone over. The 6220 is in `web_core.rs`.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_runs_on_and_stops_after_the_browser_deleted_its_files() {
    let test = "web_app::a_phone_runs_on_and_stops_after_the_browser_deleted_its_files";
    let scenes = [
        ("rh12-v0550", &["cleared-stop", "cleared-taken"][..]),
        ("rh51-v4.0421.4", &["cleared-stop"]),
        ("nhm7-v0620", &["cleared-stop"]),
    ];
    for (build, scenes) in scenes {
        let Some(die) = ngfxe_tests::die_or_skip(test, build) else {
            continue;
        };
        let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
            return;
        };
        let Some(node) = node_or_skip(test) else {
            return;
        };
        if !chrome_or_skip(test) {
            return;
        }
        on_this_die(test, &dist, &die, &node, "", &[], scenes);
    }
}

/// The whole way of a phone whose files the browser deletes while it runs, once a 6220 (`rh20-0408`), a 6230
/// (`rh12-v0550`) and a 7610 (`rh51-v4.0421.4`), the last two with a file on their memory card: a contact is written on its
/// keys, the files are deleted, a text comes in. *Export phone instance…* gives a zip made from the phone itself; after a
/// reload Home has no phone, and the one imported from the zip has the contact, the text and the card's file.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_whose_files_the_browser_deleted_is_exported_from_its_own_memory() {
    let test = "web_app::a_phone_whose_files_the_browser_deleted_is_exported_from_its_own_memory";
    for (build, takes_a_card) in [("rh20-0408", false), ("rh12-v0550", true), ("rh51-v4.0421.4", true)] {
        let Some(die) = ngfxe_tests::die_or_skip(test, build) else {
            continue;
        };
        let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
            return;
        };
        let Some(node) = node_or_skip(test) else {
            return;
        };
        if !chrome_or_skip(test) {
            return;
        }
        let scratch = TempDir::new("web-gone").unwrap_or_else(|e| panic!("{test}: a scratch directory: {e}"));
        let d = scratch.path();
        let mut zip = ngfxe_app_shell::zip::Zip::new();
        let mut add = |name: &str, bytes: &[u8]| {
            zip.add(&format!("gone-phone/{name}"), bytes, 1_790_000_000)
                .unwrap_or_else(|e| panic!("{test}: {name} into the zip: {e}"));
        };
        let nor = std::fs::read(&die).unwrap_or_else(|e| panic!("{test}: {}: {e}", die.display()));
        add("media/upp.nor", &nor);
        if let Ok(nand) = std::fs::read(die.with_extension("nand")) {
            add("media/upp.nand", &nand);
        }
        let mut extra = Vec::new();
        if takes_a_card {
            let now = ngfxe_app_files::PhoneTime::new(2005, [1, 1, 12, 0, 0]).expect("a time");
            let music: Vec<u8> = (0..300_000_u32).map(|n| (n * 7 % 251) as u8).collect();
            let at = d.join("Long.mp3");
            std::fs::write(&at, &music).expect("the card's file");
            let given = [ngfxe_app_files::card::Given {
                path: String::from("Music files/Long.mp3"),
                data: Some(music),
                time: None,
            }];
            let card = ngfxe_app_files::card::new_card(ngfxe_app_files::card::SIZES[0].1, now, &given).expect("a card");
            add("media/upp.mmc", &card.to_file());
            extra.extend([String::from("--gone-file"), at.display().to_string()]);
        }
        let zip_at = d.join("gone-phone.zip");
        std::fs::write(&zip_at, zip.finish().expect("a zip")).expect("the zip's file");
        extra.extend([String::from("--gone-zip"), zip_at.display().to_string()]);
        if let Some(shots) = shots_kept(&format!("cleared-export/{build}")) {
            extra.extend([String::from("--shots"), shots]);
        }
        let extra: Vec<&str> = extra.iter().map(String::as_str).collect();
        on_this_die(test, &dist, &die, &node, "", &extra, &["cleared-export"]);
    }
}

/// Where a scene's pictures are kept, `name` below the folder `NGFXE_SHOTS_KEEP` names; `None`: nowhere.
fn shots_kept(name: &str) -> Option<String> {
    std::env::var_os("NGFXE_SHOTS_KEEP").map(|k| PathBuf::from(k).join(name).display().to_string())
}

/// Page A runs a 6230 (`rh12-v0550`), in OPFS and IndexedDB, and stands still in the middle of its step, right before
/// it writes the phone's state, as a page the system puts to sleep; page B takes the phone over. What A does once it
/// goes on changes nothing of what B keeps: both memory files, the memory card (in IndexedDB A's write has it whole,
/// and B took it out meanwhile), the SIM card and the clock. In OPFS B waits for the files A has open.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_page_that_slept_before_a_write_does_not_write_into_a_phone_taken_over_meanwhile() {
    let test = "web_app::a_page_that_slept_before_a_write_does_not_write_into_a_phone_taken_over_meanwhile";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh12-v0550") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for query in ["", "?store=idb"] {
        on_this_die(test, &dist, &die, &node, query, &[], &["owner-late-write"]);
    }
}

/// A 6230's page (`rh12-v0550`), in OPFS and IndexedDB, closed in the middle of writing the copy of the memory its
/// phone starts from, and in the middle of packing it: in the page opened next the phone starts from its own memory,
/// whole, and no part of a copy lies among the copies ([`start_copy_cut`]).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_6230_starts_whole_after_its_page_closed_in_the_middle_of_a_copy() {
    start_copy_cut(
        "web_app::a_6230_starts_whole_after_its_page_closed_in_the_middle_of_a_copy",
        "rh12-v0550",
    );
}

/// The same with a 7610 (`rh51-v4.0421.4`).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_7610_starts_whole_after_its_page_closed_in_the_middle_of_a_copy() {
    start_copy_cut(
        "web_app::a_7610_starts_whole_after_its_page_closed_in_the_middle_of_a_copy",
        "rh51-v4.0421.4",
    );
}

/// The scene `start-copy-cut` with the die of `build`, in both storages.
fn start_copy_cut(test: &str, build: &str) {
    let Some(die) = ngfxe_tests::die_or_skip(test, build) else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for query in ["", "?store=idb"] {
        on_this_die(test, &dist, &die, &node, query, &[], &["start-copy-cut"]);
    }
}

/// Page A runs a 6230 (`rh12-v0550`) with a memory card, in OPFS and IndexedDB: page B's *Memory card…* neither takes the
/// card out nor puts another in, and says why; the card's files stay as they were, byte for byte; B's *Phone content* says
/// that the phone runs in another tab. Once A's phone has stopped, B takes out the card as A left it.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_memory_card_stays_as_it_is_while_another_tab_runs_its_phone() {
    let test = "web_app::a_memory_card_stays_as_it_is_while_another_tab_runs_its_phone";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh12-v0550") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for query in ["", "?store=idb"] {
        on_this_die(test, &dist, &die, &node, query, &[], &["owner-card"]);
    }
}

/// Page A runs the phone, in OPFS and IndexedDB: page B neither deletes nor resets it, and its *Clear all data* deletes
/// nothing, each saying which phone is open in another tab; every file stays. Once A's process is gone, B resets the phone,
/// deletes it and clears all data.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_open_in_another_tab_is_neither_deleted_nor_reset() {
    let test = "web_app::a_phone_open_in_another_tab_is_neither_deleted_nor_reset";
    for query in ["", "?store=idb"] {
        checked(
            test,
            query,
            "owner-delete",
            &[
                "delete_refused",
                "reset_refused",
                "clear_refused",
                "nothing_gone",
                "state_untouched",
                "a_runs_on",
                "lock_goes_with_its_page",
                "reset_waits_for_a_lock_that_goes",
                "reset_after",
                "deleted_after",
                "cleared_after",
                "no_errors",
            ],
        );
    }
}

/// Page A runs the phone and page B's Start asks; once A's tab closes, B's phone starts by itself within 30 s, with no
/// take-over.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_starts_by_itself_once_the_tab_that_ran_it_closes() {
    checked(
        "web_app::a_phone_starts_by_itself_once_the_tab_that_ran_it_closes",
        "",
        "owner-wait",
        &["b_runs", "within_the_wait", "no_take_over", "no_errors"],
    );
}

/// Two pages opened at once on a phone's `?power=` address, as a browser restores its tabs: one runs and keeps it, the
/// other says it is open in another tab and runs nothing.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn two_pages_opened_at_once_on_one_phone_run_it_once() {
    checked(
        "web_app::two_pages_opened_at_once_on_one_phone_run_it_once",
        "",
        "owner-restored",
        &["one_runs", "it_keeps", "no_errors"],
    );
}

/// What `kept-refused` checks, in either storage.
const REFUSED: [&str; 11] = [
    "refused_said_once",
    "nothing_raw",
    "still_whole",
    "not_kept_again_while_refused",
    "kept_again_said_once",
    "record_after",
    "export_committed",
    "export_of_one_moment",
    "export_has_no_journal",
    "plain_words",
    "no_errors",
];

/// In IndexedDB (`?store=idb`), commits refused by the origin's quota (`Storage.overrideQuotaForOrigin`) are reported once
/// with how to keep a moment, in plain words; once the quota is lifted the next commit is kept and reported once; after a
/// reload, *Export phone instance* holds the committed state, its card and its clock of that moment, and no journal.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_refused_kept_state_is_said_once_and_kept_again_once_the_storage_takes_it() {
    checked(
        "web_app::a_refused_kept_state_is_said_once_and_kept_again_once_the_storage_takes_it",
        "?store=idb",
        "kept-refused",
        &REFUSED,
    );
}

/// The same in OPFS, whose journal writes into space no quota takes back (a commit cut short there is
/// `ngfxe-app-shell`'s journal tests'): the phone's log and its replay are refused first, and that is the same one notice.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_s_files_refused_by_a_full_storage_are_said_once() {
    checked(
        "web_app::a_phone_s_files_refused_by_a_full_storage_are_said_once",
        "",
        "kept-refused",
        &REFUSED,
    );
}

/// With the origin's quota exceeded before the phone starts, the phone runs anyway, the bar's *Not kept* mark up (its
/// title says why and that a snapshot keeps a moment), reported once, and *Save snapshot* downloads; with the quota
/// lifted, keeping starts by itself and is reported once, and the mark goes.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_whose_state_cannot_be_kept_runs_marked_and_is_kept_once_it_can() {
    checked(
        "web_app::a_phone_whose_state_cannot_be_kept_runs_marked_and_is_kept_once_it_can",
        "",
        "kept-unopened",
        &[
            "runs",
            "marked",
            "said_once",
            "snapshot_downloaded",
            "kept_from_now_on_once",
            "nothing_more",
            "mark_gone",
            "kept_after",
            "plain_words",
            "no_errors",
        ],
    );
}

/// The checks of the tab left for another site and brought back (`bfcache-return`, `bfcache-return-touch`).
const BACK: [&str; 17] = [
    "committed_before",
    "whole_away",
    "never_older",
    "nothing_committed_away",
    "old_worker_gone",
    "listed_whole",
    "no_handle_refused",
    "loaded_again_after_cache",
    "start_shown_after_cache",
    "own_entry_replaced",
    "history_as_left",
    "lock_while_running",
    "no_lock_away",
    "lock_after",
    "powered_on",
    "closed_without_journal",
    "no_errors",
];

/// A tab left and brought back (`scene`), asserting `BACK` and `more`; prints how it came back.
fn left_and_back(test: &str, scene: &str, more: &[&str]) {
    let checks: Vec<&str> = BACK.iter().chain(more).copied().collect();
    if let Some(r) = checked(test, "", scene, &checks) {
        say(&format!(
            "{test}: came back by {}; not restored: {}",
            r[0]["how"], r[0]["not_restored"]
        ));
    }
}

/// The running phone's tab sent to another site and brought back by Back (from the back-forward cache or a plain load;
/// how is printed): the folder's state is as left, nothing committed while away; the old worker is gone and the files
/// reopen; the phone runs again, by itself where the browser had kept the page; the Web Lock is released while away
/// (probed from a tab on the app's `LICENSE.txt`) and held again once it runs; a clean stop leaves no journal.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_left_for_another_site_comes_back_whole_by_back() {
    left_and_back(
        "web_app::a_phone_left_for_another_site_comes_back_whole_by_back",
        "bfcache-return",
        &[],
    );
}

/// `a_phone_left_for_another_site_comes_back_whole_by_back` in a phone's viewport (touch): after the return a key is
/// pressed by a finger, and where the phone doesn't run by itself its card's Start is tapped.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_left_for_another_site_comes_back_whole_by_back_under_a_finger() {
    left_and_back(
        "web_app::a_phone_left_for_another_site_comes_back_whole_by_back_under_a_finger",
        "bfcache-return-touch",
        &["tap_after_return"],
    );
}

/// A page whose browser ended it while a phone ran, loaded again in the same tab: the phone runs again by itself, at Fit
/// though it was shown larger. The page says so for a moment, in the status bar, in a phone's bar or beside a phone on its
/// side, and the phone stands still for it. Ended again soon after, Home says so in one line with the phone's Start, which
/// starts it. Neither comes in the load after that line, in a second tab while the phone
/// runs in the first, after a reload (the person's, the app's own at an update), with the app's address opened anew in
/// that tab, or in the tab closed by the person and opened again.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_page_its_browser_closed_says_so_on_home_and_offers_the_phone_s_start() {
    checked(
        "web_app::a_page_its_browser_closed_says_so_on_home_and_offers_the_phone_s_start",
        "",
        "closed-page",
        &[
            "comes_back",
            "comes_back_after_a_person_s_start",
            "at_fit",
            "says_so_in_the_status_bar",
            "says_so_in_a_phone_s_bar",
            "says_so_beside_the_phone_on_its_side",
            "says_it_for_a_moment",
            "the_phone_stands_still",
            "said",
            "offers_start",
            "within_the_page",
            "as_the_card_below_it",
            "said_once",
            "starts_the_phone",
            "not_in_a_second_tab",
            "not_after_a_reload",
            "not_after_the_app_s_own_reload",
            "not_with_the_address_opened_anew",
            "not_in_a_tab_closed_and_opened_again",
            "no_errors",
        ],
    );
}

/// The browser's database answering nothing (a transaction held open), as WebKit's may for good: with the phones kept
/// there, Home, a phone's Start and the page's own start say within 25 seconds, not before 15, that closing the tab
/// helps, and go on once it answers, and a phone that runs is said not to be saved; on Home nothing moves or is covered
/// meanwhile, on a desktop's window and a phone's; with the phones kept in files, the same database is never spoken of.
/// With a phone whose DSP is the page's, which opens at once, and one whose Start has the core's other module loaded
/// first (`apart`).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_browser_s_database_that_answers_nothing_is_said_only_where_the_phones_are_kept_in_it() {
    let test = "web_app::a_browser_s_database_that_answers_nothing_is_said_only_where_the_phones_are_kept_in_it";
    let Some((dist, die, node)) = die_inputs(test) else {
        return;
    };
    let Some(other) = ngfxe_tests::die_or_skip(test, "rh37-v0622") else {
        return;
    };
    for (die, apart) in [(die, false), (other, true)] {
        let Some(r) = on_this_die(test, &dist, &die, &node, "", &[], &["storage-silent"]) else {
            return;
        };
        for check in [
            "said_on_home",
            "nothing_moves_or_is_covered",
            "said_as_the_phone_starts",
            "said_at_the_start",
            "said_of_a_running_phone",
            "after_its_seconds",
            "gone_with_the_answer",
            "silent_database_no_matter_in_files",
            "no_errors",
        ] {
            assert_eq!(r[0]["checks"][check], true, "{test}: {check}: {}", r[0]);
        }
        assert_eq!(r[0]["apart"], apart, "{test}: {}", r[0]);
    }
}

/// Stop's dialog: four choices in order, the recommended first and focused, the one keeping nothing last, apart and
/// never the default; Escape cancels. *Stop and delete this phone instance* removes the instance and its folder and
/// says the flash image stays; the image is still listed and another phone made from it runs.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn stop_and_delete_keeps_nothing_of_the_phone_and_leaves_its_firmware_image() {
    let test = "web_app::stop_and_delete_keeps_nothing_of_the_phone_and_leaves_its_firmware_image";
    let Some(r) = on_die(test, "", &[], &["discard"]) else {
        return;
    };
    for check in [
        "instance_gone",
        "folder_gone",
        "image_still_there",
        "another_phone_runs",
    ] {
        assert_eq!(r[0]["checks"][check], true, "{test}: {check}: {}", r[0]);
    }
}

/// The core keeps nothing of the files it reads from the browser's database, where the phones are kept there: an image
/// imported, its phone started and stopped twice, and once the engine has cleared what nobody holds none is left.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn nothing_read_from_the_browser_s_database_is_held_after_its_use() {
    checked(
        "web_app::nothing_read_from_the_browser_s_database_is_held_after_its_use",
        "",
        "storage-held",
        &["files_read", "none_still_held", "no_errors"],
    );
}

/// The RH-20 04.08 die imported, exported from its row (its bytes as kept, named after its firmware) and imported
/// again: the same bytes, so the image already kept, said plainly ("… was already imported") and counted as no new
/// image, its SHA-256 in storage the die's, listed as *Imported*.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn an_exported_image_comes_back_in_as_an_equal_image() {
    on_die(
        "web_app::an_exported_image_comes_back_in_as_an_equal_image",
        "",
        &[],
        &["export-image"],
    );
}

/// *Settings › Storage…* with the RH-20 04.08 die imported and a phone made of it: the flash image counted at a die's
/// size, the phone's folder listed, no leftovers; *Clear all data* empties the core's storage and loads the page again
/// with no phone and no image.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn storage_says_what_is_kept_and_clears_it_all_in_the_app() {
    on_die(
        "web_app::storage_says_what_is_kept_and_clears_it_all_in_the_app",
        "",
        &[],
        &["storage"],
    );
}

/// *Export phone instance* on a running phone downloads a zip with its kept die (16 MiB) and `rtc.txt`; after the
/// instance is deleted, *Import phone instance…* brings it back with its memory and it runs; importing the zip again
/// overwrites nothing.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn export_phone_gives_a_zip_in_the_app() {
    on_die("web_app::export_phone_gives_a_zip_in_the_app", "", &[], &["export"]);
}

/// An exported phone's zip comes back whatever its name (`export-names`): as a GUID with no extension in the flash
/// image picker, as `my phone backup.zip` by *Import phone instance…*, and dropped on the page under the download's
/// name and as the GUID; each time as the phone instance with its memory, never as a flash image.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn an_exported_phone_s_zip_comes_back_under_any_name_in_the_app() {
    on_die(
        "web_app::an_exported_phone_s_zip_comes_back_under_any_name_in_the_app",
        "",
        &[],
        &["export-names"],
    );
}

/// An ngfxe phone folder at `folder` (`media/upp.nor`, a copy of `die`) whose record (`image.stamp`) is a phone's
/// imported earlier: its source unknown, so its panel says `unknown (imported from …)`.
fn imported_phone_folder(folder: &Path, die: &Path) {
    std::fs::create_dir_all(folder.join("media")).expect("a scratch folder");
    std::fs::copy(die, folder.join("media").join("upp.nor")).expect("the die copied");
    std::fs::write(
        folder.join("image.stamp"),
        "imported_from = \"an earlier import (the test's)\"\n",
    )
    .expect("the record written");
}

/// An ngfxe phone folder (a copy of the die, recorded as imported earlier) through the folder picker and dropped on the
/// page: listed among the phones with its memory and its source `unknown (imported from …)`, and started.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_folder_comes_into_the_app_by_the_picker_and_by_a_drop() {
    let test = "web_app::a_phone_folder_comes_into_the_app_by_the_picker_and_by_a_drop";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    // made outside the repository, removed after
    let root = TempDir::new("web-app").expect("a scratch directory");
    let folder = root.path().join("web-app-phone");
    imported_phone_folder(&folder, &die);
    let folder_s = folder.display().to_string();
    let results = on_die(test, "", &["--folder", &folder_s], &["import", "drop"]);
    drop(root);
    for r in results.unwrap_or_default() {
        assert_eq!(r["imported"], true, "{test}: its source unknown (imported): {r}");
        assert_eq!(
            r["row"]["memory"], true,
            "{test}: among your phones with its memory: {r}"
        );
    }
}

/// A 6230 die (`rh12-v0550`, its NAND beside it) brought in on Home (`tiku-home`). Where the page offers its family,
/// its two files picked, its folder picked and its folder dropped, each on a fresh page: today's modules read none of
/// its images, so each loads the family's module first, and the image is listed as the 6230's, the family's module kept
/// for the next load. Where the page does not offer it, its two files picked are left out as the 6230's flash image,
/// not in this version. Never is a file of it said not to be a flash image. On its page, its NOR alone and then both of
/// its files are one image, which takes its NAND, each said plainly, with the page's line for each. A phone made of it
/// and exported, as made (never run: its zip carries the die laid from its image and the NAND beside it) and after a
/// run, its zip imported on a fresh page, is listed, the family's module started once the import has answered, and
/// starts and runs, with no error on the console. A shipped phone's image (`rh20-0408`) picked twice is one image, the
/// second import said plainly.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_6230_die_picked_or_dropped_on_home_loads_its_family_s_module_first() {
    let test = "web_app::a_6230_die_picked_or_dropped_on_home_loads_its_family_s_module_first";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh12-v0550") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    // a shipped phone's image for the same file picked twice, where it is here
    let upp = ngfxe_tests::die_or_skip(&format!("{test} (rh20-0408)"), "rh20-0408").map(|d| d.display().to_string());
    let extra: Vec<&str> = upp.as_deref().map(|u| vec!["--upp", u]).unwrap_or_default();
    on_this_die(test, &dist, &die, &node, "", &extra, &["tiku-home"]);
}

/// A 7610 die (`rh51-v4.0421.4`) brought in on Home (`wd2-home`). Where the page offers its family, its file picked on
/// a fresh page: today's modules read none of its images, so the family's module loads first, the image is listed as
/// the 7610's and kept for the next load, and a phone made of it starts and runs. Where the page does not offer it, its
/// file is left out as the 7610's flash image, not in this version, and nothing is kept.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_7610_die_picked_on_home_loads_its_family_s_module_first() {
    wd2_home(
        "web_app::a_7610_die_picked_on_home_loads_its_family_s_module_first",
        "rh51-v4.0421.4",
    );
}

/// The same with a 6600 die (`nhl10-v5.53.0`), listed or left out as the 6600's.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_6600_die_picked_on_home_loads_its_family_s_module_first() {
    wd2_home(
        "web_app::a_6600_die_picked_on_home_loads_its_family_s_module_first",
        "nhl10-v5.53.0",
    );
}

/// The scene `wd2-home` with the die of `build`.
fn wd2_home(test: &str, build: &str) {
    let Some(die) = ngfxe_tests::die_or_skip(test, build) else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    on_this_die(test, &dist, &die, &node, "", &[], &["wd2-home"]);
}

/// A new phone asked for as soon as its model's page is open, while the module just started has not listed the images yet
/// (`image-facts`: that listing kept back, as on a busy computer), from a 7610's, a 6230's and an 8310's die
/// (`rh51-v4.0421.4`, `rh12-v0550`, `nhm7-v0620`): the image's row is being read and its Start waits, the dialog opens as
/// on a settled page, with its memory card, and the phone is made with the card and with the options its phone takes; an
/// 8310's image is known already, and its dialog opens at once. The same image kept twice makes the same phone from
/// either.
#[test]
#[ignore = "gate: real dies and the web build (cargo xtask validate --tier default)"]
fn a_phone_asked_for_before_its_image_is_read_is_made_whole() {
    let test = "web_app::a_phone_asked_for_before_its_image_is_read_is_made_whole";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for build in ["rh51-v4.0421.4", "rh12-v0550", "nhm7-v0620"] {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test}: {build}"), build) else {
            continue;
        };
        on_this_die(
            &format!("{test} {build}"),
            &dist,
            &die,
            &node,
            "",
            &[],
            &["image-facts"],
        );
    }
}

/// FBUS and IrDA addresses typed into the Configure sheet: a PC tool's TCP client reaches the phone's FBUS through
/// `ngfxe bridge` (its version request ACKed) and an IrDA client connects; the links' lines report both coming and
/// going.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_links_reach_a_pc_tool_through_the_bridge_from_the_app() {
    // `ngfxe bridge` in process on a free port, for the page's origin alone, named by the environment's `links` (which
    // adds it to `connect-src`)
    let test = "web_app::the_links_reach_a_pc_tool_through_the_bridge_from_the_app";
    let Some((dist, die, node)) = die_inputs(test) else {
        return;
    };
    let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
        let bridge = ngfxe_hostlink::bridge::Server::open(
            ngfxe_hostlink::bridge::Options {
                ports: vec![0],
                origins: vec![page.to_owned()],
            },
            std::sync::Arc::new(|l: &str| say(&format!("bridge: {l}"))),
        )
        .expect("the bridge on a loopback port")
        .spawn();
        let links = format!("ws://{bridge}");
        (
            format!(r#"{{"schema": "ngfxe.env/1", "env": "local", "links": "{links}"}}"#),
            vec![links],
        )
    });
    let die_s = die.display().to_string();
    for r in e2e(&node, &url, &["--die", &die_s], &["links"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
}

/// A page aimed at `ngfxe bridge` on the person's own computer (as the hosted site's is) reaches none of its ports while it
/// loads, makes a phone, shows its PC tools before and beside the running phone, and starts it. The FBUS cable turned on,
/// it tries the ports in order, past a program that hangs up and a web server, to the bridge on the third, and a PC tool
/// gets the phone's answer through it.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_page_reaches_for_this_computer_only_once_a_link_is_on() {
    let test = "web_app::a_page_reaches_for_this_computer_only_once_a_link_is_on";
    let Some((dist, die, node)) = die_inputs(test) else {
        return;
    };
    let ports = ngfxe_site_policy::BRIDGE_PORTS;
    if let Some(p) = ports
        .iter()
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", **p)).is_err())
    {
        skip(test, &format!("port {p} is in use (`ngfxe bridge` running?)"));
        return;
    }
    let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
        let seen = std::sync::Arc::clone(&lines);
        let _ = ngfxe_hostlink::bridge::Server::open(
            ngfxe_hostlink::bridge::Options {
                ports: vec![ports[2]],
                origins: vec![page.to_owned()],
            },
            std::sync::Arc::new(move |l: &str| {
                say(&format!("bridge: {l}"));
                seen.lock().unwrap().push(l.to_owned());
            }),
        )
        .expect("the bridge on its third port")
        .spawn();
        (
            String::from(r#"{"schema": "ngfxe.env/1", "env": "local", "links": "bridge"}"#),
            ngfxe_site_policy::bridge_origins(),
        )
    });
    let die_s = die.display().to_string();
    let all = ports.map(|p| p.to_string()).join(",");
    let at = ports[2].to_string();
    let args = ["--die", die_s.as_str(), "--ports", &all, "--bridge-at", &at];
    for r in e2e(&node, &url, &args, &["links-reach"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
    let lines = lines.lock().unwrap();
    assert_eq!(
        lines.iter().filter(|l| l.contains("listening on")).count(),
        2,
        "{test}: the link as it came on, and at the port typed: {lines:?}"
    );
    assert!(
        lines.iter().all(|l| l.starts_with("link fbus")),
        "{test}: nothing else reached the bridge: {lines:?}"
    );
}

/// A first visit (no DSP asked or kept) runs the RH-20 04.08 die's own DSP code (LLE): the status bar names it, the
/// configuration offers it first and checked with HLE beside it, and nothing is kept until a person chooses. Other
/// tests' pages ask for HLE (`?dsp=hle`) unless they name LLE.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_first_visits_6220_runs_its_own_dsp_code() {
    let test = "web_app::a_first_visits_6220_runs_its_own_dsp_code";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    ngfxe_tests::web::has_or_fail(
        test,
        &dist,
        &["ngfxe_web_core_lle_bg.wasm"],
        "web build's LLE module (the DSP's own code)",
    );
    let _ = on_die(test, "", &[], &["own-dsp"]);
}

/// LLE (`?dsp=lle`) on the 04.08 die at full speed: the status bar names LLE; the phone reaches the network through its
/// own DSP code; the start-up tune is captured whole as a WAV; a `snap-lle-*` snapshot is saved and loaded. The
/// exported zip holds the snapshot, the sound, the replay log, `machine.txt` and the translator's profile, from which a
/// restart and a second phone of the same image start warm. The session's log replayed natively matches record for
/// record and reaches every snapshot at its step (`replays_exactly`).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_phones_own_dsp_code_runs_in_the_app() {
    let test = "web_app::the_phones_own_dsp_code_runs_in_the_app";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    ngfxe_tests::web::has_or_fail(
        test,
        &dist,
        &["ngfxe_web_core_lle_bg.wasm"],
        "web build's LLE module (the DSP's own code)",
    );
    let Some(results) = on_die(test, "", &[], &["lle"]) else {
        return;
    };
    // the session's log, replayed natively, reaches every snapshot the phone wrote, at its step
    if let (Some(zip), Some(die)) = (
        results[0]["zipFile"].as_str(),
        ngfxe_tests::die_or_skip(test, "rh20-0408"),
    ) {
        replays_exactly(test, Path::new(zip), &die);
    }
}

/// The members of a stored zip (method 0, local headers back to back) as *Export phone instance* writes it
/// (`src/emulator/libs/app/ngfxe-app-shell/src/zip.rs`): each name and its bytes.
fn stored_zip(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 30 <= b.len() && u32_at(at) == 0x0403_4b50 {
        assert_eq!(u16_at(at + 8), 0, "a stored member");
        let size = u32_at(at + 18) as usize;
        let (n, x) = (usize::from(u16_at(at + 26)), usize::from(u16_at(at + 28)));
        let name = String::from_utf8_lossy(&b[at + 30..at + 30 + n]).into_owned();
        let data = at + 30 + n + x;
        out.push((name, b[data..data + size].to_vec()));
        at = data + size;
    }
    out
}

/// A D4SN snapshot's sections, its header left out (a capture's and a save's headers say how each was taken): each
/// name and its bytes.
fn sections_of(f: &[u8]) -> Vec<(String, Vec<u8>)> {
    let payload = &f[ngfxe_emu_state::d4sn::HEADER_BYTES..];
    ngfxe_emu_state::Framing::new(payload)
        .map(|s| {
            let s = s.expect("a well-framed snapshot");
            (s.name_lossy(), payload[s.range].to_vec())
        })
        .collect()
}

/// Replays the exported session log with `ngfxe run --replay` in process (as `content_install.rs` does): the replay's
/// log equals the session's, and at each snapshot's step (the person's save, the rewind captures) the machine equals
/// that snapshot, section for section.
fn replays_exactly(test: &str, zip: &Path, die: &Path) {
    use ngfxe_emu_proto::decode_replay;
    let files = stored_zip(&std::fs::read(zip).expect("the exported zip"));
    let _ = std::fs::remove_file(zip);
    // the folder as the browser's storage held it (`phones/<slug>/…`, the paths the session's options name), the
    // replay run beside it; `rtc.txt` left out: the session started with a new phone's backup domain (none), and the
    // zip's is from the session's end
    let scratch = TempDir::new("web-app-lle").expect("a scratch directory");
    let dir = scratch.path();
    let root = dir.join("phones");
    for (name, bytes) in files.iter().filter(|(n, _)| !n.ends_with("/rtc.txt")) {
        let p = root.join(name);
        std::fs::create_dir_all(p.parent().expect("a folder")).expect("a folder");
        std::fs::write(&p, bytes).expect("written");
    }
    let log = files
        .iter()
        .map(|(n, _)| n)
        .find(|n| n.ends_with("/session.ngrl"))
        .unwrap_or_else(|| panic!("{test}: no session log in the zip"));
    let log_path = root.join(log);
    // the session's copy of the die it started from, where it made one: packed beside the name its log gives (as 0.4
    // kept it, that name itself), which `ngfxe run` reads either way
    let start = log_path.with_file_name("start.nor");
    let flash = if start.is_file() || start.with_file_name("start.nor.gz").is_file() {
        start
    } else {
        die.to_path_buf()
    };
    let (_, records) = decode_replay(&std::fs::read(&log_path).expect("the log")).expect("a log");
    let snaps: Vec<(u64, &str, &[u8])> = files
        .iter()
        .filter(|(n, _)| n.contains("/snapshots/") && n.ends_with(".snap"))
        .map(|(n, b)| {
            let steps = ngfxe_emu_state::d4sn::File::parse(b, n)
                .map(|f| f.info.steps)
                .expect("a snapshot");
            (steps, n.as_str(), b.as_slice())
        })
        .collect();
    assert!(!snaps.is_empty(), "{test}: no snapshot in the zip");
    let end = snaps
        .iter()
        .map(|s| s.0)
        .chain(records.iter().map(|r| r.step))
        .max()
        .unwrap_or(0)
        + 1;
    let points: Vec<String> = snaps.iter().map(|s| s.0.to_string()).collect();
    let out = dir.join("replay.snap");
    let relog = dir.join("replay.ngrl");
    let snapshots = root
        .join(log)
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(|p| p.join("snapshots"));
    let mut args = vec![
        "run".to_owned(),
        "--flash".to_owned(),
        flash.display().to_string(),
        "--replay".to_owned(),
        log_path.display().to_string(),
        "--steps".to_owned(),
        end.to_string(),
        "--snapshot-at".to_owned(),
        points.join(","),
        "--snapshot-out".to_owned(),
        out.display().to_string(),
        "--log".to_owned(),
        relog.display().to_string(),
        "--quiet".to_owned(),
    ];
    if let Some(s) = snapshots {
        args.extend(["--snapshots".to_owned(), s.display().to_string()]);
    }
    let was = std::env::current_dir().expect("the working folder");
    std::env::set_current_dir(dir).expect("the replay's folder");
    let (code, _, _) = ngfxe_tests::session::in_process(&args);
    std::env::set_current_dir(was).expect("the working folder again");
    assert_eq!(
        code,
        0,
        "{test}: ngfxe run --replay exited {code}: ngfxe {}",
        args.join(" ")
    );
    let (_, relogged) = decode_replay(&std::fs::read(&relog).expect("the replay's log")).expect("a log");
    assert_eq!(relogged, records, "{test}: the replay's log is not the session's");
    for (steps, name, bytes) in &snaps {
        let at = dir.join(format!("replay-{steps}.snap"));
        let got = std::fs::read(&at).unwrap_or_else(|e| panic!("{test}: the replay's snapshot at {steps}: {e}"));
        assert!(
            sections_of(&got) == sections_of(bytes),
            "{test}: the replay's machine at step {steps} is not {name}'s"
        );
    }
    say(&format!(
        "{test}: the session's log replayed natively, {} records the same; the machine at {} snapshots' steps ({}) \
         theirs, section for section",
        records.len(),
        snaps.len(),
        points.join(", ")
    ));
}

/// A phone whose `machine.txt` says an older ngfxe kept it (behaviour 3): Start asks (*Another ngfxe version*, no
/// behaviour number shown); *Keep it and start* runs it from its kept state and rewrites `machine.txt` as this ngfxe's.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_an_older_ngfxe_kept_is_asked_about_at_power_on() {
    on_die(
        "web_app::a_phone_an_older_ngfxe_kept_is_asked_about_at_power_on",
        "",
        &[],
        &["kept"],
    );
}

/// *Emulator › Screenshot* (a PNG) and *Save snapshot* each download; after the phone is closed and the page reloaded,
/// the exported zip holds both (at least 7 entries). The snapshot downloads from the page's record, since a browser
/// asks before a page's second automatic download.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn screenshots_and_snapshots_come_out_of_the_app() {
    let test = "web_app::screenshots_and_snapshots_come_out_of_the_app";
    let Some(r) = on_die(test, "", &[], &["shots"]) else {
        return;
    };
    assert!(
        r[0]["entries"].as_array().is_some_and(|e| e.len() >= 7),
        "{test}: the zip's entries: {}",
        r[0]
    );
}

/// The RM-37 04.40 phone through a local gateway with *Convert pages to be viewable on the phone* set to *Off
/// (bypass)*: the canned mixed-content site (`mix.test`, a deck and two pictures) arrives as served, the status says
/// so, and the relay's log names the host. `the_app_opens_a_page_through_the_relay_cross_origin` covers the default
/// setting.
#[test]
#[ignore = "gate: a real die, the web build and the relay (cargo xtask validate --tier default)"]
fn the_app_opens_a_page_as_served_through_the_relay() {
    let test = "web_app::the_app_opens_a_page_as_served_through_the_relay";
    let Some((dist, _, node)) = die_inputs(test) else {
        return;
    };
    let Some(die) = ngfxe_tests::die_or_skip(test, "rm37-0440") else {
        return;
    };
    let mut relay = None;
    let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
        let r = ngfxe_tests::web::LocalRelay::start(test, page, None, "ngfxe_code_local");
        let text = r.as_ref().map_or_else(String::new, |r| {
            format!(
                r#"{{"schema": "ngfxe.env/1", "env": "local", "internet": {{"relay": "{}/api/internet/v1", "wire": 1, "cookie": null}}}}"#,
                r.origin
            )
        });
        let connect = r.as_ref().map(|r| vec![r.origin.clone()]).unwrap_or_default();
        relay = r;
        (text, connect)
    });
    let Some(relay) = relay else { return };
    let die_s = die.display().to_string();
    let args = [
        "--die",
        die_s.as_str(),
        "--address",
        "mix.test",
        "--content",
        "served",
        "--through",
        "ngfxe's gateway",
    ];
    for r in e2e(&node, &url, &args, &["internet"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
        assert_eq!(
            r["internet"]["as_served"], true,
            "{test}: the status says the pages came as served: {r}"
        );
    }
    let lines = relay.lines();
    say(&format!("{test}: the relay's log {lines:?}"));
    assert!(
        lines.iter().any(|l| l.contains("host=mix.test outcome=200")),
        "{test}: the page came through the relay: {lines:?}"
    );
}

/// The hosted setup on loopback: `env.json` names a local gateway on another origin. The RM-37 04.40 phone opens
/// `wap.test` by *Services › Go to address*, the core asking the relay cross-origin with credentials; the form says
/// *Through ngfxe's gateway* (never *this computer*), the status's internet row *ngfxe's gateway*, and the relay's log
/// names `wap.test` but never its path.
#[test]
#[ignore = "gate: a real die, the web build and the relay (cargo xtask validate --tier default)"]
fn the_app_opens_a_page_through_the_relay_cross_origin() {
    let test = "web_app::the_app_opens_a_page_through_the_relay_cross_origin";
    let Some((dist, _, node)) = die_inputs(test) else {
        return;
    };
    let Some(die) = ngfxe_tests::die_or_skip(test, "rm37-0440") else {
        return;
    };
    let mut relay = None;
    let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
        let r = ngfxe_tests::web::LocalRelay::start(test, page, None, "ngfxe_code_local");
        let text = r.as_ref().map_or_else(String::new, |r| {
            format!(
                r#"{{"schema": "ngfxe.env/1", "env": "local", "internet": {{"relay": "{}/api/internet/v1", "wire": 1, "cookie": null}}}}"#,
                r.origin
            )
        });
        let connect = r.as_ref().map(|r| vec![r.origin.clone()]).unwrap_or_default();
        relay = r;
        (text, connect)
    });
    let Some(relay) = relay else { return };
    let die_s = die.display().to_string();
    let args = [
        "--die",
        die_s.as_str(),
        "--address",
        "wap.test",
        "--through",
        "ngfxe's gateway",
    ];
    for r in e2e(&node, &url, &args, &["internet"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
    let lines = relay.lines();
    say(&format!("{test}: the relay's log {lines:?}"));
    assert!(
        lines.iter().any(|l| l.contains("host=wap.test outcome=200")),
        "{test}: the page came through the relay: {lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.contains("wap.test/")),
        "{test}: the log names the host alone"
    );
}

/// A site by its address: the 6610i (RM-37 04.40) types `127.0.0.1:PORT` (the colon is key 1's thirteenth tap) and a
/// local gateway on the network with loopback allowed (`NGFXE_GW_INTERNET=network`, `NGFXE_GW_ALLOW_LOOPBACK=1`)
/// fetches the test's page: it arrives as served, the status says *ngfxe's gateway*, and the relay logs the address
/// with a `200`.
#[test]
#[ignore = "gate: a real die, the web build and the relay (cargo xtask validate --tier default)"]
fn the_6610i_opens_a_page_by_its_address_through_the_relay() {
    // the operator's WAP gateway fetches through the relay's hosted rules, which pass an address written as four
    // decimal numbers through to the guard
    let test = "web_app::the_6610i_opens_a_page_by_its_address_through_the_relay";
    let Some((dist, _, node)) = die_inputs(test) else {
        return;
    };
    let Some(die) = ngfxe_tests::die_or_skip(test, "rm37-0440") else {
        return;
    };
    // the test's own site on loopback: one HTML page, every request counted
    let site = std::net::TcpListener::bind("127.0.0.1:0").expect("the trial's site binds");
    let port = site.local_addr().expect("its address").port();
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = std::sync::Arc::clone(&asked);
    std::thread::spawn(move || {
        use std::io::{Read as _, Write as _};
        let page = b"<html><head><title>By address</title></head><body><p>A page by its address.</p></body></html>";
        for c in site.incoming().flatten() {
            let mut c = c;
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if c.read(&mut b).unwrap_or(0) == 0 {
                    break;
                }
                head.push(b[0]);
            }
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                page.len()
            );
            let _ = c.write_all(resp.as_bytes());
            let _ = c.write_all(page);
        }
    });
    let mut relay = None;
    let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
        let r = ngfxe_tests::web::LocalRelay::start_with(
            test,
            page,
            None,
            "ngfxe_code_local",
            &[("NGFXE_GW_INTERNET", "network"), ("NGFXE_GW_ALLOW_LOOPBACK", "1")],
        );
        let text = r.as_ref().map_or_else(String::new, |r| {
            format!(
                r#"{{"schema": "ngfxe.env/1", "env": "local", "internet": {{"relay": "{}/api/internet/v1", "wire": 1, "cookie": null}}}}"#,
                r.origin
            )
        });
        let connect = r.as_ref().map(|r| vec![r.origin.clone()]).unwrap_or_default();
        relay = r;
        (text, connect)
    });
    let Some(relay) = relay else { return };
    let die_s = die.display().to_string();
    let address = format!("127.0.0.1:{port}");
    let args = [
        "--die",
        die_s.as_str(),
        "--address",
        address.as_str(),
        "--content",
        "served",
        "--through",
        "ngfxe's gateway",
    ];
    for r in e2e(&node, &url, &args, &["internet"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
        assert_eq!(r["internet"]["as_served"], true, "{test}: {r}");
    }
    let lines = relay.lines();
    say(&format!("{test}: the relay's log {lines:?}"));
    assert!(
        lines.iter().any(|l| l.contains(&format!("host={address} outcome=200"))),
        "{test}: the page came through the relay: {lines:?}"
    );
    assert!(
        asked.load(std::sync::atomic::Ordering::SeqCst) >= 1,
        "{test}: the trial's site was asked"
    );
}

/// A stand-in in front of the local gateway (`relay-faults`) drops connections, then answers `503` (`Retry-After: 1`)
/// and `429` (`Retry-After: 3`): the app starts without waiting and shows the RM-37 04.40 phone's way *unavailable*;
/// going offline and online shows in the status bar and a toast and retries at once; `wap.test` comes through by
/// retries paced by `Retry-After`, with no internet error after.
#[test]
#[ignore = "gate: a real die, the web build and the relay (cargo xtask validate --tier default)"]
fn the_phone_rides_out_a_failing_relay() {
    let test = "web_app::the_phone_rides_out_a_failing_relay";
    let Some((dist, _, node)) = die_inputs(test) else {
        return;
    };
    let Some(die) = ngfxe_tests::die_or_skip(test, "rm37-0440") else {
        return;
    };
    let stand_in = ngfxe_tests::web::free_port();
    let mut relay = None;
    let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
        let r = ngfxe_tests::web::LocalRelay::start(test, page, None, "ngfxe_code_local");
        let origin = format!("http://127.0.0.1:{stand_in}");
        let text = format!(
            r#"{{"schema": "ngfxe.env/1", "env": "local", "internet": {{"relay": "{origin}/api/internet/v1", "wire": 1, "cookie": null}}}}"#
        );
        relay = r;
        (text, vec![origin])
    });
    let Some(relay) = relay else { return };
    let die_s = die.display().to_string();
    let port = stand_in.to_string();
    let args = [
        "--die",
        die_s.as_str(),
        "--address",
        "wap.test",
        "--stand-in",
        port.as_str(),
        "--upstream",
        relay.origin.as_str(),
    ];
    for r in e2e(&node, &url, &args, &["relay-faults"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
    let lines = relay.lines();
    assert!(
        lines.iter().any(|l| l.contains("host=wap.test outcome=200")),
        "{test}: the page came through the relay at last: {lines:?}"
    );
}

/// The opt-in counts, recorded in front of a local gateway (`counts`) on the RM-37 04.40 phone: off (the default), a
/// hidden page sends nothing; turned on in Settings, it sends one `text/plain` report of numbers in the gateway's keys
/// (seconds by speed, phone by model, DSP mode), which the gateway accepts (`204`) and does not log.
#[test]
#[ignore = "gate: a real die, the web build and the relay (cargo xtask validate --tier default)"]
fn the_app_sends_its_counts_only_when_turned_on() {
    let test = "web_app::the_app_sends_its_counts_only_when_turned_on";
    let Some((dist, _, node)) = die_inputs(test) else {
        return;
    };
    let Some(die) = ngfxe_tests::die_or_skip(test, "rm37-0440") else {
        return;
    };
    let stand_in = ngfxe_tests::web::free_port();
    let mut relay = None;
    let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
        let r = ngfxe_tests::web::LocalRelay::start(test, page, None, "ngfxe_code_local");
        let origin = format!("http://127.0.0.1:{stand_in}");
        let text = format!(
            r#"{{"schema": "ngfxe.env/1", "env": "local", "internet": {{"relay": "{origin}/api/internet/v1", "wire": 1, "cookie": null}}}}"#
        );
        relay = r;
        (text, vec![origin])
    });
    let Some(relay) = relay else { return };
    let die_s = die.display().to_string();
    let port = stand_in.to_string();
    let args = [
        "--die",
        die_s.as_str(),
        "--stand-in",
        port.as_str(),
        "--upstream",
        relay.origin.as_str(),
    ];
    for r in e2e(&node, &url, &args, &["counts"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
    let lines = relay.lines();
    assert!(
        !lines.iter().any(|l| l.contains("counts")),
        "{test}: the gateway's log names no report: {lines:?}"
    );
}

/// The 3220's 06.22 (its Java through its own access point).
/// A region of the firmware's frame (a scenario script's `X,Y,W,H`) in the pixels of a screenshot of `build`'s phone:
/// offset by where the frame lies in the board's view, as the scenario runner reads it.
fn frame_region(build: &str, region: &str) -> String {
    let board = ngfxe_catalogue::CATALOGUE
        .build(build)
        .and_then(|(_, b)| b.pins)
        .map(|p| p.board)
        .unwrap_or_else(|| panic!("{build}: no board its die is laid on"));
    ngfxe_tests::scn::in_view(board, region)
}

const RELAY_BUILD: &str = "rh37-v0622";
/// The 3220's form titled `110`, the echo's first octet: its title bar's hash (`internet_replay`'s `ANSWERED_RH37`).
const RELAY_ANSWERED: &str = "71B88BCAF768C257";

/// A MIDlet's `socket://echo.relay.test:7000` through the gateway's relay WebSocket (`NGFXE_GW_RELAY=on`,
/// `NGFXE_GW_RELAY_TCP=7000`) to the canned echo, on the 3220 (RH-37 06.22, its recorded DSP): the MIDlet (the
/// testkit's `net_jar`) dropped, installed and opened from *Applications › Games* titles its form `110`, the echo's
/// first octet (by its hash); the gateway logs the lookup and the closed link, 13 octets each way. Every place on the
/// relay is taken when the MIDlet connects: the page says the gateway busy, and the connection takes the place given
/// back meanwhile.
#[test]
#[ignore = "gate: the 3220's die, the web build and the relay (cargo xtask validate --tier default)"]
fn a_midlets_own_connection_goes_through_the_relays_websocket() {
    let test = "web_app::a_midlets_own_connection_goes_through_the_relays_websocket";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    let Some(die) = ngfxe_tests::die_or_skip(test, RELAY_BUILD) else {
        return;
    };
    let scratch = TempDir::new("web-relay").expect("a scratch directory");
    let dir = scratch.path();
    let jar = dir.join("NgEcho.jar");
    std::fs::write(
        &jar,
        synth::net_jar("NgEcho", "socket://echo.relay.test:7000", "ngfxe relay\r\n"),
    )
    .expect("the MIDlet written");
    let mut relay = None;
    let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
        // 7000 is not among the relay's default ports (web and mail), so the gateway is given it, as an operator's
        // list would
        let r = ngfxe_tests::web::LocalRelay::start_with(
            test,
            page,
            None,
            "ngfxe_code_local",
            &[("NGFXE_GW_RELAY", "on"), ("NGFXE_GW_RELAY_TCP", "7000")],
        );
        let text = r.as_ref().map_or_else(String::new, |r| {
            format!(
                r#"{{"schema": "ngfxe.env/1", "env": "local", "internet": {{"relay": "{}/api/internet/v1", "wire": 1, "cookie": null}}}}"#,
                r.origin
            )
        });
        // the relay's origin and its WebSocket's: `connect-src` names both, as the site's render does (an `http://`
        // source covers no `ws://` URL)
        let connect = r
            .as_ref()
            .map(|r| vec![r.origin.clone(), r.origin.replacen("http://", "ws://", 1)])
            .unwrap_or_default();
        relay = r;
        (text, connect)
    });
    let Some(relay) = relay else { return };
    // the DSP the build's goldens were recorded on; `none` asks for nothing: the page's default, LLE
    let dsp = ngfxe_tests::recorded_dsp(RELAY_BUILD)
        .get(1)
        .cloned()
        .unwrap_or_else(|| String::from("none"));
    let (die_s, jar_s) = (die.display().to_string(), jar.display().to_string());
    let shots = dir.join("shots").display().to_string();
    // the form's title bar, as the scenario's checkpoint hashes it
    let title = frame_region(RELAY_BUILD, "0,0,128,12");
    let args = [
        "--die",
        die_s.as_str(),
        "--jar",
        jar_s.as_str(),
        "--region",
        title.as_str(),
        "--answered",
        RELAY_ANSWERED,
        "--dsp",
        dsp.as_str(),
        "--shots",
        shots.as_str(),
        "--full",
        relay.origin.as_str(),
    ];
    let results = e2e(&node, &url, &args, &["relay"]);
    let lines = relay.lines();
    say(&format!("{test}: the relay's log {lines:?}"));
    for r in results {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r} (the screens in {shots})");
        let busy = r["busy"].as_str().unwrap_or_default();
        assert!(busy.starts_with("Gateway busy"), "{test}: the page's words: {r}");
    }
    assert!(
        lines
            .iter()
            .any(|l| l.contains("method=LOOKUP host=echo.relay.test outcome=address")),
        "{test}: the name asked of the gateway: {lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains(" relay=tcp far=1.2.3.4:7000 end=closed up=13 down=13 ")),
        "{test}: the link, closed, a line each way: {lines:?}"
    );
}

/// Net test's archive from `cargo xtask midlets` (`<target>/midlets/jnet/jnet.jar`), or why there is none.
fn jnet_jar() -> Result<PathBuf, String> {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .parent()
        .ok_or("no target folder")?
        .to_path_buf();
    let jar = target.join("midlets").join("jnet").join("jnet.jar");
    if jar.is_file() {
        Ok(jar)
    } else {
        Err(format!(
            "no {}: build it with `cargo xtask midlets` (a JDK 8 and ProGuard)",
            jar.display()
        ))
    }
}

/// Net test (`tests/midlets/jnet`, the internet row's `internet-jnet` suite) through the web app and a local gateway
/// (`NGFXE_GW_RELAY=on`, the canned echo on TCP 80 and 7000 and UDP 7000), on the 6220 (RH-20 04.08, MIDP 1.0) and the
/// 3220 (RH-37 06.22, MIDP 2.0) on their recorded DSPs: the suite dropped, opened from Games, its network access
/// allowed. Its form's lines hash as the native cell's (`internet-jnet`'s `results`). The gateway's lines name each
/// kind: the 6220's http:// GET and POST through the gateway's internet route and its socket:// through the relay
/// (it offers no datagram://); the 3220's http:// to the site itself, its socket:// and its datagram://, all through the
/// relay.
#[test]
#[ignore = "gate: the 6220's and the 3220's dies, the web build, the relay and Net test (cargo xtask validate --tier default)"]
fn a_java_apps_connections_go_through_the_web_app_and_the_gateway() {
    let test = "web_app::a_java_apps_connections_go_through_the_web_app_and_the_gateway";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    let jar = match jnet_jar() {
        Ok(j) => j,
        Err(why) => {
            skip(test, &why);
            return;
        }
    };
    let d = ngfxe_tests::scn::definitions().expect("the scenarios");
    let g = shards::load_repo(&repo_root()).expect("the goldens");
    let s = d.scenario("internet-jnet").expect("the scenario internet-jnet");
    // the build, its walk, and the gateway's lines its kinds leave
    let phones: [(&str, &str, &[&str]); 2] = [
        (
            "rh20-0408",
            "rh20",
            &[
                "method=GET host=echo.relay.test outcome=200 bytes=10 ",
                "method=POST host=echo.relay.test outcome=200 bytes=10 ",
                "method=LOOKUP host=echo.relay.test outcome=address",
                " relay=tcp far=1.2.3.4:7000 end=closed up=11 down=11 ",
            ],
        ),
        (
            "rh37-v0622",
            "rh37",
            &[
                "method=LOOKUP host=echo.relay.test outcome=address",
                " relay=tcp far=1.2.3.4:80 end=closed up=208 down=94 ",
                " relay=tcp far=1.2.3.4:80 end=closed up=266 down=94 ",
                " relay=tcp far=1.2.3.4:7000 end=closed up=11 down=11 ",
                " relay=udp far=1.2.3.4:7000 end=",
            ],
        ),
    ];
    for (build, walk, wanted) in phones {
        let test = format!("{test}::{build}");
        let Some(die) = ngfxe_tests::die_or_skip(&test, build) else {
            continue;
        };
        let answered = g
            .for_run(s, build)
            .get("results")
            .unwrap_or_else(|| panic!("{test}: internet-jnet's results on {build} have no golden"))
            .join(",");
        let scratch = TempDir::new("web-jnet").expect("a scratch directory");
        let dir = scratch.path();
        let mut relay = None;
        let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
            let r = ngfxe_tests::web::LocalRelay::start_with(
                &test,
                page,
                None,
                "ngfxe_code_local",
                &[
                    ("NGFXE_GW_RELAY", "on"),
                    ("NGFXE_GW_RELAY_TCP", "80,7000"),
                    ("NGFXE_GW_RELAY_UDP", "7000"),
                ],
            );
            let text = r.as_ref().map_or_else(String::new, |r| {
                format!(
                    r#"{{"schema": "ngfxe.env/1", "env": "local", "internet": {{"relay": "{}/api/internet/v1", "wire": 1, "cookie": null}}}}"#,
                    r.origin
                )
            });
            let connect = r
                .as_ref()
                .map(|r| vec![r.origin.clone(), r.origin.replacen("http://", "ws://", 1)])
                .unwrap_or_default();
            relay = r;
            (text, connect)
        });
        let Some(relay) = relay else { return };
        let dsp = ngfxe_tests::recorded_dsp(build)
            .get(1)
            .cloned()
            .unwrap_or_else(|| String::from("none"));
        let (die_s, jar_s) = (die.display().to_string(), jar.display().to_string());
        let shots = dir.join("shots").display().to_string();
        let page = frame_region(build, "0,12,128,100");
        let args = [
            "--die",
            die_s.as_str(),
            "--jar",
            jar_s.as_str(),
            "--walk",
            walk,
            "--region",
            page.as_str(),
            "--answered",
            answered.as_str(),
            "--dsp",
            dsp.as_str(),
            "--shots",
            shots.as_str(),
        ];
        let results = e2e(&node, &url, &args, &["relay"]);
        let lines = relay.lines();
        say(&format!("{test}: the gateway's log {lines:?}"));
        for r in results {
            say(&format!("{test}: {r}"));
            assert_eq!(r["ok"], true, "{test}: {r} (the screens in {shots})");
        }
        for w in wanted {
            assert!(
                lines.iter().any(|l| l.contains(w)),
                "{test}: the gateway's line {w:?}: {lines:?}"
            );
        }
    }
}

/// The local TLS rig (`src/emulator/apps/ngfxe-app-ui/test/tls-rig.mjs`: a throwaway openssl CA, `app.ngfxe.test` and
/// `gw.ngfxe.test` on loopback by Chrome's resolver rules, dev's environment, the gateway gated by the code's SHA-256):
/// without the code only `/pass/` is served; `/pass/#<code>` sets the cookie, drops the fragment and goes to `/`; the
/// core's worker reaches the relay with the cookie, by `GET` and `POST`; a changed code fails the `env.json` probe; the
/// access page follows the kept mode (dark by default) under the site's policy.
#[test]
#[ignore = "gate: the web build, the relay, openssl and Chrome (cargo xtask validate --tier default)"]
fn the_access_code_reaches_the_relay_from_the_worker_over_tls() {
    let test = "web_app::the_access_code_reaches_the_relay_from_the_worker_over_tls";
    let Some(dist) = dist_or_skip(test, &["app/index.html", "app/pass/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    let Some(gateway) = ngfxe_tests::web::exe_or_skip(test, "NGFXE_GATEWAY_EXE", "relay (ngfxe-gateway)") else {
        return;
    };
    if !openssl_or_skip(test) {
        return;
    }
    let scratch = TempDir::new("tls-rig").expect("a scratch directory");
    let tmp = scratch.path();
    let site = tmp.join("site");
    std::fs::create_dir_all(site.join("pass")).expect("the rig's folder");
    // dev's environment as `cargo xtask app render --env dev` makes it, with the rig's relay and gate domain
    let relay = "https://gw.ngfxe.test";
    let mut env: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(repo_root().join("deploy/env/dev.json")).expect("dev.json"))
            .expect("dev.json is JSON");
    env["internet"]["relay"] = serde_json::Value::from(format!("{relay}/api/internet/v1"));
    env["gate"]["domain"] = serde_json::Value::from("ngfxe.test");
    let text = serde_json::to_string_pretty(&env).expect("the environment");
    let file = ngfxe_app_model::env::EnvFile::parse(&text).expect("the rig's environment is a good one");
    let gate = file.gate.as_ref().expect("dev is gated");
    std::fs::write(site.join("env.json"), &text).expect("env.json");
    std::fs::write(
        site.join("_headers"),
        ngfxe_site_policy::headers_file(&file.connect_origins()),
    )
    .expect("_headers");
    let gate_json = serde_json::json!({
        "schema": "ngfxe.gate/1", "env": file.env, "cookie": gate.cookie, "domain": gate.domain, "days": gate.days,
    });
    std::fs::write(site.join("pass").join("gate.json"), gate_json.to_string()).expect("gate.json");
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/apps/ngfxe-app-ui/test/tls-rig.mjs"))
        .arg("--app")
        .arg(dist.join("app"))
        .arg("--site")
        .arg(&site)
        .arg("--gateway")
        .arg(&gateway)
        .arg("--canned")
        .arg(repo_root().join("tests/scenarios/internet"))
        .arg("--tmp")
        .arg(tmp.join("rig"))
        .env("NGFXE_TEST_TMP", tmp)
        .output()
        .expect("node runs");
    let lines = passed_lines(test, &out);
    let tests: Vec<&str> = lines.iter().filter_map(|r| r["test"].as_str()).collect();
    assert_eq!(
        tests,
        ["edge", "pass", "relay", "post", "rotated", "no-link", "mode"],
        "{test}: every check; stdout {}; stderr {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Whether openssl answers (the throwaway CA of a test's own https host); else a loud skip of `test`.
fn openssl_or_skip(test: &str) -> bool {
    let ok = Command::new("openssl")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        skip(
            test,
            "no openssl on the PATH (the throwaway CA of the test's https host)",
        );
    }
    ok
}

/// A driver's results, one JSON line each, said; each must have passed.
fn passed_lines(test: &str, out: &std::process::Output) -> Vec<serde_json::Value> {
    let lines: Vec<serde_json::Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.starts_with('{'))
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect();
    for r in &lines {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
    lines
}

/// A relay gated by an access code the page does not hold, and host links off (`links: null`): before any phone runs,
/// the internet is not offered and says *open the access link again* (the relay is never asked), and the host links are
/// not offered, with the reason.
#[test]
#[ignore = "gate: the web build and the relay (cargo xtask validate --tier default)"]
fn a_hosted_page_without_its_code_says_why_and_its_links_are_off() {
    let test = "web_app::a_hosted_page_without_its_code_says_why_and_its_links_are_off";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    // the gate: the SHA-256 of a code the page never holds
    let gate = ngfxe_digest::sha256_hex(b"a code this page never saw").to_string();
    let mut relay = None;
    let url = ngfxe_tests::web::serve_with_env(&dist, |page| {
        let r = ngfxe_tests::web::LocalRelay::start(test, page, Some(&gate), "ngfxe_code_local");
        let text = r.as_ref().map_or_else(String::new, |r| {
            format!(
                r#"{{"schema": "ngfxe.env/1", "env": "local", "internet": {{"relay": "{}/api/internet/v1", "wire": 1, "cookie": "ngfxe_code_local"}}, "links": null}}"#,
                r.origin
            )
        });
        let connect = r.as_ref().map(|r| vec![r.origin.clone()]).unwrap_or_default();
        relay = r;
        (text, connect)
    });
    let Some(relay) = relay else { return };
    let args = ["--reason", "open the access link again", "--links", "off"];
    for r in e2e(&node, &url, &args, &["internet-refused"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
        assert_eq!(
            r["internet"],
            ngfxe_app_model::gateway::NO_CODE,
            "{test}: the core's words: {r}"
        );
        assert_eq!(r["links"], ngfxe_app_model::env::LINKS_OFF, "{test}: {r}");
    }
    assert!(
        relay.lines().is_empty(),
        "{test}: a page without its code asks the relay nothing"
    );
}

/// The installable page (`src/emulator/apps/ngfxe-app-ui/test/pwa.mjs`), the build served at the root of an origin of
/// its own as the hosted app is: the browser takes it for an app that installs; it opens with the server gone; a later
/// build is offered and its *Reload* brings it; in a browser whose worker is an older build's, the page starts and gets
/// this build's scripts, modules and skins; and the offer to install is a phone's alone, in the browser's own way.
#[test]
#[ignore = "gate: the web build, openssl and Chrome (cargo xtask validate --tier default)"]
fn the_installed_page_starts_offline_and_after_an_update() {
    let test = "web_app::the_installed_page_starts_offline_and_after_an_update";
    let Some(dist) = dist_or_skip(test, &["app/index.html", "app/sw.js"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) || !openssl_or_skip(test) {
        return;
    }
    let scratch = TempDir::new("pwa").expect("a scratch directory");
    let scenes = ["installable", "offline", "update", "older", "banner", "ios", "desktop"];
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/apps/ngfxe-app-ui/test/pwa.mjs"))
        .arg("--site")
        .arg(dist.join("app"))
        .args(["--port", &ngfxe_tests::web::free_port().to_string()])
        .arg("--profiles")
        .arg(scratch.path())
        .args(scenes)
        .env("NGFXE_TEST_TMP", scratch.path())
        .output()
        .expect("node runs");
    let lines = passed_lines(test, &out);
    let ran: Vec<&str> = lines.iter().filter_map(|r| r["test"].as_str()).collect();
    assert_eq!(ran, scenes, "{test}: {}", String::from_utf8_lossy(&out.stderr));
}

/// Whether `src` is the built-in skin's file `path`, asked with its package's sum (`src/core/skinFiles.ts`).
fn asked_with_its_sum(src: &str, path: &str) -> bool {
    src.split_once('?').is_some_and(|(file, sum)| {
        file.ends_with(path) && sum.len() == 10 && sum.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// The phone powered on with its photo, for the 04.08 die and the 6610i (`rm37-0310`): the cutouts (lossless WebP with
/// transparency) load from the app's `skins/<id>/` with the screen on the photo's display, and the browser's layout and
/// the presenter find the same key at every tap case of the view (`skin-cases/`).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_app_shows_the_phones_photo() {
    let test = "web_app::the_app_shows_the_phones_photo";
    let Some((dist, die, node)) = die_inputs(test) else {
        return;
    };
    let Some(r) = on_this_die(test, &dist, &die, &node, "", &[], &["photo"]) else {
        return;
    };
    assert!(
        r[0]["photo"]["src"]
            .as_str()
            .is_some_and(|s| asked_with_its_sum(s, "/rh-20/grey-front.webp")),
        "{test}: the cutout (a lossless WebP): {}",
        r[0]
    );
    // the 6610i's cutout too: a WebP with transparency made from its CMYK TIFF (the original is not shipped)
    if let Some(tiff_die) = ngfxe_tests::die_or_skip(&format!("{test}: the TIFF's half"), "rm37-0310") {
        let Some(r) = on_this_die(test, &dist, &tiff_die, &node, "", &[], &["photo"]) else {
            return;
        };
        assert!(
            r[0]["photo"]["src"]
                .as_str()
                .is_some_and(|s| asked_with_its_sum(s, "/rm-37/blue-front.webp")),
            "{test}: the 6610i's cutout: {}",
            r[0]
        );
    }
}

/// On the 04.08 die (family A) and the 6610i's `rm37-0310` (family B) at idle, the volume rocker's halves and the power
/// key are hotspots on the photo: a volume key pressed there is held in the machine and changes the screen, and the
/// power key held switches the phone off and on.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_side_keys_are_pressed_on_the_photo() {
    let test = "web_app::the_side_keys_are_pressed_on_the_photo";
    let Some((dist, die, node)) = die_inputs(test) else {
        return;
    };
    let Some(r) = on_this_die(test, &dist, &die, &node, "", &[], &["side-keys"]) else {
        return;
    };
    assert_eq!(
        r[0]["side_hotspots"],
        serde_json::json!(["volup", "voldown", "power"]),
        "{test}: {}",
        r[0]
    );
    // family B: the 6610i's photo and its rocker
    if let Some(b) = ngfxe_tests::die_or_skip(&format!("{test}: family B's half"), "rm37-0310") {
        let Some(r) = on_this_die(test, &dist, &b, &node, "", &[], &["side-keys"]) else {
            return;
        };
        assert_eq!(
            r[0]["side_hotspots"],
            serde_json::json!(["volup", "voldown", "power"]),
            "{test}: {}",
            r[0]
        );
    }
}

/// Pop-Port accessories while the phone runs (`pop-port`, the 6220's 06.34 and the 6610i's 04.40): the car kit set in
/// the Configuration shows its icon and is kept in the options; None and End bring the idle screen back; the loopset
/// shows another icon and is back on the line after a restart from memory.
#[test]
#[ignore = "gate: real dies and the web build (cargo xtask validate --tier default)"]
fn the_pop_port_s_accessories_plug_in_and_out_while_the_phone_runs() {
    let test = "web_app::the_pop_port_s_accessories_plug_in_and_out_while_the_phone_runs";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for build in ["rh20-0634", "rm37-0440"] {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test} ({build})"), build) else {
            continue;
        };
        if on_this_die(test, &dist, &die, &node, "", &[], &["pop-port"]).is_none() {
            return;
        }
    }
}

/// The headset and the FM radio on the page's default DSP, LLE (`headset`, the 6220's 06.34 and the 6610i's 04.40):
/// chosen on the Configuration's Pop-Port, None chosen on Actions' and plugged in again by J, the idle icon following;
/// the station heard at the page's output (RMS above 0.01).
#[test]
#[ignore = "gate: real dies and the web build (cargo xtask validate --tier default)"]
fn the_headset_reaches_the_phone_and_the_radio_is_heard() {
    let test = "web_app::the_headset_reaches_the_phone_and_the_radio_is_heard";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    for build in ["rh20-0634", "rm37-0440"] {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test} ({build})"), build) else {
            continue;
        };
        let Some(r) = on_this_die(test, &dist, &die, &node, "", &[], &["headset"]) else {
            return;
        };
        assert!(
            r[0]["music"]["rms_max"].as_f64().is_some_and(|v| v > 0.01),
            "{test}: {build}: the station not heard: {}",
            r[0]
        );
    }
}

/// The radio from a fresh profile under the browser's autoplay rule: `radio-journey` (the 6220's 06.34 and the 6610i's
/// 04.40 as pre-built images; *Download and start*, the headset, Radio, Up held) hears the start-up tune and the
/// station; `radio-try` (the 6220 by *Try it*, no click first) holds the sound, says so, and lets it through at the
/// first click or tap.
#[test]
#[ignore = "gate: real dies and the web build (cargo xtask validate --tier default)"]
fn the_radio_is_heard_from_a_fresh_profile_as_a_person_meets_it() {
    let test = "web_app::the_radio_is_heard_from_a_fresh_profile_as_a_person_meets_it";
    let Some(dist) = dist_or_skip(test, &["app/index.html", "app/try/6220/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    let scratch = TempDir::new("web-app-radio").expect("a scratch directory");
    let images = scratch.path().join("images");
    let mut ids = Vec::new();
    for build in ["rh20-0634", "rm37-0440"] {
        if let Some(d) = ngfxe_tests::die_or_skip(&format!("{test} ({build})"), build) {
            ids.push((
                build,
                premade::publish_build(&images, build, &std::fs::read(&d).expect("the die")),
            ));
        }
    }
    if ids.is_empty() {
        return;
    }
    let url = format!("{}/app/", premade::serve(Some(&dist), &images));
    for (build, id) in &ids {
        for r in e2e(&node, &url, &["--good", id.as_str()], &["radio-journey"]) {
            say(&format!("{test}: {build}: {r}"));
            assert_eq!(r["ok"], true, "{test}: {build}: {r}");
        }
    }
    if let Some((_, id)) = ids.iter().find(|(b, _)| *b == "rh20-0634") {
        for extra in [&[][..], &["--finger", "on"][..]] {
            let mut args = vec!["--good", id.as_str()];
            args.extend_from_slice(extra);
            for r in e2e(&node, &url, &args, &["radio-try"]) {
                say(&format!("{test}: rh20-0634 Try it: {r}"));
                assert_eq!(r["ok"], true, "{test}: Try it: {r}");
            }
        }
    }
}

/// The sound after the page returns from the background (`sound-return`, the 6220's 06.34 as a pre-built image, its
/// *Try it* phone playing the radio), by mouse and by finger: hidden and shown, frozen, then under WebKit's audio
/// interruptions on the real context (suspended, interrupted, a resume never answered, a stopped clock), the station is
/// heard after each return, at once or after the next tap. A captured sound played over the station lowers the phone's
/// output while it plays. `NGFXE_SHOTS_KEEP=DIR` keeps the page after each return (`DIR/sound-return/`).
#[test]
#[ignore = "gate: real dies and the web build (cargo xtask validate --tier default)"]
fn the_sound_comes_back_after_the_page_returns_from_the_background() {
    let test = "web_app::the_sound_comes_back_after_the_page_returns_from_the_background";
    let Some(dist) = dist_or_skip(test, &["app/index.html", "app/try/6220/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0634") else {
        return;
    };
    let scratch = TempDir::new("web-app-sound-return").expect("a scratch directory");
    let images = scratch.path().join("images");
    let id = premade::publish_build(&images, "rh20-0634", &std::fs::read(&die).expect("the die"));
    let url = format!("{}/app/", premade::serve(Some(&dist), &images));
    let shots = shots_kept("sound-return");
    for extra in [&[][..], &["--finger", "on"][..]] {
        let mut args = vec!["--good", id.as_str()];
        args.extend_from_slice(extra);
        if let Some(s) = &shots {
            args.extend(["--shots", s.as_str()]);
        }
        for r in e2e(&node, &url, &args, &["sound-return"]) {
            say(&format!("{test}: {extra:?}: {r}"));
            assert_eq!(r["ok"], true, "{test}: {extra:?}: {r}");
        }
    }
}

/// The 5140 (`npl5-v0317`): the clock set and the thermometer put on the idle screen as the `thermometer` scenario
/// does; the Temperature slider in the configuration's Sensors section moved by keyboard to 37.0 °C; the phone switched
/// off and on; a screenshot's thermometer region hashes as the scenario's `idle-37` (FNV-1a 64).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_phones_world_is_set_in_the_app() {
    let test = "web_app::the_phones_world_is_set_in_the_app";
    let build = "npl5-v0317";
    let Some(die) = ngfxe_tests::die_or_skip(test, build) else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    // the scenario `thermometer`'s region and what it reads there at 37 C after a start
    let d = ngfxe_tests::scn::definitions().expect("the scenarios' definitions");
    let region = frame_region(build, &d.regions["thermometer"].replace(' ', ""));
    let g = shards::load_repo(&repo_root()).expect("the scenario goldens");
    let want = g.hashes["thermometer"][build]["idle-37"].clone();
    let Some(r) = on_this_die(test, &dist, &die, &node, "", &["--region", &region], &["world"]) else {
        return;
    };
    assert!(
        r[0]["idle"].as_str().is_some_and(|h| want.iter().any(|w| w == h)),
        "{test}: the idle screen's thermometer reads 37 C as the scenario's idle-37 ({want:?}): {}",
        r[0]
    );
}

/// Hello's descriptor and archive from `cargo xtask midlets` (`<target>/midlets/hello/`), or a loud skip.
fn hello_or_skip(test: &str) -> Option<(PathBuf, PathBuf)> {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .parent()?
        .join("midlets")
        .join("hello");
    let (jad, jar) = (target.join("hello.jad"), target.join("hello.jar"));
    if jad.is_file() && jar.is_file() {
        return Some((jad, jar));
    }
    skip(
        test,
        &format!(
            "no {}: build it with `cargo xtask midlets` (a JDK 8 and ProGuard)",
            jad.display()
        ),
    );
    None
}

/// A Java app over the air in the web app, as a person offers it (`ota`), on the 6220 06.34 (MIDP 1.0) and the 3220
/// 06.22 (MIDP 2.0), the operator network on with *Convert pages* on: *Java app over the air…* says before Offer where
/// the app appears, by the way the build's catalogue names to the operator's home page (`ContentCaps::browser_home`);
/// the core's answer names Hello's address; the phone opens the home page that way, fetches Hello's descriptor and
/// archive through the operator's gateway, installs and opens it, and a screenshot of its form hashes as the
/// `internet-ota` scenario's `hello`. The suite's files are kept in the phone's folder; after a reload the phone, started
/// again, finds Hello on the home page as before.
#[test]
#[ignore = "gate: real dies, the web build and the test MIDlets (cargo xtask validate --tier default)"]
fn a_java_app_over_the_air_installs_in_the_app() {
    let test = "web_app::a_java_app_over_the_air_installs_in_the_app";
    let Some((jad, jar)) = hello_or_skip(test) else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else {
        return;
    };
    if !chrome_or_skip(test) {
        return;
    }
    let g = shards::load_repo(&repo_root()).expect("the scenario goldens");
    let (jad, jar) = (jad.display().to_string(), jar.display().to_string());
    for build in ["rh20-0634", "rh37-v0622"] {
        let Some(die) = ngfxe_tests::die_or_skip(test, build) else {
            continue;
        };
        let home = ngfxe_catalogue::caps::by_id(build)
            .and_then(|c| c.browser_home.value())
            .unwrap_or_else(|| panic!("{test}: {build}: its way to the operator's home page in the catalogue"));
        let ota = &g.hashes["internet-ota"];
        let want = ota
            .get(build)
            .or_else(|| ota.get("*"))
            .expect("the internet-ota goldens")["hello"]
            .clone();
        // Hello's form, as the scenario's checkpoint hashes it
        let form = frame_region(build, "0,12,128,100");
        let args = [
            "--jad",
            jad.as_str(),
            "--jar",
            jar.as_str(),
            "--home",
            home,
            "--content",
            "adapted",
            "--region",
            form.as_str(),
        ];
        let Some(r) = on_this_die(test, &dist, &die, &node, "", &args, &["ota"]) else {
            return;
        };
        assert!(
            r[0]["hello"].as_str().is_some_and(|h| want.iter().any(|w| w == h)),
            "{test}: {build}: Hello's form as the scenario's hello ({want:?}): {}",
            r[0]
        );
    }
}

/// The four-view test skin (`skin_views`, `ngfxe.skin/5`) imported by the Skins page's *Import…*: chosen in the Look
/// select, the phone runs on its picture with the keys outlined; the View menu offers its back and left views at one
/// scale, and a volume key on the left view reaches the phone; the choice survives a restart; once the skin is deleted,
/// the phone starts on its default skin with a notice once.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_skin_package_installs_in_the_app() {
    let test = "web_app::a_skin_package_installs_in_the_app";
    let dir = TempDir::new("web-skin").expect("a scratch folder");
    let skin = skin_views::four_views(dir.path(), "web_app.rs").display().to_string();
    let _ = on_die(test, "", &["--skin", &skin], &["skin"]);
}

/// The Skins page (`skin-library`): the four-view test skin imported, exported, deleted, imported again and exported
/// again gives the same bytes; a built-in skin duplicated (its id offered as `<id>-copy`) exports the pictures the page
/// serves byte for byte, and round-trips too.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_skin_library_round_trips_a_package_byte_exact() {
    let test = "web_app::the_skin_library_round_trips_a_package_byte_exact";
    let dir = TempDir::new("web-skin-library").expect("a scratch folder");
    let skin = skin_views::four_views(dir.path(), "web_app.rs").display().to_string();
    let _ = on_die(test, "", &["--skin", &skin], &["skin-library"]);
}

/// Runs `scenes` (e2e.mjs tests from `skin-editor-scenes.mjs` and `skins-page-scenes.mjs`) on the web build with the
/// editor's flag, each on a fresh page, in each of `modes`, asserting every check and naming the failed ones.
/// `NGFXE_CONTENT_KEEP=DIR` keeps the screens in `DIR/editor-scenes/<test>/`, else a scratch folder holds them.
fn editor_scenes(test: &str, modes: &[&str], scenes: &[&str]) {
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    let dir = TempDir::new("web-editor-scenes").expect("a scratch folder");
    let row = test.rsplit("::").next().unwrap_or(test);
    let shots = std::env::var_os("NGFXE_CONTENT_KEEP")
        .map_or_else(|| dir.path().to_path_buf(), |k| PathBuf::from(k).join("editor-scenes"))
        .join(row)
        .display()
        .to_string();
    let url = serve(&dist);
    for mode in modes {
        for r in e2e(&node, &url, &["--mode", mode, "--shots", &shots], scenes) {
            say(&format!("{test} ({mode}): {r}"));
            assert_eq!(r["ok"], true, "{test} ({mode}): {}: {}", r["test"], failed_checks(&r));
        }
    }
}

/// A scene's failed checks, by name, with what was seen (`skin-editor-scenes.mjs`'s `checks`), or its error.
fn failed_checks(r: &serde_json::Value) -> String {
    let failed: Vec<String> = r["checks"]
        .as_object()
        .map(|c| {
            c.iter()
                .filter(|(_, v)| v["ok"] != true)
                .map(|(k, v)| format!("{k} (seen {})", v["seen"]))
                .collect()
        })
        .unwrap_or_default();
    if failed.is_empty() {
        format!("no failed check; error {}, page errors {}", r["error"], r["errors"])
    } else {
        failed.join("; ")
    }
}

/// The skin editor's tools under a mouse on the 6220's built-in skin: the Pen (polygon, smooth points, a point
/// switched); points, handles and sides dragged, a side bent beside a rounded corner, a radius dot; a point and a key
/// deleted; undo and redo; the marquee; Place's chain and chip, the checklist's filter; snapping; nudges; the zoom.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_skin_editors_tools_draw_and_edit_rings_under_a_mouse() {
    editor_scenes(
        "web_app::the_skin_editors_tools_draw_and_edit_rings_under_a_mouse",
        &["dark"],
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

/// The skin editor's mirror mode: a key's point, radius dot, side and handle dragged and nudged, its partner following
/// each in one step; a key deleted with its partner, both placed again and both brought back by undo.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_skin_editors_mirror_mode_edits_both_partners() {
    editor_scenes(
        "web_app::the_skin_editors_mirror_mode_edits_both_partners",
        &["dark"],
        &["skin-editor-mirror-mode", "skin-editor-mirror-delete"],
    );
}

/// The skin editor under a finger, on a tablet's window: a corner tapped, a smooth point press-dragged, a double-tap,
/// the steppers.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_skin_editor_works_under_a_finger() {
    editor_scenes(
        "web_app::the_skin_editor_works_under_a_finger",
        &["dark"],
        &["skin-editor-touch"],
    );
}

/// The skin editor's file: an edit saved as a copy and opened again (the same rings, the same canvas), and outlines
/// imported from an SVG drawing (the named replaced, the others kept, the refused named).
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_skin_editor_saves_reopens_and_imports_outlines() {
    editor_scenes(
        "web_app::the_skin_editor_saves_reopens_and_imports_outlines",
        &["dark"],
        &["skin-editor-save-reopen", "skin-editor-import-svg"],
    );
}

/// The skin editor's marks on every built-in skin's front, on its three grounds, in both modes (their contrast and
/// casings), and a point dragged a frame at a time on the largest view (no frame over 25 ms once the drag runs).
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_skin_editors_marks_read_on_every_ground_and_a_drag_keeps_its_frames() {
    editor_scenes(
        "web_app::the_skin_editors_marks_read_on_every_ground_and_a_drag_keeps_its_frames",
        &["dark"],
        &["skin-editor-marks", "skin-editor-frames"],
    );
    editor_scenes(
        "web_app::the_skin_editors_marks_read_on_every_ground_and_a_drag_keeps_its_frames",
        &["light"],
        &["skin-editor-marks"],
    );
}

/// The demo core's skins in the app and the editor: the two-pose phone opened and closed by its moves, and the SVG demo
/// on the phone and in the editor, a key placed, a refused SVG reported.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_two_pose_phone_and_an_svg_skin_show_and_edit() {
    editor_scenes(
        "web_app::a_two_pose_phone_and_an_svg_skin_show_and_edit",
        &["dark"],
        &["skin-poses", "skin-svg"],
    );
}

/// The Skins page on the demo core's library, in both modes: three cards a row at 1440 and 1180 px, two at 1024 (mouse)
/// and 820 (finger), one at 390; a look switched by a click, the arrow keys and a tap; a card's Preview, the focus back
/// on the card after; its menus (44 px rows under a finger); the empty library's row saying how to start, its ways in
/// in My skins' head. At every window nothing is clipped, text is at 4.5:1, nothing is on hover alone, and a finger's
/// targets are 44 px.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_skins_page_lays_out_its_cards_and_switches_their_looks() {
    editor_scenes(
        "web_app::the_skins_page_lays_out_its_cards_and_switches_their_looks",
        &["dark", "light"],
        &["skins-page-gallery", "skins-page-touch", "skins-page-empty"],
    );
}

/// Home's model cards and a model's page, in both modes, on the demo core's library at 1440, 1180, 1024, 820 and 390 px
/// and on the build's built-in skins: each model's picture is its default skin's look, the whole phone (by its frame in
/// the picture) as large as its tile allows.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn the_models_pictures_stand_whole_in_their_tiles() {
    editor_scenes(
        "web_app::the_models_pictures_stand_whole_in_their_tiles",
        &["dark", "light"],
        &["skins-page-home", "skins-page-home-built-in"],
    );
}

/// Home's bar on Home, a model's page and the Skins page from 320 to 1440 px, finger and mouse, both modes, with and
/// without an environment badge: nothing scrolls sideways or overflows the bar (its parts drop in order: the Skins
/// tool, the website and source, *Overrides*, the environment's name), and the title is whole or hidden, never cut, and
/// whole from 768 px.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn homes_bar_holds_every_window() {
    editor_scenes(
        "web_app::homes_bar_holds_every_window",
        &["dark", "light"],
        &["skins-page-bars", "skins-page-bars-built-in"],
    );
}

/// The install tests' screens folder, `DIR/web-install/` under `NGFXE_CONTENT_KEEP=DIR` (as the native test keeps
/// them), or `None`.
fn shots_arg() -> Option<String> {
    std::env::var_os("NGFXE_CONTENT_KEEP").map(|k| PathBuf::from(k).join("web-install").display().to_string())
}

/// Asserts a dropped game: before the drop the overlay showed it installs on the phone, and it installed over the
/// cable into Games.
fn installed_by_drop(test: &str, r: &serde_json::Value, game: &str) {
    assert_eq!(r["installed"]["title"], game, "{test}: {r}");
    assert_eq!(
        r["installed"]["words"], "Installed in Games or Applications",
        "{test}: {r}"
    );
    assert_eq!(r["cable"], true, "{test}: over the cable: {r}");
    let overlay = r["overlay"].as_str().unwrap_or_default();
    assert!(
        overlay.contains("Drop to put on the phone"),
        "{test}: before the drop the overlay said: {overlay}"
    );
}

/// A synthetic game (`ngfxe-content`'s test helpers) dropped on the running 04.08 phone: the overlay says it installs
/// on the phone; the browser's virtual PC sends the JAR over the emulated cable; *Menu › Games* lists it first and it
/// runs, showing its colour. `NGFXE_CONTENT_KEEP=DIR` keeps the screens in `DIR/web-install/`.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn content_installs_over_the_emulated_cable_in_the_app() {
    let test = "web_app::content_installs_over_the_emulated_cable_in_the_app";
    if die_inputs(test).is_none() {
        return;
    }
    let root = TempDir::new("web-install").expect("a scratch folder");
    let jar_s = game_jar(root.path(), "NgWeb", 0x00FF_00FF).display().to_string();
    let shots = shots_arg();
    let mut args = vec!["--jar", jar_s.as_str()];
    if let Some(s) = &shots {
        args.extend(["--shots", s.as_str()]);
    }
    let results = on_die(test, "", &args, &["install"]);
    drop(root);
    let Some(r) = results else { return };
    installed_by_drop(test, &r[0], "NgWeb");
}

/// A game dropped over the running phone view's title installs over the cable and runs. A phone folder
/// dropped on Home after the phone stops goes to the library. Check the preview before each drop.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn content_dropped_anywhere_on_the_page_installs_and_firmware_goes_to_the_library() {
    let test = "web_app::content_dropped_anywhere_on_the_page_installs_and_firmware_goes_to_the_library";
    let Some((_, die, _)) = die_inputs(test) else {
        return;
    };
    // a game (green) and a phone folder (a copy of the die), made outside the repository
    let root = TempDir::new("web-drop").expect("a scratch directory");
    let folder = root.path().join("web-drop-phone");
    imported_phone_folder(&folder, &die);
    let jar_s = game_jar(root.path(), "NgPage", 0x0000_FF00).display().to_string();
    let folder_s = folder.display().to_string();
    let shots = shots_arg();
    let mut args = vec!["--jar2", jar_s.as_str(), "--folder", folder_s.as_str()];
    if let Some(s) = &shots {
        args.extend(["--shots", s.as_str()]);
    }
    let results = on_die(test, "", &args, &["install-page"]);
    drop(root);
    let Some(r) = results else { return };
    installed_by_drop(test, &r[0], "NgPage");
    // the folder is listed among the phones, as the overlay showed
    assert!(
        r[0]["library"].as_array().is_some_and(|l| l.len() == 1),
        "{test}: the phone's folder among your phones: {}",
        r[0]
    );
    assert!(
        r[0]["folder_overlay"]
            .as_str()
            .is_some_and(|o| o.contains("phone instances")),
        "{test}: before the drop: {}",
        r[0]
    );
}

/// The camera and microphone changed while the phone runs (`media-switch`): the test card, a picture file and the test
/// card again each reach the lens at once; in a call, the test sound, this device's microphone and the test sound again
/// are each heard, with no restart.
#[test]
#[ignore = "gate: the web build and a real die (cargo xtask validate --tier default)"]
fn the_camera_and_microphone_change_while_the_phone_runs() {
    let test = "web_app::the_camera_and_microphone_change_while_the_phone_runs";
    let Some(r) = on_die(test, "", &[], &["media-switch"]) else {
        return;
    };
    let r = &r[0];
    assert_eq!(r["ok"], true, "{test}: {r}");
    // the picture is what the camera sees: plain green in the core's preview, the phone's own screen another picture
    assert!(
        r["picture"]["preview"]["mean"][1].as_u64().is_some_and(|g| g > 150)
            && r["card"]["spread"].as_u64().is_some_and(|s| s > 100),
        "{test}: the test card and the picture in the preview: {r}"
    );
    assert_ne!(
        r["screens"]["card"], r["screens"]["picture"],
        "{test}: the viewfinder: {r}"
    );
    // the level of what the phone hears, from the test sound and from the device
    assert!(
        r["levels"]["test_sound"].as_u64().is_some_and(|l| l > 0)
            && r["levels"]["device"].as_u64().is_some_and(|l| l > 0),
        "{test}: the levels: {r}"
    );
}

/// Chrome's fake camera and microphone, on the mock and on the 04.08 die: chosen in the configuration once the browser
/// allows them, shown LIVE and released at Stop; on the die a frame and at least 8,000 samples reach the session. A
/// refused permission shows under each select. A new phone asks only when it uses them, never at power-up or idle, with
/// different viewfinder words while waiting and when refused.
#[test]
#[ignore = "gate: the web build, and a real die for its second half (cargo xtask validate --tier default)"]
fn the_app_takes_this_computers_camera_and_microphone() {
    let test = "web_app::the_app_takes_this_computers_camera_and_microphone";
    let Some(dist) = dist_or_skip(test, &["app/index.html"], "web app") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // on the mock: chosen, shown LIVE, released; refused and reported
    let url = format!("{}?core=mock", serve(&dist));
    for r in e2e(&node, &url, &[], &["live", "live-denied"]) {
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {r}");
    }
    // on the die: the session takes in the frame and the sound
    let Some(r) = on_die(test, "", &[], &["live"]) else {
        return;
    };
    assert!(
        r[0]["fed"]["frames"].as_u64().is_some_and(|n| n >= 1)
            && r[0]["fed"]["samples"].as_u64().is_some_and(|n| n >= 8_000),
        "{test}: a frame and the microphone's sound in the session: {}",
        r[0]
    );
    // a new phone asks when it first uses them (granted, refused, never answered), never at power-up or idle
    let Some(r) = on_die(test, "", &[], &["ask-granted", "ask-denied", "ask-pending"]) else {
        return;
    };
    for (scene, want) in r.iter().zip(["live", "denied", "asking"]) {
        assert_eq!(
            scene["at_idle"], 0,
            "{test}: the browser asked at power-up or idle: {scene}"
        );
        assert_eq!(scene["camera"]["ask"]["state"], want, "{test}: {scene}");
    }
    // the card's words differ between the wait and the refusal: two pictures on the viewfinder
    assert_ne!(
        r[1]["screens"]["camera-denied"], r[2]["screens"]["camera-asking"],
        "{test}"
    );
}

/// A phone instance's zip with a memory card in its folder, as the desktop app exports one: the RH-20 04.08 die with a
/// 128 MB card holding a megabyte of music, the 32 MB card taken out before and a snapshot (`card-export`). It comes in by
/// *Import phone instance…*; its *Phone content…* lists the card's folder beside the phone memory's with how full it is,
/// and the card's file; its export, with its history, holds both cards whole and the snapshot.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_with_a_memory_card_comes_in_and_goes_out_with_it_in_the_app() {
    let test = "web_app::a_phone_with_a_memory_card_comes_in_and_goes_out_with_it_in_the_app";
    let Some((dist, die, node)) = die_inputs(test) else {
        return;
    };
    let scratch = TempDir::new("web-card").unwrap_or_else(|e| panic!("{test}: a scratch directory: {e}"));
    let d = scratch.path();
    let now = ngfxe_app_files::PhoneTime::new(2005, [1, 1, 12, 0, 0]).expect("a time");
    let music: Vec<u8> = (0..1_000_000_u32).map(|n| (n * 7 % 251) as u8).collect();
    let given = [ngfxe_app_files::card::Given {
        path: String::from("Music files/Long.mp3"),
        data: Some(music),
        time: None,
    }];
    let sectors = ngfxe_app_files::card::SIZES[2].1;
    let card = ngfxe_app_files::card::new_card(sectors, now, &given)
        .expect("a 128 MB card")
        .to_file();
    let card_at = d.join("card.mmc");
    std::fs::write(&card_at, &card).expect("the card's file");
    let old = [ngfxe_app_files::card::Given {
        path: String::from("Images/Old.jpg"),
        data: Some(b"\xff\xd8\xff an old picture".to_vec()),
        time: None,
    }];
    let taken_out = ngfxe_app_files::card::new_card(ngfxe_app_files::card::SIZES[0].1, now, &old)
        .expect("a 32 MB card")
        .to_file();
    let out_at = d.join("card-out.mmc");
    std::fs::write(&out_at, &taken_out).expect("the file of the card taken out");
    let mut zip = ngfxe_app_shell::zip::Zip::new();
    let image = std::fs::read(&die).expect("the die");
    zip.add("card-phone/media/upp.nor", &image, 1_790_000_000)
        .expect("the die in");
    zip.add("card-phone/media/upp.mmc", &card, 1_790_000_000)
        .expect("the card in");
    zip.add("card-phone/media/upp.mmc.out", &taken_out, 1_790_000_000)
        .expect("the card taken out in");
    zip.add("card-phone/snapshots/snap-1.snap", b"a snapshot's bytes", 1_790_000_000)
        .expect("the snapshot in");
    let zip_at = d.join("card-phone.zip");
    std::fs::write(&zip_at, zip.finish().expect("a zip")).expect("the zip's file");
    let (z, c, o) = (
        zip_at.display().to_string(),
        card_at.display().to_string(),
        out_at.display().to_string(),
    );
    let extra = [
        "--card-zip",
        z.as_str(),
        "--card-file",
        c.as_str(),
        "--card-out",
        o.as_str(),
    ];
    let Some(r) = on_this_die(test, &dist, &die, &node, "", &extra, &["card-export"]) else {
        return;
    };
    for check in [
        "taken_in",
        "card_beside_the_memory",
        "card_says_how_full",
        "card_files_listed",
        "export_holds_the_card",
        "the_card_whole",
        "the_one_taken_out_whole",
        "the_snapshot_with_it",
        "no_errors",
    ] {
        assert_eq!(r[0]["checks"][check], true, "{test}: {check}: {}", r[0]);
    }
}
