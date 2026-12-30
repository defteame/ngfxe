// SPDX-License-Identifier: MPL-2.0

//! The web build's core (`cargo xtask web`, output in `NGFXE_WEB_DIST` or `target/web`) on the RH-20 04.08 die, in
//! the default tier. The page's own checks (keys, the kept phone, export, imports, links) are in `web_app.rs`.
//!
//! Each test skips loudly without its inputs: the die (`ngfxe_testkit::corpus::die_or_why`), the web build, Node
//! (`NGFXE_NODE`) and Chrome (`NGFXE_CHROME`, else Chrome for Testing in the puppeteer cache, else an installed one;
//! always a throw-away profile), the build served by `npm run preview` (`ngfxe_tests::web::serve`). The Node scripts
//! are in `src/emulator/libs/app/ngfxe-core/test/`; their OPFS stand-in (`opfs.ts`) keeps Chrome's rule of one access
//! handle a file.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use ngfxe_app_driver::probe::{self, ProbeRequest, ProbeResult};
use ngfxe_app_proto::protocol::{DspMode, PROTOCOL};
use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::held;
use ngfxe_tests::library;
use ngfxe_tests::premade;
use ngfxe_tests::skip::skip;
use ngfxe_tests::web::chrome_or_skip;
use ngfxe_tests::web::dist_or_skip;
use ngfxe_tests::web::node_or_skip;
use ngfxe_tests::web::serve;

/// The boot: 300 M steps reach the idle screen on 04.08 (its animation ends by ~200 M).
const STEPS: u64 = 300_000_000;
/// The boot guard's points (`boot-guard.json`'s and more along the boot).
const FOLDS: &str = "1,100,1000,10000,100000,500000,1M,10M,100M,250M";
/// The builds booted in LLE mode and their steps: the tested UPP builds whose rows set `web_lle_boot`
/// (`ngfxe_tests::builds::upp`).
fn lle_boots() -> Vec<(&'static str, u64)> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .having(|f| f.web_lle_boot.as_ref())
        .into_iter()
        .map(|b| (b.name, *b.pins))
        .collect()
}

/// The web build, or a loud skip where there is none; a build without its LLE module fails
/// (`ngfxe_tests::web::has_or_fail`).
fn lle_dist_or_skip(test: &str) -> Option<PathBuf> {
    let d = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build")?;
    ngfxe_tests::web::has_or_fail(
        test,
        &d,
        &["ngfxe_web_core_lle_bg.wasm"],
        "web build's LLE module (the DSP's own code)",
    );
    Some(d)
}

