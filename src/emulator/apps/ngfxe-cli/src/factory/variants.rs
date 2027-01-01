// SPDX-License-Identifier: MPL-2.0

//! A build's variants on the command line: `ngfxe factory variants`, `factory build --variant`/`--language`, and a
//! variant's image id wherever a BUILD is taken (`rh20-0634-0510960`).
//!
//! A registered build's package (this computer's library's installer, or a person's own with `--installer`; both of a
//! build of two) is read for its table of variants (`ngfxe_emu_factory::personal::variants_of`: the tools' listing, the
//! reference entry marked). The factory finds the entry a person names (`ngfxe_emu_factory::variant::pick`,
//! `by_language`) and makes its recipe (`ngfxe_emu_factory::for_variant`): the build's own with the variant's packs,
//! its image id `<build id>-<lowest product code>[-bare]`, an untested variant. An id spelled with another code of the
//! same entry names that entry's image. A version no build registers has its package's table too (a person's
//! installer), every entry an untested version, its recipe from its product's package rule
//! (`ngfxe_emu_factory::unlisted`); the cache's images of such versions are listed after the registered builds'.

use std::path::{Path, PathBuf};

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::ids::{read_die_id, variant_die_id, variant_slug};
use ngfxe_emu_factory::personal::{self, Offered};
use ngfxe_emu_factory::variant::{self, LanguageFacts, Named, PackageVariant, Variant};
use ngfxe_emu_factory::{BuildRecipe, Host, Stamp, for_variant};
use ngfxe_host::console::{Console, To};
use ngfxe_host::files::under;
use ngfxe_host::roots;
use serde_json::{Value, json};

use super::given::Given;
use super::{Resolved, Roots, first_stage, resolve, short, stamp_json, this_computer};
use crate::exit;

/// How a person names the variant they want.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Wanted<'a> {
    /// A product code, a group's name, a die id's slug or a pack's letter (`variant::pick`).
    Named(&'a str),
    /// A language the variant carries (`variant::by_language`).
    Language(&'a str),
}

/// An installer: its name and its bytes.
pub(super) type Installer = (String, Vec<u8>);

/// The names of `installers`, for a message.
pub(super) fn names(installers: &[Installer]) -> String {
    let names: Vec<&str> = installers.iter().map(|(n, _)| n.as_str()).collect();
    names.join(" and ")
}

/// The file at `p`, with its name.
///
/// # Errors
/// The path, and why it does not read.
pub(super) fn read(p: &Path) -> Result<Installer, String> {
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    std::fs::read(p)
        .map(|b| (name, b))
        .map_err(|e| format!("{}: {e}", p.display()))
}

/// The package of `rec`'s build in this computer's library: its installer under the firmwares root (`firmwares`, else
/// the host's: `NGFXE_FIRMWARES`), and its second one where it has two, each with its name.
fn package_of(rec: &BuildRecipe, firmwares: Option<&Path>) -> Result<Vec<Installer>, String> {
    let root = match firmwares {
        Some(f) => f.to_path_buf(),
        None => roots::flag_or_resolve(None, roots::Root::Firmwares)?
            .ok_or_else(|| String::from("no firmwares root: set NGFXE_FIRMWARES"))?,
    };
    [Some(&rec.installer), rec.variant_installer.as_ref()]
        .into_iter()
        .flatten()
        .map(|rel| read(&under(&root, rel)))
        .collect()
}

/// The table of variants `build` (a build's id) has in the package `installers`.
fn table_of(build: &str, installers: &[Installer]) -> Result<Offered, String> {
    personal::variants_of(build, installers).ok_or_else(|| {
        format!(
            "{}: no table of variants of {build} in it (the package holds no product-type file of its product)",
            names(installers)
        )
    })?
}

/// The recipe of `rec`'s build's variant `wanted` (module docs), laid from the source `rec`'s die id spells; the
/// package read from this computer's library (`firmwares`: its root, else the host's).
///
/// # Errors
/// In words: the package does not read, has no table, no entry is so named (or several are), or the entry lacks a pack.
pub(crate) fn chosen(rec: &BuildRecipe, wanted: Wanted<'_>, firmwares: Option<&Path>) -> Result<BuildRecipe, String> {
    let installers = &package_of(rec, firmwares)?;
    let d = read_die_id(&rec.build);
    let table = table_of(d.build, installers)?;
    let i = match wanted {
        Wanted::Named(w) => variant::pick(&table.entries, w)?,
        Wanted::Language(l) => variant::by_language(&table.entries, l)?,
    };
    let (p, b) = CATALOGUE
        .build(d.build)
        .ok_or_else(|| format!("{}: no build of that id", d.build))?;
    let v = table
        .entries
        .get(i)
        .and_then(Variant::of_entry)
        .ok_or_else(|| format!("{}: that variant lacks a pack in {}", d.build, names(installers)))?;
    let r = for_variant(p, b, &v, d.source, this_computer())
        .ok_or_else(|| format!("{}: no recipe of that variant", d.build))?;
    // a variant the package with the main image holds is laid from that one alone
    Ok(if i < table.own { r.of_one_installer() } else { r })
}

/// An entry's die id for `build` (the reference entry's, the build's own).
fn entry_die(build: &str, e: &PackageVariant, reference: bool) -> String {
    let slug = variant_slug(e.code.as_deref(), e.letter.as_deref());
    if reference {
        String::from(build)
    } else {
        variant_die_id(build, slug.as_deref(), ngfxe_desc::PmSource::ProductFile)
    }
}

/// Whether an entry is tested: `tested`, or its untested mark (`variant::mark`), by its image id.
fn entry_trial(build: &str, e: &PackageVariant, reference: bool) -> &'static str {
    variant::mark(&entry_die(build, e, reference)).unwrap_or("tested")
}

