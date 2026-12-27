// SPDX-License-Identifier: MPL-2.0

//! `web`: the web build.
//!
//! `web build` makes the web core's module (`ngfxe-app-driver --bin ngfxe-web-core`, `profile.wasm-machine`, out name
//! `ngfxe_web_core`) through `wasm-bindgen --target web` at the version `Cargo.lock` pins (installed on demand into the
//! target directory, never globally), then `wasm-opt -O3` when one is found: held to `deploy/tools.toml`'s SHA-256 of
//! the release's own program for this platform, another or none named (a failure under `NGFXE_REQUIRE_CORPUS`, the
//! firmware profile: there the gate builds the optimised kind of module that ships). It first checks each module's
//! package graph ([`graph`]): no GUI crate in any; LLE mode (its crates, a package's `dsp-lle`), the schema writer's
//! field names (`schema-names`) and the PC (`ngfxe-pc`, a package's `virtual-pc`) only in the modules they belong to.
//! In the browser the virtual PC is its own module (`docs/architecture/apps.md#content-install`).
//!
//! The other modules, each with its own budget (the budget rule below):
//! - **The LLE module** (`ngfxe_web_core_lle`): the core with `dsp-lle` (the Lead3 core, the megacell's blocks, LLE
//!   mode's parts in the models). The worker loads it instead of the machine module when the launcher's *DSP* picks
//!   the phone's own code; it is 26 % larger \[C:run\], so only those visitors download it.
//! - **The PC module** (`ngfxe-web-pc`): the install flow and the PC's engines, loaded the first time a page installs
//!   content, or a phone that sends files opens its infrared or Bluetooth.
//! - **The factory module** (`ngfxe-web-factory`): the factory that builds a die from a person's firmware package, run
//!   in its own worker the first time a page builds; no LLE mode. **The factory's LLE module**
//!   (`ngfxe_web_factory_lle`) adds `dsp-lle` for a build whose factory boots the DSP's own code (the 7250i's), the
//!   DSP's code interpreted: the translator's browser executor made such a build no faster and the module 220 kB
//!   larger.
//! - **The sounds module** (`ngfxe-web-sounds`): the built-in sounds' Opus decoder (`ngfxe_sounds::opus`), loaded the
//!   first time the machine asks for a decoding. The machine modules hold no decoder.
//! - **The files module** (`ngfxe-web-files`): the readers of a phone's own files, run in a worker of its own for each
//!   phone whose files a page opens. No other of the emulator's modules holds a reader, and it holds nothing that reads a
//!   deleted file (`ngfxe-fw-media`'s `analysis`, the firmware studio's).
//! - **The preview module** (`ngfxe-web-preview`, `profile.wasm-ui`, `-Oz`): the decoders of the pictures a browser has
//!   none for, over base crates alone, left in `src/shared/libs/ui/ngfxe-preview/wasm/` for that package's worker.
//! - **The firmware studio's modules** (`docs/architecture/apps.md#the-firmware-tools-and-their-studio`): its core
//!   (`ngfxe_fw_studio`, `profile.wasm-ui`, `-Oz`; of the workspace the protocol alone) and its engine
//!   (`ngfxe_fw_studio_worker`, `profile.wasm-machine`; the tools track alone), left in
//!   `src/firmware-tools/libs/facade/ngfxe-fw-studio-client/wasm/` for that client's two workers.
//!
//! **The pages**: the core's and the PC's modules are left in `src/emulator/libs/app/ngfxe-core/wasm/` for
//! `@ngfxe/core`'s worker; `gen ts` writes the protocol's TypeScript; where Node is, the web workspace is installed
//! (`npm ci --ignore-scripts`) and every workspace's `build` runs. Each `dist/` is copied to `<out>/app/`, `core/`,
//! `studio/` or `site/` (the site built for the local environment), with an `index.html` at `<out>` that sends a
//! visitor to `app/`. `npm run preview` at the repository's root serves them from one origin with the site's headers
//! (`NGFXE_WEB_DIST`: an `<out>` other than `target/web`).
//!
//! **The declarations** ([`dts`]): each module's hand-written `<out_name>.d.ts` is committed beside its glue, so a page
//! type-checks before any module is built. `build` binds each module again for its declarations alone and fails where
//! the committed ones differ from its exports (a function, class or method missing, a different parameter count).
//!
//! **The themes** (`--themes`): a release build carries the default theme alone, compiled into each page's stylesheet.
//! A development build (`all`) adds every theme beside each page that lists `@ngfxe/ui-tokens`'s Vite plugin
//! (`themes/` and one loader tag in its `index.html`, written after the bundle), so every other file is the release's
//! byte for byte (`docs/architecture/ui.md#the-themes`; held by `@ngfxe/ui-tokens`'s `test/shapes.mjs`). `build` sets
//! `NGFXE_UI_THEMES` for the pages' builds from `--themes`, whatever the shell has.
//!
//! **The diagnostics collector** (`--diag`): in the web app's page in a development build, and with `--diag` in any
//! build. `build` sets `NGFXE_UI_DIAG` (`on`, else empty) for the pages' builds, whatever the shell has
//! (`src/emulator/apps/ngfxe-app-ui/build/diag.ts`).
//!
//! `web size` measures the modules `build` left (raw, gzip -9, brotli 11) against their `*_BUDGET_BR` budgets. **The
//! budget rule**: the module as measured + 10 %, rounded up to the thousand, raised in the change of a feature that
//! needs it (`docs/decisions.md#size`), never here. The web app's JavaScript budget (`BUDGET_BR` in its
//! `scripts/size.mjs`) is `cargo xtask web-app size`'s. `web` alone runs both; [`build::gate`] is the `default` tier's
//! step.
//!
//! **The skin packages** (`docs/architecture/apps.md#phone-skins`): `build` copies each built-in package from
//! `modules/ngfxe-assets/skins/<id>/` to `<out>/skins/<id>/` and each app's `skins/`, checked with `ngfxe-skin` (the
//! picture against its manifest's size and SHA-256): the manifest, the picture (a lossless WebP cutout) and the readme,
//! never the original. A page fetches a picture when a phone first shows it. The web app's build reads the copies
//! (`NGFXE_UI_SKINS`): its page asks each with a sum of its package's bytes, so the service worker of an earlier build
//! never answers with its own copy (`src/emulator/apps/ngfxe-app-ui/build/skins.ts`). **The built-in sounds**
//! (`modules/ngfxe-assets/sounds/`): the manifest, credits and stored files are copied to `<out>/sounds/` and each
//! app's `sounds/`, checked against the manifest; the worker fetches a file the first time a phone needs it. Neither
//! counts against a module's budget: `size` reports each on its own line.
//!
//! **The wasm pipeline** ([`wasm_build::build_module`]: cargo for `wasm32-unknown-unknown`, wasm-bindgen, wasm-opt)
//! makes the web modules ([`modules::MODULES`], whose rows `size`, `sizes.json` and the gate's notes read), the bench's
//! (`crate::bench`) and the translator's harness (`crate::ship::xlat_web`).
//!
//! **Two phases** ([`build`]): the modules, then the pages over them. The module phase writes the module manifest
//! beside the modules ([`manifest`]: each file's SHA-256, the table's rows, the tools and the switches that made them).
//! `web pages --from DIR --out DIR2` is the pages phase alone over another build's modules, each copy held to that
//! manifest, in any shape (`--themes`, `--diag`): a build of the same tree, its modules post-processed once
//! ([`reuse`]). `web same-modules DIR DIR2` holds two builds' deployed modules (the `.wasm` files under `app/` and
//! `studio/`) to each other by SHA-256.

/// The web modules' packages ([`modules::MODULES`]), each once, by name.
pub(crate) fn module_packages() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = modules::MODULES.iter().map(|m| m.module.package).collect();
    v.sort_unstable();
    v.dedup();
    v
}

pub(crate) mod build;
pub(crate) mod dts;
pub(crate) mod graph;
pub(crate) mod manifest;
pub(crate) mod modules;
pub(crate) mod pages;
pub(crate) mod reuse;
mod size;
mod staging;
pub(crate) mod wasm_build;

/// The web build's modules as `gen crates`' family index names them ([`modules::MODULES`]).
pub(crate) fn for_the_layout() -> Vec<crate::r#gen::crates::WebModule> {
    modules::MODULES
        .iter()
        .map(|m| crate::r#gen::crates::WebModule {
            package: m.module.package,
            out_name: m.module.out_name,
            features: m.module.features,
        })
        .collect()
}
