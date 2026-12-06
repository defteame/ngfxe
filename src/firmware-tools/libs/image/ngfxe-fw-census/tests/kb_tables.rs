// SPDX-License-Identifier: MPL-2.0

//! `gen census` (by library): the library census's tables in `ngfxe-fw-kb`, written as Rust from the records `ngfxe-fw
//! census` leaves outside the tree, by this crate's own tests, never by a program that links the census and the kb.
//! `the_census_tables_are_current` runs with the crate's tests and writes nothing; `write_the_census_tables`, ignored,
//! writes the shards. `cargo xtask gen census [--library L] [--check]` runs the pair, the library handed over as
//! `NGFXE_CENSUS_LIBRARY`. The pair is this crate's and not the kb's, whose files it writes: the roll-up is here, and
//! the kb may not reach it.
//!
//! A shard a library: the records are JSON lines, one per package and one per distinct image (`ngfxe-fw-census` is
//! their schema), in the library's census directory: `<NGFXE_CORPUS>/derived/<directory>`, the directory by library
//! `ngfxe_fw_census::jsonl::directory`'s (`census`, `census-bb5`, `census-dct3`). They are rolled up
//! (`ngfxe_fw_census::rollup`) and rendered as the library's shard of
//! `src/firmware-tools/libs/foundation/ngfxe-fw-kb/src/census/`: its root `<library>.rs` and the six `@generated`
//! modules of `<library>/` (the distinct DSP programs, the hardware block tables, the silicon sets, the builds, the
//! software images and the product rows), digests, numbers and version strings only. Without a library named the run is
//! of every shard the kb holds (`ngfxe_fw_kb::census::SHARDS`); with one, of that library alone, whether or not the kb
//! holds its shard. `NGFXE_CENSUS` names one library's directory in place of its own: the run's, when it is of one
//! library. The check renders in memory and fails when a checked-in module differs; without a library's records it is a
//! loud skip, never a pass.
//!
//! A record is typed or refused. A word of a record (a core class, an architecture level, an image kind) is written as
//! the kb's value of that name (`ngfxe_fw_kb::census::CoreClass::from_name` and its kin: the kb's types own the words,
//! and this file has no table of them); a slot and a decryption outcome are the kb's values already (the records hold
//! them typed, and a line with another word does not read); an image platform is written as the census's own mapping
//! gives it (`ngfxe_fw_census::record::Platform::image_platform`). A word the kb's type lacks, an ASIC id that is no
//! 16-bit id, a count or an index beyond the row's width, evidence the row has no field for (a BB5 file's application
//! engine, its devices, its SoC names; a version taken from a package) fail the generation with the record's key:
//! nothing is dropped, clamped or written as another value. So a library whose records the row types do not hold
//! (BB5's) is refused by name.
//!
//! After a regeneration two pinned values move, and the kb's tests name both: the shard's own digest (its row of
//! `ngfxe_fw_kb::census::TABLES_SHA256`, `tests/census.rs`) and the kb's digest (`tests/tables.rs`), which folds it in.
//! They are pinned by hand, in the commit that carries the new tables. A new shard is declared by hand too, in
//! `src/census.rs`: its module, its row of `SHARDS` and its pin.
//!
//! The order of every table is the roll-up's (sorted by key), so a re-run over the same records writes the same bytes,
//! in whatever order a census run left its lines. The product rows' module names what was censused: the count of the
//! package and image records, and the SHA-256 of each set of keys (the packages' and the images' own digests, sorted),
//! the library's content, not the record files' bytes.

use std::collections::BTreeMap;
use std::fmt::{Debug, Write as _};
use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};
use ngfxe_fw_census::jsonl::{FileKind, directory};
use ngfxe_fw_census::rollup::{Build, Library, Rollup, SiliconSet, rollup};
use ngfxe_fw_core::Generation;
use ngfxe_fw_kb::census::{ArchLevel, CoreClass, Kind, SHARDS};
use ngfxe_testkit::corpus::{Corpus, Root, process_env};
use ngfxe_testkit::generated::{Generator, Outcome, addr};

/// Where the shards live, relative to the repository root: `<DIR>.rs` declares them, `<DIR>/<library>.rs` is a
/// shard's root and `<DIR>/<library>/` holds its tables.
const DIR: &str = "src/firmware-tools/libs/foundation/ngfxe-fw-kb/src/census";
/// A shard's tables, in the order its root declares their modules.
const TABLES: [&str; 6] = ["blocks", "builds", "images", "products", "programs", "silicon"];
/// The variable that names the one library a run is of (`dct4`, `bb5`, `dct3`): `cargo xtask gen census --library L`
/// sets it for the pair. Unset: every shard the kb holds.
const LIBRARY_VAR: &str = "NGFXE_CENSUS_LIBRARY";
/// The variable that names one library's census directory in place of its own.
const CENSUS_VAR: &str = "NGFXE_CENSUS";