/// One entry as `variants --json` writes it.
fn entry_json(build: &str, e: &PackageVariant, reference: bool) -> Value {
    json!({
        "code": e.code, "codes": e.codes().collect::<Vec<_>>(),
        "groups": e.rows.iter().map(|r| json!({"code": r.code, "group": r.group})).collect::<Vec<_>>(),
        "group": e.group(), "letter": e.letter,
        "languages": e.languages.iter().map(language_json).collect::<Vec<_>>(),
        "mcu": e.mcu, "version": e.version, "ppm": e.ppm, "content": e.content, "content_files": e.content_files,
        "complete": e.complete, "reference": reference, "die": entry_die(build, e, reference),
        "trial": entry_trial(build, e, reference),
    })
}

/// One variant's line: the mark, its code (or slug), its group, its letter, its languages in English, its codes' count,
/// its image id, and whether it is tested. `whole`: the files hold every file it lays.
fn line_of<E: Named>(e: &E, die: &str, whole: bool, reference: bool) -> String {
    let names: Vec<String> = e.languages().iter().map(|l| l.name.clone()).collect();
    let first = e.rows().first();
    let id = first
        .map(|r| r.code.clone())
        .or_else(|| variant_slug(None, e.letter()))
        .unwrap_or_else(|| String::from("-"));
    format!(
        "  {} {:<8} {:<22} {:<3} {}  ({} code{}; {die}{})",
        if reference { '*' } else { ' ' },
        id,
        first.and_then(|r| r.group.as_deref()).unwrap_or("(no product code)"),
        e.letter().unwrap_or("-"),
        variant::languages_in_english(&names).join(", "),
        e.rows().len(),
        if e.rows().len() == 1 { "" } else { "s" },
        if whole || reference {
            format!(", {}", variant::mark(die).unwrap_or("tested"))
        } else {
            String::from(", INCOMPLETE: a pack is not in the package")
        },
    )
}