/// `src/emulator/apps/ngfxe-app-ui/test/e2e.mjs TEST` on the web app of the served build, with `extra`: its JSON line.
fn app_test(node: &str, url: &str, die: &Path, test: &str, extra: &[&str]) -> serde_json::Value {
    let script = repo_root().join("src/emulator/apps/ngfxe-app-ui/test/e2e.mjs");
    let out = Command::new(node)
        .arg(&script)
        .args(["--url", &format!("{}/app/", url.trim_end_matches('/')), "--die"])
        .arg(die)
        .args(extra)
        .arg(test)
        .env("NGFXE_TEST_TMP", std::env::temp_dir())
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no result from e2e.mjs; stderr {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"))
}

/// The folds a probe came to, as compared (its timing left out).
fn folds_of(r: &ProbeResult) -> serde_json::Value {
    serde_json::json!({
        "steps": r.steps,
        "folds": r.folds,
        "lines": r.lines,
        "lines_fnv": r.lines_fnv,
        "sound": r.sound,
        "screen_fnv": r.screen_fnv,
        "snapshot_sha256": r.snapshot_sha256,
        "die_sha256": r.die_sha256,
        "stop": r.stop,
        "error": r.error,
    })
}

/// The boot to the idle screen (`STEPS`) ends identically natively, under Node through `@ngfxe/core`'s client
/// (`node-boot.ts`, then a phone opened to 50 M steps and closed) and in headless Chrome's core worker
/// (`src/emulator/apps/ngfxe-app-ui/test/e2e.mjs probe`): the same folds, lines (count and FNV-1a-64), screen hash,
/// snapshot and die SHA-256, and step count.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_wasm_build_boots_to_the_same_folds_as_native() {
    let test = "web_core::the_wasm_build_boots_to_the_same_folds_as_native";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let req = ProbeRequest {
        steps: STEPS,
        image: "rh20-0408/final.nor".to_owned(),
        fold_at: Some(FOLDS.to_owned()),
        ..ProbeRequest::default()
    };
    let bytes = std::fs::read(&die).expect("the die");
    let t0 = Instant::now();
    let native = probe::run(&req, bytes, None, None, &|| t0.elapsed().as_secs_f64() * 1e3);
    assert!(native.error.is_none(), "{test}: natively: {:?}", native.error);
    assert_eq!(
        native.folds.len(),
        10,
        "{test}: every fold point reached: {:?}",
        native.folds
    );
    let want = folds_of(&native);
    say(&format!(
        "{test}: natively {} steps in {:.1} s ({:.1} M steps/s): {}",
        native.steps,
        native.ms / 1e3,
        native.msteps_per_s,
        want
    ));
    // under Node through `@ngfxe/core`'s client on a MessageChannel
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/node-boot.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--request")
        .arg(serde_json::to_string(&req).expect("json"))
        .arg("--image")
        .arg(&die)
        .args(["--open", "50000000"])
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from node-boot.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let answer: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    let client: ProbeResult =
        serde_json::from_value(answer["probe"].clone()).unwrap_or_else(|e| panic!("{test}: {e}: {answer}"));
    say(&format!(
        "{test}: under Node through @ngfxe/core {} steps in {:.1} s ({:.1} M steps/s); the phone: {}",
        client.steps,
        client.ms / 1e3,
        client.msteps_per_s,
        answer["phone"]
    ));
    assert_eq!(
        folds_of(&client),
        want,
        "{test}: under Node through the client the folds differ from native"
    );
    assert_eq!(answer["ready"]["protocol"], PROTOCOL, "{test}: {answer}");
    let phone = &answer["phone"];
    assert!(
        phone["steps"].as_u64().is_some_and(|s| s >= 50_000_000),
        "{test}: {phone}"
    );
    assert!(phone["keys"].as_u64().is_some_and(|k| k > 20), "{test}: {phone}");
    assert_eq!(
        phone["states"],
        serde_json::json!(["running", "closed"]),
        "{test}: {phone}"
    );
    // in headless Chrome: the web app's page, its core's probe in the worker
    if !chrome_or_skip(test) {
        return;
    }
    let url = serve(&dist);
    let request = serde_json::to_string(&req).expect("json");
    let r = app_test(&node, &url, &die, "probe", &["--request", &request]);
    let chrome: ProbeResult =
        serde_json::from_value(r["probe"].clone()).unwrap_or_else(|e| panic!("{test}: Chrome's answer: {e}: {r}"));
    say(&format!(
        "{test}: in {} (the web app's core, a dedicated worker, sliced) {} steps in {:.1} s ({:.1} M steps/s)",
        r["browser"],
        chrome.steps,
        chrome.ms / 1e3,
        chrome.msteps_per_s
    ));
    assert_eq!(
        folds_of(&chrome),
        want,
        "{test}: in Chrome the folds differ from native"
    );
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// Under Node through the web core's client: the probe (a snapshot beside it, when given), and with `open` a phone
/// opened to 50 M steps (`node-boot.ts`); `Err` when node-boot.ts gives no answer.
fn node_boot_with(
    node: &str,
    dist: &Path,
    req: &ProbeRequest,
    die: &Path,
    dsp: &str,
    open: bool,
    snapshot: Option<&Path>,
) -> Result<serde_json::Value, String> {
    let mut cmd = Command::new(node);
    cmd.arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/node-boot.ts"))
        .arg("--wasm")
        .arg(dist)
        .arg("--request")
        .arg(serde_json::to_string(req).expect("json"))
        .arg("--image")
        .arg(die)
        .args(["--dsp", dsp]);
    if open {
        cmd.args(["--open", "50000000"]);
    }
    if let Some(s) = snapshot {
        cmd.arg("--snapshot").arg(s);
    }
    let out = cmd.output().map_err(|e| format!("node does not run: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).ok_or_else(|| {
        format!(
            "no answer from node-boot.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    })?;
    serde_json::from_str(line).map_err(|e| format!("{e}: {line}"))
}

/// The LLE module (`ngfxe_web_core_lle`) boots each of [`lle_boots`] in LLE mode with the cell on, as the web app runs
/// an LLE phone, to native LLE's folds (checkpoint hashes, lines, screen, snapshot, die, step count): under Node
/// through `@ngfxe/core` (then a phone opened to 50 M steps) and in Chrome's core worker (`?dsp=lle`).
#[test]
#[ignore = "gate: the real dies and the web build (cargo xtask validate --tier default)"]
fn the_lle_module_boots_to_the_native_lle_folds() {
    let test = "web_core::the_lle_module_boots_to_the_native_lle_folds";
    let Some(dist) = lle_dist_or_skip(test) else { return };
    let Some(node) = node_or_skip(test) else { return };
    let chrome = chrome_or_skip(test);
    let url = chrome.then(|| serve(&dist));
    for (build, steps) in lle_boots() {
        let Some(die) = ngfxe_tests::die_or_skip(test, build) else {
            continue;
        };
        let req = ProbeRequest {
            steps,
            image: format!("{build}/final.nor"),
            fold_at: Some(FOLDS.to_owned()),
            dsp: Some(DspMode::Lle),
            ..ProbeRequest::default()
        };
        let bytes = std::fs::read(&die).expect("the die");
        let t0 = Instant::now();
        let native = probe::run(&req, bytes, None, None, &|| t0.elapsed().as_secs_f64() * 1e3);
        assert!(native.error.is_none(), "{test}: {build} natively: {:?}", native.error);
        assert_eq!(
            native.folds.len(),
            10,
            "{test}: {build}: every fold point: {:?}",
            native.folds
        );
        let want = folds_of(&native);
        say(&format!(
            "{test}: {build} LLE natively {} steps in {:.1} s ({:.1} M steps/s): {want}",
            native.steps,
            native.ms / 1e3,
            native.msteps_per_s
        ));
        // under Node: the probe, then a phone in LLE mode
        let answer =
            node_boot_with(&node, &dist, &req, &die, "lle", true, None).unwrap_or_else(|e| panic!("{test}: {e}"));
        let client: ProbeResult = serde_json::from_value(answer["probe"].clone())
            .unwrap_or_else(|e| panic!("{test}: {build}: {e}: {answer}"));
        say(&format!(
            "{test}: {build} LLE under Node {} steps in {:.1} s ({:.1} M steps/s); the phone: {}",
            client.steps,
            client.ms / 1e3,
            client.msteps_per_s,
            answer["phone"]
        ));
        assert_eq!(
            folds_of(&client),
            want,
            "{test}: {build}: under Node the LLE module's folds differ from native LLE's"
        );
        let phone = &answer["phone"];
        assert_eq!(phone["dsp"], "lle", "{test}: {build}: {phone}");
        assert!(
            phone["steps"].as_u64().is_some_and(|s| s >= 50_000_000),
            "{test}: {build}: {phone}"
        );
        assert_eq!(
            phone["states"],
            serde_json::json!(["running", "closed"]),
            "{test}: {build}: {phone}"
        );
        // in Chrome: the core's worker loading the LLE module (`?dsp=lle`)
        let Some(url) = &url else { continue };
        let request = serde_json::to_string(&req).expect("json");
        let r = app_test(&node, url, &die, "probe", &["--request", &request]);
        let in_chrome: ProbeResult = serde_json::from_value(r["probe"].clone())
            .unwrap_or_else(|e| panic!("{test}: {build}: Chrome's answer: {e}: {r}"));
        say(&format!(
            "{test}: {build} LLE in {} (the web app's core, its LLE module, a dedicated worker, sliced) {} steps \
             in {:.1} s ({:.1} M steps/s)",
            r["browser"],
            in_chrome.steps,
            in_chrome.ms / 1e3,
            in_chrome.msteps_per_s
        ));
        assert_eq!(
            r["dsp"], "lle",
            "{test}: {build}: the page's core is not the LLE module's: {r}"
        );
        assert_eq!(
            folds_of(&in_chrome),
            want,
            "{test}: {build}: in Chrome the LLE module's folds differ from native LLE's"
        );
        assert_eq!(r["ok"], true, "{test}: {build}: {r}");
    }
}

/// The step an LLE snapshot is saved at for the restore test (04.08: the DSP released at ~10.5 M, synced, its L1 and
/// the start-up tune under way; with the cell, the MCU's first access asked for at ~141.9 M and its burst sent at
/// ~154.7 M), and the steps run after it (through the assignment and the location update).
const SAVE_AT: u64 = 150_000_000;
const THEN: u64 = 60_000_000;

/// Runs `req` natively as a probe does, but with the die hash in its snapshots' header as `--snapshot-out` writes it;
/// returns what it came to (the screen, the whole-machine snapshot and the die, as `probe::Probe::finish` reports
/// them) and the snapshot. A snapshot names the die it was laid on only with a snapshot in or out, a rewind or a
/// window; a restore has it, so the runs it is compared with must too.
fn native_run(req: &ProbeRequest, image: Vec<u8>, snapshot: Option<Vec<u8>>) -> (ProbeResult, Vec<u8>) {
    use ngfxe_emu_proto::api::{Command as SessionCommand, Event};
    use ngfxe_emu_proto::common::HostPath;
    use ngfxe_emu_proto::payload::SnapshotCause;
    use ngfxe_emu_session::RunStop;
    use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
    let mut o = probe::options_of(req);
    o.snapshots.out = Some(HostPath("trial.snap".to_owned()));
    let inputs = SessionInputs {
        image: Some(Ok(image)),
        builtin_signatures: !req.no_landmarks,
        restore: snapshot.map(Ok),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).expect("opens");
    let until = s.steps() + req.steps;
    while s.steps() < until {
        let left = until - s.steps();
        let stop = s.run(GuestDuration::Steps(left.min(ngfxe_app_driver::driver::SLICE_MAX)));
        assert!(
            !matches!(stop, RunStop::Ended(_) | RunStop::Broken(_)),
            "the run stopped at {}: {stop:?}",
            s.steps()
        );
    }
    let mut r = ProbeResult {
        steps: s.steps(),
        ..ProbeResult::default()
    };
    if let Some(f) = s.frames().first() {
        r.screen_fnv = ngfxe_digest::fold::screen_hash(f.rgb, f.width, 0, 0, f.width, f.height)
            .map_or_else(String::new, |h| format!("{h:016x}"));
    }
    s.command(SessionCommand::SaveSnapshot);
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let bytes = events
        .into_iter()
        .find_map(|e| match e {
            Event::Snapshot(t) if t.cause == SnapshotCause::Command => Some(t.bytes),
            _ => None,
        })
        .expect("the snapshot");
    r.snapshot_sha256 = ngfxe_digest::sha256_hex(&bytes).to_string();
    let die = s
        .media()
        .into_iter()
        .next()
        .and_then(|(_, m)| m.whole().ok())
        .unwrap_or_default();
    r.die_sha256 = ngfxe_digest::sha256_hex(&die).to_string();
    (r, bytes)
}

/// What a restore test compares: the machine at the end (its snapshot, the die, the screen, the step count).
fn machine_of(r: &ProbeResult) -> serde_json::Value {
    serde_json::json!({
        "steps": r.steps,
        "screen_fnv": r.screen_fnv,
        "snapshot_sha256": r.snapshot_sha256,
        "die_sha256": r.die_sha256,
        "stop": r.stop,
        "error": r.error,
    })
}

/// An LLE snapshot (D4SN v3) of 04.08 with the cell, saved at `SAVE_AT` ([`native_run`]), is the same byte for byte
/// from the LLE module; restored and run `THEN` more natively, under Node and in Chrome's core worker, it comes to the
/// straight run's machine (snapshot, die and screen).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn an_lle_snapshot_restores_exactly_natively_under_node_and_in_chrome() {
    let test = "web_core::an_lle_snapshot_restores_exactly_natively_under_node_and_in_chrome";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = lle_dist_or_skip(test) else { return };
    let Some(node) = node_or_skip(test) else { return };
    let base = ProbeRequest {
        image: "rh20-0408/final.nor".to_owned(),
        dsp: Some(DspMode::Lle),
        ..ProbeRequest::default()
    };
    let bytes = std::fs::read(&die).expect("the die");
    let (_, saved) = native_run(
        &ProbeRequest {
            steps: SAVE_AT,
            ..base.clone()
        },
        bytes.clone(),
        None,
    );
    let (straight, _) = native_run(
        &ProbeRequest {
            steps: SAVE_AT + THEN,
            ..base.clone()
        },
        bytes.clone(),
        None,
    );
    assert!(straight.error.is_none(), "{test}: {:?}", straight.error);
    let want = machine_of(&straight);
    // the LLE module's run to SAVE_AT makes the same snapshot (the probe's: no die hash in either header)
    let to_save = ProbeRequest {
        steps: SAVE_AT,
        ..base.clone()
    };
    let t0 = Instant::now();
    let native_at = probe::run(&to_save, bytes.clone(), None, None, &|| {
        t0.elapsed().as_secs_f64() * 1e3
    });
    let wasm_at =
        node_boot_with(&node, &dist, &to_save, &die, "lle", false, None).unwrap_or_else(|e| panic!("{test}: {e}"));
    assert_eq!(
        wasm_at["probe"]["snapshot_sha256"], native_at.snapshot_sha256,
        "{test}: the LLE module's snapshot at {SAVE_AT} is not native LLE's: {wasm_at}"
    );
    let scratch = TempDir::new("web-core-lle").expect("a scratch directory");
    let file = scratch.path().join("lle.snap");
    std::fs::write(&file, &saved).expect("the snapshot's file");
    let restore = ProbeRequest {
        steps: THEN,
        snapshot: Some("lle.snap".to_owned()),
        ..base.clone()
    };
    let t1 = Instant::now();
    let native = probe::run(&restore, bytes, Some(saved.clone()), None, &|| {
        t1.elapsed().as_secs_f64() * 1e3
    });
    say(&format!(
        "{test}: saved natively at {SAVE_AT} ({} B); natively restored to {}: {}",
        saved.len(),
        native.steps,
        machine_of(&native)
    ));
    assert_eq!(machine_of(&native), want, "{test}: natively the restore is not exact");
    let under_node = node_boot_with(&node, &dist, &restore, &die, "lle", false, Some(&file))
        .unwrap_or_else(|e| panic!("{test}: {e}"));
    let n: ProbeResult =
        serde_json::from_value(under_node["probe"].clone()).unwrap_or_else(|e| panic!("{test}: {e}: {under_node}"));
    say(&format!(
        "{test}: under Node restored to {}: {}",
        n.steps,
        machine_of(&n)
    ));
    assert_eq!(machine_of(&n), want, "{test}: under Node the restore is not exact");
    if chrome_or_skip(test) {
        let url = serve(&dist);
        let request = serde_json::to_string(&restore).expect("json");
        let file_s = file.display().to_string();
        let r = app_test(
            &node,
            &url,
            &die,
            "probe",
            &["--request", &request, "--snapshot", &file_s],
        );
        let c: ProbeResult =
            serde_json::from_value(r["probe"].clone()).unwrap_or_else(|e| panic!("{test}: Chrome's answer: {e}: {r}"));
        say(&format!(
            "{test}: in {} restored to {}: {}",
            r["browser"],
            c.steps,
            machine_of(&c)
        ));
        assert_eq!(machine_of(&c), want, "{test}: in Chrome the restore is not exact");
        assert_eq!(r["dsp"], "lle", "{test}: {r}");
    }
}

/// The call's guest seconds run from the held state: 2 gs, the DSP's codec and channel work throughout.
const CALL_STEPS: u64 = 52_000_000;

/// The held states' maker: `ngfxe run --no-landmarks` in this process (`ngfxe_tests::session::in_process`), keyed by
/// this machine's behaviour.
struct InProcess;

impl held::Maker for InProcess {
    fn behaviour(&self) -> u32 {
        ngfxe_emu_factory::MACHINE_BEHAVIOUR
    }

    fn run(&mut self, args: &[String]) -> Result<String, String> {
        let run: Vec<String> = ["run", "--no-landmarks"]
            .into_iter()
            .map(String::from)
            .chain(args.iter().cloned())
            .collect();
        let (code, out, err) = ngfxe_tests::session::in_process(&run);
        held::outcome(args, i32::from(code), out, &err)
    }
}

/// The bench's held call (`[held.lle-call]` in `tools/measure/ngfxe-bench/classes.toml`: 04.08 in LLE mode, in a call
/// answered with *send*) from the bench's cache (`<cache>/bench/held-lle-call-<key>.snap`), made there as the bench
/// makes it when the cache has none ([`held::snapshot`]: the same key, the same three runs).
fn held_lle_call(test: &str, die: &Path) -> Option<Vec<u8>> {
    let classes: toml::Table = std::fs::read_to_string(repo_root().join("tools/measure/ngfxe-bench/classes.toml"))
        .expect("the classes file")
        .parse()
        .expect("the classes file reads");
    let h = &classes["held"]["lle-call"];
    let strs = |k: &str| -> Vec<String> {
        h.get(k)
            .and_then(toml::Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    };
    let state = held::Held {
        name: String::from("lle-call"),
        build: h["build"].as_str().expect("the held state's build").to_owned(),
        args: strs("args"),
        prep: strs("prep"),
        script: h["script"].as_str().expect("the held state's script").to_owned(),
    };
    let cache = match ngfxe_testkit::corpus::cache_root() {
        Ok(c) => c.join("bench"),
        Err(e) => {
            skip(test, &e.to_string());
            return None;
        }
    };
    // the bench's still scene: the held call's options name none
    let scene = cache.join("scene.ppm");
    let snap = held::snapshot(&state, die, &cache, &scene, &mut InProcess, |l| {
        say(&format!("{test}: {l}"));
    })
    .unwrap_or_else(|e| panic!("{test}: {e}"));
    say(&format!("{test}: the held call {}", snap.display()));
    Some(std::fs::read(&snap).expect("the held call"))
}

/// The DSP's instructions run translated, from a translator's report (`xlat … N instruction(s) run translated`).
fn translated_of(report: Option<&str>) -> u64 {
    report
        .and_then(|r| r.lines().next())
        .and_then(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            w.iter()
                .position(|x| *x == "instruction(s)")
                .and_then(|i| w.get(i.checked_sub(1)?))
                .and_then(|n| n.parse().ok())
        })
        .unwrap_or(0)
}

/// The bench's held call (the DSP's busiest work) runs `CALL_STEPS` natively, under Node and in Chrome's core worker,
/// each translated (the LLE module's default) and interpreted (the probe's `xlat`): the same machine everywhere, and
/// the translator's report shows it ran only where it was on.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn an_lle_call_translated_in_the_browser_comes_to_the_native_end() {
    let test = "web_core::an_lle_call_translated_in_the_browser_comes_to_the_native_end";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = lle_dist_or_skip(test) else { return };
    let Some(node) = node_or_skip(test) else { return };
    let Some(held) = held_lle_call(test, &die) else { return };
    let req = ProbeRequest {
        steps: CALL_STEPS,
        image: "rh20-0408/final.nor".to_owned(),
        snapshot: Some("lle-call.snap".to_owned()),
        quiet: true,
        no_landmarks: true,
        dsp: Some(DspMode::Lle),
        ..ProbeRequest::default()
    };
    let interp = ProbeRequest {
        xlat: Some(false),
        ..req.clone()
    };
    let bytes = std::fs::read(&die).expect("the die");
    let scratch = TempDir::new("web-core-held-call").expect("a scratch directory");
    let file = scratch.path().join("call.snap");
    std::fs::write(&file, &held).expect("the held call's file");
    let line = |side: &str, r: &ProbeResult| {
        format!(
            "{test}: {side}: {} steps in {:.2} s ({:.2} M steps/s, {:.3}x real time), {} DSP instructions translated",
            r.ran,
            r.ms / 1e3,
            r.msteps_per_s,
            r.msteps_per_s / 26.0,
            translated_of(r.xlat.as_deref())
        )
    };
    let t0 = Instant::now();
    let native = probe::run(&req, bytes.clone(), Some(held.clone()), None, &|| {
        t0.elapsed().as_secs_f64() * 1e3
    });
    assert!(native.error.is_none(), "{test}: natively: {:?}", native.error);
    let want = machine_of(&native);
    say(&line("natively, translated", &native));
    assert!(
        translated_of(native.xlat.as_deref()) > 0,
        "{test}: natively nothing ran translated: {:?}",
        native.xlat
    );
    let t1 = Instant::now();
    let native_i = probe::run(&interp, bytes, Some(held), None, &|| t1.elapsed().as_secs_f64() * 1e3);
    say(&line("natively, interpreted", &native_i));
    assert_eq!(
        machine_of(&native_i),
        want,
        "{test}: natively the interpreter's end differs"
    );
    assert!(
        native_i.xlat.is_none(),
        "{test}: a translator with xlat off: {:?}",
        native_i.xlat
    );
    for (what, r) in [("translated", &req), ("interpreted", &interp)] {
        let a =
            node_boot_with(&node, &dist, r, &die, "lle", false, Some(&file)).unwrap_or_else(|e| panic!("{test}: {e}"));
        let n: ProbeResult = serde_json::from_value(a["probe"].clone()).unwrap_or_else(|e| panic!("{test}: {e}: {a}"));
        say(&line(&format!("under Node, {what}"), &n));
        assert_eq!(
            machine_of(&n),
            want,
            "{test}: under Node, {what}, the end differs from native"
        );
        assert_eq!(
            translated_of(n.xlat.as_deref()) > 0,
            r.xlat != Some(false),
            "{test}: under Node, {what}: {:?}",
            n.xlat
        );
    }
    if chrome_or_skip(test) {
        let url = serve(&dist);
        let file_s = file.display().to_string();
        for (what, r) in [("translated", &req), ("interpreted", &interp)] {
            let request = serde_json::to_string(r).expect("json");
            let a = app_test(
                &node,
                &url,
                &die,
                "probe",
                &["--request", &request, "--snapshot", &file_s],
            );
            let c: ProbeResult = serde_json::from_value(a["probe"].clone())
                .unwrap_or_else(|e| panic!("{test}: Chrome's answer: {e}: {a}"));
            say(&line(
                &format!("in {} (the web app's core worker), {what}", a["browser"]),
                &c,
            ));
            assert_eq!(a["dsp"], "lle", "{test}: {a}");
            assert_eq!(
                machine_of(&c),
                want,
                "{test}: in Chrome, {what}, the end differs from native"
            );
            assert_eq!(
                translated_of(c.xlat.as_deref()) > 0,
                r.xlat != Some(false),
                "{test}: in Chrome, {what}: {:?}",
                c.xlat
            );
        }
    }
}

/// Under storage stress the core never asks for a second handle on a file (`opfs-race.ts`, with `--expose-gc`: a
/// request is lost, as in Chrome, if its file handle is collected first). A phone runs at full speed writing its logs
/// while, for twelve rounds, a snapshot is saved, the library listed and the phone exported: no handle refused or lost,
/// no file unwritten or unread, every zip with the replay log and the die, every snapshot's download come.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_core_never_asks_opfs_for_a_second_handle_on_a_file() {
    let test = "web_core::the_core_never_asks_opfs_for_a_second_handle_on_a_file";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    // a request lost to an early collection leaves the export waiting on it to run out its 60 s
    let out = Command::new(&node)
        .arg("--expose-gc")
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-race.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .args(["--rounds", "12"])
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-race.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(
        r["storage"], "OPFS (synchronous access handles)",
        "{test}: the stand-in in use: {r}"
    );
    assert_eq!(
        r["refused"], 0,
        "{test}: the core asked for a second handle on a file: {r}"
    );
    assert_eq!(r["gc"], true, "{test}: collecting garbage (--expose-gc): {r}");
    assert_eq!(
        r["lost"],
        serde_json::json!([]),
        "{test}: a request lost, its file handle let go before the answer: {r}"
    );
    assert_eq!(
        r["errors"],
        serde_json::json!([]),
        "{test}: a file not written or read: {r}"
    );
    let zips = r["zips"].as_array().expect("the zips");
    assert_eq!(zips.len(), 12, "{test}: every round's export: {r}");
    assert!(
        zips.iter()
            .all(|z| z["replay"] == true && z["die"] == true && z["log"] == false),
        "{test}: a zip without the session's replay log or its die, or with its lines: {r}"
    );
    assert!(
        r["snapshots"]
            .as_array()
            .is_some_and(|s| s.iter().all(|s| s["download_ms"].is_u64())),
        "{test}: a snapshot's download did not come: {r}"
    );
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// A kept phone's SIM card file that cannot be read (`opfs-card.ts`): one that does not read, or is not looked up, refuses
/// the start and stays as it was, and the phone starts with its text once it reads; one this ngfxe does not know is kept
/// under a name of its own, and the phone starts with a new card and says so.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_card_that_cannot_be_read_is_never_replaced() {
    let test = "web_core::a_card_that_cannot_be_read_is_never_replaced";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let parts = ["ngfxe_web_core_bg.wasm", "ngfxe_web_pc_bg.wasm"];
    let Some(dist) = dist_or_skip(test, &parts, "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    for at in ["read", "lookup", "damaged"] {
        let out = Command::new(&node)
            .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-card.ts"))
            .arg("--wasm")
            .arg(&dist)
            .arg("--image")
            .arg(&die)
            .args(["--at", at])
            .output()
            .expect("node runs");
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
            panic!(
                "{test}: {at}: no answer from opfs-card.ts: {text} {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
        say(&format!("{test}: {r}"));
        assert_eq!(r["ok"], true, "{test}: {at}: {r}");
    }
}

/// A memory card's files changed in the browser's core (`node-card.ts`), the TIKU family's module holding the phone: files
/// go onto its card into a folder, one beside a file of its name numbered, and one is deleted, each changed by a files
/// worker of the page's on the card's file the core read and put back by the core, and *Phone content* lists the card as it
/// then is; too much for the card, and a file no longer there, are turned down with the card's file as it was.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_memory_card_s_files_change_in_the_browser_as_a_card_reader_changes_them() {
    let test = "web_core::a_memory_card_s_files_change_in_the_browser_as_a_card_reader_changes_them";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh12-v0550") else {
        return;
    };
    let parts = ["ngfxe_web_machine_tiku_bg.wasm", "ngfxe_web_files_bg.wasm"];
    let Some(dist) = dist_or_skip(test, &parts, "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/node-card.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--die")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from node-card.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// A running phone's cable in the web core (`node-personal.ts`): a text from the network read with the phone's other
/// lists, a picture put into the photos' folder and deleted by the listing of the flash, an export with the messages, and
/// the text still unread on the SIM card after the phone was stopped and started again.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_s_personal_data_and_files_over_its_cable() {
    let test = "web_core::a_phone_s_personal_data_and_files_over_its_cable";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let parts = [
        "ngfxe_web_core_bg.wasm",
        "ngfxe_web_pc_bg.wasm",
        "ngfxe_web_files_bg.wasm",
    ];
    let Some(dist) = dist_or_skip(test, &parts, "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/node-personal.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--die")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from node-personal.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// A phone's files in the browser's core (`node-files.ts`): read by the files module in a worker of its own while the phone
/// runs and once it is stopped, and everything exported as the zip a browser downloads, each file of it the one
/// `ngfxe files export` makes of the same flash image.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_s_files_in_the_browser_are_the_native_reader_s() {
    let test = "web_core::a_phone_s_files_in_the_browser_are_the_native_reader_s";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0634") else {
        return;
    };
    let modules = ["app/index.html", "ngfxe_web_core_bg.wasm", "ngfxe_web_files_bg.wasm"];
    let Some(dist) = dist_or_skip(test, &modules, "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let scratch = TempDir::new("web-files").expect("a scratch directory");
    let zip = scratch.path().join("web.zip");
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/node-files.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--die")
        .arg(&die)
        .arg("--zip")
        .arg(&zip)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from node-files.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(r["ok"], true, "{test}: {r}");
    let args = ["files", "export", "--zip", "--out"].map(String::from);
    let args = [
        &args[..],
        &[scratch.path().display().to_string(), die.display().to_string()],
    ]
    .concat();
    let (code, said, err) = ngfxe_tests::session::in_process(&args);
    assert_eq!(code, 0, "{test}: {said}{err}");
    let own = said
        .rsplit_once(" bytes: ")
        .map(|(_, p)| p.trim().to_owned())
        .expect("where");
    // the files alone: the README has the phone instance's name
    let members = |p: &Path| -> std::collections::BTreeMap<String, Vec<u8>> {
        let b = std::fs::read(p).expect("an archive");
        let all = ngfxe_app_shell::zip::read(&b).unwrap_or_else(|e| panic!("{test}: {}: {e}", p.display()));
        all.into_iter().filter(|(n, _)| !n.ends_with("README.txt")).collect()
    };
    let (web, native) = (members(&zip), members(Path::new(&own)));
    assert!(web.len() > 50, "{test}: {} files", web.len());
    assert!(web == native, "{test}: {:?} and {:?}", web.keys(), native.keys());
}

