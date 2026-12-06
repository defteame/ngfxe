// SPDX-License-Identifier: MPL-2.0

//! The catalog browser in a real browser (`src/product-catalog/apps/ngfxe-catalog-browser`): its page built with
//! Vite, then its end-to-end walk (`test/e2e.mjs`) in headless Chrome over the test catalog, with a mouse, then a
//! finger. The walk starts its own servers on free ports; it never reads the catalog's data or Nokia's pictures.
//!
//! | Test | What |
//! |---|---|
//! | `the_catalog_browser_walks_its_journeys` | the lists (facets, chips, the query box, groups, sorts, the gallery, the timeline, the side panel), Back with the scroll kept, a product type, an item, the comparison and Select, a second tab following it, a file edit shown without a reload, the server stopped and back, a phone's pages; then a phone's window under a finger; each run ending with its console and requests |
//!
//! It skips loudly without Node (`NGFXE_NODE`) or Chrome (`NGFXE_CHROME`, else Chrome for Testing in the puppeteer
//! cache, else an installed one; always with a throw-away profile).

use std::process::Command;

use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::trial::say;
use ngfxe_tests::web::chrome_or_skip;
use ngfxe_tests::web::node_or_skip;

#[test]
#[ignore = "gate: in the browser (cargo xtask validate --tier default)"]
fn the_catalog_browser_walks_its_journeys() {
    let test = "the_catalog_browser_walks_its_journeys";
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    let app = repo_root().join("src/product-catalog/apps/ngfxe-catalog-browser");
    let build = Command::new(&node)
        .arg(repo_root().join("node_modules/vite/bin/vite.js"))
        .args(["build", "--logLevel", "warn"])
        .current_dir(&app)
        .output()
        .expect("node runs");
    assert!(
        build.status.success(),
        "the page's build failed (the workspace's packages: `npm ci` at the root): {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let out = Command::new(&node)
        .arg("test/e2e.mjs")
        .current_dir(&app)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let steps: Vec<serde_json::Value> = text
        .lines()
        .filter(|l| l.starts_with('{'))
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect();
    for s in &steps {
        say(&format!("{test}: {s}"));
    }
    let failed: Vec<&serde_json::Value> = steps.iter().filter(|s| s["ok"] != true).collect();
    assert!(
        out.status.success() && failed.is_empty() && !steps.is_empty(),
        "{} step(s) failed: {failed:?}; stderr {}",
        failed.len(),
        String::from_utf8_lossy(&out.stderr)
    );
}
