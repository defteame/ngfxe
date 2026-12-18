// SPDX-License-Identifier: MPL-2.0

//! Sets `cfg(mcu_xlat)` and `cfg(dsp_xlat)` where the node has an executor for the MCU's and the DSPs' blocks, by the same
//! conditions as the manifest's target tables: `xlat-native` on any target but wasm32, `mcu-xlat-wasm` and `xlat-wasm` in
//! the browser. There the node compiles the translators (`src/mcu_xlat.rs`, `src/dsp_xlat.rs`); elsewhere the stand-ins
//! (`src/mcu_xlat_none.rs`, `src/dsp_xlat_none.rs`). This is the package's build script, not the builder (`src/build.rs`).

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_macros,
    reason = "a build script: it reads cargo's environment and speaks to cargo by printing (the node's own code \
              touches neither)"
)]

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(mcu_xlat)");
    println!("cargo::rustc-check-cfg=cfg(dsp_xlat)");
    let feature = |name: &str| std::env::var_os(format!("CARGO_FEATURE_{name}")).is_some();
    let target = |key: &str| std::env::var(format!("CARGO_CFG_TARGET_{key}")).unwrap_or_default();
    let wasm32 = target("ARCH") == "wasm32";
    let native = feature("XLAT_NATIVE") && !wasm32;
    let browser = wasm32 && target("OS") == "unknown";
    if native || (browser && feature("MCU_XLAT_WASM")) {
        println!("cargo::rustc-cfg=mcu_xlat");
    }
    if native || (browser && feature("XLAT_WASM")) {
        println!("cargo::rustc-cfg=dsp_xlat");
    }
}
