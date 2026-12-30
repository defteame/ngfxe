// SPDX-License-Identifier: MPL-2.0

//! `gen ts` for the web core's protocol: what [`ngfxe_app_proto::typescript`] makes (`protocol.ts`, the tap rule's
//! cases, the options check's, the glass's and the texts', in `src/emulator/libs/app/ngfxe-core/src/generated/`) and the
//! feature flags' register (`ngfxe_app_model::flags::REGISTER`). `the_web_protocol_is_current` runs with the crate's tests and
//! writes nothing; `write_the_web_protocol`, ignored, writes the files. `cargo xtask gen ts [--check]` runs the pair
//! with the others.
//!
//! The folder's `firmware.json` is the catalogue's table and `firmware-tiku.json`, `firmware-wd2.json` and
//! `firmware-upp-omap1.json` the rows of the families being brought up, written by the catalogue's pair:
//! [`the_support_table_reads_as_the_protocols_type`] holds the types equal field for field. `key-faces.json`, every
//! phone's keys, is the catalogue's too: [`the_key_faces_read_as_the_protocols_face`].

use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::support::Support;
use ngfxe_app_proto::typescript::{
    FLAGS_REGISTER, GLASS_CASES, OPTIONS_CASES, PROTOCOL_TS, SMS_CASES, TAP_CASES, glass_cases, options_cases,
    protocol_ts, sms_cases, tap_cases,
};
use ngfxe_testkit::generated::Generator;

/// The firmware this ngfxe runs and builds, as the catalogue's pair writes it for the browser's page, and the models
/// of the families being brought up beside it.
const FIRMWARE: [&str; 4] = [
    "src/emulator/libs/app/ngfxe-core/src/generated/firmware.json",
    "src/emulator/libs/app/ngfxe-core/src/generated/firmware-tiku.json",
    "src/emulator/libs/app/ngfxe-core/src/generated/firmware-wd2.json",
    "src/emulator/libs/app/ngfxe-core/src/generated/firmware-upp-omap1.json",
];

/// One run of the pair: each file held to what the Rust types make.
fn run(mut g: Generator) {
    for (rel, text) in [
        (PROTOCOL_TS, protocol_ts()),
        (TAP_CASES, tap_cases()),
        (OPTIONS_CASES, options_cases()),
        (GLASS_CASES, glass_cases()),
        (SMS_CASES, sms_cases()),
        (FLAGS_REGISTER, ngfxe_app_model::flags::register_markdown()),
    ] {
        g.keep(rel, &text, "the Rust types make");
    }
    g.finish();
}

#[test]
fn the_web_protocol_is_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/: protocol.ts, tap-cases.json, options-cases.json, \
            glass-cases.json, sms-cases.json; and the flags' register"]
fn write_the_web_protocol() {
    run(Generator::write("ts"));
}

/// The catalogue's table as the protocol carries it: read as [`Support`] and written again, it is the same text, so the
/// catalogue's type (`ngfxe_catalogue::support`) and the protocol's agree field for field.
#[test]
fn the_support_table_reads_as_the_protocols_type() {
    for file in FIRMWARE {
        let text = ngfxe_testkit::golden::repo_file(file).expect("the generated table");
        let text = String::from_utf8(text).expect("the generated table is text");
        let back: Support = serde_json::from_str(&text).expect("the catalogue's table reads as the protocol's Support");
        let mut again = serde_json::to_string_pretty(&back).expect("the protocol's Support serialises");
        again.push('\n');
        assert!(
            again == text,
            "{file}: the catalogue's table (ngfxe_catalogue::support) and the protocol's (ngfxe_app_proto::support) \
             differ in a field"
        );
    }
}

/// The catalogue's file of every phone's keys spells them as the protocol does: read as a [`Face`] and written again,
/// each of a phone's fields is the same.
#[test]
fn the_key_faces_read_as_the_protocols_face() {
    let text = ngfxe_testkit::golden::repo_file("src/emulator/libs/app/ngfxe-core/src/generated/key-faces.json")
        .expect("the generated faces");
    let rows: Vec<serde_json::Map<String, serde_json::Value>> =
        serde_json::from_slice(&text).expect("a list of phones");
    for field in ["titles", "marks", "places", "nav", "poses", "typing"] {
        assert!(rows.iter().any(|r| r.contains_key(field)), "no phone with {field}");
    }
    for mut row in rows {
        let product = row.remove("product").expect("its product");
        row.insert("about".to_owned(), "".into());
        let face: Face = serde_json::from_value(row.clone().into()).unwrap_or_else(|e| panic!("{product}: {e}"));
        let again = serde_json::to_value(&face).expect("the protocol's Face serialises");
        for (field, v) in &row {
            assert_eq!(&again[field], v, "{product}: {field}");
        }
    }
}
