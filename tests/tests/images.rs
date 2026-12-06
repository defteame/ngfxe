// SPDX-License-Identifier: MPL-2.0

//! Pre-built images on the real dies: this ngfxe's dies in the die cache (`NGFXE_CACHE/dies`, default
//! `%LOCALAPPDATA%\ngfxe\dies`; read only) are published (`ngfxe factory publish --no-build`) into a temporary folder,
//! served on the loopback (`ngfxe_testkit::http`) and fetched (`ngfxe images fetch`) into an empty die cache. Each die
//! and stamp comes back byte for byte, each entry's facts are `ngfxe identify --json`'s, the manifest holds no die
//! bytes, and `ngfxe factory verify` finds every die the one its goldens were recorded on. Skips loudly without a die
//! of this ngfxe; the synthetic end-to-end test is `src/emulator/apps/ngfxe-cli/tests/images.rs`.

#![allow(clippy::print_stdout)]

use std::path::Path;
use std::time::Instant;

use ngfxe_emu_factory::{FACTORY_REV, MACHINE_BEHAVIOUR, Stamp};
use ngfxe_images::manifest::{Manifest, image_id};
use ngfxe_testkit::corpus::Root;
use ngfxe_testkit::corpus::dies_root;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::fail;
use ngfxe_tests::session::in_process;

/// The builds whose die in `dies` is this ngfxe's: its stamp's factory revision and machine behaviour.
fn builds_of_this_ngfxe(dies: &Path) -> Vec<String> {
    ngfxe_emu_factory::recipes(&ngfxe_emu_factory::NoLibrary)
        .into_iter()
        .filter(|r| {
            let stamp = dies.join(ngfxe_emu_factory::stamp_path(&r.build));
            let die = dies.join(ngfxe_emu_factory::die_path(&r.build));
            die.is_file()
                && std::fs::read(stamp)
                    .ok()
                    .and_then(|b| Stamp::from_json(&b))
                    .is_some_and(|s| s.key.factory == FACTORY_REV && s.key.machine == MACHINE_BEHAVIOUR)
        })
        .map(|r| r.build)
        .collect()
}

fn args(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

fn the_dies_published_served_and_fetched(dies: &Path, builds: &[String]) -> Result<(), Failed> {
    let mut c = Checks::new("the dies published, served and fetched");
    let tmp = TempDir::new("images").map_err(fail)?;
    let out = tmp.path().join("pub");
    let fetched = tmp.path().join("dies");
    let t0 = Instant::now();
    let mut a = args(&["factory", "publish", "--no-build", "--dies"]);
    a.push(dies.display().to_string());
    a.push("--out".to_owned());
    a.push(out.display().to_string());
    a.extend(builds.iter().cloned());
    let (code, o, e) = in_process(&a);
    c.eq("publish's exit", code, ngfxe_cli::exit::OK)
        .map_err(|f| fail(format!("{f:?}\n{o}{e}")))?;
    let published_s = t0.elapsed().as_secs_f64();
    let text = std::fs::read(out.join("manifest.json")).map_err(fail)?;
    let m = Manifest::read(&text).map_err(fail)?;
    c.eq("the manifest's entries", m.images.len(), builds.len())?;

    let addr = ngfxe_testkit::http::serve_folder(&out, "/images/");
    let t1 = Instant::now();
    let mut a = args(&["images", "fetch", "--server"]);
    a.push(format!("http://{addr}/images/"));
    a.push("--dies".to_owned());
    a.push(fetched.display().to_string());
    let (code, o, e) = in_process(&a);
    c.eq("fetch's exit", code, ngfxe_cli::exit::OK)
        .map_err(|f| fail(format!("{f:?}\n{o}{e}")))?;
    let fetched_s = t1.elapsed().as_secs_f64();

    let mut gz = 0u64;
    for b in builds {
        let id = image_id(b, FACTORY_REV, MACHINE_BEHAVIOUR);
        let img = m
            .find(&id)
            .ok_or_else(|| fail(format!("{id} is not in the manifest")))?;
        gz += img.file.size;
        let die_rel = ngfxe_emu_factory::die_path(b);
        let stamp_rel = ngfxe_emu_factory::stamp_path(b);
        let die = std::fs::read(dies.join(&die_rel)).map_err(fail)?;
        c.ok(&format!("{b}: the fetched die is the cache's, byte for byte"), {
            std::fs::read(fetched.join(&die_rel)).map_err(fail)? == die
        })?;
        c.eq(
            &format!("{b}: the fetched stamp is the cache's"),
            std::fs::read(fetched.join(&stamp_rel)).map_err(fail)?,
            std::fs::read(dies.join(&stamp_rel)).map_err(fail)?,
        )?;
        c.eq(
            &format!("{b}: the entry's SHA-256"),
            img.image.sha256.clone(),
            ngfxe_digest::sha256_hex(&die).to_string(),
        )?;
        // the entry's facts are `ngfxe identify --json`'s
        let (_, j, _) = in_process(&[
            "identify".to_owned(),
            "--json".to_owned(),
            fetched.join(&die_rel).display().to_string(),
        ]);
        let v: serde_json::Value = serde_json::from_str(j.trim()).map_err(fail)?;
        c.eq(
            &format!("{b}: product, version and board as identify says"),
            (img.product.clone(), img.firmware.clone(), img.board.clone()),
            (
                v["identity"]["product"].as_str().unwrap_or_default().to_owned(),
                v["identity"]["version"].as_str().unwrap_or_default().to_owned(),
                v["machine"]["board"].as_str().unwrap_or_default().to_owned(),
            ),
        )?;
    }
    // facts, not bytes: a few hundred bytes of JSON per image (its fields are typed and checked by `Manifest::read`)
    c.ok(
        "the manifest is facts: under 2 KiB an image",
        text.len() < 2048 * builds.len(),
    )?;
    let mut a = args(&["factory", "verify", "--dies"]);
    a.push(fetched.display().to_string());
    a.extend(builds.iter().cloned());
    let (code, o, _) = in_process(&a);
    c.eq(
        "verify on the fetched cache: every die the goldens'",
        code,
        ngfxe_cli::exit::OK,
    )
    .map_err(|f| fail(format!("{f:?}\n{o}")))?;
    println!(
        "images: {} dies published in {published_s:.1} s ({:.1} MiB of gzip members), fetched and checked in \
         {fetched_s:.1} s",
        builds.len(),
        gz as f64 / f64::from(1u32 << 20)
    );
    c.finish()
}

fn main() {
    let name = "the dies of this ngfxe published, served, fetched and verified";
    let trial = match dies_root() {
        Err(e) => trial::no_die(name, &e),
        Ok(dies) => {
            let builds = builds_of_this_ngfxe(&dies);
            if builds.is_empty() {
                trial::absent(
                    name,
                    &format!(
                        "no die of this ngfxe (factory revision {FACTORY_REV}, machine behaviour {MACHINE_BEHAVIOUR}) \
                         in {}: `ngfxe factory build`",
                        dies.display()
                    ),
                )
            } else {
                Trial::test(name, move || the_dies_published_served_and_fetched(&dies, &builds))
            }
        }
    };
    trial::run(vec![trial.with_kind(Root::Cache.canonical())]);
}
