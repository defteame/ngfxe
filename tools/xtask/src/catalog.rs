// SPDX-License-Identifier: MPL-2.0

//! `catalog gen|check|withdraw|originals`: the product catalog's commands, run by its library (`ngfxe-catalog-facts`)
//! over `src/product-catalog/data/` and the pictures in the assets.

use std::path::Path;

use anyhow::Result;

use crate::util::report::{Print as _, Report};

/// The pictures' folder, in the assets: each display copy at its record's `file` (`<generation>/<folder>/<name>`).
const IMAGES: &str = crate::util::repos::CATALOG_PICTURES;

const USAGE: &str = "usage: cargo xtask catalog gen|check|withdraw <picture>... [--with-variants]|originals --at <dir>";

/// The library's report as xtask prints it.
fn report(r: ngfxe_catalog_facts::report::Report) -> Report {
    let mut out = Report::new(&r.name);
    out.failures = r.failures;
    out.notes = r.notes;
    out
}

/// `catalog check`: the facts held to schema 7, the generated files to what they would be; nothing written.
///
/// # Errors
/// A file cannot be read.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = report(ngfxe_catalog_facts::run(root, &root.join(IMAGES), true)?);
    if r.ok() {
        r.absorb(crate::r#gen::emulation::tables(root, true)?);
    }
    Ok(r)
}

/// `catalog gen`: the facts written in their canonical form, their pages' blocks, then the tables written from them.
fn generate(root: &Path) -> Result<bool> {
    let r = report(ngfxe_catalog_facts::run(root, &root.join(IMAGES), false)?);
    if !r.print() {
        return Ok(false);
    }
    Ok(crate::r#gen::emulation::tables(root, false)?.print())
}

/// `catalog withdraw`: the pictures taken down from the assets, their records from the facts, the assets' attribution
/// written again. A picture is named by its path in the pictures' folder, or from the repository's root.
fn withdraw(root: &Path, args: &[&str]) -> Result<bool> {
    let with_variants = args.contains(&"--with-variants");
    let prefix = format!("{IMAGES}/");
    let pictures: Vec<String> = args
        .iter()
        .filter(|a| **a != "--with-variants")
        .map(|p| p.strip_prefix(&prefix).unwrap_or(p).to_owned())
        .collect();
    anyhow::ensure!(!pictures.is_empty(), "{USAGE}");
    let mut ok = true;
    for r in ngfxe_catalog_facts::withdraw::withdraw(root, &root.join(IMAGES), &pictures, with_variants)? {
        ok &= report(r).print();
    }
    ok &= crate::assets::attribution::write(root)?.print();
    if ok {
        println!(
            "catalog withdraw: commit the assets first (the pictures and ATTRIBUTION.yaml), then ngfxe (the facts and \
             the assets' gitlink)"
        );
    }
    Ok(ok)
}

/// `cargo xtask catalog …`.
///
/// # Errors
/// A usage error, or a file that cannot be read or written.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let args: Vec<&str> = rest.iter().map(String::as_str).collect();
    let r = match args.as_slice() {
        ["gen"] => return generate(root),
        ["check"] => check(root)?,
        ["withdraw", pictures @ ..] => return withdraw(root, pictures),
        ["originals", "--at", dir] if !dir.starts_with("--") => {
            report(ngfxe_catalog_facts::originals::check(root, Path::new(dir))?)
        }
        _ => anyhow::bail!("{USAGE}"),
    };
    Ok(r.print())
}
