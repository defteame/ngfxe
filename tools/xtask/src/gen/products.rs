// SPDX-License-Identifier: MPL-2.0

//! `gen products [--check]`: the product list of each products crate, generated.
//!
//! For every `src/emulator/libs/phones/ngfxe-products-*`: each product is **one folder**, `src/products/<slug>/` — its
//! `mod.rs` (the product, its boards, pairings and builds), its `content.rs` (its verified builds' content caps) and
//! its `machine-digests.tsv` (its boards' pinned machine digests); or, for a sketch (never registered), one file
//! `src/products/<slug>.rs`. Its source declares `pub static PRODUCT: Product` exactly once, the module named by its
//! designator's slug (`ngfxe_catalogue::ids::slug`). The block between the markers in `src/lib.rs` (the `products`
//! module list, `PRODUCTS` and `MACHINE_DIGESTS`) is written from them, sorted by module name; `--check` (the fast
//! tier) fails when the block differs and changes nothing. The content-caps index is computed by the products crate
//! from `PRODUCTS` (`content::CAPS`), not written.

use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::util::generated::{Block, FileState, write_or_check};
use crate::util::lex::code_only;
use crate::util::report::Report;

/// A product folder's machine-digest pins: `board<TAB>16 hex digits` lines, `#` comments.
pub(crate) const PINS_FILE: &str = "machine-digests.tsv";

/// The block of a products crate's `src/lib.rs`: its begin marker says who writes it.
fn block() -> Block {
    Block::rust(
        "products",
        "`cargo xtask gen products` writes this block from src/products/; do not edit.",
    )
}

/// One product of a products crate, as its source spells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProductModule {
    /// Its module name: its designator's slug.
    pub(crate) name: String,
    /// Whether its folder pins its boards' machine digests (`<slug>/machine-digests.tsv`).
    pub(crate) pins: bool,
}

/// The block's text for a sorted module list, each line ending in `\n`.
pub(crate) fn render(modules: &[ProductModule]) -> String {
    let mut s = String::new();
    s.push_str("pub mod products {\n");
    s.push_str(
        "    //! The products of this family, one module each: a folder (`src/products/<slug>/`), or a file where nothing \
         is\n    //! beside it (a sketch).\n",
    );
    for m in modules {
        s.push_str(&format!("    pub mod {};\n", m.name));
    }
    s.push_str("}\n\n");
    s.push_str("/// Every product of this family, sorted by module name.\n");
    s.push_str("#[rustfmt::skip]\n");
    s.push_str("pub static PRODUCTS: &[&Product] = &[\n");
    for m in modules {
        s.push_str(&format!("    &products::{}::PRODUCT,\n", m.name));
    }
    s.push_str("];\n\n");
    s.push_str(
        "/// Every product's boards' machine digests, pinned in its folder (`src/products/<slug>/machine-digests.tsv`), \
         sorted\n/// by module name: what `Family::machine_digests` carries to the catalogue.\n",
    );
    s.push_str("#[rustfmt::skip]\n");
    s.push_str("pub static MACHINE_DIGESTS: &[ngfxe_desc::DigestPins] = &[\n");
    for m in modules.iter().filter(|m| m.pins) {
        s.push_str(&format!(
            "    ngfxe_desc::DigestPins::recorded(include_str!(\"products/{}/{PINS_FILE}\")),\n",
            m.name
        ));
    }
    s.push_str("];\n");
    s
}

/// Whether a product source declares `pub static PRODUCT: Product` exactly once (in code, not a comment or string).
fn declares_product(src: &str) -> usize {
    let flat = code_only(src).split_whitespace().collect::<Vec<_>>().join(" ");
    flat.matches("pub static PRODUCT: Product =").count()
}

/// The designator a product file's `PRODUCT` names: the first `designator` field after its declaration, as rustfmt
/// writes it (`pub static PRODUCT: Product = Product {` … `designator: "RH-20",`).
fn product_designator(src: &str) -> Option<&str> {
    let decl = src.find("pub static PRODUCT: Product = Product {")?;
    let rest = src.get(decl..)?;
    let field = "designator: \"";
    let start = rest.find(field)? + field.len();
    let len = rest.get(start..)?.find('"')?;
    rest.get(start..start + len)
}

