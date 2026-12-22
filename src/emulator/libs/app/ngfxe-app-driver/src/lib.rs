// SPDX-License-Identifier: MPL-2.0

//! The emulator app with its machine: the session driver, and the web worker's and the desktop's cores over the shell.
//! The web core runs in the browser's worker (wasm), the desktop's natively; the shell is `ngfxe-app-shell`, the app
//! without a machine. The modules are listed in the README.
//!
//! The web core (`docs/architecture/apps.md#one-ui-three-hosts`) runs the session in one dedicated Web Worker, never on
//! the page's main thread: it draws the LCD into the canvas the page transferred, posts the sound to the audio
//! worklet's port the page transferred, keeps the phones in the origin's storage and applies the key map to the page's
//! raw key codes. The page speaks the typed protocol of [`ngfxe_app_proto::protocol`] through its client `@ngfxe/core`.
//! Its package graph holds no GUI toolkit (`cargo xtask web` checks the module's graph).
//!
//! Two machine modules: the machine module runs the stand-in (HLE mode) without LLE mode; the LLE module (feature
//! `dsp-lle`, `ngfxe_web_core_lle`) adds the phone's own DSP code on the emulated Lead3, and `@ngfxe/core`'s worker
//! loads it by default ([`dsp`]).
//!
//! The pre-built images are not the module's: `@ngfxe/core`'s worker script fetches, checks and unpacks them (with the
//! browser's `fetch`, `crypto.subtle` and `DecompressionStream`) and installs a die through this core's `import`. The
//! module gives it the two versions a die is judged by, `factory_revision()` and `machine_behaviour()`.

// the internet's answers in the web core, for the run that asked: the web core's alone, built natively for its tests
#[cfg(any(target_arch = "wasm32", test))]
mod answers;
pub mod display;
pub mod driver;
pub mod dsp;
// *Export phone instance*'s zip as an import knows one: both hosts', built natively for its tests too
#[cfg(any(target_arch = "wasm32", feature = "native", test))]
mod exported;
// *Export flash image…*'s files (an image's NAND beside its NOR): both hosts' rule, built natively for its tests too
#[cfg(any(target_arch = "wasm32", feature = "native", test))]
mod image_export;
// the browser's keeper's queue: the web core's alone, built natively for its tests
#[cfg(any(target_arch = "wasm32", test))]
mod keeper;
// how Export waits for the keeper: both hosts' rule, built natively for its tests too
#[cfg(any(target_arch = "wasm32", feature = "native", test))]
mod keeper_wait;
pub mod kept;
// the note for a file picked for the camera or the microphone: both hosts' words, built natively for its tests too
#[cfg(any(target_arch = "wasm32", feature = "native", test))]
mod picked;
// the sound the web core posted last: the web core's alone, built natively for its tests
#[cfg(any(target_arch = "wasm32", test))]
mod posted;
pub mod probe;
#[cfg(any(target_arch = "wasm32", feature = "native", test))]
mod refusals;
// a phone made from an old snapshot's memory: both hosts' rule, built natively for its tests too
#[cfg(any(target_arch = "wasm32", feature = "native", test))]
mod snapshot_memory;
pub mod switches;
mod xlat;

/// The factory revision this ngfxe makes dies with: the protocol's (`ngfxe_emu_proto::FACTORY_REV`, re-exported by the
/// factory; the web core does not link the factory, which would bring the firmware tools into its graph for one
/// number). A pre-built image of another revision is shown with a note and kept in its own `r<N>` folder.
pub use ngfxe_emu_proto::FACTORY_REV;

#[cfg(target_arch = "wasm32")]
pub mod web;

#[cfg(all(not(target_arch = "wasm32"), feature = "native"))]
pub mod native;