/// A phone's own files asked for never hold the requests after them (`files-bounds.ts`): with the lookup of its clock held
/// back, their listing fails in words after 30 s, the core answers the next request while the storage is still silent,
/// and the same files are listed once it answers.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phones_files_never_hold_the_requests_after_them() {
    let test = "web_core::a_phones_files_never_hold_the_requests_after_them";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let modules = ["app/index.html", "ngfxe_web_core_bg.wasm", "ngfxe_web_files_bg.wasm"];
    let Some(dist) = dist_or_skip(test, &modules, "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/files-bounds.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from files-bounds.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(
        r["storage"], "OPFS (synchronous access handles)",
        "{test}: the stand-in in use: {r}"
    );
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// The list of the files a new phone came with, made while the phone runs for the first time (`opfs-first-list.ts`, over
/// the browser's storage as `opfs.ts` keeps it): the core works on the phone's own thread, so it reads the flash image
/// once at most for it and nothing of the phone's own memory.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_new_phones_files_are_listed_without_reading_its_memory() {
    let test = "web_core::a_new_phones_files_are_listed_without_reading_its_memory";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let modules = ["app/index.html", "ngfxe_web_core_bg.wasm", "ngfxe_web_files_bg.wasm"];
    let Some(dist) = dist_or_skip(test, &modules, "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-first-list.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-first-list.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(
        r["storage"], "OPFS (synchronous access handles)",
        "{test}: the stand-in in use: {r}"
    );
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// What a tab lists of a phone that runs in another tab (`opfs-other-tab.ts`): the SIM card is the one that tab's phone
/// last kept, in the journal of its folder; the card's own file is written as that phone stops.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_s_sim_card_is_read_as_another_tab_kept_it() {
    let test = "web_core::a_phone_s_sim_card_is_read_as_another_tab_kept_it";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let modules = ["app/index.html", "ngfxe_web_core_bg.wasm", "ngfxe_web_files_bg.wasm"];
    let Some(dist) = dist_or_skip(test, &modules, "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-other-tab.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-other-tab.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// The copy of the memory a session started from, which its replay log and its snapshots need (`opfs-start-copies.ts`,
/// over the browser's storage as `opfs.ts` keeps it): written as it is at the start and packed once the phone has
/// stopped, given up for a phone that starts (`packed`); a page gone at any moment of the packing leaves a copy that
/// reads, and the next one packs it (`cut`); where the storage has little room it is packed at the start (`little`),
/// and where it then has none for the phone's memory, before that is kept (`full`).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_starts_copy_is_packed_once_the_phone_has_stopped() {
    let test = "web_core::a_starts_copy_is_packed_once_the_phone_has_stopped";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    for (case, wanted) in [("packed", 13), ("cut", 13), ("little", 6), ("full", 11)] {
        let out = Command::new(&node)
            .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-start-copies.ts"))
            .arg("--wasm")
            .arg(&dist)
            .arg("--image")
            .arg(&die)
            .args(["--case", case])
            .output()
            .expect("node runs");
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
            panic!(
                "{test} ({case}): no answer from opfs-start-copies.ts: {text} {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        let r: serde_json::Value =
            serde_json::from_str(line).unwrap_or_else(|e| panic!("{test} ({case}): {e}: {line}"));
        say(&format!("{test} ({case}): {r}"));
        assert_eq!(r["ok"], true, "{test} ({case}): {r}");
        let checks = r["checks"].as_object().map_or(0, serde_json::Map::len);
        assert_eq!(checks, wanted, "{test} ({case}): the checks it made: {r}");
    }
}

/// A phone taken in to the browser's storage (`opfs-import.ts`), as a zip whose options are spelled another way and as a
/// folder with none, over defaults with the links to PC tools, the camera and the microphone on: its links are off and it
/// asks for the camera and the microphone again. One whose flash image the storage refuses leaves nothing, and can be tried
/// again.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_taken_in_by_the_browser_brings_nothing_on() {
    let test = "web_core::a_phone_taken_in_by_the_browser_brings_nothing_on";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-import.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-import.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// Export never hangs when the storage stops answering (`export-bounds.ts`): with one stage held back at a time by the
/// stand-in's `hold` (the row's lookup, the keeper's wait, the folder's listing, a file's read) or the zip's file
/// refused (`Blob`), each export ends within the stage's bound (30 s; the keeper's 5 s) with one error naming the
/// stage and no zip, and the core answers the next request.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn export_never_hangs_whatever_stage_the_storage_holds_back() {
    let test = "web_core::export_never_hangs_whatever_stage_the_storage_holds_back";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    // one process a stage, all at once: most of each run waits for a bound
    let cases = ["row", "keeper", "listing", "read", "handoff"];
    let script = repo_root().join("src/emulator/libs/app/ngfxe-core/test/export-bounds.ts");
    let results: Vec<(&str, serde_json::Value)> = std::thread::scope(|s| {
        let runs: Vec<_> = cases
            .iter()
            .map(|&c| {
                let (node, script, dist, die) = (&node, &script, &dist, &die);
                s.spawn(move || {
                    let out = Command::new(node)
                        .arg(script)
                        .arg("--wasm")
                        .arg(dist)
                        .arg("--image")
                        .arg(die)
                        .args(["--case", c])
                        .output()
                        .expect("node runs");
                    let text = String::from_utf8_lossy(&out.stdout);
                    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
                        panic!(
                            "{test}: {c}: no answer from export-bounds.ts: {text} {}",
                            String::from_utf8_lossy(&out.stderr)
                        )
                    });
                    let r: serde_json::Value =
                        serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {c}: {e}: {line}"));
                    (c, r)
                })
            })
            .collect();
        runs.into_iter().map(|h| h.join().expect("a stage's run")).collect()
    });
    for (c, r) in &results {
        say(&format!("{test}: {c}: {r}"));
    }
    for (c, r) in &results {
        assert_eq!(
            r["storage"], "OPFS (synchronous access handles)",
            "{test}: {c}: the stand-in in use: {r}"
        );
        assert_eq!(
            r["checks"]["held"], true,
            "{test}: {c}: the stage was never held back (the stand-in's hold, the runtime's refusal): {r}"
        );
        assert_eq!(
            r["ok"], true,
            "{test}: {c}: Export held back there did not end in its words, once, in its time: {r}"
        );
    }
}