/// The library the bare commands are of (`ngfxe-fw census`, and `gen census` before the kb held shards): its files
/// name no `--library`.
const DEFAULT: Generation = Generation::Dct4;

/// A library as a document names it.
const fn words(library: Generation) -> &'static str {
    match library {
        Generation::Dct4 => "DCT-4 library",
        Generation::Bb5 => "BB5 library",
        Generation::Dct3 => "DCT-3 collection",
    }
}

/// A library's census directory: `NGFXE_CENSUS` where the run is of this library `alone`, else
/// `<NGFXE_CORPUS>/derived/<directory>` (the corpus by the kit's rules: the variable or an alias, else the checkout's
/// sibling `ngfxe-corpus`); `None` when the directory does not hold both record files.
fn census_dir(library: Generation, alone: bool) -> Result<Option<PathBuf>> {
    let named = match process_env(CENSUS_VAR).map(PathBuf::from) {
        Some(p) if !p.exists() => bail!("{CENSUS_VAR}={} is set but does not exist", p.display()),
        Some(p) if alone => Some(p),
        Some(_) => bail!(
            "NGFXE_CENSUS names one library's census directory and this run is of several: name the library \
             (--library)"
        ),
        None => Corpus::open(Root::Corpus)?.map(|c| c.dir().join("derived").join(directory(library))),
    };
    Ok(named
        .filter(|d| d.join(FileKind::Images.file_name()).is_file() && d.join(FileKind::Packages.file_name()).is_file()))
}

/// A generated file's first lines: for the default library the commands as they are typed bare; for another, a line
/// that names its flag.
fn header(library: Generation, what: &str) -> String {
    let flag = if library == DEFAULT {
        String::new()
    } else {
        format!(
            "// The {}'s shard: `ngfxe-fw census` and the generator take `--library {library}`.\n",
            words(library)
        )
    };
    format!(
        "// SPDX-License-Identifier: MPL-2.0\n\
         // @generated by cargo xtask gen census from the library census's records (`ngfxe-fw census`); do not edit.\n\
         {flag}\n\
         //! {what}\n\
         \n"
    )
}

fn list<T>(items: &[T], f: impl Fn(&T) -> String) -> String {
    format!("&[{}]", items.iter().map(f).collect::<Vec<_>>().join(", "))
}

fn option(v: Option<String>) -> String {
    v.map_or_else(|| "None".to_owned(), |s| format!("Some({s})"))
}

/// A Rust string literal of `s` (versions and dates are plain ASCII; anything else is escaped).
fn literal(s: &str) -> String {
    format!("\"{}\"", s.escape_default())
}

/// The kb's value of type `ty` a record spells `word`, as Rust (`Slot::Adsp`): the kb's own reading of the word
/// (`from_name`), so a word its type lacks is an error here and never another value.
fn typed<T: Copy + Debug>(ty: &str, from_name: fn(&str) -> Option<T>, word: &str) -> Result<String> {
    match from_name(word) {
        Some(v) => Ok(format!("{ty}::{v:?}")),
        None if word.is_empty() => Err(anyhow!("it states no {ty}, and the kb's row needs one")),
        None => Err(anyhow!(
            "`{word}` is no `{ty}` of the kb's census tables (ngfxe_fw_kb::census::{ty})"
        )),
    }
}

/// As [`typed`], for a word a record may leave out (an image whose probe found nothing): `None`, or `Some(…)`.
fn typed_or_none<T: Copy + Debug>(ty: &str, from_name: fn(&str) -> Option<T>, word: &str) -> Result<String> {
    if word.is_empty() {
        return Ok("None".to_owned());
    }
    Ok(format!("Some({})", typed(ty, from_name, word)?))
}

/// A row's index into a table of its shard: the tables' indices are 16 bits.
fn index(i: usize) -> Result<u16> {
    u16::try_from(i).context("a census table of the shard has more than 65,535 rows")
}

/// A count of a row, 16 bits wide.
fn count(n: u32, what: &str) -> Result<u16> {
    u16::try_from(n).with_context(|| format!("{n} {what}: the row's count is 16 bits wide"))
}

/// The distinct block tables of the silicon sets, in first-seen order.
fn block_tables(sets: &[SiliconSet]) -> Vec<&[u32]> {
    let mut out: Vec<&[u32]> = Vec::new();
    for s in sets {
        if !s.blocks.is_empty() && !out.contains(&s.blocks.as_slice()) {
            out.push(&s.blocks);
        }
    }
    out
}

