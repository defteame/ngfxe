// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds' identities (from sounds.yaml), the Ogg Opus reader, and behind features the decoder and the
//! manifest.
//!
//! No sound is in a binary. The machine names a decoding ([`Form`]) or a call's speech frames ([`Frames`]) by its
//! SHA-256; the host finds the file with [`find`], reads or fetches it, decodes it (feature `decode`) and hands the
//! samples back. The session checks their digest, so a host that decoded otherwise is refused, never heard.
//!
//! The samples are the same everywhere because the decoder is ropus, the Rust port of libopus 1.5.2's fixed-point
//! build: a complete file takes integer paths only. Its floating point is in packet-loss concealment and the neural
//! networks, which a file with no lost packet never reaches (the networks' weights are empty). The trial
//! `sounds_decoders` holds the samples equal natively, with AVX2, and in wasm32 with or without SIMD.
//!
//! `no_std` + `alloc`; ropus, the decoder's dependency, needs std.

#![no_std]

extern crate alloc;

#[cfg(feature = "manifest")]
pub mod manifest;
pub mod ogg;
#[cfg(feature = "decode")]
pub mod opus;
mod set;

pub use set::*;

/// The sounds' folder, from the repository's root: the stored files (each [`Item::file`] and [`Frames::file`] is under
/// it), the manifest, its credits and its readme.
pub const DIR: &str = "modules/ngfxe-assets/sounds";
/// The manifest's name in [`DIR`]: what the set is generated from, and what marks a folder of sounds.
pub const MANIFEST: &str = "sounds.yaml";

/// A stored Ogg Opus file under [`DIR`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Item {
    /// Its path under [`DIR`] without the extension (`radio/sneaky-snitch`).
    pub id: &'static str,
    /// Its path under [`DIR`].
    pub file: &'static str,
    /// Its piece's title, as the credits name it (`"Sneaky Snitch"`).
    pub title: &'static str,
    /// Its piece's author, as the credits name them (`"Kevin MacLeod"`; the project's own sounds: `"ngfxe"`).
    pub author: &'static str,
    /// Its length in bytes.
    pub bytes: u32,
    /// Its SHA-256.
    pub sha256: [u8; 32],
    /// The decodings the machine takes of it.
    pub forms: &'static [Form],
    /// Its far end's speech frames (a call's item), a file per codec.
    pub frames: &'static [Frames],
}

/// A decoding of an [`Item`]: what the machine takes, by its SHA-256.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Form {
    /// Samples a second.
    pub rate: u32,
    /// 1 or 2 (interleaved).
    pub channels: u8,
    /// Samples per channel.
    pub samples: u32,
    /// The SHA-256 of the samples, each little-endian 16-bit, interleaved.
    pub sha256: [u8; 32],
}

/// The speech codecs an item's frames are stored in: a call's far end takes the full rate's and AMR 12.2's, the
/// operator's streaming server AMR's in the mode its channel carries. There is no enhanced full rate: its frames are the
/// same 244 bits as AMR 12.2's. The manifest names each by [`Codec::name`], and reading it refuses any other name.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "manifest", derive(serde::Serialize, serde::Deserialize))]
pub enum Codec {
    /// The full rate (46.010): 260 bits a frame, d(0..259) in 45.003's order.
    #[cfg_attr(feature = "manifest", serde(rename = "fr"))]
    Fr,
    /// AMR 12.2 kbit/s (26.090): 244 bits a frame, s(1..244) in 26.090's order.
    #[cfg_attr(feature = "manifest", serde(rename = "amr122"))]
    Amr12_2,
    /// AMR 10.2 kbit/s: 204 bits a frame, s(1..204) in 26.090's order.
    #[cfg_attr(feature = "manifest", serde(rename = "amr102"))]
    Amr10_2,
    /// AMR 7.95 kbit/s: 159 bits a frame, s(1..159) in 26.090's order.
    #[cfg_attr(feature = "manifest", serde(rename = "amr795"))]
    Amr7_95,
    /// AMR 4.75 kbit/s: 95 bits a frame, s(1..95) in 26.090's order.
    #[cfg_attr(feature = "manifest", serde(rename = "amr475"))]
    Amr4_75,
}

impl Codec {
    /// The bits of a frame.
    #[must_use]
    pub const fn bits(self) -> usize {
        match self {
            Codec::Fr => 260,
            Codec::Amr12_2 => 244,
            Codec::Amr10_2 => 204,
            Codec::Amr7_95 => 159,
            Codec::Amr4_75 => 95,
        }
    }

