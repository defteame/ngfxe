// SPDX-License-Identifier: MPL-2.0

//! `--build`: a build's text in its product's file (`build_text`, its names spelled as the file
//! imports them, its static named by `build_static`), and the mode that adds the builds to a product
//! that is written and has its boards (`add_builds`).

use super::*;

use crate::util::report::Print as _;

/// How `name` is spelled in `src`: by itself where `src` imports it from `ngfxe_desc`, else by its path.
fn desc_name(src: &str, name: &str) -> String {
    let imported = src.split("use ngfxe_desc::").skip(1).any(|u| {
        let list = u.split(';').next().unwrap_or_default();
        list.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|w| w == name)
    });
    if imported {
        name.to_owned()
    } else {
        format!("ngfxe_desc::{name}")
    }
}

/// A build added to a product's file (`--build`): `Unverified` (registered, resolvable, laid by the factory, run by no
/// test), its identity and DSP program the catalog's row; its pins, content caps and `Verified` come with its
/// verification. `src` is the file it goes into, whose imports its names follow.
pub(crate) fn build_text(f: &Folder, b: &NewBuild, src: &str) -> String {
    let d = &f.designator;
    let model = f.names.first().map_or(String::new(), |m| format!("{m} "));
    let shared = if src.contains("use crate::shared;") {
        "shared"
    } else {
        "crate::shared"
    };
    // its MCU image's identity: the descriptors' constructor for the `MM.mm` form, the literal for the dotted form
    let image = desc_name(src, "ImageVersion");
    let identity = match b.version {
        ngfxe_desc::SwVersion::MajorMinor { major, minor } => format!("{image}::mcu({}, {major}, {minor})", lit(d)),
        ngfxe_desc::SwVersion::ShortDotted {
            major,
            minor,
            patch,
            padded,
        } => format!(
            "{image} {{ role: {}::Mcu, designator: {}, version: {}::ShortDotted {{ major: {major}, minor: {minor}, \
             patch: {patch}, padded: {padded} }} }}",
            desc_name(src, "ImageRole"),
            lit(d),
            desc_name(src, "SwVersion")
        ),
        ngfxe_desc::SwVersion::Dotted {
            major,
            build,
            patch,
            china,
        } => format!(
            "{image} {{ role: {}::Mcu, designator: {}, version: {}::Dotted {{ major: {major}, build: {build}, patch: \
             {patch}, china: {china} }} }}",
            desc_name(src, "ImageRole"),
            lit(d),
            desc_name(src, "SwVersion")
        ),
    };
    // the version as people read it (`05.41`; the dotted form whole), and as the catalog's row spells it (`5.41`)
    let shown = ngfxe_catalogue::support::version_text(b.version);
    let row = match b.version {
        ngfxe_desc::SwVersion::MajorMinor { major, minor } => format!("{major}.{minor:02}"),
        ngfxe_desc::SwVersion::Dotted { .. } | ngfxe_desc::SwVersion::ShortDotted { .. } => {
            b.version.id_fragment().to_string()
        }
    };
    let programs: Vec<String> = b
        .dsp
        .iter()
        .filter(|(slot, ..)| slot == "dsp")
        .map(|(_, size, code)| format!("{shared}::dsp::program({}, {})", lit(code), group(*size)))
        .collect();
    let mut s = String::from("\n");
    s.push_str(&doc(
        "///",
        &format!(
            "MCU SW {shown}, added by `cargo xtask new-product --build`: its identity and its DSP program the \
             catalog's row of it (the build `{}…`), unverified until its verification gives it its pins, content caps \
             and status.",
            &b.key[..b.key.len().min(16)]
        ),
    ));
    let _ = writeln!(
        s,
        "pub static {}: {} = {} {{",
        build_static(&b.id),
        desc_name(src, "Build"),
        desc_name(src, "Build")
    );
    let _ = writeln!(s, "    id: {},", lit(&b.id));
    let _ = writeln!(s, "    kind: {}::Retail,", desc_name(src, "BuildKind"));
    let _ = writeln!(s, "    title: {},", lit(&format!("{model}{d}, MCU {shown}")));
    let _ = writeln!(
        s,
        "    identity: {}::Images(&[{identity}]),",
        desc_name(src, "BuildIdentity")
    );
    s.push_str("    variants: &[],\n    content: None,\n    pins: None,\n    landmarks: None,\n    dsp: None,\n");
    let _ = writeln!(s, "    dsp_programs: &[{}],", programs.join(", "));
    s.push_str(
        "    accessory_ids: None,
",
    );
    let _ = writeln!(s, "    status: {}::Unverified,", desc_name(src, "BuildStatus"));
    let ev = desc_name(src, "Ev");
    s.push_str(&call_field(
        4,
        "ev",
        &format!("{ev}::c"),
        &format!(
            "the product catalog, its folder {}, builds.yaml: the build {} (MCU {row})",
            f.path, b.key
        ),
    ));
    s.push_str("};\n");
    s
}

