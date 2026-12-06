// SPDX-License-Identifier: MPL-2.0

//! The web build's modules, a row each in [`MODULES`]: package, profile, features, name, words and budget. Every
//! budget is the measured size given in its doc + 10 %, to the next thousand (the budget rule, module docs of `web`).

use super::wasm_build::Module;

/// One of the web build's modules: the module, and what `size` holds it to and says of it.
pub(crate) struct Shipped {
    pub(crate) module: Module,
    /// What `size`'s line and the gate's notes call it.
    pub(super) label: &'static str,
    /// Its budget's key in `sizes.json`, `_br` after it.
    pub(super) key: &'static str,
    /// Its budget, B brotli (the constant's notes say how it was set).
    pub(super) budget_br: u64,
    /// Whose budget `size`'s line says it is: `the` (the machine module's), or `its own`.
    pub(super) whose: &'static str,
    /// The words that close `size`'s line: when the module loads.
    pub(super) why: &'static str,
    /// Where the module's glue goes, from the repository's root: the `wasm/` of the client that imports it, beside the
    /// module's committed declarations (`<out_name>.d.ts`, which the web build holds to its exports: `super::dts`).
    pub(super) wasm_dir: &'static str,
}

/// The modules `build` makes (module docs of `web`), in the order `size`, `sizes.json` and the gate's notes read them.
pub(crate) const MODULES: [Shipped; 8] = [
    Shipped {
        module: Module {
            package: "ngfxe-app-driver",
            bin: "ngfxe-web-core",
            features: &[],
            profile: "wasm-machine",
            out_name: CORE_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the machine module",
        key: "machine",
        budget_br: MACHINE_BUDGET_BR,
        whose: "the",
        why: "loaded when a page runs a phone",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-web-pc",
            bin: "ngfxe-web-pc",
            features: &[],
            profile: "wasm-machine",
            out_name: PC_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the PC module",
        key: "pc",
        budget_br: PC_BUDGET_BR,
        whose: "its own",
        why: "loaded when a page first installs content",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-web-sounds",
            bin: "ngfxe-web-sounds",
            features: &[],
            profile: "wasm-machine",
            out_name: SOUNDS_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the sounds module",
        key: "sounds",
        budget_br: SOUNDS_BUDGET_BR,
        whose: "its own",
        why: "loaded when a phone first needs a built-in sound decoded",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-app-driver",
            bin: "ngfxe-web-core",
            features: LLE_FEATURES,
            profile: "wasm-machine",
            out_name: LLE_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the LLE module",
        key: "lle",
        budget_br: LLE_BUDGET_BR,
        whose: "its own",
        why: "loaded instead of the machine module when a visitor picks the phone's own DSP code",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-web-factory",
            bin: "ngfxe-web-factory",
            features: &[],
            profile: "wasm-machine",
            out_name: FACTORY_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the factory module",
        key: "factory",
        budget_br: FACTORY_BUDGET_BR,
        whose: "its own",
        why: "run in a worker of its own when a page builds a firmware image",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-web-factory",
            bin: "ngfxe-web-factory",
            features: FACTORY_LLE_FEATURES,
            profile: "wasm-machine",
            out_name: FACTORY_LLE_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the factory's LLE module",
        key: "factory_lle",
        budget_br: FACTORY_LLE_BUDGET_BR,
        whose: "its own",
        why: "loaded instead of the factory module for a build whose factory boots the DSP's own code",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-fw-studio",
            bin: "ngfxe-fw-studio",
            features: STUDIO_FEATURES,
            profile: "wasm-ui",
            out_name: STUDIO_OUT,
            opt_level: "-Oz",
            strip: true,
        },
        label: "the studio's core module",
        key: "studio",
        budget_br: STUDIO_BUDGET_BR,
        whose: "its own",
        why: "the firmware studio's core, in the studio worker",
        wasm_dir: STUDIO_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-fw-studio",
            bin: "ngfxe-fw-studio-worker",
            features: STUDIO_ENGINE_FEATURES,
            profile: "wasm-machine",
            out_name: STUDIO_ENGINE_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the studio's engine module",
        key: "studio_engine",
        budget_br: STUDIO_ENGINE_BUDGET_BR,
        whose: "its own",
        why: "the tools' engine, in a worker the studio's core starts",
        wasm_dir: STUDIO_WASM_DIR,
    },
];

