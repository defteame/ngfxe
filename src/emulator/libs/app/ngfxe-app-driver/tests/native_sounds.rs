// SPDX-License-Identifier: MPL-2.0

//! A native core's host: the built-in sounds' folder (`Options::sounds`), where the one named is the one used and a core
//! whose folder holds no sounds does not start, saying which folder it looked in; and what the host offers its page
//! (`Options::host`), said in `ready` in that host's own words. No phone runs.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(clippy::disallowed_methods, reason = "a trial: its files")]

use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ngfxe_app_driver::native::{HostKind, NativeCore, Options, Outlet, Roots};
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_testkit::scratch::TempDir;

/// A page that hears nothing.
struct Deaf;

impl Outlet for Deaf {
    fn event(&self, _envelope: String) {}
    fn frame(&self, _message: Vec<u8>) {}
}

/// A core over scratch folders, its sounds in `sounds`: whether it started, or why not.
fn started(scratch: &TempDir, sounds: Option<PathBuf>) -> Result<(), String> {
    let options = Options {
        sounds,
        ..Options::new(Roots::under(&scratch.path().join("data")), false)
    };
    NativeCore::start(options, Arc::new(Deaf)).map(NativeCore::stop)
}

#[test]
fn a_core_without_its_sounds_folder_does_not_start_and_says_so() {
    let scratch = TempDir::new("native-sounds").expect("a scratch directory");
    let folder = scratch.path().join("the sounds");
    // the repository's own folder is there, and is no stand-in for the one named
    for made in [false, true] {
        if made {
            std::fs::create_dir_all(&folder).unwrap();
        }
        let why = started(&scratch, Some(folder.clone())).expect_err("no sounds: no core");
        assert!(why.starts_with("The built-in sounds are missing: "), "{why}");
        assert!(
            why.contains(&folder.display().to_string()) && why.contains("sounds.yaml"),
            "{why}"
        );
    }
    std::fs::write(folder.join("sounds.yaml"), "schema: a trial's\n").unwrap();
    started(&scratch, Some(folder)).expect("the folder named is taken");
    started(&scratch, None).expect("the folder found, where none is named");
}

/// A page that passes on what it hears.
struct Hears(Mutex<Sender<serde_json::Value>>);

impl Outlet for Hears {
    fn event(&self, envelope: String) {
        let v: serde_json::Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send(v["event"].clone());
    }
    fn frame(&self, _message: Vec<u8>) {}
}

#[test]
fn a_core_says_what_its_own_host_offers() {
    let scratch = TempDir::new("native-host").expect("a scratch directory");
    for host in [HostKind::DESKTOP, HostKind::ANDROID] {
        let options = Options {
            host,
            ..Options::new(Roots::under(&scratch.path().join(host.app)), false)
        };
        let (tx, rx) = channel();
        let core = NativeCore::start(options, Arc::new(Hears(Mutex::new(tx)))).expect("a core");
        core.post(format!(
            r#"{{"protocol":{PROTOCOL},"command":{{"type":"hello","protocol":{PROTOCOL},"macos":false,"store":"auto","links":""}}}}"#
        ));
        let ready = loop {
            let e = rx.recv_timeout(Duration::from_secs(60)).expect("ready");
            if e["type"] == "ready" {
                break e;
            }
        };
        core.stop();
        assert!(
            ready["host"]
                .as_str()
                .unwrap()
                .starts_with(&format!("the {}: ", host.app)),
            "{ready}"
        );
        // no helper is named here, so no host reads a phone's files
        let offered: Vec<serde_json::Value> = host
            .capabilities
            .iter()
            .map(|c| serde_json::to_value(c).unwrap())
            .filter(|c| c != "phone_files")
            .collect();
        assert_eq!(ready["capabilities"], serde_json::Value::Array(offered));
    }
}
