// SPDX-License-Identifier: MPL-2.0

//! The emulator apps' host-free model: options, configuration, store layout, key map, commands, install flow and flags.
//! It is what a core knows and decides about a phone and the PC's keys before any machine runs, whatever its host. The
//! protocol (`ngfxe-app-proto`) is written over it; the shell, the session driver, the CLI (`--install`) and the
//! browser's PC module (`ngfxe-web-pc`) use it. The modules are listed in the README.
//!
//! Host-free: no file, clock, thread, socket or console is touched here (the hosts supply them), so every target builds
//! it: the desktop's core, the web core's worker and Node.

pub mod accessory;
pub mod command;
pub mod config;
pub mod content;
pub mod data_url;
pub mod env;
pub mod files;
pub mod flags;
pub mod folder;
pub mod gateway;
pub mod ini;
pub mod input;
pub mod internet;
pub mod keycode;
pub mod keymap;
pub mod mail;
pub mod mailbox;
pub mod mms;
pub mod options;
pub mod ota;
pub mod pen;
pub mod personal;
pub mod power;
pub mod recent;
pub mod settings;
pub mod shortcuts;
pub mod sms;
pub mod store;
pub mod stroke;
pub mod sync;
pub mod tap;
pub mod threads;
pub mod travel;
pub mod typing;

/// A record as TOML text under its comment line, `# <header>`: how each file the app writes for a phone or for the
/// launcher begins (`phone.toml`, `image.stamp`, `options.toml`, `gui.toml`).
pub(crate) fn toml_with_header(header: &str, record: &impl serde::Serialize) -> String {
    format!("# {header}\n{}", toml::to_string(record).unwrap_or_default())
}
