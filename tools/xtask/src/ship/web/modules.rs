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
pub(crate) const MODULES: [Shipped; 16] = [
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
            features: PC_FEATURES,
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
            package: "ngfxe-web-files",
            bin: "ngfxe-web-files",
            features: &[],
            profile: "wasm-machine",
            out_name: FILES_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the files module",
        key: "files",
        budget_br: FILES_BUDGET_BR,
        whose: "its own",
        why: "run in a worker of its own when a page opens a phone's files",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-web-preview",
            bin: "ngfxe-web-preview",
            features: &[],
            profile: "wasm-ui",
            out_name: PREVIEW_OUT,
            opt_level: "-Oz",
            strip: true,
        },
        label: "the preview module",
        key: "preview",
        budget_br: PREVIEW_BUDGET_BR,
        whose: "its own",
        why: "run in a worker of its own when a page first shows a picture the browser has no decoder for",
        wasm_dir: PREVIEW_WASM_DIR,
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
    Shipped {
        module: Module {
            package: "ngfxe-app-driver",
            bin: "ngfxe-web-core",
            features: TIKU_FEATURES,
            profile: "wasm-machine",
            out_name: TIKU_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the TIKU machine module",
        key: "machine_tiku",
        budget_br: TIKU_BUDGET_BR,
        whose: "its own",
        why: "loaded instead of the machine module on a page that holds or makes a TIKU phone",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-web-factory",
            bin: "ngfxe-web-factory",
            features: FACTORY_TIKU_FEATURES,
            profile: "wasm-machine",
            out_name: FACTORY_TIKU_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the TIKU factory module",
        key: "factory_tiku",
        budget_br: FACTORY_TIKU_BUDGET_BR,
        whose: "its own",
        why: "run in the factory's worker for a TIKU build, or the files a page gives for one",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-app-driver",
            bin: "ngfxe-web-core",
            features: WD2_FEATURES,
            profile: "wasm-machine",
            out_name: WD2_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the WD2 machine module",
        key: "machine_wd2",
        budget_br: WD2_BUDGET_BR,
        whose: "its own",
        why: "loaded instead of the machine module on a page that holds or makes a WD2 phone",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-web-factory",
            bin: "ngfxe-web-factory",
            features: FACTORY_WD2_FEATURES,
            profile: "wasm-machine",
            out_name: FACTORY_WD2_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the WD2 factory module",
        key: "factory_wd2",
        budget_br: FACTORY_WD2_BUDGET_BR,
        whose: "its own",
        why: "run in the factory's worker for a WD2 build, or the files a page gives for one",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-app-driver",
            bin: "ngfxe-web-core",
            features: UPP_OMAP1_FEATURES,
            profile: "wasm-machine",
            out_name: UPP_OMAP1_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the UPP-OMAP1 machine module",
        key: "machine_upp_omap1",
        budget_br: UPP_OMAP1_BUDGET_BR,
        whose: "its own",
        why: "loaded instead of the machine module on a page that holds or makes a UPP-OMAP1 phone",
        wasm_dir: CORE_WASM_DIR,
    },
    Shipped {
        module: Module {
            package: "ngfxe-web-factory",
            bin: "ngfxe-web-factory",
            features: FACTORY_UPP_OMAP1_FEATURES,
            profile: "wasm-machine",
            out_name: FACTORY_UPP_OMAP1_OUT,
            opt_level: "-O3",
            strip: true,
        },
        label: "the UPP-OMAP1 factory module",
        key: "factory_upp_omap1",
        budget_br: FACTORY_UPP_OMAP1_BUDGET_BR,
        whose: "its own",
        why: "run in the factory's worker for a UPP-OMAP1 build, or the files a page gives for one",
        wasm_dir: CORE_WASM_DIR,
    },
];

