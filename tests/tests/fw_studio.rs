// SPDX-License-Identifier: MPL-2.0

//! The firmware studio's facts against the CLI's on real inputs
//! (`docs/architecture/apps.md#the-firmware-tools-and-their-studio`): `ngfxe_fw_facade::identify::record`, which the
//! studio's Details view shows, equals what `ngfxe-fw identify --json` prints for the same input (as JSON values). The
//! CLI reads the facade's record, so this checks what differs: each surface's opener (a host path, a VFS path into it)
//! and the record's output, nothing added, dropped or reworded. The CLI's text output has its own golden
//! (`src/firmware-tools/apps/ngfxe-fw-cli/tests/golden/identify.txt`).
//!
//! Each trial skips loudly without its input: the cache's dies (`NGFXE_CACHE`), or an installer's MCU container and an
//! RH-12 TIKU-encrypted one inside the corpus's zip (`NGFXE_FIRMWARES`).

use std::path::{Path, PathBuf};

use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_testkit::corpus::Root;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::tiku::ZIP;
use serde_json::Value;

/// The CLI's record for `input` (`ngfxe-fw identify --json INPUT`).
fn cli(input: &str) -> Result<Value, Failed> {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = ngfxe_fw_cli::main_with(
        vec!["ngfxe-fw".into(), "identify".into(), "--json".into(), input.into()],
        &mut out,
        &mut err,
    );
    if code != 0 {
        return Err(Failed::from(format!(
            "ngfxe-fw identify {input}: exit {code}: {}",
            String::from_utf8_lossy(&err)
        )));
    }
    let doc: Value = serde_json::from_slice(&out).map_err(|e| Failed::from(e.to_string()))?;
    Ok(doc["records"][0].clone())
}

/// The facade's record for `input` (a host path, or a VFS path into one), as the studio's dispatcher builds it.
fn facade(input: &str) -> Result<Value, Failed> {
    let s = Session::new(Config::default(), HostServices::default()).map_err(|e| Failed::from(e.to_string()))?;
    let d = DefaultCtx::default();
    let c = d.ctx();
    let (host, inner) = match input.find("!/") {
        Some(i) => (&input[..i], Some(&input[i..])),
        None => (input, None),
    };
    let root = ngfxe_fw_host::open_path(&s, Path::new(host), &c).map_err(|e| Failed::from(e.to_string()))?;
    let node = match inner {
        Some(rest) => {
            let name = s.path_of(root).unwrap().as_str().to_owned();
            s.resolve(&format!("{name}{rest}"), &c)
                .map_err(|e| Failed::from(e.to_string()))?
        }
        None => root,
    };
    let r = ngfxe_fw_facade::identify::record(&s, node, input, &c).map_err(|e| Failed::from(e.to_string()))?;
    serde_json::to_value(r).map_err(|e| Failed::from(e.to_string()))
}

fn same(c: &mut Checks, input: &str) -> Result<(), Failed> {
    let a = cli(input)?;
    let b = facade(input)?;
    c.eq(&format!("identify {input}"), b, a)
}

fn real_dies() -> Trial {
    // each build's newest die in the cache (the cache root and rule of ngfxe_testkit::corpus)
    let dies: Vec<PathBuf> = ngfxe_testkit::corpus::cache_root()
        .ok()
        .map(|c| c.join("dies"))
        .and_then(|dies| {
            let builds = std::fs::read_dir(&dies).ok()?;
            Some(
                builds
                    .flatten()
                    .filter_map(|b| ngfxe_testkit::corpus::newest_die(&dies, &b.file_name().to_string_lossy()))
                    .collect(),
            )
        })
        .unwrap_or_default();
    if dies.is_empty() {
        return trial::absent(
            "identify: the facade's record is the CLI's (the cache's dies)",
            "no die in the cache",
        );
    }
    Trial::test(
        "identify: the facade's record is the CLI's (the cache's dies)",
        move || {
            let mut c = Checks::new("dies");
            for d in &dies {
                same(&mut c, &d.display().to_string())?;
            }
            c.finish()
        },
    )
    // a firmware trial (the fast tier leaves it out, the default tier runs it)
    .with_kind(Root::Cache.canonical())
}

fn real_installer() -> Trial {
    const REL: &str = "6220 RH-20/rh20_408.exe";
    trial::root_trial(
        "identify: the facade's record is the CLI's (an installer's MCU container)",
        Root::Firmwares,
        &[REL],
        |corpus, c| {
            let inst = corpus.path(REL).display().to_string();
            same(c, &format!("{inst}!/@overlay!/Disk1/@is/rh2040pra04.080"))?;
            same(c, &inst)
        },
    )
}

/// An RH-12 installer's MCU container (Phoenix `McuTiku`, the TIKU cipher) inside the corpus's zip: the Details view's
/// record for an encrypted image is the CLI's.
fn real_tiku() -> Trial {
    trial::root_trial(
        "identify: the facade's record is the CLI's (a TIKU MCU container)",
        Root::Firmwares,
        &[ZIP],
        |corpus, c| {
            let zip = corpus.path(ZIP).display().to_string();
            same(
                c,
                &format!("{zip}!/rh12_428.exe!/@overlay!/Disk1/@is/rh-12/rh12_28_11004.280"),
            )
        },
    )
}

fn main() {
    trial::run_within_jobs(vec![real_dies(), real_installer(), real_tiku()]);
}
