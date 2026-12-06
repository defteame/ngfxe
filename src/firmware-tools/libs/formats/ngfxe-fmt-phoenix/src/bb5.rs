// SPDX-License-Identifier: MPL-2.0

//! BB5 flash files beyond the record walk (`phoenix.b2`, the TOC, the BB5 partition header and the security
//! partitions), measured on the BB5 corpus (`NGFXE_BB5_FIRMWARES`: an S60 5th-edition NAND product, an S60
//! 2nd-edition dual-processor product and two S40 products).
//!
//! Tokens ([`Tokens`]): `E6` a `u32be` Unix time; `F4` the image builder's text (it repeats); `D4` a `u8` entry
//! size (8) and entries (not `u16` ids as in `A2`); `C8` a `u8` count of erase entries `{0x12, u8 len, asic, device,
//! index, (u32be start, u32be end_inclusive)*}`; `F7` the record count `u32be` and two bytes; `F3` an embedded `B0`
//! loader and `FA` an embedded `B1` flash algorithm (their token walks are this crate's own); `ED` 13-byte names
//! after a byte; `E7`/`E8`/`E1` the application engine's phone type, algorithm and supported hardware. The widths `B2`
//! adds are the `B2` rows of `ngfxe_fw_kb::tokens::WIDE_TOKENS` ([`crate::header`]); every one of the corpus's 5,793
//! distinct `B2` files walks exactly `N` tokens onto `5 + L` with them \[C\]. `EC`, `EE`, `F0`, `F2`, `F5`, `F6`, `C9`,
//! `CD`–`CF`, `D1` and `EB`
//! are read and kept, not interpreted. `F7`'s count equals the records in every file without `EC` and falls short
//! of them by 1, 5 or 312 in some files with `EC` \[C\]: its rule is open, so a difference is `Unverifiable`.
//!
//! Blocks ([`BlockHeader`]): every record is `ctype · 01 · block type · n · body[n] · hchk` (`hchk` the ones'
//! complement of the header's byte sum; the payload's XOR16 in the body, both checked: `Bb5Xor16`) with `body = asic,
//! device, index · u16be xor16 · middle · u32be len · u32be address`: block type `0x17` (a data block, middle `01`),
//! `0x2E` (a block at an offset of a named area, middle = a 12-byte area name: `SOS-USER`, the S60 2nd-edition user
//! area), `0x30` (at an offset of a numbered area, middle = `u32be` area and `0xFFFFFFFF`: area 8, the S40 NAND
//! product's user FAT), `0x27` (a partition certificate, `0x5D`) and `0x28` (the
//! public-key certificate, `0x5D`). The certificate body is `20-byte key digest · name[12] · asic, device, index ·
//! xor16 · len · address` (+ a second digest and a `u16` for `0x28`). The device byte takes 0 (NOR), 1 (NAND) and 3
//! (MuxOneNAND) in the corpus; the asic byte 0 (the cellular engine) and 1 (the application engine), each an address
//! space, `@flash:bb5-<asic>` (`ngfxe_fw_kb::bb5`'s `DEVICE_TYPES`, `ASICS`). The record walk reads these fields once
//! ([`Body::Bb5Block`], [`Body::Bb5Cert`]); [`block_header`] gathers them.
//!
//! Certificates ([`Cert`]) carry a partition's first kilobyte: the common header (`0x809795A3`, [`Common`]) for
//! code and data partitions, or a security partition's own content, identify-only: KEYS `0x337D3C19`, PRIMAPP
//! `0x5A991032`, PAPUBKEYS `UPAP`, PASUBTOC a table of 32-byte entries. A partition is certified once per key
//! hierarchy (1 to 6 in the corpus). The common header's little-endian words: `+0x04` the version (2), `+0x08` one of
//! two ids per product line, `+0x0C` a Unix time, `+0x1C` start, `+0x20` last. The signature over a certificate is
//! never verified (`Bb5Cert` stays `Unverifiable`); the SHA-1 the common header carries at `+0x24` is (`Bb5DataSha1`,
//! [`Hashed`]): over the partition's bytes `[start, last]` (`+0x1C`, `+0x20`, inclusive), counting the certificate's
//! payload as the partition's first kilobyte (a `start` of 0x3D0 hashes the payload's tail); over the bytes a partition
//! compressed in place inflates to (its name carries `*` for `+`; raw DEFLATE from `start`, inside the certificate
//! where `start` is); where `last` is 0, over a table of `{u32le start, u32le last, SHA-1}` entries at `start`, each
//! entry checked in turn (a core's unpaged ROM and its header's tail); and from mid-2009 with bit 7 of its first byte
//! inverted (`marked`: every certificate-level digest of the S60 5th-edition cores of software 30 and later, never a
//! table's own entries). 1,437 of the corpus's 1,437 digests verify \[C\].
//!
//! TOC ([`Toc`]): 32-byte entries `{u32le offset, u32le size, u32le, u32le, u32le load, name[12]}`, offsets relative to
//! the table itself. Where it sits is the build's layout, not a constant of the die or the medium (ten places over the
//! library: the cellular engine's `0x80000`, `0x400`, `0x40000`, `0xA0000`, `0x20000`, `0x1500000`, `0x140000` and the
//! application engine's `0`, `0x200`, `0xA0000`, on NOR and on NAND alike), so it is found by structure: the table
//! whose entries land on the file's certificates.
//!
//! Partitions and images ([`Partition`], [`PartView`], [`Loose`]): a partition's image starts at its data (the
//! certificate's tail first where `start` lies inside it), or at the OS image or file system that starts at `+0x1000`
//! (the S60 5th-edition core's EKA2 ROM and ROFS partitions) or past the certificate (the S60 2nd-edition core's EKA1
//! ROM, `+0x400` of the inflated partition). An OS image or file system no certificate owns (a variant's ROFx, a core
//! ROFS written after the certified core at NAND `0x6F0000`, a user area's FAT) is a [`Loose`] image. The container
//! serves both as views: `@part:<name>` (`@part:<name>.bb5-<asic>` when two devices share the name) and
//! `@image:bb5-<asic>.<address>`. A partition ends at its TOC size, else where its certificate's digests end (a
//! compressed one where its stream's input did), else at the next partition of its device.
//!
//! This file holds the vocabulary (the tokens, the blocks, the certificates, the TOC, the partitions, their images and
//! views, [`Bb5`]), the helpers the tests reach and the lookups the parts share (`bb5_views`, `dev_of`); the rest:
//!
//! | Part | What |
//! |---|---|
//! | `structure` | a file's tokens with their BB5 meanings, and the whole of [`Bb5::of`] |
//! | `certs` | the block and certificate headers read, a certificate's content, the TOC found by structure |
//! | `images` | what a partition's data starts with, the loose images, a compressed partition's head |
//! | `hash` | the hash forms and their checks |