/// The static a `--build` is written as: `V` and its id's version tail (`nhl4jx-v0541` → `V0541`), a dotted version's
/// dots as `_` (`xx51-v4.0421.4` → `V4_0421_4`).
pub(super) fn build_static(id: &str) -> String {
    let tail = id.rsplit_once("-v").map_or(id, |(_, t)| t);
    format!("V{}", tail.to_ascii_uppercase().replace(['-', '.'], "_"))
}

/// `--build <version>...` on a product that is written: each build added to its file, `Unverified`.
pub(super) fn add_builds(
    root: &Path,
    a: &Args,
    folder: &Folder,
    dir: &Path,
    web: &[crate::r#gen::crates::WebModule],
) -> Result<bool> {
    let mut r = Report::new("new-product --build");
    let path = dir.join("mod.rs");
    let src = std::fs::read_to_string(&path).with_context(|| {
        format!(
            "{} is no product of its family yet: `cargo xtask new-product {}` writes it, then its boards",
            folder.designator, folder.designator
        )
    })?;
    // xtask is built with the catalogue: the product as it is written now
    let Some(product) = ngfxe_catalogue::CATALOGUE
        .products()
        .find(|p| p.designator == folder.designator)
    else {
        bail!(
            "new-product --build: {} is not registered in this build of xtask (`cargo xtask gen products`, then again)",
            folder.designator
        );
    };
    if product.boards.is_empty() {
        bail!(
            "new-product --build: {} has no board yet — a build's die is laid on one: write its boards (their ids {}), \
             `--pin` them, then add the build",
            folder.designator,
            board_ids(&folder.designator, &folder.hwids).join(", ")
        );
    }
    if product.parent.is_some() {
        bail!(
            "new-product --build: {} is a twin: it lists no build of its own, it shares its parent's",
            folder.designator
        );
    }
    let listed: Vec<(Option<String>, String)> = product
        .builds
        .iter()
        .map(|b| {
            (
                b.mcu_version().map(|v| v.id_fragment().to_string()),
                b.key().map_or_else(String::new, |k| k.sha256.to_owned()),
            )
        })
        .collect();
    let builds = new_builds(folder, &a.builds, &listed)?;
    let fresh = with_builds(&src, folder, &builds)?;
    if a.dry_run {
        println!("--- {}\n{fresh}", path.display());
        r.note("dry run: nothing written");
        return Ok(r.print());
    }
    std::fs::write(&path, &fresh).with_context(|| format!("cannot write {}", path.display()))?;
    rustfmt(root, &path)?;
    for b in &builds {
        r.note(format!(
            "{}: added `{}` (Unverified), its DSP program the catalog's",
            folder.designator, b.id
        ));
    }
    let mut ok = r.print();
    if !a.no_gen {
        ok &= generators(root, web)?;
    }
    Ok(ok)
}