/// The variants a package's files themselves make (a folder's, loose ones: no package's table), each as its line, or
/// `json`'s row in `rows`.
fn from_set(build: &str, files: &[Installer], json: bool, con: &mut Console) -> Option<Value> {
    let offers = personal::offers(build, files).ok().filter(|o| !o.is_empty())?;
    if !json {
        con.line(
            To::Out,
            &format!("{build} {} variants, by the files given; * tested", offers.len()),
        );
        for o in &offers {
            con.line(To::Out, &line_of(o, &o.die, o.complete, o.reference));
        }
    }
    let entries: Vec<Value> = offers
        .iter()
        .map(|o| {
            json!({
                "code": o.code, "codes": o.rows.iter().map(|r| &r.code).collect::<Vec<_>>(),
                "group": o.group(), "letter": o.letter,
                "languages": o.languages.iter().map(language_json).collect::<Vec<_>>(),
                "complete": o.complete, "reference": o.reference, "die": o.die,
                "trial": variant::mark(&o.die).unwrap_or("tested"),
            })
        })
        .collect();
    Some(json!({"build": build, "package": names(files), "entries": entries}))
}

/// A language as `variants --json` writes it.
fn language_json(l: &LanguageFacts) -> Value {
    json!({"name": l.name, "id": l.id, "tag": l.tag, "english": l.english, "own": l.own})
}

/// `ngfxe factory variants [BUILD…] [--installer FILE]…`: each build's table of variants (module docs).
pub(crate) fn main(builds: &[String], installers: &[PathBuf], roots: &Roots, con: &mut Console) -> u8 {
    let fail = |con: &mut Console, why: &str, code: u8| {
        con.line(To::Err, &format!("ngfxe factory variants: {why}"));
        code
    };
    // the packages to read, each a build's: a person's installers', or each named build's (every registered build's)
    // from the library
    let mut packages: Vec<(Option<String>, Vec<Installer>)> = Vec::new();
    // why the files given are no build's
    let mut none = None;
    if !installers.is_empty() {
        match Given::read(installers) {
            Ok(given) => match given.builds() {
                Ok(held) => packages.extend(held.into_iter().map(|b| (Some(b), given.files.clone()))),
                Err(why) => {
                    none = Some(why);
                    packages.push((None, given.files));
                }
            },
            Err(e) => return fail(con, &e, exit::REJECTED),
        }
    } else {
        let r = match resolve(&roots.given(), false) {
            Ok(r) => r,
            Err(e) => return fail(con, &e, exit::REJECTED),
        };
        // a die id names its build (a variant's too)
        let names: Vec<String> = builds.iter().map(|n| String::from(read_die_id(n).build)).collect();
        let recipes = match super::recipes(&names) {
            Ok(l) => l,
            Err(u) => return fail(con, &format!("unknown build(s) {}", u.join(", ")), exit::USAGE),
        };
        for rec in recipes {
            let build = String::from(read_die_id(&rec.build).build);
            match package_of(&rec, r.firmwares.as_deref()) {
                Ok(package) => packages.push((Some(build), package)),
                Err(e) => {
                    if !roots.json {
                        con.line(To::Out, &format!("  SKIP   {build:<10} {e}"));
                    }
                }
            }
        }
    }
    let mut rows = Vec::new();
    let mut any = false;
    for (build, package) in &packages {
        let name = names(package);
        let offered = build.as_deref().and_then(|b| personal::variants_of(b, package));
        if offered.is_none()
            && let Some(row) = build.as_deref().and_then(|b| from_set(b, package, roots.json, con))
        {
            any = true;
            rows.push(row);
            continue;
        }
        if !roots.json {
            match &offered {
                Some(Ok(_)) => {}
                Some(Err(why)) => con.line(To::Out, why),
                None => {
                    let what = format!("{name}: no table of variants of a registered build in it");
                    con.line(To::Out, &what);
                    if let Some(why) = &none {
                        con.line(To::Out, why);
                    }
                }
            }
        }
        for o in offered.into_iter().flatten() {
            any = true;
            let by_code = o.entries.iter().filter(|e| e.code.is_some()).count();
            if !roots.json {
                // the reference entry is tested only for a registered build (of a version no build registers, every
                // entry is untested)
                let star = match variant::mark(&o.build) {
                    Some(m) => format!("* its product's reference variant, {m}"),
                    None => String::from("* tested"),
                };
                con.line(
                    To::Out,
                    &format!(
                        "{} {name}: {} variants ({by_code} by product code, {} by language pack alone); {star}",
                        o.build,
                        o.entries.len(),
                        o.entries.len() - by_code
                    ),
                );
                for (i, e) in o.entries.iter().enumerate() {
                    let reference = o.reference == Some(i);
                    con.line(
                        To::Out,
                        &line_of(e, &entry_die(&o.build, e, reference), e.complete, reference),
                    );
                }
            }
            rows.push(json!({
                "build": o.build, "package": name,
                "entries": o.entries.iter().enumerate()
                    .map(|(i, e)| entry_json(&o.build, e, o.reference == Some(i))).collect::<Vec<_>>(),
            }));
        }
    }
    let code = if any { exit::OK } else { exit::REJECTED };
    if roots.json {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.factory/1", "command": "variants", "builds": rows, "exit": code}),
        );
    }
    code
}

