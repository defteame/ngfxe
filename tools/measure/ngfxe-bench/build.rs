// SPDX-License-Identifier: MPL-2.0

//! The bench's wasm module with LLE mode links with a growable function table (`--growable-table`): the machine's own
//! DSP translator there is the browser executor, which grows the table for every module of blocks it instantiates
//! (`ngfxe_xlat_wasm::js`, as the web core's LLE module); lld fixes the table's maximum at its initial size otherwise.

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_macros,
    reason = "a build script: it reads cargo's environment (the target, the features) and tells cargo (its standard \
              output)"
)]

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|a| a == "wasm32")
        && std::env::var_os("CARGO_FEATURE_DSP_LLE").is_some()
    {
        println!("cargo::rustc-link-arg-bins=--growable-table");
    }
}
