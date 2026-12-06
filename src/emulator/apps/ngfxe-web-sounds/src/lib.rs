// SPDX-License-Identifier: MPL-2.0

//! The browser's sounds module: the built-in sounds' Opus decoder in a separate wasm module, loaded on a phone's first
//! sound.
//!
//! It stays outside the machine modules and their budgets. The worker fetches a sound's file
//! (`src/emulator/libs/app/ngfxe-core/src/sounds/layer.ts`), checks it, keeps it in the browser's private storage,
//! decodes it here and passes the samples to the machine module, which checks their digest before the machine hears
//! them. The decoder is `ngfxe_sounds::opus`, the one every host uses; [`decode`] runs natively too, so the
//! `sounds_decoders` test holds the module's samples to the native ones.

#[cfg(target_arch = "wasm32")]
pub mod web;

/// The samples of an Ogg Opus file at `rate` with `channels` (`ngfxe_sounds::opus::decode`), or why not.
///
/// # Errors
/// The decoder's refusal.
pub fn decode(file: &[u8], rate: u32, channels: u8) -> Result<Vec<i16>, String> {
    ngfxe_sounds::opus::decode(file, rate, channels).map_err(|e| e.to_string())
}