/// `factory list`'s variants' images: those the cache holds of `builds` (of every registered build when none is
/// named), each named by its variant (untested variants), and the images of versions no build registers (untested
/// versions: those named, or every one the cache holds when none is), a row each added to `rows`.
pub(super) fn list(
    builds: &[String],
    r: &Resolved,
    host: &dyn Host,
    roots: &Roots,
    con: &mut Console,
    rows: &mut Vec<Value>,
) {
    let wanted: Vec<String> = if builds.is_empty() {
        ngfxe_emu_factory::recipes(this_computer())
            .into_iter()
            .map(|r| r.build)
            .collect()
    } else {
        builds
            .iter()
            .map(|b| String::from(ngfxe_catalogue::ids::parse_die_id(b).0))
            .collect()
    };
    let mut held: Vec<String> = std::fs::read_dir(&r.dies)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| {
            let d = read_die_id(n);
            let unlisted = ngfxe_emu_factory::unlisted::Unlisted::by_id(d.build).is_some()
                && (builds.is_empty() || wanted.iter().any(|w| w == d.build));
            (d.variant.is_some() && wanted.iter().any(|w| w == d.build)) || unlisted
        })
        .collect();
    held.sort();
    for die in held {
        if let Some(s) = ngfxe_emu_factory::read_stamp(host, &die).map(Box::new) {
            let path = under(&r.dies, &ngfxe_emu_factory::die_path(&die));
            rows.push(held_row(&die, &s, &path, roots, con));
        }
    }
}

/// One variant's die the cache holds: its lines (unless `--json`) and its row.
fn held_row(die: &str, s: &Stamp, path: &Path, roots: &Roots, con: &mut Console) -> Value {
    let named = s.variant.as_ref().map_or_else(String::new, |v| {
        Variant {
            code: v.code.clone(),
            group: v.group.clone(),
            letter: v.letter.clone(),
            languages: v.languages.clone(),
            mcu: None,
            core: None,
            ppm: String::new(),
            content: String::new(),
            nai: None,
        }
        .name()
    });
    let mark = variant::mark(die).unwrap_or(variant::NOT_TRIALLED);
    if !roots.json {
        con.line(To::Out, &format!("  {die:<10} {}", path.display()));
        con.line(
            To::Out,
            &format!(
                "  {:<10} {} -- {mark}; built {}; {}; {}; die {} (no digest of record)",
                "",
                s.title,
                s.host.built,
                first_stage(s, true),
                s.stage_c
                    .as_ref()
                    .map_or_else(|| String::from("no stage C"), |c| format!("off at step {}", c.off_at)),
                short(&s.die.image.sha256),
            ),
        );
    }
    let mut v = stamp_json(s, path);
    v["build"] = json!(die);
    v["title"] = json!(s.title);
    v["built"] = json!(true);
    v["variant"] = json!(named);
    v["trial"] = json!(mark);
    v
}