/// The SHA-256 of a set of keys: each once, sorted, one per line.
fn set_digest<'a>(keys: impl Iterator<Item = &'a str>) -> String {
    let mut v: Vec<&str> = keys.collect();
    v.sort_unstable();
    v.dedup();
    ngfxe_digest::sha256_hex(v.join("\n").as_bytes()).to_string()
}

/// One silicon set as a `Silicon` row.
fn silicon_row(s: &SiliconSet, tables: &[&[u32]]) -> Result<String> {
    // what the row has no field for is refused, not left out: two sets that differ in it alone would be one row twice
    for (what, of) in [
        ("an application engine's algorithm and hardware ids", &s.ape),
        ("the devices it writes", &s.devices),
        ("SoC and companion-chip names", &s.soc_names),
    ] {
        if let Some(first) = of.first() {
            bail!("it carries {what} (`{first}`…), a BB5 file's evidence the kb's `Silicon` row has no field for");
        }
    }
    let blocks = match tables.iter().position(|b| *b == s.blocks.as_slice()) {
        Some(i) => Some(index(i)?.to_string()),
        None if s.blocks.is_empty() => None,
        None => bail!("its block table is not among the shard's"),
    };
    let asic = s
        .asic_ids
        .iter()
        .map(|a| {
            u16::from_str_radix(a, 16)
                .map_err(|_| anyhow!("the ASIC id `{a}` is no 16-bit id: the kb's row holds four hexadecimal digits"))
        })
        .collect::<Result<Vec<u16>>>()?;
    let ram: Vec<u64> = s.ram.iter().map(|b| b >> 20).collect();
    Ok(format!(
        "    Silicon {{ platform: {}, asic_ids: {}, core: {}, level: {}, control_values: {}, midr_parts: {}, blocks: \
         {}, ram_marks: {}, ram_mib: {}, flash: {}, pll: {} }},",
        option(s.platform.image_platform().map(|p| format!("ImagePlatform::{p:?}"))),
        list(&asic, |a| format!("0x{a:04X}")),
        typed_or_none("CoreClass", CoreClass::from_name, &s.core)?,
        typed_or_none("ArchLevel", ArchLevel::from_name, &s.arch)?,
        list(&s.control_values, |v| addr(*v)),
        list(&s.midr_parts, |v| format!("0x{v:03X}")),
        option(blocks),
        list(&s.ram_marks, |v| addr(*v)),
        list(&ram, u64::to_string),
        list(&s.flash, |[m, d]| format!("(0x{m:04X}, 0x{d:04X})")),
        option(s.pll.map(|[m, d]| format!("({m}, {d})"))),
    ))
}

/// One build as a `Build` row.
fn build_row(b: &Build, r: &Rollup) -> Result<String> {
    if b.version_from_package {
        bail!(
            "its version is its packages' (a BB5 core without a version file of its own), which the kb's `Build` row \
             has no field to say"
        );
    }
    let silicon = match &b.silicon {
        None => None,
        Some(s) => {
            let i = r
                .silicon
                .binary_search(s)
                .map_err(|_| anyhow!("its silicon set is not among the roll-up's"))?;
            Some(index(i)?.to_string())
        }
    };
    let mut programs = Vec::new();
    for p in &b.programs {
        let i = r
            .programs
            .binary_search(p)
            .map_err(|_| anyhow!("its DSP program {} is not among the roll-up's", p.code_id))?;
        programs.push(index(i)?);
    }
    let Some(plain) = b.decrypt else {
        bail!("it states no Plain, and the kb's row needs one");
    };
    Ok(format!(
        "    Build {{ digest: h(\"{}\"), kind: {}, version: {}, date: {}, version_from_variants: {}, \
         plain: Plain::{plain:?}, silicon: {}, programs: {} }},",
        b.key,
        typed("Kind", Kind::from_name, b.kind.name())?,
        literal(&b.version),
        literal(&b.date),
        b.version_from_variants,
        option(silicon),
        list(&programs, u16::to_string),
    ))
}

