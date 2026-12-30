// SPDX-License-Identifier: MPL-2.0

//! The images a DCT-4 communicator starts from, made in code as the volume of its DiskOnChip they lie in: the layout
//! measured on the 9500's and the 7710's (`ngfxe_card::images`, `ngfxe-fmt-symbian`'s `ape`), at a small scale. Every byte
//! is synthetic.
//!
//! - **The volume** ([`Images::volume`]): the directory with its copy at `0x4000`, then the images, each from a whole
//!   sector on.
//! - **The core ROM and the language's extension ROM** ([`Images::of`]), each packed behind a 56-byte header. The extension's
//!   tree names the core's files too, at their places in the core.
//! - **The core's ROFS and the language's ROFx** as they are, the ROFS as long as its header says a core may be. The ROFx's
//!   tree names the core's files too.

use crate::synth::symbian::{ext_rom_eka1, rofs, rom};

/// The core ROM's first virtual address.
pub const ROM_BASE: u32 = 0x5000_0000;
/// The extension ROM's.
pub const EXTENSION_BASE: u32 = 0x5120_0000;
/// The core ROM's id.
pub const CORE: u32 = 2;
/// The extension ROM's.
pub const EXTENSION: u32 = 3;
/// The ROFS's.
pub const ROFS: u32 = 5;
/// The ROFx's.
pub const ROFX: u32 = 6;

/// A file by its path and its bytes.
type File<'a> = (&'a str, &'a [u8]);

/// The images by their ids, in the volume's order.
#[derive(Clone, Debug)]
pub struct Images(pub Vec<(u32, Vec<u8>)>);

fn put(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// The directory's sum: an Adler-32 begun at 0.
fn sum(bytes: &[u8]) -> u32 {
    let step = |(a, b): (u32, u32), x: &u8| {
        let a = (a + u32::from(*x)) % 65_521;
        (a, (b + a) % 65_521)
    };
    let (a, b) = bytes.iter().fold((0, 0), step);
    b << 16 | a
}

/// Where the entry of the file called `name` is in a tree of `image`, whose names stand `before` bytes into their entries.
///
/// # Panics
/// Where the tree has no such name.
#[must_use]
pub fn entry(image: &[u8], name: &str, before: usize) -> usize {
    let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let at = image.windows(name.len()).position(|w| w == name);
    at.expect("the tree has the name") - before
}

/// `image` as it lies in the chip behind its header, packed.
#[must_use]
pub fn packed(image: &[u8], load: u32) -> Vec<u8> {
    let laid = miniz_oxide::deflate::compress_to_vec(image, 6);
    let sum = ngfxe_digest::sum::adler32;
    let mut out = vec![0; 56];
    let (len, laid_len) = (image.len() as u32, laid.len() as u32);
    let words = [0x9912_3456, 0, sum(image), len, 1, sum(&laid), laid_len, load, load];
    for (k, w) in words.into_iter().enumerate() {
        put(&mut out, 4 * k, w);
    }
    out[0x24..0x28].copy_from_slice(b"001V");
    let own = sum(&out);
    put(&mut out, 4, own);
    out.extend(laid);
    out
}

impl Images {
    /// The images of a phone whose core has the files `core` in its ROM and `core_rofs` in its ROFS, and whose language adds
    /// `language` and `language_rofs`.
    #[must_use]
    pub fn of(core: &[File<'_>], language: &[File<'_>], core_rofs: &[File<'_>], language_rofs: &[File<'_>]) -> Images {
        let name = |f: &File<'_>| f.0.rsplit('/').next().unwrap_or_default().to_owned();
        let core_rom = rom(false, ROM_BASE, core);
        let mut extension = ext_rom_eka1(EXTENSION_BASE, 0, 0x1234_5678, &[core, language].concat());
        for f in core {
            // size and address
            let (from, to) = (entry(&core_rom, &name(f), 10), entry(&extension, &name(f), 10));
            extension[to..to + 8].copy_from_slice(&core_rom[from..from + 8]);
        }
        let mut first = rofs(0, core_rofs, &[]);
        let most = u32::from_le_bytes(first[0x2C..0x30].try_into().expect("four bytes"));
        first.resize(most as usize, 0xFF);
        let mut more = rofs(most, &[core_rofs, language_rofs].concat(), &[]);
        for f in core_rofs {
            let (from, to) = (entry(&first, &name(f), 30), entry(&more, &name(f), 30));
            more[to + 20..to + 28].copy_from_slice(&first[from + 20..from + 28]);
        }
        Images(vec![
            (1, vec![0x5A; 700]),
            (CORE, packed(&core_rom, 0x1060_0000)),
            (ROFS, first),
            (EXTENSION, packed(&extension, 0x1180_0000)),
            (ROFX, more),
        ])
    }

    /// The image `id`.
    ///
    /// # Panics
    /// Where there is none.
    pub fn get(&mut self, id: u32) -> &mut Vec<u8> {
        let found = self.0.iter_mut().find(|(i, _)| *i == id);
        &mut found.expect("the image").1
    }

    /// The volume they lie in.
    #[must_use]
    pub fn volume(&self) -> Vec<u8> {
        let mut out = vec![0xFF; 0x8000];
        let mut directory = vec![0xFF; 1024];
        directory[..0x34].fill(0);
        for (at, w) in [(0, 0x1234_5678), (0x0C, 1024), (0x28, self.0.len() as u32)] {
            put(&mut directory, at, w);
        }
        for (k, (id, image)) in self.0.iter().enumerate() {
            let (at, len) = (out.len() as u32, image.len() as u32);
            for (n, w) in [*id, at, len.div_ceil(512), len, sum(image)].into_iter().enumerate() {
                put(&mut directory, 0x34 + 0x28 * k + 4 * n, w);
            }
            out.extend(image);
            out.resize(out.len().next_multiple_of(512), 0xFF);
        }
        let own = sum(&directory[8..]);
        put(&mut directory, 4, own);
        for at in [0, 0x4000] {
            out[at..at + 1024].copy_from_slice(&directory);
        }
        out
    }
}
