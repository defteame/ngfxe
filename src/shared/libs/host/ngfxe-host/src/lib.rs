// SPDX-License-Identifier: MPL-2.0

//! Host services: files, roots, the portable home, clocks and pacing, thread placement, media codecs, sounds and the
//! camera.
//!
//! What a program needs of the host and the libraries may not touch (the host boundary). An emulator-only service with
//! a dependency of its own sits behind a feature (`sounds`, `capture`).
//!
//! | Module | What |
//! |---|---|
//! | [`files`] | the files a session's options name, read and written as stdio's `fopen`/`fread` see them, behind [`files::Store`]; the atomic write ([`files::write_atomic`]); whether a place is inside a git tree; a `/`-separated path under a folder ([`files::under`]) |
//! | [`console`] | stdout and stderr byte for byte: a character up to U+00FF as one byte, text-mode newlines, the flush points |
//! | [`clock`] | the wall, the calendar and sleeps behind [`clock::HostTime`] and [`clock::Sleep`]; the civil calendar ([`clock::civil`], [`clock::unix_of`]), `YYYY-MM-DD` dates and the [`clock::Utc`] stamp |
//! | [`exit`] | `ngfxe`'s and `ngfxe-fw`'s exit codes (xtask keeps its own) |
//! | [`pace`] | the `Pacer` contract: guest time kept from running ahead of the wall |
//! | [`placement`] | where LLE mode's machine thread and its compiler threads run |
//! | [`wav`] | the WAV writer (`--audio-out`) and reader (`--mic`) |
//! | [`png`] | the PNG writer, its bytes pinned |
//! | [`image`] | the picture decoder (`--camera FILE`: PNG, BMP, PPM) |
//! | [`gzip`] | a file kept as one gzip member beside its own name (a phone folder's replay copies): packed fast, read back checked |
//! | [`roots`] | the host's roots: the environment table and its rule, the data roots, the user's cache directory, the roots a command line names |
//! | [`library`] | the firmware library index beside the data roots: where the files the catalogue pins sit, by digest |
//! | [`portable`] | where a desktop program keeps what it writes: a named folder, a portable copy's `data\` (marker `portable.txt`), or the user's folders |
//! | [`rtc`] | the backup cell's file (`--rtc`) |
//! | [`sounds`] | the built-in sounds' folder and names (native); with the `sounds` feature, a sound found, read, checked and decoded |
//! | `local` | the person's own clock, in their time zone; a helper process's bounds (native) |
//! | [`outputs`] | the screenshot and sound files and the lines printed about them |
//! | [`url`] | a URL's authority, split as its readers split it; the loopback hosts a configured origin may name |
//! | `capture` | the live camera (the `capture` feature, native) |
//!
//! Native and pure: host-touching services sit behind traits whose native implementations are here
//! ([`files::Native`], [`clock::Native`]); the web core brings its own (`ngfxe-app-driver`'s store over the worker's
//! OPFS handles, `setTimeout`). The codecs ([`wav`], [`png`], [`image`], [`gzip`], [`rtc`]'s text), [`url`] and [`pace::Pacer`]
//! are pure and run unchanged in a worker. Layer `host-services`: it depends on nothing of the emulator but, with the
//! `sounds` feature, `ngfxe-sounds` (layer `base`).

#[cfg(all(feature = "capture", not(target_arch = "wasm32")))]
pub mod capture;
pub mod clock;
pub mod console;
pub mod exit;
pub mod files;
pub mod gzip;
pub mod image;
pub mod library;
#[cfg(any(windows, unix))]
pub mod local;
pub mod outputs;
pub mod pace;
pub mod placement;
pub mod png;
#[cfg(not(target_arch = "wasm32"))]
pub mod portable;
pub mod roots;
pub mod rtc;
#[cfg(not(target_arch = "wasm32"))]
pub mod sounds;
pub mod url;
pub mod wav;