mod certs;
mod hash;
mod images;
mod structure;

use certs::{cert_content, find_toc};
use hash::verify;
use images::{inflate_head, is_os, looks_deflated, loose_images};

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{be_u32, bytes_at, le_u32};
use ngfxe_digest::{Sha1, sha1};
use ngfxe_fw_codec::CodecLimits;
use ngfxe_fw_codec::deflate::Inflater;
use ngfxe_fw_core::Verdict;

use crate::header::{self, Kind, walk_tokens};
use crate::model::Phoenix;
use crate::record::{Body, Record};
use crate::space::{FILL, SpaceId, SpaceView};

/// The common header's magic (little-endian at a certificate payload's start; `KBB5_CommonHeaderMagic` of the EPL
/// `bgahsmmcptn.h`).
pub const COMMON_MAGIC: u32 = 0x8097_95A3;
/// KEYS' payload magic.
pub const KEYS_MAGIC: u32 = 0x337D_3C19;
/// PRIMAPP's payload magic.
pub const PRIMAPP_MAGIC: u32 = 0x5A99_1032;
/// PAPUBKEYS' payload magic (`UPAP` read little-endian).
pub const PAPUBKEYS_MAGIC: u32 = 0x5041_5055;

/// The largest partition hashed in one go (the largest measured core partition is about 50 MB).
const HASH_MAX: u64 = 256 << 20;

/// Where a block or certificate lives: the three bytes after the header's length.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dev {
    /// 0 the cellular engine, 1 the application engine (`ngfxe_fw_kb::bb5::ASICS`).
    pub asic: u8,
    /// 0 NOR, 1 NAND, 3 MuxOneNAND, 4 MMC (`ngfxe_fw_kb::bb5::DEVICE_TYPES`).
    pub device: u8,
    /// The device's index.
    pub index: u8,
}

impl Dev {
    /// The three device bytes at the start of `b`: the ASIC, the device, the index.
    pub(crate) fn of(b: &[u8]) -> Option<Dev> {
        Some(Dev {
            asic: *b.first()?,
            device: *b.get(1)?,
            index: *b.get(2)?,
        })
    }

