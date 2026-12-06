// SPDX-License-Identifier: MPL-2.0

//! `gen ts`, the firmware studio's protocol: what [`ngfxe_fw_proto::typescript`] makes (`studio.ts`), held to the file of
//! `src/firmware-tools/libs/facade/ngfxe-fw-studio-client/src/generated/` by this crate's own tests, never by a program
//! that links the crate. `the_studio_protocol_is_current` runs with the crate's tests and writes nothing;
//! `write_the_studio_protocol`, ignored, writes the file. `cargo xtask gen ts [--check]` runs the pair with the others of
//! `gen ts`.

use ngfxe_fw_proto::typescript::{STUDIO_TS, studio_ts};
use ngfxe_testkit::generated::Generator;

/// One run of the pair: the file held to what the Rust types make.
fn run(mut g: Generator) {
    g.keep(STUDIO_TS, &studio_ts(), "the Rust types make");
    g.finish();
}

#[test]
fn the_studio_protocol_is_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/firmware-tools/libs/facade/ngfxe-fw-studio-client/src/generated/studio.ts"]
fn write_the_studio_protocol() {
    run(Generator::write("ts"));
}
