// SPDX-License-Identifier: MPL-2.0

//! `gen ts`, the support table: the firmware this ngfxe runs and builds ([`ngfxe_catalogue::support::table`]) as the
//! browser's page reads it, held to `src/emulator/libs/app/ngfxe-core/src/generated/firmware.json` by this crate's own
//! tests, never by a program that links the catalogue. `the_support_table_is_current` runs with the crate's tests and
//! writes nothing; `write_the_support_table`, ignored, writes the file. `cargo xtask gen ts [--check]` runs the pair
//! with the rest of `gen ts`. The protocol crate's test checks that the file reads as the protocol's `Support`.

use ngfxe_testkit::generated::Generator;

/// The firmware this ngfxe runs and builds: the catalogue's table, for the browser's page.
const FIRMWARE: &str = "src/emulator/libs/app/ngfxe-core/src/generated/firmware.json";

/// The table as its file's text: JSON, pretty-printed, a line feed at its end.
fn firmware_json() -> String {
    let mut text = serde_json::to_string_pretty(&ngfxe_catalogue::support::table()).expect("the table serialises");
    text.push('\n');
    text
}

/// One run of the pair: the file held to what the catalogue makes.
fn run(mut g: Generator) {
    g.keep(FIRMWARE, &firmware_json(), "the Rust types make");
    g.finish();
}

#[test]
fn the_support_table_is_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/firmware.json"]
fn write_the_support_table() {
    run(Generator::write("ts"));
}