/// Export and Duplicate of a phone whose journal or die the storage refuses to read (`export-unread.ts`), its folder as a
/// commit cut after its record left it: refused for good, each ends after 10 s with one error naming the file, no zip and
/// no copy, never the die without its record or the flash image in its place; refused for 3 s, the zip holds the record's
/// state. An export ends the same way where the phone's options or a folder of its files do not read, and makes no zip
/// once the browser has deleted the files.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_whose_journal_does_not_read_is_never_exported_without_it() {
    let test = "web_core::a_phone_whose_journal_does_not_read_is_never_exported_without_it";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/export-unread.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from export-unread.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    say(&format!("{test}: {line}"));
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    assert_eq!(
        r["storage"], "OPFS (synchronous access handles)",
        "{test}: the stand-in in use: {r}"
    );
    assert_eq!(
        r["ok"], true,
        "{test}: an export or a duplicate over a refused read did not end as it should: {r}"
    );
}

/// Requests asked before any `hello` opened the storage (the export of a phone and of a flash image, a duplicate, a
/// new phone, an import and a file's hash) are sent under Node as raw envelopes (`no-store.ts`); each ends once in its
/// request's `failed` (the hash in its answer's `error`), never in silence.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_request_with_no_storage_is_answered() {
    let test = "web_core::a_request_with_no_storage_is_answered";
    let Some(dist) = dist_or_skip(test, &["ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let script = repo_root().join("src/emulator/libs/app/ngfxe-core/test/no-store.ts");
    let out = Command::new(&node)
        .arg(&script)
        .arg("--wasm")
        .arg(&dist)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from no-store.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    say(&format!("{test}: {line}"));
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    assert_eq!(
        r["ok"], true,
        "{test}: a request with no storage was not answered in words, once: {r}"
    );
}

/// A skin draft through `@ngfxe/core`'s client (`skin-drafts.ts`, a memory store): kept with the editor's block and a
/// picture, read back as kept (the picture byte for byte), listed, refused unchanged for a built-in skin's id or a
/// non-JSON document, then discarded.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn skin_draft_keep_then_read_answers_with_the_document() {
    let test = "web_core::skin_draft_keep_then_read_answers_with_the_document";
    let Some(dist) = dist_or_skip(test, &["ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let script = repo_root().join("src/emulator/libs/app/ngfxe-core/test/skin-drafts.ts");
    let out = Command::new(&node)
        .arg(&script)
        .arg("--wasm")
        .arg(&dist)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from skin-drafts.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    say(&format!("{test}: {line}"));
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    let json = |v: &serde_json::Value| serde_json::from_str::<serde_json::Value>(v.as_str().unwrap_or("null")).ok();
    assert_eq!(r["kept"]["ok"]["id"], "my-front", "{test}: {r}");
    let changed = r["kept"]["ok"]["changed"].as_u64().unwrap_or(0);
    assert!(changed > 0, "{test}: {r}");
    let read = &r["read"]["ok"];
    assert_eq!(read["package"], "my-skin", "{test}: {r}");
    assert_eq!(read["changed"].as_u64(), Some(changed), "{test}: {r}");
    assert_eq!(json(&read["manifest"]), json(&r["doc"]), "{test}: {r}");
    assert_eq!(json(&read["editor"]), json(&r["block"]), "{test}: {r}");
    assert_eq!(read["files"], serde_json::json!(["front.png"]), "{test}: {r}");
    assert_eq!(r["file"]["ok"], r["picture"], "{test}: {r}");
    // refused; the draft as it was kept
    let words = |v: &serde_json::Value| v["error"].as_str().unwrap_or_default().to_owned();
    assert!(words(&r["builtin"]).contains("it is edited as a copy"), "{test}: {r}");
    assert!(
        words(&r["notJson"]).contains("the draft's document is not JSON"),
        "{test}: {r}"
    );
    assert_eq!(r["after"]["ok"]["changed"].as_u64(), Some(changed), "{test}: {r}");
    assert!(words(&r["none"]).contains("no skin draft none"), "{test}: {r}");
    let listed = r["listed"].as_array().cloned().unwrap_or_default();
    assert!(
        listed
            .iter()
            .any(|d| d["id"] == "my-front" && d["title"] == "My front" && d["package"] == "my-skin"),
        "{test}: {r}"
    );
    assert!(words(&r["gone"]).contains("no skin draft my-front"), "{test}: {r}");
}

/// A flash image's export never hangs when the storage stops answering (`export-image-bounds.ts`): with its read held
/// back or its file refused (`Blob`), it ends with one error naming the stage (the read within 30 s) and no file, and
/// the core answers the next request.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn an_image_export_never_hangs_whatever_stage_the_storage_holds_back() {
    let test = "web_core::an_image_export_never_hangs_whatever_stage_the_storage_holds_back";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    // one process a case, both at once: most of each run waits for a bound
    let cases = ["read", "handoff"];
    let script = repo_root().join("src/emulator/libs/app/ngfxe-core/test/export-image-bounds.ts");
    let results: Vec<(&str, serde_json::Value)> = std::thread::scope(|s| {
        let runs: Vec<_> = cases
            .iter()
            .map(|&c| {
                let (node, script, dist, die) = (&node, &script, &dist, &die);
                s.spawn(move || {
                    let out = Command::new(node)
                        .arg(script)
                        .arg("--wasm")
                        .arg(dist)
                        .arg("--image")
                        .arg(die)
                        .args(["--case", c])
                        .output()
                        .expect("node runs");
                    let text = String::from_utf8_lossy(&out.stdout);
                    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
                        panic!(
                            "{test}: {c}: no answer from export-image-bounds.ts: {text} {}",
                            String::from_utf8_lossy(&out.stderr)
                        )
                    });
                    let r: serde_json::Value =
                        serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {c}: {e}: {line}"));
                    (c, r)
                })
            })
            .collect();
        runs.into_iter().map(|h| h.join().expect("a stage's run")).collect()
    });
    for (c, r) in &results {
        say(&format!("{test}: {c}: {r}"));
    }
    for (c, r) in &results {
        assert_eq!(
            r["storage"], "OPFS (synchronous access handles)",
            "{test}: {c}: the stand-in in use: {r}"
        );
        assert_eq!(
            r["checks"]["held"], true,
            "{test}: {c}: the stage was never held back (the stand-in's hold, the runtime's refusal): {r}"
        );
        assert_eq!(
            r["ok"], true,
            "{test}: {c}: the image's export held back there did not end in its words, once, in its time: {r}"
        );
    }
}