/// A shard's root module: the six tables' modules, their tables by name, and the `Shard` of them.
fn root_module(library: Generation) -> String {
    let (slug, words) = (library.slug(), words(library));
    let mut t = header(
        library,
        &format!(
            "The {words}'s shard: its six tables, the `@generated` modules of `census/{slug}/`, and the [`Shard`] of \
             them."
        ),
    );
    t.push_str(
        "use ngfxe_fw_core::Generation;\n\
         \n\
         // the row types and constructors the tables' modules take from here (`use super::…`), and the shard's own\n\
         use super::{\n    ArchLevel, Build, CoreClass, Image, Kind, Plain, Product, Program, Records, Shard, Silicon, Slot, \
         h, image, program,\n};\n\
         \n",
    );
    for stem in TABLES {
        let _ = writeln!(t, "mod {stem};");
    }
    let _ = write!(
        t,
        "\n\
         pub use blocks::BLOCK_TABLES;\n\
         pub use builds::BUILDS;\n\
         pub use images::IMAGES;\n\
         pub use products::{{PRODUCTS, RECORDS}};\n\
         pub use programs::PROGRAMS;\n\
         pub use silicon::SILICON;\n\
         \n\
         /// The {words}'s tables as one shard.\n\
         pub const SHARD: Shard = Shard {{\n    library: Generation::{library:?},\n    records: RECORDS,\n    products: \
         PRODUCTS,\n    builds: BUILDS,\n    images: IMAGES,\n    programs: PROGRAMS,\n    silicon: SILICON,\n    \
         block_tables: BLOCK_TABLES,\n}};\n"
    );
    t
}

/// The files of a library's shard: path under [`DIR`] → source text (`<library>.rs`, its root, and
/// `<library>/<table>.rs`, each of [`TABLES`]).
///
/// # Errors
/// A record the kb's row types do not hold, named by its key.
fn render(library: Generation, r: &Rollup, lib: &Library) -> Result<BTreeMap<String, String>> {
    let slug = library.slug();
    let mut out = BTreeMap::new();
    let mut table = |stem: &str, text: String| {
        debug_assert!(TABLES.contains(&stem));
        out.insert(format!("{slug}/{stem}.rs"), text);
    };

    // programs
    let mut t = header(
        library,
        "The distinct DSP programs of the library: slot, `CodeId`, length; sorted by slot, then `CodeId`.",
    );
    t.push_str("use super::{Program, Slot, program};\n\n");
    t.push_str("/// Every distinct DSP program.\n#[rustfmt::skip]\npub const PROGRAMS: &[Program] = &[\n");
    for p in &r.programs {
        let _ = writeln!(t, "    program(Slot::{:?}, \"{}\", {}),", p.slot, p.code_id, p.len);
    }
    t.push_str("];\n");
    table("programs", t);

    // block tables
    let tables = block_tables(&r.silicon);
    let mut t = header(
        library,
        "The distinct hardware block address tables: each the empty execution regions of an image's linker table that\n\
         //! lie in the device space (the bases of the SoC's register blocks), in the image's order.",
    );
    t.push_str("/// Every distinct block table.\n#[rustfmt::skip]\npub const BLOCK_TABLES: &[&[u32]] = &[\n");
    for b in &tables {
        let _ = writeln!(t, "    {},", list(b, |v| addr(*v)));
    }
    t.push_str("];\n");
    table("blocks", t);

    // silicon
    let mut t = header(library, "The distinct silicon sets of the library's builds, sorted.");
    t.push_str("use ngfxe_fw_core::ImagePlatform;\n\nuse super::{ArchLevel, CoreClass, Silicon};\n\n");
    t.push_str("/// Every distinct silicon set.\n#[rustfmt::skip]\npub const SILICON: &[Silicon] = &[\n");
    for (i, s) in r.silicon.iter().enumerate() {
        // a set has no key of its own: the first build that carries it names it
        let row = silicon_row(s, &tables).with_context(|| {
            let of = r.builds.iter().find(|b| b.silicon.as_ref() == Some(s));
            format!(
                "silicon set {i} (build {})",
                of.map_or("of no build", |b| b.key.as_str())
            )
        })?;
        let _ = writeln!(t, "{row}");
    }
    t.push_str("];\n");
    table("silicon", t);

    // builds
    let mut t = header(
        library,
        "The builds of the library: each a distinct plaintext (its SHA-256; its container's when it was not decrypted),\n\
         //! sorted by digest.",
    );
    t.push_str("use super::{Build, Kind, Plain, h};\n\n");
    t.push_str("/// Every build.\n#[rustfmt::skip]\npub const BUILDS: &[Build] = &[\n");
    for b in &r.builds {
        let row = build_row(b, r).with_context(|| format!("build {}", b.key))?;
        let _ = writeln!(t, "{row}");
    }
    t.push_str("];\n");
    table("builds", t);

    // images
    let mut rows: Vec<(&str, u16)> = Vec::new();
    for (i, b) in r.builds.iter().enumerate() {
        for key in &b.images {
            rows.push((key, index(i)?));
        }
    }
    rows.sort_unstable();
    let mut t = header(
        library,
        "The software images of the library as its packages hold them (each container's SHA-256) and the build each\n\
         //! carries; sorted by digest.",
    );
    t.push_str("use super::{Image, image};\n\n");
    t.push_str("/// Every software image.\n#[rustfmt::skip]\npub const IMAGES: &[Image] = &[\n");
    for (key, b) in rows {
        let _ = writeln!(t, "    image(\"{key}\", {b}),");
    }
    t.push_str("];\n");
    table("images", t);

    // products
    let mut t = header(
        library,
        "The product types of the library: each with the packages that name it, those that only lie on its shelf, and\n\
         //! its builds (by date, then version); sorted by designator. And the records these tables were written from.",
    );
    t.push_str("use super::{Product, Records, h};\n\n");
    let _ = writeln!(
        t,
        "/// The census records the tables were written from.\npub const RECORDS: Records = Records {{\n    packages: \
         {},\n    images: {},\n    packages_sha256: h(\"{}\"),\n    images_sha256: h(\"{}\"),\n}};\n",
        lib.packages.len(),
        lib.images.len(),
        set_digest(lib.packages.iter().map(|p| p.key.as_str())),
        set_digest(lib.images.keys().map(String::as_str)),
    );
    t.push_str("/// Every product type.\n#[rustfmt::skip]\npub const PRODUCTS: &[Product] = &[\n");
    for p in &r.products {
        let row = (|| -> Result<String> {
            let mut builds = Vec::new();
            for i in &p.builds {
                builds.push(index(*i)?);
            }
            Ok(format!(
                "    Product {{ designator: {}, packages: {}, shelf_packages: {}, builds: {} }},",
                literal(&p.designator),
                count(p.packages.values().sum(), "packages")?,
                count(p.shelf_packages.values().sum(), "packages on its shelf")?,
                list(&builds, u16::to_string),
            ))
        })()
        .with_context(|| format!("product type {}", p.designator))?;
        let _ = writeln!(t, "{row}");
    }
    t.push_str("];\n");
    table("products", t);

    out.insert(format!("{slug}.rs"), root_module(library));
    Ok(out)
}