    /// The octets a stored frame takes: its bits packed, bit k as bit `k mod 8` of octet `k div 8`.
    #[must_use]
    pub const fn octets(self) -> usize {
        self.bits().div_ceil(8)
    }

    /// Its name in the manifest and in a frames file's name (`<item>.<name>.frames`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Codec::Fr => "fr",
            Codec::Amr12_2 => "amr122",
            Codec::Amr10_2 => "amr102",
            Codec::Amr7_95 => "amr795",
            Codec::Amr4_75 => "amr475",
        }
    }
}

/// An [`Item`]'s far end's frames in one codec: a file of [`Codec::octets`] a frame, 50 frames a second.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Frames {
    /// The codec.
    pub codec: Codec,
    /// Its path under [`DIR`].
    pub file: &'static str,
    /// Its length in bytes.
    pub bytes: u32,
    /// Its SHA-256 (what the machine names).
    pub sha256: [u8; 32],
    /// The frames it holds.
    pub count: u32,
}

/// What a SHA-256 the machine names is: a decoding of an item, or an item's frames.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Want {
    /// Samples: `form` of `item`.
    Pcm {
        /// The item.
        item: &'static Item,
        /// Its decoding.
        form: &'static Form,
    },
    /// Frames: `frames` of `item`.
    Frames {
        /// The item.
        item: &'static Item,
        /// The frames.
        frames: &'static Frames,
    },
}

impl Want {
    /// The file a host reads or fetches for it (under [`DIR`]), its length and its SHA-256.
    #[must_use]
    pub fn file(&self) -> (&'static str, u32, [u8; 32]) {
        match self {
            Want::Pcm { item, .. } => (item.file, item.bytes, item.sha256),
            Want::Frames { frames, .. } => (frames.file, frames.bytes, frames.sha256),
        }
    }

    /// The SHA-256 the machine named.
    #[must_use]
    pub fn sha256(&self) -> [u8; 32] {
        match self {
            Want::Pcm { form, .. } => form.sha256,
            Want::Frames { frames, .. } => frames.sha256,
        }
    }
}

/// What the machine names by `sha256`, if it is in the set.
#[must_use]
pub fn find(sha256: &[u8; 32]) -> Option<Want> {
    for item in ITEMS {
        for form in item.forms {
            if form.sha256 == *sha256 {
                return Some(Want::Pcm { item, form });
            }
        }
        for frames in item.frames {
            if frames.sha256 == *sha256 {
                return Some(Want::Frames { item, frames });
            }
        }
    }
    None
}

impl Item {
    /// Its decoding at `rate` with `channels`, if the machine takes it so.
    #[must_use]
    pub fn form(&self, rate: u32, channels: u8) -> Option<&'static Form> {
        self.forms.iter().find(|f| f.rate == rate && f.channels == channels)
    }

    /// Its frames in `codec`, if they are stored.
    #[must_use]
    pub fn frames_of(&self, codec: Codec) -> Option<&'static Frames> {
        self.frames.iter().find(|f| f.codec == codec)
    }
}

/// The bytes a [`Form`]'s SHA-256 is taken over: each sample little-endian, interleaved.
#[must_use]
pub fn pcm_bytes(pcm: &[i16]) -> alloc::vec::Vec<u8> {
    let mut b = alloc::vec::Vec::with_capacity(pcm.len() * 2);
    for s in pcm {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

#[cfg(all(test, feature = "manifest"))]
mod tests {
    use super::Codec;

    #[test]
    fn the_manifest_names_each_codec_by_its_name() {
        for c in [
            Codec::Fr,
            Codec::Amr12_2,
            Codec::Amr10_2,
            Codec::Amr7_95,
            Codec::Amr4_75,
        ] {
            // every codec listed: a new one fails to compile here until it is
            match c {
                Codec::Fr | Codec::Amr12_2 | Codec::Amr10_2 | Codec::Amr7_95 | Codec::Amr4_75 => {}
            }
            let json = alloc::format!("\"{}\"", c.name());
            assert_eq!(serde_json::to_string(&c).unwrap(), json);
            assert_eq!(serde_json::from_str::<Codec>(&json).unwrap(), c);
        }
        assert!(
            serde_json::from_str::<Codec>("\"efr\"").is_err(),
            "a codec the set does not store"
        );
    }
}