/// A 6230's flash image goes out with its NAND, or not at all (`export-image-bounds.ts --nand`, the TIKU family's module
/// holding the die and the NAND beside it, picked together): both files come as kept, the NAND named as the image with
/// its own extension and the answer the image's; with the NAND's read held back, or the file refused (`Blob`), it ends
/// with one error naming the stage (the NAND's file, read within 30 s) and no file at all, and the core answers the next
/// request.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_6230_image_goes_out_with_its_nand_or_not_at_all() {
    let test = "web_core::a_6230_image_goes_out_with_its_nand_or_not_at_all";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh12-v0550") else {
        return;
    };
    let nand = die.with_file_name("final.nand");
    if !nand.is_file() {
        skip(test, &format!("no NAND beside {}", die.display()));
        return;
    }
    let Some(dist) = dist_or_skip(test, &["ngfxe_web_machine_tiku_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let cases = ["both", "read", "handoff"];
    let script = repo_root().join("src/emulator/libs/app/ngfxe-core/test/export-image-bounds.ts");
    let results: Vec<(&str, serde_json::Value)> = std::thread::scope(|s| {
        let runs: Vec<_> = cases
            .iter()
            .map(|&c| {
                let (node, script, dist, die, nand) = (&node, &script, &dist, &die, &nand);
                s.spawn(move || {
                    let out = Command::new(node)
                        .arg(script)
                        .arg("--wasm")
                        .arg(dist)
                        .arg("--image")
                        .arg(die)
                        .arg("--nand")
                        .arg(nand)
                        .args(["--case", c])
                        .output()
                        .expect("node runs");
                    let text = String::from_utf8_lossy(&out.stdout);
                    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
                        panic!(
                            "{test}: {c}: no answer from export-image-bounds.ts: {text} {}",
                            String::from_utf8_lossy(&out.stderr)
                        )
                    });
                    let r: serde_json::Value =
                        serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {c}: {e}: {line}"));
                    (c, r)
                })
            })
            .collect();
        runs.into_iter().map(|h| h.join().expect("a case's run")).collect()
    });
    for (c, r) in &results {
        say(&format!("{test}: {c}: {r}"));
    }
    for (c, r) in &results {
        assert_eq!(r["nand"], true, "{test}: {c}: the NAND given: {r}");
        assert_eq!(
            r["checks"]["held"], true,
            "{test}: {c}: the stage was never held back (the stand-in's hold, the runtime's refusal): {r}"
        );
        assert_eq!(
            r["ok"], true,
            "{test}: {c}: the image's export with its NAND did not end as it should: {r}"
        );
    }
}