pub(crate) fn is_module_name(s: &str) -> bool {
    s.bytes().next().is_some_and(|c| c.is_ascii_lowercase())
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// The product modules of one products crate, sorted; a malformed product folder or file is a finding.
pub(crate) fn product_modules(dir: &Path, name: &str, r: &mut Report) -> Result<Vec<ProductModule>> {
    let products_dir = dir.join("src/products");
    let mut modules: Vec<ProductModule> = Vec::new();
    if !products_dir.is_dir() {
        return Ok(modules);
    }
    for e in std::fs::read_dir(&products_dir)? {
        let p = e?.path();
        let file = p
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        // a folder `<slug>/` with its `mod.rs`, or a file `<slug>.rs`
        let (stem, source, pins) = if p.is_dir() {
            let source = p.join("mod.rs");
            if !source.is_file() {
                r.fail(format!(
                    "{name}: src/products/{file}/: a product folder holds its product in `mod.rs`"
                ));
                continue;
            }
            (file.clone(), source, p.join(PINS_FILE).is_file())
        } else if let Some(stem) = file.strip_suffix(".rs") {
            (stem.to_owned(), p.clone(), false)
        } else {
            continue;
        };
        let at = if p.is_dir() {
            format!("src/products/{stem}/mod.rs")
        } else {
            format!("src/products/{stem}.rs")
        };
        if !is_module_name(&stem) {
            r.fail(format!("{name}: {at}: not a module name (lowercase, digits, _)"));
            continue;
        }
        if modules.iter().any(|m| m.name == stem) {
            r.fail(format!(
                "{name}: src/products/{stem}: the product is both a folder and a file; a product is one folder"
            ));
            continue;
        }
        let src = std::fs::read_to_string(&source).with_context(|| format!("cannot read {}", source.display()))?;
        match declares_product(&src) {
            1 => match product_designator(&src) {
                Some(d) if ngfxe_catalogue::ids::slug(d) == stem => modules.push(ProductModule { name: stem, pins }),
                Some(d) => r.fail(format!(
                    "{name}: {at}: `{d}`'s module is named by its slug, `{}`",
                    ngfxe_catalogue::ids::slug(d)
                )),
                None => r.fail(format!(
                    "{name}: {at}: `PRODUCT` names no `designator` (`Product {{ designator: \"…\", …`)"
                )),
            },
            0 => r.fail(format!("{name}: {at} declares no `pub static PRODUCT: Product`")),
            n => r.fail(format!("{name}: {at} declares `PRODUCT` {n} times")),
        }
    }
    modules.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(modules)
}

/// Writes (or with `check`, verifies) one products crate's block.
fn one_crate(dir: &Path, check: bool, r: &mut Report) -> Result<()> {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let modules = product_modules(dir, &name, r)?;
    let lib_path = dir.join("src/lib.rs");
    let lib = std::fs::read_to_string(&lib_path).with_context(|| format!("cannot read {}", lib_path.display()))?;
    let fresh = match block().splice(&lib, &render(&modules)) {
        Ok(s) => s,
        Err(e) => {
            r.fail(format!("{name}: src/lib.rs: {e}"));
            return Ok(());
        }
    };
    match write_or_check(&lib_path, &fresh, check)? {
        FileState::Current => r.note(format!("{name}: {} product(s), up to date", modules.len())),
        FileState::Stale | FileState::Missing => r.fail(format!(
            "{name}: src/lib.rs's product list is stale: run `cargo xtask gen products`"
        )),
        FileState::Written => r.note(format!("{name}: {} product(s), written", modules.len())),
    }
    Ok(())
}

/// Where the products crates live, and the prefix of their names.
pub(crate) const PRODUCTS_DIR: &str = "src/emulator/libs/phones";
/// See [`PRODUCTS_DIR`].
pub(crate) const PRODUCTS_PREFIX: &str = "ngfxe-products-";

/// Generates (or with `check`, verifies) the block of every products crate.
pub(crate) fn run(root: &Path, check: bool) -> Result<Report> {
    let mut r = Report::new(if check { "gen products --check" } else { "gen products" });
    let catalogue = root.join(PRODUCTS_DIR);
    let mut crates: Vec<_> = std::fs::read_dir(&catalogue)
        .with_context(|| format!("cannot list {}", catalogue.display()))?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(PRODUCTS_PREFIX))
        .map(|e| e.path())
        .collect();
    crates.sort();
    if crates.is_empty() {
        bail!("no {PRODUCTS_DIR}/{PRODUCTS_PREFIX}* crate");
    }
    for dir in crates {
        one_crate(&dir, check, &mut r)?;
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use ngfxe_testkit::scratch::TempDir;

    use super::{ProductModule, block, declares_product, product_designator, product_modules, render};
    use crate::util::report::Report;

    const LIB: &str = "//! x\n\nuse a::Product;\n\n// @generated begin products: `cargo xtask gen products` writes this \
                       block from src/products/; do not edit.\npub mod products {}\n// @generated end \
                       products\n\npub static FAMILY: u8 = 0;\n";

    fn module(name: &str, pins: bool) -> ProductModule {
        ProductModule {
            name: name.to_owned(),
            pins,
        }
    }

    #[test]
    fn splices_and_detects_staleness() {
        let splice = |lib: &str, text: &str| block().splice(lib, text);
        let text = render(&[module("aa10", true), module("bb20", false)]);
        let fresh = splice(LIB, &text).expect("markers");
        assert!(fresh.starts_with("//! x\n\nuse a::Product;\n\n// @generated begin products: `cargo xtask"));
        assert!(fresh.contains("do not edit.\npub mod products {\n    //! The products"));
        assert!(fresh.contains("    pub mod aa10;\n    pub mod bb20;\n"));
        assert!(fresh.contains("    &products::aa10::PRODUCT,\n    &products::bb20::PRODUCT,\n];\n"));
        // the pins of the folder that has them, and only those
        assert!(fresh.contains(
            "pub static MACHINE_DIGESTS: &[ngfxe_desc::DigestPins] = &[\n    \
             ngfxe_desc::DigestPins::recorded(include_str!(\"products/aa10/machine-digests.tsv\")),\n];\n"
        ));
        assert!(fresh.ends_with("];\n// @generated end products\n\npub static FAMILY: u8 = 0;\n"));
        // idempotent: a fresh file splices to itself; a file with a module missing does not
        assert_eq!(splice(&fresh, &text).expect("markers"), fresh);
        let short = splice(&fresh, &render(&[module("aa10", true)])).expect("markers");
        assert_ne!(short, fresh);
        assert!(splice("no markers", &text).is_err());
    }

    #[test]
    fn a_module_is_named_by_its_designator_s_slug() {
        let src = "static A: Board = Board { designator: \"XX-1\" };\npub static PRODUCT: Product = Product {\n    \
                   designator: \"AB-12\",\n    names: &[],\n};\n";
        assert_eq!(product_designator(src), Some("AB-12"));
        assert_eq!(ngfxe_catalogue::ids::slug("AB-12"), "ab12");
        assert_eq!(product_designator("pub static PRODUCT: Product = P;"), None);
    }

    #[test]
    fn product_declarations() {
        assert_eq!(declares_product("pub static PRODUCT: Product = Product { };"), 1);
        assert_eq!(
            declares_product("// pub static PRODUCT: Product = x;\nconst A: u8 = 0;"),
            0
        );
        assert_eq!(
            declares_product("pub static PRODUCT:\n    Product = P;\npub static PRODUCT: Product = P;"),
            2
        );
    }

    /// A product is a folder with its `mod.rs` (and its pins beside it), or a file; a folder without `mod.rs`, a
    /// product spelled both ways and a module not named by its designator's slug are findings.
    #[test]
    fn a_product_is_a_folder_or_a_file() {
        let scratch = TempDir::new("gen-products").unwrap();
        let dir = scratch.path();
        let products = dir.join("src/products");
        let product = |d: &str| format!("pub static PRODUCT: Product = Product {{\n    designator: \"{d}\",\n}};\n");
        let write = |rel: &str, text: &str| {
            let p = products.join(rel);
            std::fs::create_dir_all(p.parent().expect("a parent")).expect("a folder");
            std::fs::write(p, text).expect("written");
        };
        write("xx7/mod.rs", &product("XX-7"));
        write("xx7/machine-digests.tsv", "xx7-r1\t0000000000000000\n");
        write("xx8/mod.rs", &product("XX-8"));
        write("xx9.rs", &product("XX-9"));
        let mut r = Report::new("t");
        let got = product_modules(dir, "c", &mut r).expect("read");
        assert!(r.failures.is_empty(), "{:?}", r.failures);
        assert_eq!(got, [module("xx7", true), module("xx8", false), module("xx9", false)]);
        // the findings
        write("xx9/mod.rs", &product("XX-9"));
        std::fs::create_dir_all(products.join("empty")).expect("a folder");
        write("ab1/mod.rs", &product("XX-1"));
        let mut r = Report::new("t");
        let got = product_modules(dir, "c", &mut r).expect("read");
        assert_eq!(got.len(), 3, "{got:?}");
        let words = r.failures.join("\n");
        assert!(
            words.contains("src/products/empty/: a product folder holds its product in `mod.rs`"),
            "{words}"
        );
        assert!(
            words.contains("src/products/xx9: the product is both a folder and a file"),
            "{words}"
        );
        assert!(
            words.contains("src/products/ab1/mod.rs: `XX-1`'s module is named by its slug, `xx1`"),
            "{words}"
        );
    }
}