    /// The device type's name (`device` for a code the kb does not list).
    #[must_use]
    pub fn device_name(self) -> &'static str {
        ngfxe_fw_kb::bb5::device_type(self.device).unwrap_or("device")
    }

    /// The ASIC's name (`asic` for a code the kb does not list).
    #[must_use]
    pub fn asic_name(self) -> &'static str {
        ngfxe_fw_kb::bb5::asic(self.asic).unwrap_or("asic")
    }
}

/// A `C8` erase entry of a `B2` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EraseEntry {
    /// The entry kind (`0x12` measured).
    pub kind: u8,
    /// The device.
    pub dev: Dev,
    /// The areas, `(start, end_inclusive)`.
    pub areas: Vec<(u32, u32)>,
}

/// The tokens of a `B2` file, read with their BB5 meanings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    /// `C2`.
    pub platform: Option<String>,
    /// `C3`.
    pub algorithm: Option<String>,
    /// `E6`: the build time, Unix seconds.
    pub time: Option<u32>,
    /// `F4`, every occurrence: the image builder's text.
    pub tool: Vec<String>,
    /// `D4`: the entries (`u8` entry size first).
    pub asic: Vec<Vec<u8>>,
    /// `C8`.
    pub erase: Vec<EraseEntry>,
    /// `C8` did not parse with the BB5 layout.
    pub erase_raw: bool,
    /// `F7`: the record count and the two bytes after it.
    pub records: Option<(u32, u8, u8)>,
    /// `F3`: the embedded `B0` loader (a file range).
    pub loader: Option<Range<u64>>,
    /// `FA`: the embedded `B1` flash algorithm (a file range).
    pub algorithm_file: Option<Range<u64>>,
    /// `ED`: names.
    pub names: Vec<String>,
    /// `E7`: the application engine's phone type.
    pub ape_type: Option<String>,
    /// `E8`: the application engine's algorithm.
    pub ape_algorithm: Option<String>,
    /// `E1`: the application engine's supported hardware (entries after an entry-size byte).
    pub ape_hw: Vec<Vec<u8>>,
    /// Every token id in file order, with its value length.
    pub order: Vec<(u8, u64)>,
}

fn asciiz(v: &[u8]) -> String {
    let end = v.iter().position(|&c| c == 0).unwrap_or(v.len());
    v.get(..end)
        .unwrap_or_default()
        .iter()
        .map(|&c| {
            if (0x20..0x7F).contains(&c) || c == b'\n' {
                char::from(c)
            } else {
                '.'
            }
        })
        .collect()
}

/// Entries of `v` after its first byte, the entry size.
fn sized_entries(v: &[u8]) -> Vec<Vec<u8>> {
    let Some((&size, rest)) = v.split_first() else {
        return Vec::new();
    };
    if size == 0 {
        return Vec::new();
    }
    rest.chunks(usize::from(size)).map(<[u8]>::to_vec).collect()
}

/// The BB5 `C8` layout: `u8 count` then `count × {kind, len, asic, device, index, (start, end)*}`.
fn erase_entries(v: &[u8]) -> Option<Vec<EraseEntry>> {
    let (&count, mut rest) = v.split_first()?;
    let mut out = Vec::new();
    for _ in 0..count {
        let kind = *rest.first()?;
        let len = usize::from(*rest.get(1)?);
        let body = rest.get(2..2usize.checked_add(len)?)?;
        let dev = Dev::of(body)?;
        let pairs = body.get(3..)?;
        if pairs.len() % 8 != 0 {
            return None;
        }
        let areas = pairs
            .chunks_exact(8)
            .filter_map(|c| Some((be_u32(c, 0)?, be_u32(c, 4)?)))
            .collect();
        out.push(EraseEntry { kind, dev, areas });
        rest = rest.get(2usize.checked_add(len)?..)?;
    }
    rest.is_empty().then_some(out)
}

/// An embedded loader container (`F3`'s `B0`, `FA`'s `B1`): its type, header and token walk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Embedded {
    /// The container type.
    pub kind: Option<Kind>,
    /// Whether its token walk consumed exactly `N` tokens onto `5 + L`.
    pub walks: bool,
    /// Its `C2`/`C3` text.
    pub name: Option<String>,
    /// Its `dataBin` length.
    pub data_len: u64,
}