/// A duplicate never hangs when the storage stops answering (`duplicate-bounds.ts`): with one stage held back at a time
/// (the keeper's wait, the folder's listing, a file's read, a write into the copy), each ends within the stage's bound
/// (30 s; the keeper's 5 s) with one error naming the stage and no copy left, and the core answers the next request;
/// with nothing held, the copy is made.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_duplicate_never_hangs_whatever_stage_the_storage_holds_back() {
    let test = "web_core::a_duplicate_never_hangs_whatever_stage_the_storage_holds_back";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    // one process a stage and one with nothing held, all at once: most of each run waits for a bound
    let cases = ["keeper", "listing", "read", "write", "none"];
    let script = repo_root().join("src/emulator/libs/app/ngfxe-core/test/duplicate-bounds.ts");
    let results: Vec<(&str, serde_json::Value)> = std::thread::scope(|s| {
        let runs: Vec<_> = cases
            .iter()
            .map(|&c| {
                let (node, script, dist, die) = (&node, &script, &dist, &die);
                s.spawn(move || {
                    let out = Command::new(node)
                        .arg(script)
                        .arg("--wasm")
                        .arg(dist)
                        .arg("--image")
                        .arg(die)
                        .args(["--case", c])
                        .output()
                        .expect("node runs");
                    let text = String::from_utf8_lossy(&out.stdout);
                    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
                        panic!(
                            "{test}: {c}: no answer from duplicate-bounds.ts: {text} {}",
                            String::from_utf8_lossy(&out.stderr)
                        )
                    });
                    let r: serde_json::Value =
                        serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {c}: {e}: {line}"));
                    (c, r)
                })
            })
            .collect();
        runs.into_iter().map(|h| h.join().expect("a stage's run")).collect()
    });
    for (c, r) in &results {
        say(&format!("{test}: {c}: {r}"));
    }
    for (c, r) in &results {
        assert_eq!(
            r["storage"], "OPFS (synchronous access handles)",
            "{test}: {c}: the stand-in in use: {r}"
        );
        if *c != "none" {
            assert_eq!(
                r["checks"]["held"], true,
                "{test}: {c}: the stage was never held back (the stand-in's hold): {r}"
            );
        }
        assert_eq!(
            r["ok"], true,
            "{test}: {c}: the duplicate held back there did not end in its words, once, in its time, no copy left (or, nothing held, no copy made): {r}"
        );
    }
}

/// A phone whose page is left a second in, before its first save, starts again (`opfs-leave.ts`): a new core lists it,
/// its memory its whole die (never an empty file), and runs it. A phone whose `media/upp.nor` and `rtc.txt` are empty
/// files (as an older ngfxe could leave them) starts from its image again, says why, and keeps a whole memory after.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_left_in_its_first_second_starts_again() {
    let test = "web_core::a_phone_left_in_its_first_second_starts_again";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-leave.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .env("NGFXE_TEST_TMP", std::env::temp_dir())
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-leave.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    let checks = &r["checks"];
    assert_eq!(
        checks["whole_at_once"], true,
        "{test}: the phone's memory a second in is not its whole die: {r}"
    );
    assert_eq!(
        checks["starts_again"], true,
        "{test}: the phone left a second in does not start again: {r}"
    );
    assert_eq!(
        checks["empty_is_no_memory"], true,
        "{test}: a phone whose memory is an empty file does not start from its image, told why: {r}"
    );
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// A 6230 whose page goes away at any moment of its first session starts again ([`cut_session`], the TIKU family's
/// module), from a memory whose NOR and NAND are of one moment. One whose NAND was never written, as an earlier ngfxe
/// could leave it, is refused in plain words, its NOR as it was.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_starts_again_wherever_its_first_session_was_cut() {
    let test = "web_core::a_phone_starts_again_wherever_its_first_session_was_cut";
    cut_session(test, "rh12-v0550", Some(("tiku", "ngfxe_web_machine_tiku_bg.wasm")));
}

/// The same of a 6220, whose memory is one file: never the blocks of one save over those of a later one, where the page
/// goes away as the Stop lets the journal's two files go.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_with_one_memory_file_starts_again_wherever_its_first_session_was_cut() {
    let test = "web_core::a_phone_with_one_memory_file_starts_again_wherever_its_first_session_was_cut";
    cut_session(test, "rh20-0408", None);
}

/// A first session of the phone made from the die of `build`, its page gone at any moment (`opfs-stop.ts`, on the OPFS
/// stand-in): before and after each file its start, its run and its Stop change, and as an earlier ngfxe could leave it.
/// It starts again from its image, or from a state kept whole. `family`: its name and its module, where it has its own; a
/// build with a NAND has it beside its die.
fn cut_session(test: &str, build: &str, family: Option<(&str, &str)>) {
    let Some(die) = ngfxe_tests::die_or_skip(test, build) else {
        return;
    };
    let nand = die.with_file_name("final.nand");
    if family.is_some() && !nand.is_file() {
        skip(test, &format!("no NAND beside {}", die.display()));
        return;
    }
    let module = family.map_or("ngfxe_web_core_bg.wasm", |(_, module)| module);
    let Some(dist) = dist_or_skip(test, &[module], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let scratch = TempDir::new("web-stop").expect("a scratch directory");
    let mut scene = Command::new(&node);
    scene
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-stop.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die);
    if let Some((family, _)) = family {
        scene.arg("--nand").arg(&nand).args(["--family", family]);
    }
    let out = scene.env("NGFXE_TEST_TMP", scratch.path()).output().expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-stop.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    let cuts = r["cuts"].as_array().map_or(&[][..], Vec::as_slice);
    say(&format!("{test}: {} cuts: {}", cuts.len(), r["checks"]));
    let of = |c: &serde_json::Value| format!("{} {}: {} from {}", c["stage"], c["at"], c["opened"], c["from"]);
    let whole = cuts.iter().filter(|c| c["lost"] != true);
    let bad: Vec<String> = whole.filter(|c| c["opened"] != "running").map(of).collect();
    assert!(
        bad.is_empty(),
        "{test}: the phone does not start again after these: {bad:#?}"
    );
    assert_eq!(
        r["checks"]["whole"], true,
        "{test}: a start from a memory of two moments: {r}"
    );
    assert_eq!(
        r["checks"]["refused"], true,
        "{test}: a phone without its NAND is not refused with its NOR as it was: {r}"
    );
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// A 6230 made from its NOR alone (`opfs-nor-alone.ts`), which its page says starts without its Gallery: it starts with an
/// erased NAND, formats it and keeps it, and goes on from what it kept and from a snapshot. A phone whose memory, or whose
/// image, had a NAND and lost it is refused in plain words, nothing of it changed.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_6230_made_from_its_nor_alone_starts_with_an_erased_nand() {
    let test = "web_core::a_6230_made_from_its_nor_alone_starts_with_an_erased_nand";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh12-v0550") else {
        return;
    };
    let nand = die.with_file_name("final.nand");
    if !nand.is_file() {
        skip(test, &format!("no NAND beside {}", die.display()));
        return;
    }
    let Some(dist) = dist_or_skip(test, &["ngfxe_web_machine_tiku_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-nor-alone.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .arg("--nand")
        .arg(&nand)
        .args(["--family", "tiku"])
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-nor-alone.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(r["first"], "running", "{test}: its first start: {r}");
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// A phone's options the storage refuses (`QuotaExceededError`) while a Save keeps them (`opfs-options.ts`), at each
/// step of their whole-file write. The move over the file refused: the new options are written in place, the Save kept,
/// nothing said. The temporary's write refused, or the move and the write in place (a full storage): reported with the
/// phone (`options_not_kept`) in plain words, the file as it was, never empty. Every write at the file refused, the old
/// bytes back included: reported, the options before said to be lost, and the next start puts the new ones in their place.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_s_options_the_storage_refuses_are_said_with_the_phone() {
    let test = "web_core::a_phone_s_options_the_storage_refuses_are_said_with_the_phone";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    for at in ["move", "write", "full", "all"] {
        let out = Command::new(&node)
            .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-options.ts"))
            .arg("--wasm")
            .arg(&dist)
            .arg("--image")
            .arg(&die)
            .args(["--at", at])
            .output()
            .expect("node runs");
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
            panic!(
                "{test} ({at}): no answer from opfs-options.ts: {text} {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test} ({at}): {e}: {line}"));
        say(&format!("{test} ({at}): {r}"));
        let checks = r["checks"]
            .as_object()
            .unwrap_or_else(|| panic!("{test} ({at}): no checks: {r}"));
        let names: &[&str] = match at {
            "move" => &["refused", "kept", "quiet", "no_temporary_left"],
            "write" | "full" => &["refused", "said", "unchanged", "no_temporary_left"],
            _ => &["refused", "said", "restored", "no_temporary_left"],
        };
        for name in names {
            assert_eq!(
                checks.get(*name),
                Some(&serde_json::Value::Bool(true)),
                "{test} ({at}): {name}: {r}"
            );
        }
        assert_eq!(r["ok"], true, "{test} ({at}): {r}");
    }
}