/// One library's shard rendered from its records and held to, or written into, the tree.
fn one(library: Generation, alone: bool, g: &mut Generator) -> Result<()> {
    let (slug, name) = (library.slug(), words(library));
    let Some(dir) = census_dir(library, alone)? else {
        if g.checks() {
            // a skip of one library is the step's: loud, and never a pass of that shard
            g.skip(format!(
                "the {name}'s census records are absent (NGFXE_CENSUS, or <NGFXE_CORPUS>/derived/{}): its shard was NOT \
                 re-rendered from them",
                directory(library)
            ));
            return Ok(());
        }
        bail!(
            "gen census needs the {name}'s census records: run `ngfxe-fw census --library {slug}`, or set NGFXE_CENSUS"
        );
    };
    let read = |kind: FileKind| -> Result<String> {
        let path = dir.join(kind.file_name());
        let bytes = ngfxe_testkit::files::read(&path).map_err(|e| anyhow!("cannot read {}: {e}", path.display()))?;
        String::from_utf8(bytes).with_context(|| format!("{} is not text", path.display()))
    };
    let (images, packages) = (read(FileKind::Images)?, read(FileKind::Packages)?);
    let lib = Library::read(&images, &packages).map_err(|e| anyhow!("{}: {e}", dir.display()))?;
    let rolled = rollup(&lib);
    g.note(format!(
        "{slug}: {} packages, {} images -> {} products, {} builds, {} DSP programs, {} silicon sets",
        lib.packages.len(),
        lib.images.len(),
        rolled.products.len(),
        rolled.builds.len(),
        rolled.programs.len(),
        rolled.silicon.len()
    ));
    let files = match render(library, &rolled, &lib) {
        Ok(files) => files,
        Err(e) => {
            g.fail(format!(
                "{slug}: the {name}'s records do not fit the kb's row types, and no file of its shard was written: {e:#}"
            ));
            return Ok(());
        }
    };
    let mut wrote = false;
    for (file, text) in &files {
        let rel = format!("{DIR}/{file}");
        match g.hold(&rel, text) {
            // a check says nothing of a file that is current
            Outcome::Current if g.checks() => {}
            Outcome::Current => g.note(format!("{rel}: current")),
            Outcome::Stale | Outcome::Missing => g.fail(format!(
                "{rel} differs from what the {name}'s census records give: run `cargo xtask gen census`"
            )),
            Outcome::Written => {
                wrote = true;
                g.note(format!("wrote {rel} ({} KiB)", text.len().div_ceil(1024)));
            }
        }
    }
    // the kb holds a shard by three hand-written lines: the generator says which are missing
    let parent =
        ngfxe_testkit::golden::repo_file(&format!("{DIR}.rs")).with_context(|| format!("cannot read {DIR}.rs"))?;
    let parent = String::from_utf8_lossy(&parent);
    for line in [
        format!("pub mod {slug};"),
        format!("{slug}::SHARD"),
        format!("Generation::{library:?},"),
    ] {
        if !parent.contains(&line) {
            g.fail(format!(
                "{DIR}.rs does not hold the {name}'s shard (no `{line}`): declare its module, its row of SHARDS and its \
                 pin in TABLES_SHA256"
            ));
        }
    }
    if wrote {
        g.note(format!(
            "pin the {name}'s digest (its row of TABLES_SHA256, src/census.rs) and the kb's (tests/tables.rs): `cargo \
             test -p ngfxe-fw-kb` names both"
        ));
    }
    Ok(())
}

