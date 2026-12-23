// SPDX-License-Identifier: MPL-2.0

//! Sets `cfg(mcu_xlat)` where the node has an executor for the MCU's blocks, by the same conditions as the manifest's
//! target tables: `xlat-native` on any target but wasm32, `mcu-xlat-wasm` in the browser. There the node compiles the
//! translator (`src/mcu_xlat.rs`); elsewhere its stand-in (`src/mcu_xlat_none.rs`).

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
    let browser = wasm32 && target("OS") == "unknown" && feature("MCU_XLAT_WASM");
    if native || browser {
        println!("cargo::rustc-cfg=mcu_xlat");
    }
}
