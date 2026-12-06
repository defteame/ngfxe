// SPDX-License-Identifier: MPL-2.0

//! The LLE module links with a growable function table: on wasm32 with `dsp-lle` the translator's browser executor puts
//! every module of blocks it compiles into this module's table, growing it (`ngfxe_xlat_wasm::js`); otherwise lld fixes
//! the table's maximum at its initial size. (The built-in skins' table is `ngfxe-app-shell`'s build script's.)

#![allow(
    clippy::disallowed_methods,
    reason = "a build script: it reads cargo's environment (the core's own code touches none)"
)]

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|a| a == "wasm32")
        && std::env::var_os("CARGO_FEATURE_DSP_LLE").is_some()
    {
        println!("cargo::rustc-link-arg-bins=--growable-table");
    }
}