/// The libraries a run is of: the one [`LIBRARY_VAR`] names, whether or not the kb holds its shard, else every shard
/// the kb holds.
fn libraries() -> Result<Vec<Generation>> {
    match process_env(LIBRARY_VAR) {
        None => Ok(SHARDS.iter().map(|s| s.library).collect()),
        Some(named) => {
            let named = named.to_string_lossy();
            Ok(vec![Generation::from_slug(&named).ok_or_else(|| {
                anyhow!("gen census --library takes dct4, bb5 or dct3 (got `{named}`)")
            })?])
        }
    }
}

/// One run of the pair: each library's shard rendered from its records and held to the kb's files.
fn run(mut g: Generator) {
    let done = (|| -> Result<()> {
        let libraries = libraries()?;
        for library in &libraries {
            one(*library, libraries.len() == 1, &mut g)?;
        }
        Ok(())
    })();
    if let Err(e) = done {
        g.fail(format!("{e:#}"));
    }
    g.finish();
}

#[test]
fn the_census_tables_are_current() {
    run(Generator::check("census"));
}

#[test]
#[ignore = "writes src/firmware-tools/libs/foundation/ngfxe-fw-kb/src/census/<library>.rs and <library>/*.rs from the census's records"]
fn write_the_census_tables() {
    run(Generator::write("census"));
}

/// The renderer on synthetic records.
mod rendering {
    use ngfxe_fw_census::jsonl::to_line;
    use ngfxe_fw_census::record::{
        ArchCounts, Bb5Facts, ContainerFacts, DecryptFacts, Dsp, DspProgram, Identity, ImageKind, ImageRecord,
        ImageRef, Locator, PackageManifest, PackageOutcome, PackageRecord, PlainFacts, Platform, RegionTable, Silicon,
    };
    use ngfxe_fw_census::rollup::{Library, rollup};
    use ngfxe_fw_core::Generation;
    use ngfxe_fw_kb::census::{Plain, Slot};

    use super::{TABLES, render};

    fn digest(c: char) -> String {
        std::iter::repeat_n(c, 64).collect()
    }

    /// One image record: a TIKU MCU image with a version, a block table and a DSP program.
    fn image() -> ImageRecord {
        let mut r = ImageRecord::new(digest('a'), 9, "x.fls".to_owned(), ImageKind::Mcu, Platform::Tiku);
        r.container = Some(ContainerFacts {
            asic_ids: vec!["1052".to_owned()],
            ..ContainerFacts::default()
        });
        r.decrypt = Some(DecryptFacts {
            profile: "tiku.mcu".to_owned(),
            outcome: Plain::Supported,
            ladder: Vec::new(),
            error: None,
        });
        r.plain = Some(PlainFacts {
            base: 0,
            len: 9,
            sha256: digest('b'),
        });
        r.identity = Some(Identity {
            source: "identity-block".to_owned(),
            version: "05.50".to_owned(),
            date: "11-07-05".to_owned(),
            product: "RH-900".to_owned(),
            designators: vec!["RH-900".to_owned()],
            models: Vec::new(),
        });
        r.silicon = Some(Silicon {
            regions: Some(RegionTable {
                at: 0,
                init: Vec::new(),
                empty: (0..12u32).map(|k| 0x0C20_0000 + k * 0x1000).collect(),
            }),
            ..Silicon::default()
        });
        r.dsp = Some(Dsp {
            interfaces: Vec::new(),
            programs: vec![DspProgram {
                slot: Slot::Adsp,
                at: 0x80_0000,
                len: 655_360,
                code_id: digest('c'),
                rule: "tiku-heads".to_owned(),
                vec: None,
                walk: None,
            }],
        });
        r
    }

