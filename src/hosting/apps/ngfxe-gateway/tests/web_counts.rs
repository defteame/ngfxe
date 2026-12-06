// SPDX-License-Identifier: MPL-2.0

//! `gen ts`'s pair for the app's opt-in counts: `contract.json`'s `counts` (the route, the wire, each family's keys,
//! the models it names, the bounds and the rate) held as JSON to
//! `src/emulator/libs/app/ngfxe-core/src/generated/counts.json`, which the web app reads, so it sends no key the gateway
//! does not take and names a model only where the gateway lists it (another is `other`). The same pair writes
//! `generated/diag.json` beside it: the diagnostics as this gateway reads them (`contract.json`'s `diag` and each kind's
//! fields from `src/diag.rs`), for the development shape's collector. `the_counts_contract_is_current` runs with the
//! crate's tests and writes nothing; `write_the_counts_contract`, ignored, writes the files. `cargo xtask gen ts
//! [--check]` runs the pair with the others.

use ngfxe_testkit::generated::Generator;

/// The app's file.
const COUNTS: &str = "src/emulator/libs/app/ngfxe-core/src/generated/counts.json";

/// The file's text: the contract's counts, without its prose.
fn counts() -> String {
    let contract: serde_json::Value = serde_json::from_str(include_str!("../contract.json")).expect("the contract");
    let c = &contract["counts"];
    let doc = serde_json::json!({
        "schema": "ngfxe.counts/1",
        "path": c["path"],
        "wire": c["wire"],
        "content_type": "text/plain",
        "octets_max": c["octets_max"],
        "period_s_max": c["period_s_max"],
        "count_max": c["count_max"],
        "speed": c["speed"],
        "failures": c["failures"],
        "dsp": c["dsp"],
        "models": c["models"],
        "other": "other",
        "rate": c["rate"],
    });
    assert!(
        c["content_types"]
            .as_array()
            .is_some_and(|t| t.iter().any(|t| t == "text/plain")),
        "the gateway takes text/plain (no preflight: a hidden page's keepalive send goes)"
    );
    format!("{}\n", serde_json::to_string_pretty(&doc).expect("JSON"))
}

/// The app's file of the diagnostics' wire.
const DIAG: &str = "src/emulator/libs/app/ngfxe-core/src/generated/diag.json";

/// That file's text: the contract's facts and the gateway's own fields, kind by kind.
fn diag() -> String {
    let contract: serde_json::Value = serde_json::from_str(include_str!("../contract.json")).expect("the contract");
    let d = &contract["diag"];
    let doc = serde_json::json!({
        "schema": "ngfxe.diag/1",
        "path": d["path"],
        "wire": d["wire"],
        "content_type": "text/plain",
        "octets_max": d["octets_max"],
        "events_max": d["events_max"],
        "session_len": d["session_len"],
        "seq_max": d["seq_max"],
        "rate": d["rate"],
        "kinds": ngfxe_gateway::kinds_json(),
    });
    format!("{}\n", serde_json::to_string_pretty(&doc).expect("JSON"))
}

/// One run of the pair: the files held to the contract.
fn run(mut g: Generator) {
    g.keep(COUNTS, &counts(), "the gateway's contract makes");
    g.keep(DIAG, &diag(), "the gateway's contract and src/diag.rs make");
    g.finish();
}

#[test]
fn the_counts_contract_is_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/counts.json and diag.json"]
fn write_the_counts_contract() {
    run(Generator::write("ts"));
}
