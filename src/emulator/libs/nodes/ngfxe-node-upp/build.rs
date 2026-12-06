// SPDX-License-Identifier: MPL-2.0

//! Sets `cfg(mcu_xlat)` where the node has an executor for the MCU's blocks: `xlat-native` on any target but wasm32,
//! `mcu-xlat-wasm` on `wasm32-unknown-unknown`, in step with the manifest's target tables for `ngfxe-xlat-native` and
//! `ngfxe-xlat-wasm`. There the node compiles the translator (`src/mcu_xlat.rs`) and the helpers only it calls;
//! elsewhere the stand-in (`src/mcu_xlat_none.rs`). This is the package's build script, not the builder
//! (`src/build.rs`).

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_macros,
    reason = "a build script: it reads cargo's environment and speaks to cargo by printing (the node's own code \
              touches neither)"
)]

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(mcu_xlat)");
    let feature = |name: &str| std::env::var_os(format!("CARGO_FEATURE_{name}")).is_some();
    let target = |key: &str| std::env::var(format!("CARGO_CFG_TARGET_{key}")).unwrap_or_default();
    let wasm32 = target("ARCH") == "wasm32";
    let native = feature("XLAT_NATIVE") && !wasm32;
    let browser = feature("MCU_XLAT_WASM") && wasm32 && target("OS") == "unknown";
    if native || browser {
        println!("cargo::rustc-cfg=mcu_xlat");
    }
}