    /// The package that carries `r`.
    fn package(r: &ImageRecord) -> PackageRecord {
        let locator = Locator {
            archive: "a.zip".to_owned(),
            member: "p.exe".to_owned(),
            size: 1,
            root: String::new(),
        };
        let mut p = PackageRecord::new(digest('d'), locator, PackageOutcome::Ok);
        p.files = 1;
        p.manifest = Some(PackageManifest {
            product_types: vec!["RH-900".to_owned()],
            ..PackageManifest::default()
        });
        p.images = vec![ImageRef {
            key: r.key.clone(),
            name: r.name.clone(),
            kind: r.kind,
            size: r.size,
        }];
        p
    }

    /// The library of one package that carries `r`.
    fn library(r: &ImageRecord) -> Library {
        let images = to_line(r).unwrap() + "\n";
        let packages = to_line(&package(r)).unwrap() + "\n";
        Library::read(&images, &packages).unwrap()
    }

    /// What the generator says of a library it cannot type.
    fn refusal(of: Generation, r: &ImageRecord) -> String {
        let lib = library(r);
        format!("{:#}", render(of, &rollup(&lib), &lib).unwrap_err())
    }

    #[test]
    fn the_tables_render_as_rows_of_digests_and_numbers() {
        let lib = library(&image());
        let files = render(Generation::Dct4, &rollup(&lib), &lib).unwrap();
        let mut names: Vec<String> = TABLES.iter().map(|t| format!("dct4/{t}.rs")).collect();
        names.insert(0, "dct4.rs".to_owned());
        assert_eq!(files.keys().cloned().collect::<Vec<_>>(), names);
        for text in files.values() {
            assert!(text.starts_with(
                "// SPDX-License-Identifier: MPL-2.0\n// @generated by cargo xtask gen census from the library census's \
                 records (`ngfxe-fw census`); do not edit.\n\n//! "
            ));
        }
        let of = |stem: &str| files[&format!("dct4/{stem}.rs")].as_str();
        let b = "b".repeat(64);
        assert!(of("programs").contains(&format!("    program(Slot::Adsp, \"{}\", 655360),\n", "c".repeat(64))));
        assert!(of("blocks").contains("    &[0x0C20_0000, 0x0C20_1000, 0x0C20_2000, "));
        assert!(
            of("silicon").contains("platform: Some(ImagePlatform::Dct4Tiku), asic_ids: &[0x1052], core: None,"),
            "{}",
            of("silicon")
        );
        assert!(of("silicon").contains("blocks: Some(0), ram_marks: &[], ram_mib: &[], flash: &[], pll: None }"));
        assert!(
            of("builds").contains(&format!(
                "Build {{ digest: h(\"{b}\"), kind: Kind::Mcu, version: \"05.50\", date: \"11-07-05\", \
                 version_from_variants: false, plain: Plain::Supported, silicon: Some(0), programs: &[0] }},"
            )),
            "{}",
            of("builds")
        );
        assert!(of("images").contains(&format!("    image(\"{}\", 0),\n", "a".repeat(64))));
        assert!(
            of("products")
                .contains("    Product { designator: \"RH-900\", packages: 1, shelf_packages: 0, builds: &[0] },\n")
        );
        assert!(of("products").contains("    packages: 1,\n    images: 1,\n"));
        // the records' identity is the set of their keys: SHA-256 of the one key and no line end
        let sha = |c: char| ngfxe_digest::sha256_hex(digest(c).as_bytes());
        assert!(of("products").contains(&format!("packages_sha256: h(\"{}\")", sha('d'))));
        assert!(of("products").contains(&format!("images_sha256: h(\"{}\")", sha('a'))));
        // the root declares the six modules and makes the shard of their tables
        let root = &files["dct4.rs"];
        for t in TABLES {
            assert!(root.contains(&format!("\nmod {t};\n")), "{root}");
        }
        assert!(
            root.contains("pub const SHARD: Shard = Shard {\n    library: Generation::Dct4,\n    records: RECORDS,")
        );
        // rendering is a function of the records
        assert_eq!(files, render(Generation::Dct4, &rollup(&lib), &lib).unwrap());
    }