/// Reads the embedded container at `range` of the token area `head`.
#[must_use]
pub fn embedded(head: &[u8], range: &Range<u64>) -> Option<Embedded> {
    let v = head.get(usize::try_from(range.start).ok()?..usize::try_from(range.end).ok()?)?;
    let s = header::sniff(v, v.len() as u64)?;
    let t = walk_tokens(v, &s);
    let name = t
        .tokens
        .iter()
        .find(|k| k.id == 0xC2 || k.id == 0xC3)
        .map(|k| asciiz(k.bytes(v)));
    Some(Embedded {
        kind: Some(s.kind),
        walks: t.count_ok && t.lands && t.overrun.is_none(),
        name,
        data_len: (v.len() as u64).saturating_sub(s.payload_at()),
    })
}

/// One record's BB5 header fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockHeader {
    /// `0x54` data, `0x5D` certificate.
    pub ctype: u8,
    /// The block type (the header's third byte).
    pub block: u8,
    /// Where.
    pub dev: Dev,
    /// The file range of the middle of the body: `01` for `0x17`, the name of a `0x2E` block; empty for a certificate.
    pub middle: Range<u64>,
    /// The payload length.
    pub len: u32,
    /// The address.
    pub address: u32,
}

/// The BB5 header of record `r`, from the fields its walk read.
#[must_use]
pub fn block_header(r: &Record) -> Option<BlockHeader> {
    let (ctype, block, dev, middle, address) = match &r.body {
        Body::Bb5Block {
            block,
            dev,
            middle,
            address,
        } => (0x54, *block, *dev, middle.clone(), *address),
        Body::Bb5Cert { block, dev, address } => (0x5D, *block, *dev, 0..0, *address),
        _ => return None,
    };
    Some(BlockHeader {
        ctype,
        block,
        dev,
        middle,
        len: u32::try_from(r.len()).ok()?,
        address,
    })
}

/// A certificate's content, by its payload's first word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertContent {
    /// The common header of a code or data partition.
    Common(Common),
    /// KEYS (identify-only).
    Keys,
    /// PRIMAPP (identify-only).
    PrimApp,
    /// PAPUBKEYS (identify-only).
    PaPubKeys,
    /// PASUBTOC: the names of its 32-byte entries (identify-only).
    PaSubToc(Vec<String>),
    /// Anything else: the first word.
    Other(u32),
}

/// The common header's fields read so far (its layout re-measured: little-endian words).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Common {
    /// `+0x04` (2 measured).
    pub version: u32,
    /// `+0x08`: one of two values per product line (a key or certificate id, \[H\]).
    pub key_id: u32,
    /// `+0x0C`: a Unix time (the signing time, \[H\]).
    pub time: u32,
    /// `+0x1C`: the first partition byte hashed.
    pub start: u32,
    /// `+0x20`: the last partition byte hashed; 0 = the hash covers a table at `start`.
    pub last: u32,
    /// `+0x24`: the SHA-1.
    pub sha1: [u8; 20],
}

/// A certificate record (`0x5D`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cert {
    /// The record's index.
    pub record: usize,
    /// The block type (`0x27` a partition, `0x28` the public keys).
    pub block: u8,
    /// The partition name.
    pub name: String,
    /// Where.
    pub dev: Dev,
    /// The partition's address (`0xFFFFFFFF` for PAPUBKEYS on NOR).
    pub address: u32,
    /// The certificate's length.
    pub len: u32,
    /// The first key digest (a key hierarchy's id: a partition is certified once per hierarchy).
    pub key: [u8; 20],
    /// What the payload holds.
    pub content: CertContent,
    /// The payload's range in the file: the partition's first `len` bytes.
    pub payload: Range<u64>,
}

/// One TOC entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TocEntry {
    /// The name.
    pub name: String,
    /// The absolute address (the table's address + the entry's offset).
    pub address: u64,
    /// The size.
    pub size: u32,
    /// The words at `+8` and `+0x0C`.
    pub words: (u32, u32),
    /// `+0x10`: a load address, or 0.
    pub load: u32,
}

/// A table of contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toc {
    /// Where it is.
    pub address: u64,
    /// The device it is on.
    pub dev: Dev,
    /// Its entries.
    pub entries: Vec<TocEntry>,
    /// How many entries land on a certificate of the file.
    pub on_certs: usize,
}

