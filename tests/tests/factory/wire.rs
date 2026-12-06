// SPDX-License-Identifier: MPL-2.0

//! The factory's answers in the protocol's types (`ngfxe_app_factory`, shared by the desktop core and the browser's
//! factory module), firmware tier: every registered package's installer, loose files and folder identified, and their
//! variants, each mapped and read back from JSON as the same value.

use super::*;

use std::collections::BTreeSet;

use ngfxe_app_proto::support::{FirmwareFile, VariantOffer};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Checks that `v`'s JSON reads back into the protocol's type as the same value; returns the JSON.
fn read_back<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(
    what: &str,
    v: &T,
    c: &mut Checks,
) -> Result<serde_json::Value, Failed> {
    let json = serde_json::to_value(v).map_err(fail)?;
    let back: T = serde_json::from_value(json.clone()).map_err(|e| fail(format!("{what}: {e}: {json}")))?;
    c.eq(&format!("{what}: read back from its JSON, the same"), &back, v)?;
    Ok(json)
}

/// The JSON's string at `key`, where it is one (an enum's spelling).
fn word(v: &serde_json::Value, key: &str) -> Option<String> {
    v.get(key).and_then(serde_json::Value::as_str).map(str::to_owned)
}

/// The file, member and offer kinds met, by their JSON spellings.
#[derive(Default)]
struct Met {
    kinds: BTreeSet<String>,
    members: BTreeSet<String>,
    offers: BTreeSet<String>,
}

/// Every registered package through the mapping; prints the kinds met and requires the ones every package holds.
pub(super) fn wire_of_packages(c: &mut Checks) -> Result<(), Failed> {
    let mut met = Met::default();
    let dir = TempDir::new("factory-wire").map_err(fail)?;
    for r in all() {
        files_of(r, dir.path(), &mut met, c)?;
        offers_of(r, &mut met, c)?;
    }
    let Met { kinds, members, offers } = met;
    println!("factory: in the protocol's types: kinds {kinds:?}; members {members:?}; offers {offers:?}");
    for k in ["installer", "flash_file"] {
        c.ok(&format!("a file of kind {k} met"), kinds.contains(k))?;
    }
    for m in ["main_image", "language_pack", "content_pack"] {
        c.ok(&format!("a member {m} met"), members.contains(m))?;
    }
    c.ok("a standard variant offered", offers.contains("standard"))?;
    Ok(())
}

/// `r`'s installer, its three loose flash files and its unpacked folder (laid under `dir`), identified and mapped.
fn files_of(r: &BuildRecipe, dir: &Path, met: &mut Met, c: &mut Checks) -> Result<(), Failed> {
    let b = r.build.as_str();
    let (installer, _) = package(r)?;
    let name = r.installer.rsplit('/').next().unwrap_or(&r.installer).to_owned();
    let size = installer.len() as u64;
    let mut files: Vec<FirmwareFile> = vec![ngfxe_app_factory::firmware_file(
        name.clone(),
        name.clone(),
        size,
        personal::identify(&name, &installer),
    )];
    for (n, bytes) in ngfxe_tests::loose::three(r, &installer).map_err(fail)? {
        let x = personal::identify(&n, &bytes);
        files.push(ngfxe_app_factory::firmware_file(n.clone(), n, bytes.len() as u64, x));
    }
    let (_, pkg) = ngfxe_tests::loose::lay(r, &installer, &dir.join(b)).map_err(fail)?;
    let mut folder = Vec::new();
    for e in std::fs::read_dir(&pkg).map_err(fail)? {
        let p = e.map_err(fail)?.path();
        let n = format!(
            "{}/{}",
            r.product,
            p.file_name().map(|f| f.to_string_lossy()).unwrap_or_default()
        );
        folder.push((n, std::fs::read(&p).map_err(fail)?));
    }
    folder.sort();
    let folder_size = folder.iter().map(|(_, x)| x.len() as u64).sum();
    files.push(ngfxe_app_factory::firmware_file(
        r.product.clone(),
        r.product.clone(),
        folder_size,
        personal::identify_files(&r.product, folder),
    ));
    for f in &files {
        let json = read_back(&format!("{b}: {}", f.name), f, c)?;
        met.kinds.extend(word(&json, "kind"));
        for m in json
            .get("members")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            met.members.extend(word(m, "kind"));
        }
    }
    c.ok(
        &format!("{b}: its installer, the build's own"),
        files[0].builds.iter().any(|x| x == b),
    )
}

/// The variants `r`'s installer and its three loose flash files offer, mapped.
fn offers_of(r: &BuildRecipe, met: &mut Met, c: &mut Checks) -> Result<(), Failed> {
    let b = r.build.as_str();
    let (installer, _) = package(r)?;
    let name = r.installer.rsplit('/').next().unwrap_or(&r.installer).to_owned();
    let loose = ngfxe_tests::loose::three(r, &installer).map_err(fail)?;
    let mut offered: Vec<VariantOffer> = Vec::new();
    if let Ok(o) = personal::offers(b, &[(name, installer)]) {
        offered.extend(o.into_iter().map(ngfxe_app_factory::offer));
    }
    offered.extend(
        personal::offers(b, &loose)
            .map_err(fail)?
            .into_iter()
            .map(ngfxe_app_factory::offer),
    );
    for o in &offered {
        let json = read_back(&format!("{b}: variant {}", o.die), o, c)?;
        met.offers
            .insert(word(&json, "kind").unwrap_or_else(|| String::from("standard")));
    }
    Ok(())
}