/// Deleting a phone or a flash image, replacing a file, removing the leftovers and clearing all data never take the
/// usage Chrome keeps for the origin below zero (`opfs-usage.ts`, its stand-in keeping that usage as Chrome does):
/// below zero, Chrome reads it back after a restart as nearly 4 GiB used.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn deleting_never_takes_the_kept_usage_below_zero() {
    let test = "web_core::deleting_never_takes_the_kept_usage_below_zero";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-usage.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-usage.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    let checks = &r["checks"];
    assert_eq!(
        checks["never_below_zero"], true,
        "{test}: a removal or a replacement took the kept usage below zero: {r}"
    );
    assert_eq!(
        checks["storage_told"], true,
        "{test}: Storage did not count the part left over, or Remove leftovers left it: {r}"
    );
    assert_eq!(checks["all_cleared"], true, "{test}: Clear all data left files: {r}");
    assert_eq!(checks["phone_gone"], true, "{test}: the phone's files are left: {r}");
    assert_eq!(checks["images_gone"], true, "{test}: the image's file is left: {r}");
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// The translators' stores in the browser while none is written or taken (`opfs-store.ts`: the LLE module on the OPFS
/// stand-in, handed its build's identity as the worker script hands it; `xlat_store::WRITTEN`, `TAKEN`): a phone that
/// runs and closes twice writes no store and takes none; two an earlier build wrote (the phone's, a gone phone's) are
/// counted in the start-up cache where they lie and as leftovers; the phone deleted takes its own along, *Remove
/// leftovers* the other, and the start-up cache cleared with none running leaves nothing.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_writes_no_translators_store_and_earlier_ones_are_leftovers() {
    let test = "web_core::a_phone_writes_no_translators_store_and_earlier_ones_are_leftovers";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_lle_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-store.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-store.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    for check in [
        "phone_folder",
        "none_written",
        "none_taken_at_the_next_opening",
        "counted_where_they_lie",
        "earlier_builds_leftovers",
        "deleted_with_the_phone",
        "removed_with_the_leftovers",
        "cleared_with_none_running",
    ] {
        assert_eq!(r["checks"][check], true, "{test}: {check}: {r}");
    }
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// A whole-file write cut between emptying the old file and moving the new one over it (`opfs-cut.ts`: the stand-in
/// never answers that move, then a new core starts over what it kept) is finished at the next start: the file gets its
/// new bytes, never stays empty. A temporary cut off before it was whole, or one for a file never emptied, never
/// replaces the good file. A phone started from a snapshot and cut there has the snapshot's memory and clock when the
/// page is opened again at once, never the one with the other's.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_replace_cut_after_emptying_is_finished_at_the_next_start() {
    let test = "web_core::a_replace_cut_after_emptying_is_finished_at_the_next_start";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-cut.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-cut.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    for check in [
        "cut_leaves_it_empty",
        "restored_whole",
        "no_temporary_left",
        "good_file_kept",
        "cut_off_temporaries_removed",
        "memory_left_empty",
        "memory_the_snapshots",
        "clock_kept_with_it",
        "clock_not_from_before",
        "never_below_zero",
    ] {
        assert_eq!(r["checks"][check], true, "{test}: {check}: {r}");
    }
}

/// A flash image updated or deleted under phones whose snapshots were taken on it (`opfs-update.ts`, over the browser's
/// storage as `opfs.ts` keeps it): a snapshot of a phone's first session, which leaves no copy of the image, starts and
/// exports after, though it was never opened before (`whole`). A storage that is full replaces nothing, keeps no copy
/// and says what to do (`full`); a page gone between the two leaves an image whole and the snapshots starting (`cut`).
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_snapshot_outlives_the_flash_image_it_was_taken_on() {
    flash_image_updates(
        "web_core::a_snapshot_outlives_the_flash_image_it_was_taken_on",
        &["whole", "full", "cut"],
    );
}

/// A duplicate's snapshots start and export as the original's do, whichever session each was taken in
/// (`opfs-update.ts`, `copied`): it takes the starts they need from the original's replays, and no other.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_duplicates_snapshots_start_whichever_session_they_were_taken_in() {
    flash_image_updates(
        "web_core::a_duplicates_snapshots_start_whichever_session_they_were_taken_in",
        &["copied"],
    );
}

/// A phone made from a person's own firmware file (`opfs-update.ts`, `own`): a snapshot of its first session, which
/// names the die as a session laid it, starts and exports after a later session too.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_first_sessions_snapshot_of_a_firmware_file_starts_after_later_sessions() {
    flash_image_updates(
        "web_core::a_first_sessions_snapshot_of_a_firmware_file_starts_after_later_sessions",
        &["own"],
    );
}

/// A snapshot another version of ngfxe took (`opfs-update.ts`, `older`): the start says so and changes nothing of the
/// phone, and the phone made from it has the memory in the snapshot and starts. Loaded into the running phone, it is
/// refused in plain words with the same offer, and the phone runs on.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn another_versions_snapshot_gives_a_new_phone_its_memory() {
    flash_image_updates(
        "web_core::another_versions_snapshot_gives_a_new_phone_its_memory",
        &["older"],
    );
}

/// A snapshot of another phone, or of an earlier run of the one that runs (`opfs-update.ts`, `whose`): refused in words
/// that name the phones, and the phone runs on.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_snapshot_of_another_phone_or_run_says_whose_it_is() {
    flash_image_updates(
        "web_core::a_snapshot_of_another_phone_or_run_says_whose_it_is",
        &["whose"],
    );
}

/// A phone that fails again and again (`opfs-update.ts`, `captures`) keeps the newest two captures from before its
/// failures: the oldest goes once the new one is stored, with the image kept for it alone, but not one that a snapshot
/// the person saved needs.
#[test]
#[ignore = "gate: the web build (cargo xtask validate --tier default)"]
fn a_phone_that_fails_again_keeps_its_newest_two_captures() {
    flash_image_updates_of(
        "web_core::a_phone_that_fails_again_keeps_its_newest_two_captures",
        &["captures"],
        premade::failing_die,
    );
}

/// `opfs-update.ts`'s `cases` for `test`, each over two registries with an image each of one build.
fn flash_image_updates(test: &str, cases: &[&'static str]) {
    flash_image_updates_of(test, cases, premade::running_die);
}

/// [`flash_image_updates`], over the images `die` makes.
fn flash_image_updates_of(test: &str, cases: &[&'static str], die: fn(u8) -> Vec<u8>) {
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let scratch = TempDir::new("web-update").expect("a scratch directory");
    let registry = |name: &str, n: u8| {
        let dir = scratch.path().join(name);
        let release = premade::PublishedAs {
            firmware: "04.08",
            ..premade::PublishedAs::default()
        };
        let id = premade::publish_as(&dir, "zz-update", &release, &die(n));
        (format!("{}/images/", premade::serve(None, &dir)), id)
    };
    let (first, second) = (registry("first", 1), registry("second", 2));
    // one process a case, all at once
    let results: Vec<(&str, String)> = std::thread::scope(|s| {
        let runs: Vec<_> = cases
            .iter()
            .map(|&case| {
                let mut run = Command::new(&node);
                run.arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-update.ts"))
                    .arg("--wasm")
                    .arg(&dist)
                    .args(["--first", &first.0, "--old", &first.1])
                    .args(["--second", &second.0, "--new", &second.1])
                    .args(["--case", case]);
                (case, s.spawn(move || run.output().expect("node runs")))
            })
            .collect();
        runs.into_iter()
            .map(|(case, run)| {
                let out = run.join().expect("the run ended");
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
                    panic!(
                        "{test} ({case}): no answer from opfs-update.ts: {text} {}",
                        String::from_utf8_lossy(&out.stderr)
                    )
                });
                (case, line.to_owned())
            })
            .collect()
    });
    // every case said before one is judged
    for (_, line) in &results {
        say(&format!("{test}: {line}"));
    }
    for (case, line) in results {
        let v: serde_json::Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
        assert_eq!(v["ok"], true, "{test} ({case}): {v}");
    }
}

/// A snapshot the person saves (`opfs-snapshot.ts`) is said saved only once its file is in storage, and the snapshots
/// list that follows names it, however long the storage takes (`slow`: the move of its file answered after 6 s, longer
/// than a list waits for a keeper that writes nothing) and however many appends given after it were merged into jobs
/// given before it (`merged`: the phone at full speed, its log slow to open). One the storage refuses (`refused`) is
/// said to be in the downloads alone, never saved, and the list that follows has no such snapshot. Its file goes to the
/// page at once either way. One asked for while the phone still opens (`early`) is saved once it is open, under its name.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_saved_snapshot_is_said_and_listed_once_it_is_kept() {
    let test = "web_core::a_saved_snapshot_is_said_and_listed_once_it_is_kept";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    for case in ["slow", "merged", "refused", "early"] {
        let out = Command::new(&node)
            .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-snapshot.ts"))
            .arg("--wasm")
            .arg(&dist)
            .arg("--image")
            .arg(&die)
            .args(["--case", case])
            .output()
            .expect("node runs");
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
            panic!(
                "{test} ({case}): no answer from opfs-snapshot.ts: {text} {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        let r: serde_json::Value =
            serde_json::from_str(line).unwrap_or_else(|e| panic!("{test} ({case}): {e}: {line}"));
        say(&format!("{test} ({case}): {r}"));
        let names: &[&str] = match case {
            "slow" | "merged" => &[
                "download_at_once",
                "said_once_kept",
                "listed",
                "last_list_has_it",
                "nothing_refused",
            ],
            "early" => &[
                "asked_while_opening",
                "saved_once_open",
                "listed",
                "last_list_has_it",
                "one_file",
                "nothing_refused",
            ],
            _ => &[
                "download_at_once",
                "refused",
                "said_downloads_only",
                "never_said_saved",
                "listed_without_it",
                "no_file_left",
            ],
        };
        for name in names {
            assert_eq!(r["checks"][name], true, "{test} ({case}): {name}: {r}");
        }
        assert_eq!(r["ok"], true, "{test} ({case}): {r}");
    }
}