/// The web core's module's name (`ngfxe_web_core.js`, `ngfxe_web_core_bg.wasm`).
pub(crate) const CORE_OUT: &str = "ngfxe_web_core";
/// The PC module's name (`ngfxe_web_pc.js`, `ngfxe_web_pc_bg.wasm`).
const PC_OUT: &str = "ngfxe_web_pc";
/// The sounds module's name (`ngfxe_web_sounds.js`, `ngfxe_web_sounds_bg.wasm`).
const SOUNDS_OUT: &str = "ngfxe_web_sounds";
/// The LLE module's name (`ngfxe_web_core_lle.js`, `ngfxe_web_core_lle_bg.wasm`).
const LLE_OUT: &str = "ngfxe_web_core_lle";
/// The factory module's name (`ngfxe_web_factory.js`, `ngfxe_web_factory_bg.wasm`).
const FACTORY_OUT: &str = "ngfxe_web_factory";
/// The factory's LLE module's name (`ngfxe_web_factory_lle.js`, `ngfxe_web_factory_lle_bg.wasm`).
const FACTORY_LLE_OUT: &str = "ngfxe_web_factory_lle";
/// What cargo is given for the factory's LLE module: the factory package's feature that turns LLE mode on (its
/// `Cargo.toml`: the session's `dsp-lle`, the DSP's code interpreted).
pub(super) const FACTORY_LLE_FEATURES: &[&str] = &["--features", "dsp-lle"];
/// The firmware studio's core module's name: the core loop over the model, in the studio worker; no engine.
const STUDIO_OUT: &str = "ngfxe_fw_studio";
/// The firmware studio's engine module's name: the tools' dispatcher over the browser's `File`s, in a worker of the core.
const STUDIO_ENGINE_OUT: &str = "ngfxe_fw_studio_worker";
/// What cargo is given for the studio's core module: no engine, no window (the desktop program's `shell`).
pub(super) const STUDIO_FEATURES: &[&str] = &["--no-default-features"];
/// What cargo is given for the studio's engine module: the engine alone.
pub(super) const STUDIO_ENGINE_FEATURES: &[&str] = &["--no-default-features", "--features", "engine"];
/// What cargo is given for the LLE module: the web core's feature that turns LLE mode on (its `Cargo.toml`).
pub(super) const LLE_FEATURES: &[&str] = &["--features", "dsp-lle"];
/// Where `@ngfxe/core` finds the emulator's modules (the core's, the PC's, the sounds', the factory's), from the
/// repository's root.
pub(crate) const CORE_WASM_DIR: &str = "src/emulator/libs/app/ngfxe-core/wasm";
/// Where `@ngfxe/fw-studio-client` finds the firmware studio's two modules, from the repository's root.
const STUDIO_WASM_DIR: &str = "src/firmware-tools/libs/facade/ngfxe-fw-studio-client/wasm";

/// The machine module's budget by the budget rule (module docs of `web`): 1,413,833 B brotli after `wasm-opt` (133).
const MACHINE_BUDGET_BR: u64 = 1_556_000;
/// The PC module's budget: 180,999 B brotli after `wasm-opt -O3` (133).
const PC_BUDGET_BR: u64 = 200_000;
/// The sounds module's budget: 108,923 B brotli after `wasm-opt -O3` (133).
const SOUNDS_BUDGET_BR: u64 = 120_000;
/// The LLE module's budget: 1,955,697 B brotli after `wasm-opt` (133).
const LLE_BUDGET_BR: u64 = 2_152_000;
/// The factory module's budget: 1,189,137 B brotli before `wasm-opt`.
const FACTORY_BUDGET_BR: u64 = 1_309_000;
/// The factory's LLE module's budget: 1,537,748 B brotli.
const FACTORY_LLE_BUDGET_BR: u64 = 1_692_000;
/// The firmware studio's core module's budget: 142,116 B brotli after `wasm-opt -Oz` (133).
const STUDIO_BUDGET_BR: u64 = 157_000;
/// The firmware studio's engine module's budget: 440,304 B brotli after `wasm-opt -O3` (133).
const STUDIO_ENGINE_BUDGET_BR: u64 = 485_000;