    /// Another library's shard is the same six tables under its own folder, its files naming its flag; and an image
    /// platform is the census's own mapping, so DCT-3's is written and not lost (the hand table had no row).
    #[test]
    fn a_shard_is_its_library_s() {
        let mut r = image();
        r.platform = Platform::Dct3;
        r.dsp = None;
        // a DCT-3 image is taken as ARM code by its Thumb call pairs (`rollup::NOT_ARM_BELOW`)
        r.silicon.as_mut().unwrap().arch = Some(ArchCounts {
            thumb_bl: 40_000,
            arm_bx: 17,
            ..ArchCounts::default()
        });
        let lib = library(&r);
        let files = render(Generation::Dct3, &rollup(&lib), &lib).unwrap();
        assert!(
            files.keys().all(|k| k == "dct3.rs" || k.starts_with("dct3/")),
            "{:?}",
            files.keys()
        );
        assert!(
            files["dct3/silicon.rs"].contains(
                "platform: Some(ImagePlatform::Dct3), asic_ids: &[0x1052], core: None, level: Some(ArchLevel::V4t),"
            ),
            "{}",
            files["dct3/silicon.rs"]
        );
        for text in files.values() {
            assert!(
                text.contains(
                    "\n// The DCT-3 collection's shard: `ngfxe-fw census` and the generator take `--library dct3`.\n\n//! "
                ),
                "{text}"
            );
        }
        assert!(files["dct3.rs"].contains("    library: Generation::Dct3,\n"));
        assert!(files["dct3.rs"].contains("//! The DCT-3 collection's shard: its six tables"));
    }

    /// A record the row types do not hold is refused with its key: never dropped, clamped or written as another value.
    #[test]
    fn a_record_the_rows_cannot_hold_is_refused_by_name() {
        let key = digest('b');
        // a slot or a decryption outcome the kb does not name (the hand table wrote them as `Slot::Dsp` and
        // `Plain::Failed`): the line does not read, so no table is written from it
        let line = to_line(&image()).unwrap();
        let packages = to_line(&package(&image())).unwrap() + "\n";
        for (word, other, says) in [
            (r#""slot":"adsp""#, r#""slot":"dsp9""#, "a DSP slot `dsp9`"),
            (
                r#""outcome":"supported""#,
                r#""outcome":"half""#,
                "decrypt outcome `half`",
            ),
        ] {
            assert!(line.contains(word), "{line}");
            let said = Library::read(&(line.replace(word, other) + "\n"), &packages).unwrap_err();
            assert!(said.starts_with("images: line 1: ") && said.contains(says), "{said}");
        }
        // no decryption outcome at all
        let mut r = image();
        r.decrypt = None;
        let said = refusal(Generation::Dct4, &r);
        assert!(
            said.contains(&format!("build {key}")) && said.contains("it states no Plain"),
            "{said}"
        );
        // an ASIC id that is no 16-bit id (it was dropped): a BB5 file's are eight bytes
        let mut r = image();
        r.container.as_mut().unwrap().asic_ids = vec!["4003192101002003".to_owned()];
        let said = refusal(Generation::Dct4, &r);
        assert!(
            said.contains(&format!("silicon set 0 (build {key})"))
                && said.contains("`4003192101002003` is no 16-bit id"),
            "{said}"
        );
        // a BB5 file's evidence the row has no field for
        let mut r = image();
        r.platform = Platform::Bb5;
        r.dsp = None;
        r.bb5 = Some(Box::new(Bb5Facts {
            soc_names: vec!["CHIPX".to_owned()],
            ..Bb5Facts::default()
        }));
        let said = refusal(Generation::Bb5, &r);
        assert!(said.contains("SoC and companion-chip names (`CHIPX`…)"), "{said}");
    }

    #[test]
    fn a_word_is_the_kb_s_value_of_that_name() {
        use ngfxe_fw_kb::census::{ArchLevel, CoreClass, Kind};

        use super::{typed, typed_or_none};
        // every value of the kb's types is written under its own name: the generator has no table to fall out of step
        for v in Kind::ALL {
            assert_eq!(
                typed("Kind", Kind::from_name, v.name()).unwrap(),
                format!("Kind::{v:?}")
            );
        }
        for v in CoreClass::ALL {
            assert_eq!(
                typed_or_none("CoreClass", CoreClass::from_name, v.name()).unwrap(),
                format!("Some(CoreClass::{v:?})")
            );
        }
        for v in ArchLevel::ALL {
            assert_eq!(
                typed_or_none("ArchLevel", ArchLevel::from_name, v.name()).unwrap(),
                format!("Some(ArchLevel::{v:?})")
            );
        }
        assert_eq!(typed_or_none("CoreClass", CoreClass::from_name, "").unwrap(), "None");
        assert_eq!(
            typed("CoreClass", CoreClass::from_name, "arm9-by-part").unwrap(),
            "CoreClass::Arm9ByPart",
            "a value's Rust name is its variant's"
        );
        // the census's words the kb's types lack: BB5's core class and DCT-3's
        for word in ["arm11", "not-arm"] {
            let said = format!(
                "{:#}",
                typed_or_none("CoreClass", CoreClass::from_name, word).unwrap_err()
            );
            assert!(said.contains(&format!("`{word}` is no `CoreClass`")), "{said}");
        }
    }
}