/// Options kept with a phone as it stops (`opfs-stop-options.ts`) are in the first listing after the stop, the one a page
/// starts the phone again from, and in the phone's folder.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn options_kept_as_a_phone_stops_are_in_the_listing_after_it() {
    let test = "web_core::options_kept_as_a_phone_stops_are_in_the_listing_after_it";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-stop-options.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-stop-options.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    for name in ["changed", "listed_at_once", "listed_later", "written"] {
        assert_eq!(r["checks"][name], true, "{test}: {name}: {r}");
    }
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// The browser deletes the site's files while a phone runs from them (`opfs-cleared.ts`): it goes on, its page is told,
/// it is exported from its own memory, so that a page loaded anew takes it in and starts it, and it stops; or another tab
/// takes it over, the files deleted in the middle of a write to its log. No file the browser has deleted is closed, since
/// Chrome never comes back from that. The core asks for a file before it closes it: where the browser refuses that for
/// another reason, or takes its time, every save is kept as ever and the files are closed, so another tab starts the
/// phone.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn no_file_the_browser_has_deleted_is_closed() {
    let test = "web_core::no_file_the_browser_has_deleted_is_closed";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    for then in ["stop", "taken", "refused", "late"] {
        let out = Command::new(&node)
            .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-cleared.ts"))
            .arg("--wasm")
            .arg(&dist)
            .arg("--image")
            .arg(&die)
            .args(["--then", then])
            .output()
            .expect("node runs");
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
            panic!(
                "{test} ({then}): no answer from opfs-cleared.ts: {text} {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
        say(&format!("{test} ({then}): {r}"));
        assert_eq!(r["ok"], true, "{test} ({then}): {r}");
    }
}

/// Pages opened at the same moment all have the phones, as a browser restores its tabs (`opfs-together.ts`): each core
/// tries the storage on a scratch file of its own, however slow the browser is to answer one of them, and each writes
/// its files whole, moved into place. A scratch file that a closed page left goes at a later start.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn pages_opened_at_once_all_have_the_phones() {
    let test = "web_core::pages_opened_at_once_all_have_the_phones";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-together.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--image")
        .arg(&die)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from opfs-together.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(r["ok"], true, "{test}: {r}");
}

/// A phone's start while another tab has a file of it open (`opfs-held.ts`): it waits for one let go after a moment,
/// and gives up on one never let go, after its wait and in plain words. Once with a storage that answers as Chrome's
/// does, once as Safari's.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_s_start_waits_for_a_file_another_tab_has_open() {
    let test = "web_core::a_phone_s_start_waits_for_a_file_another_tab_has_open";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    for engine in [&[][..], &["--as", "webkit"]] {
        let out = Command::new(&node)
            .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-held.ts"))
            .arg("--wasm")
            .arg(&dist)
            .arg("--image")
            .arg(&die)
            .args(engine)
            .output()
            .expect("node runs");
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
            panic!(
                "{test} ({engine:?}): no answer from opfs-held.ts: {text} {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
        say(&format!("{test} ({engine:?}): {r}"));
        assert_eq!(r["ok"], true, "{test} ({engine:?}): {r}");
    }
}

/// What a tab still writes into a phone's folder as another tab takes the phone over (`opfs-take-over.ts`): each write
/// a page makes by itself, a start's and a stop's, on its way to a slow storage at that moment. It ends before the
/// other tab's start reads the folder, which says that it waits; so that tab runs the memory its folder holds, never
/// one written over since. A stopped phone that still finishes what it writes ends there, and writes nothing more. Once
/// with a storage that answers as Chrome's does, once as Safari's: they name a file another tab has open differently.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn nothing_is_written_into_a_phone_another_tab_took_over() {
    let test = "web_core::nothing_is_written_into_a_phone_another_tab_took_over";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    let mut red = Vec::new();
    let writes = ["memory", "log", "list", "options", "start", "stopping", "stopped"];
    // as Chrome's storage answers, and as Safari's does
    let runs = [&[][..], &["--as", "webkit"]]
        .into_iter()
        .flat_map(|e| writes.map(|at| (at, e)));
    for (at, engine) in runs {
        let out = Command::new(&node)
            .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-take-over.ts"))
            .arg("--wasm")
            .arg(&dist)
            .arg("--image")
            .arg(&die)
            .args(["--at", at])
            .args(engine)
            .output()
            .expect("node runs");
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
            panic!(
                "{test} ({at} {engine:?}): no answer from opfs-take-over.ts: {text} {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
        say(&format!("{test} ({at} {engine:?}): {r}"));
        let checks = [
            "b_holds_the_folder",
            "b_asks_nothing_before",
            "a_wrote_it",
            "nothing_of_a_after",
            "b_runs_what_is_kept",
            "a_told",
            "b_told",
        ];
        for name in checks {
            if r["checks"][name] != true {
                red.push(format!("{at} {engine:?}: {name}"));
            }
        }
        if r["ok"] != true && red.is_empty() {
            red.push(format!("{at} {engine:?}: {r}"));
        }
    }
    assert!(red.is_empty(), "{test}: {red:?}");
}

/// Options the storage refuses while a phone starts (`opfs-start-options.ts`): the move over the file refused, they are
/// written in place and nothing is said; the temporary's write refused, the phone says once that its state could not be
/// kept (no `options_not_kept`). The file stays whole, and the phone runs all the same.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_s_start_whose_options_the_storage_refuses_is_said() {
    let test = "web_core::a_phone_s_start_whose_options_the_storage_refuses_is_said";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(test, &["app/index.html", "ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    // refused at the whole-file write's move over the file, and at the write into its temporary (Chrome's)
    for at in ["move", "write"] {
        let out = Command::new(&node)
            .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/opfs-start-options.ts"))
            .arg("--wasm")
            .arg(&dist)
            .arg("--image")
            .arg(&die)
            .args(["--at", at])
            .output()
            .expect("node runs");
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
            panic!(
                "{test} ({at}): no answer from opfs-start-options.ts: {text} {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test} ({at}): {e}: {line}"));
        say(&format!("{test} ({at}): {r}"));
        let checks = &r["checks"];
        assert_eq!(
            checks["refused"], true,
            "{test} ({at}): the storage did not refuse the options' file: {r}"
        );
        assert_eq!(
            checks["said"], true,
            "{test} ({at}): written in place yet said, or the temporary refused and not said once: {r}"
        );
        assert_eq!(
            checks["plain"], true,
            "{test} ({at}): a start named a Save's options not kept: {r}"
        );
        assert_eq!(
            checks["whole"], true,
            "{test} ({at}): the options' file is not whole: {r}"
        );
        assert_eq!(checks["ran"], true, "{test} ({at}): the phone did not run: {r}");
        assert_eq!(r["ok"], true, "{test} ({at}): {r}");
    }
}

/// `@ngfxe/core`'s demo page at `/core/` (`demo-test.mjs`): the worker and module start under the page's CSP; a die
/// from the picker runs at full speed to the idle screen with snapshots and exports in rounds (no file refused); the
/// LCD reads back from the canvas; `NumpadMultiply` presses `*` through `attachKeyboard`; the pause, the sound
/// worklet, a screenshot, a key map and the skins' pictures (`skinImageUrl`) work.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_core_client_runs_a_phone_in_the_browser() {
    let test = "web_core::the_core_client_runs_a_phone_in_the_browser";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(
        test,
        &["core/index.html", "ngfxe_web_core_bg.wasm"],
        "web build with @ngfxe/core's demo",
    ) else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    let url = serve(&dist);
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/demo-test.mjs"))
        .args(["--url", &url, "--die"])
        .arg(&die)
        .env("NGFXE_TEST_TMP", std::env::temp_dir())
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no result from demo-test.mjs; stderr {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(r["ok"], true, "{test}: {r}");
    assert_eq!(
        r["keydown"]["prevented"], true,
        "{test}: the browser's default kept: {r}"
    );
    assert_eq!(r["ready"]["protocol"], PROTOCOL, "{test}: {r}");
}

/// The browser's factory module (`ngfxe_web_factory`) builds a die under Node (`node-factory.mjs`) from a person's
/// installer alone, its first stage running an FBUS script on the module's session as the native factory does.
#[test]
#[ignore = "gate: the firmware tier's data roots and the web build (cargo xtask validate --tier default)"]
fn the_factory_module_builds_a_die_under_node_from_an_installer() {
    use ngfxe_testkit::{Corpus, Root};
    let test = "web_core::the_factory_module_builds_a_die_under_node_from_an_installer";
    let Some(f) = Corpus::open(Root::Firmwares).ok().flatten() else {
        return skip(test, "NGFXE_FIRMWARES (a person's package: its installer)");
    };
    let Some(dist) = dist_or_skip(
        test,
        &["ngfxe_web_factory.js", "ngfxe_web_factory_bg.wasm"],
        "factory module",
    ) else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    // the first build the factory module makes (the stand-in's: the factory's LLE module makes the other)
    let Some(r) = library::recipes_for_the_web().into_iter().next() else {
        return skip(test, "no build the factory module makes");
    };
    if !f.has(&r.installer) {
        return skip(test, &format!("{}: the roots lack {}", r.build, r.installer));
    }
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/node-factory.mjs"))
        .arg(&dist)
        .arg(&r.build)
        .arg(f.path(&r.installer))
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    say(&format!("{test}: {}", text.trim()));
    assert!(
        out.status.success() && text.contains(" built: "),
        "{test}: {text} {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