/// The web core's module's name (`ngfxe_web_core.js`, `ngfxe_web_core_bg.wasm`).
pub(crate) const CORE_OUT: &str = "ngfxe_web_core";
/// The PC module's name (`ngfxe_web_pc.js`, `ngfxe_web_pc_bg.wasm`).
const PC_OUT: &str = "ngfxe_web_pc";
/// What cargo is given for the PC module: every family's content facts, as a page has one PC module whichever phone it runs.
pub(super) const PC_FEATURES: &[&str] = &["--features", "tiku,wd2,upp-omap1"];
/// The sounds module's name (`ngfxe_web_sounds.js`, `ngfxe_web_sounds_bg.wasm`).
const SOUNDS_OUT: &str = "ngfxe_web_sounds";
/// The files module's name (`ngfxe_web_files.js`, `ngfxe_web_files_bg.wasm`).
const FILES_OUT: &str = "ngfxe_web_files";
/// The preview module's name (`ngfxe_web_preview.js`, `ngfxe_web_preview_bg.wasm`).
const PREVIEW_OUT: &str = "ngfxe_web_preview";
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
/// The TIKU family's machine module's name (`ngfxe_web_machine_tiku.js`, `ngfxe_web_machine_tiku_bg.wasm`): named by
/// the family, as today's modules will be.
const TIKU_OUT: &str = "ngfxe_web_machine_tiku";
/// What cargo is given for the TIKU machine module: the LLE module's core with the family (its node crate through the
/// session, its images identified by the shell), so one core holds the whole library and runs every phone of either
/// family; a UPP visitor never loads it.
pub(super) const TIKU_FEATURES: &[&str] = &["--features", "tiku,dsp-lle"];
/// The TIKU family's factory module's name (`ngfxe_web_factory_tiku.js`, `ngfxe_web_factory_tiku_bg.wasm`).
const FACTORY_TIKU_OUT: &str = "ngfxe_web_factory_tiku";
/// What cargo is given for the TIKU factory module: the factory with the family (a TIKU package identified, its die
/// laid) and LLE mode (TIKU's DSP cores run their own code, interpreted, wherever its procedure boots the phone).
pub(super) const FACTORY_TIKU_FEATURES: &[&str] = &["--features", "tiku,dsp-lle"];
/// The WD2 family's machine module's name (`ngfxe_web_machine_wd2.js`, `ngfxe_web_machine_wd2_bg.wasm`).
const WD2_OUT: &str = "ngfxe_web_machine_wd2";
/// What cargo is given for the WD2 machine module: the LLE module's core with the family (its node crate and the tools'
/// facade its opener reads a die through, by the session; its dies identified by the shell), so one core holds the
/// whole library and runs every phone of today's family and this one; a UPP visitor never loads it.
pub(super) const WD2_FEATURES: &[&str] = &["--features", "wd2,dsp-lle"];
/// The WD2 family's factory module's name (`ngfxe_web_factory_wd2.js`, `ngfxe_web_factory_wd2_bg.wasm`).
const FACTORY_WD2_OUT: &str = "ngfxe_web_factory_wd2";
/// What cargo is given for the WD2 factory module: the factory with the family (a WD2 installer identified, its core
/// and variant laid as Phoenix flashes them) and LLE mode (WD2's DSP runs its own code, interpreted, where its procedure
/// boots the phone for its factory state and first boot).
pub(super) const FACTORY_WD2_FEATURES: &[&str] = &["--features", "wd2,dsp-lle"];
/// The UPP-OMAP1 family's machine module's name (`ngfxe_web_machine_upp_omap1.js`,
/// `ngfxe_web_machine_upp_omap1_bg.wasm`).
const UPP_OMAP1_OUT: &str = "ngfxe_web_machine_upp_omap1";
/// What cargo is given for the UPP-OMAP1 machine module: the LLE module's core with the family (its application
/// engine's node beside the UPP's, by the session's machine of two nodes), so one core holds the whole library and runs
/// every phone of today's family and this one; a UPP visitor never loads it.
pub(super) const UPP_OMAP1_FEATURES: &[&str] = &["--features", "upp-omap1,dsp-lle"];
/// The UPP-OMAP1 family's factory module's name (`ngfxe_web_factory_upp_omap1.js`,
/// `ngfxe_web_factory_upp_omap1_bg.wasm`).
const FACTORY_UPP_OMAP1_OUT: &str = "ngfxe_web_factory_upp_omap1";
/// What cargo is given for the UPP-OMAP1 factory module: the factory with the family (its packages identified, the
/// modem's image and the application engine's disk laid) and LLE mode, as the phone's processors all run their own code.
pub(super) const FACTORY_UPP_OMAP1_FEATURES: &[&str] = &["--features", "upp-omap1,dsp-lle"];
/// Where `@ngfxe/core` finds the emulator's modules (the core's, the PC's, the sounds', the files', the factory's), from the
/// repository's root.
pub(crate) const CORE_WASM_DIR: &str = "src/emulator/libs/app/ngfxe-core/wasm";
/// Where `@ngfxe/preview` finds its module, from the repository's root.
const PREVIEW_WASM_DIR: &str = "src/shared/libs/ui/ngfxe-preview/wasm";
/// Where `@ngfxe/fw-studio-client` finds the firmware studio's two modules, from the repository's root.
const STUDIO_WASM_DIR: &str = "src/firmware-tools/libs/facade/ngfxe-fw-studio-client/wasm";

