// SPDX-License-Identifier: MPL-2.0

//! The flash files of a phone's application engine, made in code: the records a chip maker's flash loader writes
//! ([`record28`]), each an image or a division of the chip, as the files of the 7710 and the 9500 hold them. An image's
//! head is a word and, at `0x24`, the text it is known by; the text's two forms, the partitions and the order of the
//! records are those of every file of both phones' packages \[C:fw\]. Every byte after the head is synthetic.

use super::images::{Images, ROFS, ROFX};
use super::phoenix::{container, record28};

/// The partition of a core's system, and of the system a phone with a user disk of its own states beside it.
pub const SYSTEM: u8 = 0x02;
/// The partition of a variant's language.
pub const LANGUAGE: u8 = 0x03;
/// The partition of a core's file system, and of the one a variant adds to it.
pub const FILES: u8 = 0x05;
/// See [`FILES`].
pub const MORE_FILES: u8 = 0x06;
/// The partition of a user disk.
pub const USER_DISK: u8 = 0xF1;

/// An image known by `text`.
#[must_use]
pub fn image(text: &str) -> Vec<u8> {
    let mut b = vec![0u8; 0x80];
    b[..4].copy_from_slice(&0x9912_3456_u32.to_le_bytes());
    b[0x24..0x24 + text.len()].copy_from_slice(text.as_bytes());
    b
}

/// A flash file that writes `images`, each its partition and its bytes, in their order.
#[must_use]
pub fn file(images: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let records: Vec<u8> = images.iter().flat_map(|(p, data)| record28(*p, 1, data)).collect();
    container(0xA2, &[], &records)
}

/// The core of the version `text` names (`V4.10.0 0538 RM-12`, `001C03110505.22(07)`).
#[must_use]
pub fn core(text: &str) -> Vec<u8> {
    file(&[(SYSTEM, image(text))])
}

/// A variant known by `text` (`V4.10.0 ID01 RM-12`, `001V03110505.22(07)`).
#[must_use]
pub fn variant(text: &str) -> Vec<u8> {
    file(&[(LANGUAGE, image(text))])
}

/// A core and a variant made for it, known by the texts `core` and `variant`, each with a file system: the core's holds
/// `files`, and the variant's lists them too, each at its place in the core's.
#[must_use]
pub fn made_together(core: &str, variant: &str, files: &[(&str, &[u8])]) -> [Vec<u8>; 2] {
    let one: [(&str, &[u8]); 1] = [("ekern.exe", b"the kernel")];
    let mut images = Images::of(&one, &one, files, &[("System/Apps/Paint/Paint.rsc", b"words")]);
    let mut of = |id| images.get(id).clone();
    [
        file(&[(SYSTEM, image(core)), (FILES, of(ROFS))]),
        file(&[(MORE_FILES, of(ROFX)), (LANGUAGE, image(variant))]),
    ]
}

/// A user disk.
#[must_use]
pub fn user_disk() -> Vec<u8> {
    file(&[(USER_DISK, vec![0xE9; 0x40])])
}
