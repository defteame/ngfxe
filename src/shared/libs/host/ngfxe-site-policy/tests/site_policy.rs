// SPDX-License-Identifier: MPL-2.0

//! `gen ts`, the site's header policy for the pages' own servers: this crate's policy ([`base_headers`] with [`CSP`]
//! and [`PATH_HEADERS`]) held as JSON in `src/shared/libs/host/ngfxe-host-web/src/generated/site-policy.json`, which
//! the two pages' Vite configurations read for `npm run dev` and a package's own `vite preview`. The root's
//! `npm run preview`, nginx and the hosted site send the built site's `_headers`, which the render writes from the same
//! constants. `the_site_policy_is_current` runs with the crate's tests and writes nothing; `write_the_site_policy`,
//! ignored, writes the file. `cargo xtask gen ts [--check]` runs the pair with the others of `gen ts`.

use ngfxe_site_policy::{CSP, PATH_HEADERS, base_headers};
use ngfxe_testkit::generated::Generator;

/// The pages' policy.
const SITE_POLICY: &str = "src/shared/libs/host/ngfxe-host-web/src/generated/site-policy.json";

/// The file's text: the CSP apart (the dev server's own client is an inline script, which it would refuse), the
/// other headers every answer carries, the paths that carry one more.
fn policy() -> String {
    let headers: serde_json::Map<String, serde_json::Value> = base_headers(CSP)
        .iter()
        .filter(|(name, _)| *name != "Content-Security-Policy")
        .map(|(name, value)| ((*name).to_owned(), serde_json::Value::from(*value)))
        .collect();
    let paths: Vec<serde_json::Value> = PATH_HEADERS
        .iter()
        .map(|(path, name, value)| serde_json::json!({ "path": path, "name": name, "value": value }))
        .collect();
    let doc = serde_json::json!({
        "schema": "ngfxe.site-policy/1",
        "csp": CSP,
        "headers": headers,
        "paths": paths,
    });
    format!("{}\n", serde_json::to_string_pretty(&doc).expect("JSON"))
}

/// One run of the pair: the file held to the policy.
fn run(mut g: Generator) {
    g.keep(SITE_POLICY, &policy(), "the site's policy makes");
    g.finish();
}

#[test]
fn the_site_policy_is_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/shared/libs/host/ngfxe-host-web/src/generated/site-policy.json"]
fn write_the_site_policy() {
    run(Generator::write("ts"));
}