/// The machine module's budget by the budget rule (module docs of `web`): 2,113,869 B brotli after `wasm-opt` (133),
/// with the network's mail service and the mailbox it keeps, its Sync service, the special text messages, cell
/// broadcasts, position requests, second calls, the SIM card's phone book, the accessories and the battery by each
/// board's scale.
const MACHINE_BUDGET_BR: u64 = 2_326_000;
/// The PC module's budget: 516,608 B brotli after `wasm-opt -O3` (133), with the PC's Bluetooth and USB and the jobs
/// over them, the PC by infrared, the 7610's and the 6600's own link to a PC (PPP and mRouter: files, contacts,
/// calendar), the files and folders of a running phone changed over its links, and the synchronisation with a phone.
const PC_BUDGET_BR: u64 = 569_000;
/// The sounds module's budget: 108,923 B brotli after `wasm-opt -O3` (133).
const SOUNDS_BUDGET_BR: u64 = 120_000;
/// The files module's budget: 408,315 B brotli after `wasm-opt -O3` (133), with every store's reader, the multimedia messages,
/// the exports of personal data, the unpacking of a Java app's manifest and icon, a memory card's files, the files,
/// contacts and calls of the 7610 and the 6600, and the 1600's contacts.
const FILES_BUDGET_BR: u64 = 450_000;
/// The preview module's budget: 11,300 B brotli before `wasm-opt`.
const PREVIEW_BUDGET_BR: u64 = 13_000;
/// The LLE module's budget: 2,790,818 B brotli after `wasm-opt` (133), with the same.
const LLE_BUDGET_BR: u64 = 3_070_000;
/// The factory module's budget: 1,773,861 B brotli after `wasm-opt -O3` (133), with any version of a phone built by its
/// phone's rules, loose files and the other forms of Nokia's packages read, and a flash chip its software knows.
const FACTORY_BUDGET_BR: u64 = 1_952_000;
/// The factory's LLE module's budget: 2,086,452 B brotli after `wasm-opt -O3` (133), with the shared DSP changes, a
/// Series 30 product with its factory procedure and the later DSP head it unpacks, the accessories and the battery
/// every phone has, and for an image made from firmware files the steps it tells, the speed switches and the reading
/// within bounds.
const FACTORY_LLE_BUDGET_BR: u64 = 2_296_000;
/// The firmware studio's core module's budget: 176,693 B brotli after `wasm-opt -Oz` (133), with a phone's files and
/// records, and two images compared.
const STUDIO_BUDGET_BR: u64 = 195_000;
/// The firmware studio's engine module's budget: 643,404 B brotli after `wasm-opt -O3` (133), with every reader of
/// a phone's memory and the 7610's die and installer read as the command line reads them.
const STUDIO_ENGINE_BUDGET_BR: u64 = 708_000;
/// The TIKU machine module's budget: 3,193,829 B brotli after `wasm-opt -O3` (133), with the 6230's sound in two
/// channels, its accessories, battery, infrared, Bluetooth, USB and kept clock, and the network's mail and Sync
/// services, the special text messages, cell broadcasts, position requests, second calls and the SIM card's phone
/// book.
const TIKU_BUDGET_BR: u64 = 3_514_000;
/// The TIKU factory module's budget: 2,329,376 B brotli after `wasm-opt -O3` (133), with the translators' store, the DSPs
/// run apart, the MCU's lead over both, the 6230's Bluetooth and USB, the hardware version and the connection sets a
/// new one gets, and the network's Sync service.
const FACTORY_TIKU_BUDGET_BR: u64 = 2_563_000;
/// The WD2 machine module's budget: 3,432,925 B brotli after `wasm-opt -O3` (133), with the 6600 beside the 7610, their
/// infrared, Bluetooth, battery, chargers and sound levels, the 7610's USB, and the network's mail and Sync services,
/// the special text messages, cell broadcasts, position requests, second calls and the SIM card's phone book.
const WD2_BUDGET_BR: u64 = 3_777_000;
/// The WD2 factory module's budget: 2,374,595 B brotli after `wasm-opt -O3` (133), with the 7610's and the 6600's lay
/// from their installers, the boots for their factory state and first boot, which tell their steps and can be stopped,
/// the speed switches, the firmware files' reading within bounds, and the image's translator profile.
const FACTORY_WD2_BUDGET_BR: u64 = 2_613_000;
/// The UPP-OMAP1 machine module's budget: 3,361,128 B brotli after `wasm-opt -O3` (133), with the 9500's and the 7710's
/// two processors and their signal processors' own code, the 9500's two displays, keyboard and lid, the 7710's touch
/// screen, their cameras and DiskOnChip, and the modem's signal processor on a core of its own.
const UPP_OMAP1_BUDGET_BR: u64 = 3_698_000;
/// The UPP-OMAP1 factory module's budget: 2,408,063 B brotli after `wasm-opt -O3` (133), with the 9500's and the
/// 7710's lay from their packages on both their flash memories.
const FACTORY_UPP_OMAP1_BUDGET_BR: u64 = 2_649_000;
