// SPDX-License-Identifier: MPL-2.0

//! The harness's module on wasm32 links with a growable function table (`--growable-table`): the translator's browser
//! executor grows the table for every module of blocks it instantiates (`ngfxe_xlat_wasm::js`); lld fixes the
//! table's maximum at its initial size otherwise.

#![allow(
    clippy::disallowed_methods,
    reason = "a build script: it reads cargo's environment (the target)"
)]

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|a| a == "wasm32") {
        println!("cargo::rustc-link-arg-bins=--growable-table");
    }
}