/// 32-byte entries at `at` of `b` (at most `max`), up to an all-`FF` or all-zero entry; `None` when an entry's name
/// is not printable ASCII.
fn toc_entries(b: &[u8], base: u64, max: usize) -> Option<Vec<TocEntry>> {
    let mut out = Vec::new();
    for e in b.chunks_exact(32).take(max) {
        if e.iter().all(|&c| c == 0xFF) || e.iter().all(|&c| c == 0) {
            break;
        }
        let raw = e.get(20..32)?;
        let end = raw.iter().position(|&c| c == 0).unwrap_or(12);
        let name = raw.get(..end)?;
        if name.is_empty()
            || !name.iter().all(|&c| (0x21..0x7F).contains(&c))
            || raw.get(end..)?.iter().any(|&c| c != 0)
        {
            return None;
        }
        out.push(TocEntry {
            name: String::from_utf8_lossy(name).into(),
            address: base.saturating_add(u64::from(le_u32(e, 0)?)),
            size: le_u32(e, 4)?,
            words: (le_u32(e, 8)?, le_u32(e, 12)?),
            load: le_u32(e, 16)?,
        });
    }
    Some(out)
}

/// What a partition's data starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Image {
    /// An EKA1 `TRomHeader`: an ARM branch first, a page-aligned `iRomBase` at `+0x8C` and the root list, the
    /// primary and the secondary file inside the ROM.
    RomEka1,
    /// An EKA2 `TRomHeader` (`iRomHeaderSize` 0x200 at `+0xC0`).
    RomEka2,
    /// An EKA2 `TExtensionRomHeader` (root list = base + 0x80).
    ExtRomEka2,
    /// `ROFS`.
    Rofs,
    /// `ROFx`.
    Rofx,
    /// A FAT boot sector.
    Fat,
    /// A PPM window, little-endian (`\0MPP`).
    PpmLe,
    /// A CNT content image, little-endian (`F0F0 0100`).
    CntLe,
    /// Raw DEFLATE (a compressed partition).
    Deflate,
    /// Anything else.
    Other,
    /// No bytes (fill).
    Empty,
}

/// A partition: a certificate's or a TOC entry's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partition {
    /// The name.
    pub name: String,
    /// Where.
    pub dev: Dev,
    /// Its address.
    pub address: u64,
    /// Its size from the TOC, when the file has one.
    pub size: Option<u32>,
    /// Its certificates (one per key hierarchy).
    pub certs: usize,
    /// Bytes the file writes inside it (after the certificate).
    pub written: u64,
    /// What its data starts with (at the common header's start, else after the certificate).
    pub image: Image,
    /// What starts at `address + 0x1000`, where an OS image begins.
    pub image_1000: Image,
    /// Whether its data is raw DEFLATE.
    pub deflated: bool,
    /// An OS image or file system inside it: the partition offset it starts at (in the uncompressed data; 0x1000,
    /// or the end of the certificate) and its kind.
    pub os: Option<(u64, Image)>,
    /// How its data is stored.
    pub stored: Stored,
    /// The data hashes: none without a common header, else the partition's, then its table's entries'.
    pub sha1: Vec<Hashed>,
    /// Where the partition's image lies in its device space, for a view of it.
    pub view: Option<PartView>,
}

/// A partition's image: the certificate's bytes from the data's start when it lies inside the certificate, then
/// bytes of its device space; for a compressed partition, the length they inflate to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PartView {
    /// The file range of the certificate bytes the image starts with (a common header's `start` below the
    /// certificate's length, 0x3D0 measured).
    pub prefix: Option<Range<u64>>,
    /// The address the image continues at: `address + 0x1000` where an OS image or a file system starts there,
    /// else the data's start past the certificate (the common header's `start`, or the end of the certificate).
    pub at: u64,
    /// Its length in the space (for a compressed partition, the compressed input's).
    pub len: u64,
    /// A compressed partition's inflated length (`last + 1 − start` of its common header).
    pub inflated: Option<u64>,
    /// The inflated bytes the view skips: those before the OS image it holds.
    pub skip: u64,
}

/// A `B2` file's BB5 structure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bb5 {
    /// The tokens.
    pub tokens: Tokens,
    /// The embedded `B0` of `F3`.
    pub loader: Option<Embedded>,
    /// The embedded `B1` of `FA`.
    pub algorithm_file: Option<Embedded>,
    /// Per `(ctype, block type, dev)`: records and payload bytes.
    pub blocks: Vec<((u8, u8, Dev), usize, u64)>,
    /// Records whose header did not parse with the BB5 layout.
    pub odd_headers: usize,
    /// The certificates.
    pub certs: Vec<Cert>,
    /// The TOC, when found.
    pub toc: Option<Toc>,
    /// The partitions.
    pub partitions: Vec<Partition>,
    /// What the file's first data block starts with, per device (a variant or a user area has no certificate).
    pub first_image: Vec<(Dev, u64, Image)>,
    /// The OS images and file systems no certificate owns ([`Loose`]): a variant's ROFx, a user area's FAT, a core
    /// ROFS written after the certified core.
    pub images: Vec<Loose>,
}

