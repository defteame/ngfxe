// SPDX-License-Identifier: MPL-2.0

//! `gen ts`, a desktop program's own updates as its page sees them: what [`ngfxe_update::typescript`] makes
//! (`update.ts`), held to the file in `src/shared/libs/host/ngfxe-host-web/src/generated/` by this crate's own tests,
//! never by a program that links the crate. `the_update_types_are_current` runs with the crate's tests and writes
//! nothing; `write_the_update_types`, ignored, writes the file. `cargo xtask gen ts [--check]` runs the pair with the
//! others of `gen ts`.

use ngfxe_testkit::generated::Generator;
use ngfxe_update::typescript::{UPDATE_TS, update_ts};

/// One run of the pair: the file held to what the Rust types make.
fn run(mut g: Generator) {
    g.keep(UPDATE_TS, &update_ts(), "the Rust types make");
    g.finish();
}

#[test]
fn the_update_types_are_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/shared/libs/host/ngfxe-host-web/src/generated/update.ts"]
fn write_the_update_types() {
    run(Generator::write("ts"));
}
