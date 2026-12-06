// SPDX-License-Identifier: MPL-2.0

//! The catalog browser's generated files on a copy of the facts: `catalog gen` writes them, and `catalog check` finds
//! each one stale once it is edited or gone.

mod common;

/// The browser's files `catalog gen` writes.
const FILES: &[&str] = &[
    "src/product-catalog/apps/ngfxe-catalog-browser/src/model/generated/schema.ts",
    "src/product-catalog/apps/ngfxe-catalog-browser/test/yaml-cases.json",
    "src/product-catalog/apps/ngfxe-catalog-browser/test/schema-cases.json",
];

#[test]
fn a_stale_browser_file_fails_the_check() {
    let (scratch, images) = common::scratch_catalog("catalog-browser-files");
    let root = scratch.path();
    let run = |check| ngfxe_catalog_facts::run(root, &images, check).expect("runs");
    let written = run(false);
    assert!(written.ok(), "{written}");
    let all_stale = |what: &str| {
        let r = run(true);
        for file in FILES {
            let said = format!("{file} is stale");
            assert!(r.failures.iter().any(|f| f.starts_with(&said)), "{file} {what}: {r}");
        }
    };
    for file in FILES {
        let path = root.join(file);
        let fresh = std::fs::read_to_string(&path).expect("written");
        std::fs::write(&path, format!("{fresh}\n")).expect("edit");
    }
    all_stale("edited");
    for file in FILES {
        std::fs::remove_file(root.join(file)).expect("remove");
    }
    all_stale("gone");
}