/// An OS image or a file system outside every partition: where a run of written data starts one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Loose {
    /// The device.
    pub dev: Dev,
    /// Its address.
    pub address: u64,
    /// Its length: to the next partition or image of the device, else to the end of the space.
    pub len: u64,
    /// Its kind.
    pub image: Image,
}

/// A partition's bytes, offsets relative to its address: its certificate's payload first (the partition's first
/// `cert.len()` bytes; the common header's `start` may lie inside it, 0x3D0 measured, `KBB5_CommonHeaderSize`'s "real
/// size"), then its device space.
struct PartBytes<'a> {
    v: &'a SpaceView,
    data: &'a [u8],
    base: u64,
    cert: &'a [u8],
}

/// How a partition's data is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stored {
    /// As it is.
    Plain,
    /// Raw DEFLATE after the certificate (a `*` name whose data inflates).
    Deflated,
    /// Compressed some other way (a `*` name whose data is not raw DEFLATE): its hash is not computed.
    Other,
}

/// One data hash a certificate carries and its verdict.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Hashed {
    /// The partition-relative bytes hashed, `start..last` with `last` inclusive (a table's: its entries' bytes).
    pub range: Range<u32>,
    /// The comparison.
    pub verdict: Verdict,
    /// The stored digest matched with bit 7 of its first byte inverted: every certificate-level digest of the
    /// images built from mid-2009 on is stored so (a hash table's own entries are not).
    pub marked: bool,
}

/// The BB5 spaces of `p`, each with its ASIC.
fn bb5_views(p: &Phoenix) -> impl Iterator<Item = (u8, &SpaceView)> {
    p.spaces.views.iter().filter_map(|v| match v.id {
        SpaceId::Bb5Dev(asic) => Some((asic, v)),
        _ => None,
    })
}

/// The device of `asic`'s space: its first data block's, or `Dev::default()` without one.
fn dev_of(p: &Phoenix, asic: u8) -> Dev {
    p.records()
        .iter()
        .find_map(|r| match r.body {
            Body::Bb5Block { dev, .. } if dev.asic == asic => Some(dev),
            _ => None,
        })
        .unwrap_or_default()
}

/// The boxed [`Bb5`] of a container, when it is a `B2`.
#[must_use]
pub fn analyse(p: &Phoenix, data: &[u8]) -> Option<Box<Bb5>> {
    (p.kind == Kind::B2).then(|| Box::new(Bb5::of(p, data)))
}

#[cfg(test)]
mod tests {
    use super::{Dev, erase_entries, sized_entries, toc_entries};

    #[test]
    fn erase_entries_read_the_bb5_c8_layout() {
        // one entry: kind 0x12, 3 device bytes and one area
        let v = [1u8, 0x12, 11, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0x0F, 0xFF];
        let e = erase_entries(&v).unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(
            e[0].dev,
            Dev {
                asic: 0,
                device: 3,
                index: 0
            }
        );
        assert_eq!(e[0].areas, [(0, 0xFFF)]);
        assert!(
            erase_entries(&[1, 0x12, 5, 0, 0, 0, 1, 2]).is_none(),
            "pairs not a multiple of 8"
        );
        assert!(erase_entries(&[2, 0x12, 3, 0, 0, 0]).is_none(), "the count says two");
        assert_eq!(sized_entries(&[4, 1, 2, 3, 4, 5, 6, 7, 8]).len(), 2);
        assert!(sized_entries(&[0, 1]).is_empty());
    }

    #[test]
    fn toc_entries_stop_at_fill_and_refuse_garbage_names() {
        let mut t = alloc::vec::Vec::new();
        for (off, name) in [(0x400u32, &b"NOLO"[..]), (0x10000, b"KEYS")] {
            let mut e = [0u8; 32];
            e[..4].copy_from_slice(&off.to_le_bytes());
            e[4..8].copy_from_slice(&0x100u32.to_le_bytes());
            e[20..20 + name.len()].copy_from_slice(name);
            t.extend_from_slice(&e);
        }
        t.extend_from_slice(&[0xFF; 32]);
        let e = toc_entries(&t, 0x400, 16).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].address, e[1].name.as_str()), (0x800, "KEYS"));
        t[20] = 0x01;
        assert!(toc_entries(&t, 0, 16).is_none());
    }
}
