// SPDX-License-Identifier: MPL-2.0

//! Pre-built images through the web core: a synthetic die published into a folder (as `ngfxe factory publish` writes
//! it), served on the loopback and fetched by the web core's module under Node through `@ngfxe/core`'s API
//! (`src/emulator/libs/app/ngfxe-core/test/node-images.ts`).
//!
//! Skips loudly without the web build (`cargo xtask web`: `NGFXE_WEB_DIST`, else `target/web`) or Node.

use std::path::PathBuf;
use std::process::Command;

use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::FACTORY_REV;
use ngfxe_images::manifest::file_name;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::skip::skip;

use ngfxe_testkit::corpus::repo_root;
use ngfxe_tests::premade;
use ngfxe_tests::web::node_or_skip;

/// The web build: `NGFXE_WEB_DIST`, else `target/web` (the core's module at its root).
fn dist(test: &str) -> Option<PathBuf> {
    let d = std::env::var_os("NGFXE_WEB_DIST").map_or_else(|| repo_root().join("target/web"), PathBuf::from);
    if d.join("ngfxe_web_core_bg.wasm").is_file() && d.join("ngfxe_web_core.js").is_file() {
        Some(d)
    } else {
        skip(
            test,
            &format!("no web build in {} (`cargo xtask web` makes one)", d.display()),
        );
        None
    }
}

/// The registry index is read; the die is fetched and imported where a die cache keeps it
/// (`dies/<build>/r<N>/final.nor`, its SHA-256 the die's), listed, and its row then offers `power_on`; a second fetch
/// is done at once; a server with a changed member is refused, the stored die untouched.
#[test]
fn the_web_core_fetches_a_premade_die_into_storage() {
    let test = "the_web_core_fetches_a_premade_die_into_storage";
    let (Some(dist), Some(node)) = (dist(test), node_or_skip(test)) else {
        return;
    };
    let scratch = TempDir::new("web-images").expect("a scratch directory");
    let tmp = scratch.path();
    let build = "zz-webimage";
    let die = premade::synthetic_die(0x8000, 0);
    let id = premade::publish(&tmp.join("pub"), build, &die);
    // a second server whose member was changed after publishing
    let bad = tmp.join("bad");
    premade::publish(&bad, build, &die);
    premade::tamper(&bad, &id);
    let url = format!("{}/images/", premade::serve(None, &tmp.join("pub")));
    let bad_url = format!("{}/images/", premade::serve(None, &bad));
    let out = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/node-images.ts"))
        .args(["--wasm"])
        .arg(&dist)
        .args(["--server", &url, "--id", &id, "--bad-server", &bad_url])
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from node-images.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let v: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    let key = format!("dies/{build}/r{FACTORY_REV}/final.nor");
    assert_eq!(v["catalogue"]["error"], serde_json::Value::Null, "{v}");
    assert_eq!(v["catalogue"]["rows"][0]["id"], id.as_str(), "{v}");
    assert_eq!(v["catalogue"]["rows"][0]["action"], "download", "{v}");
    assert_eq!(v["fetched"]["key"], key.as_str(), "{v}");
    assert_eq!(
        v["fetched"]["hash"]["sha256"],
        sha256_hex(&die).to_string().as_str(),
        "the die in storage is the die: {v}"
    );
    assert_eq!(v["fetched"]["hash"]["size"], die.len(), "{v}");
    assert_eq!(
        v["fetched"]["kinds"].as_array().and_then(|k| k.last()),
        Some(&"done".into()),
        "{v}"
    );
    assert_eq!(v["listed"]["key"], key.as_str(), "the library lists it: {v}");
    assert_eq!(v["listed"]["ok"], true, "{v}");
    assert_eq!(v["after"]["action"], "power_on", "{v}");
    assert_eq!(v["after"]["key"], key.as_str(), "{v}");
    assert_eq!(v["again"], key.as_str(), "{v}");
    let refused = v["bad"]["refused"]["error"].as_str().unwrap_or_default();
    assert!(
        refused.contains("SHA-256") && refused.contains("nothing was installed"),
        "a changed member is refused: {v}"
    );
    assert_eq!(
        v["bad"]["hash"]["sha256"],
        sha256_hex(&die).to_string().as_str(),
        "the stored die is untouched: {v}"
    );
    say(&format!(
        "{test}: fetched {} B of member in {} ms under Node; refused the changed one",
        std::fs::metadata(tmp.join("pub").join(file_name(&id))).map_or(0, |m| m.len()),
        v["fetched"]["ms"]
    ));
}
