// SPDX-License-Identifier: MPL-2.0

//! A memory card's image: its sectors in pieces, the empty ones not held, its file, and a raw image in and out; the
//! file a SIM card is kept in; and a DiskOnChip's contents, their file, the volumes on it and the images in one of them. The
//! last four are [`sim`], [`disk`], [`volumes`] and [`images`].
//!
//! A card is mostly empty, so an [`Image`] holds only the [`PIECE`]s that are not all zero, and so does its file
//! ([`Image::to_file`], `docs/formats/memory-card.md`): a new 32 MB card is a few kilobytes. A clone shares its pieces until
//! one of the two is written, so the card as a session laid it costs nothing beside the card as it is now, and
//! [`Image::changed`] finds what differs without reading what is shared.
//!
//! A host that keeps a running phone's card adds what changed to the end of its file ([`Written`]).
//!
//! A card can have a password, which the phone sets and the card itself checks ([`Image::password`]). The file keeps it; a
//! raw image, as from a real card, has only sectors. Nothing here asks for it: the files on the card are its holder's.
//!
//! [`Image::open`] takes the file or a raw image, as a card reader makes one ([`Image::from_raw`], [`Image::raw`]). The
//! bytes may be a stranger's: lengths are bounded before anything is allocated. `no_std` + `alloc`; nothing here panics.

#![no_std]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

extern crate alloc;

pub mod disk;
pub mod images;
pub mod sim;
pub mod volumes;
mod written;

use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u32, le_u64};
use ngfxe_bytes::{IoError, ReadAt};
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64, fnv1a64_of};

pub use written::{ADDED_MAX, Addition, Written};

/// A sector's bytes: what a card reads and writes at once.
pub const SECTOR: usize = 512;
/// A piece's bytes: what an image and its file hold or leave out.
pub const PIECE: usize = 4096;
/// A piece's sectors.
const PER_PIECE: u32 = 8;
/// The smallest card taken, in sectors (1 MiB).
pub const SECTORS_MIN: u32 = 2048;
/// The largest, in sectors (1 GiB): what the card's own size registers can say with sectors of 512 bytes.
pub const SECTORS_MAX: u32 = 4096 << 9;
/// A 32 MB card's sectors: 62,720, as such cards have it, less than 32 MiB.
pub const SECTORS_32_MB: u32 = 62_720;

/// The file's first bytes.
pub const MAGIC: [u8; 8] = *b"NGFXCARD";
/// The file's version.
pub const VERSION: u32 = 1;
/// The longest password a card takes, bytes.
pub const PASSWORD_MAX: usize = 16;
/// The file's head: the magic, the version, the sectors, the count of pieces, the password's length and the password.
const HEAD: usize = 24 + PASSWORD_MAX;
/// A piece in the file: its number and its bytes.
const ENTRY: usize = 4 + PIECE;
/// The longest file of a card: the largest one's, every piece in it, with the check at its end and what was added since.
pub const FILE_MAX: u64 = (HEAD + ENTRY * (SECTORS_MAX / PER_PIECE) as usize + 8) as u64 + ADDED_MAX;

const ZERO: [u8; SECTOR] = [0; SECTOR];

/// Why bytes hold no card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CardError {
    /// A card's file that ends too early or whose check does not hold.
    #[error("the memory card's file is damaged or cut short")]
    Damaged,
    /// A file of a later version.
    #[error("the memory card's file is of a later version ({0}) than this reads")]
    Later(u32),
    /// A size no card here has.
    #[error("a memory card of {0} bytes is outside what is taken (1 MiB to 1 GiB, in whole sectors of 512 bytes)")]
    Size(u64),
}

/// How a card says its size (`C_SIZE` and `C_SIZE_MULT` of its register): `(c + 1) << (mult + 2)` sectors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    /// `C_SIZE`, 12 bits.
    pub c_size: u16,
    /// `C_SIZE_MULT`, 3 bits.
    pub mult: u8,
}

/// How a card of `sectors` says its size, with the smallest multiplier that can; `None` where none says it exactly.
#[must_use]
pub fn geometry(sectors: u32) -> Option<Geometry> {
    (0u8..8).find_map(|mult| {
        let shift = u32::from(mult).saturating_add(2);
        let units = sectors.checked_shr(shift)?;
        let exact = units.checked_shl(shift) == Some(sectors);
        let c_size = u16::try_from(units.checked_sub(1)?).ok().filter(|c| *c < 4096)?;
        exact.then_some(Geometry { c_size, mult })
    })
}

type Piece = Arc<[u8; PIECE]>;

/// A card's sectors, and its password. Two are equal where every sector and the password read the same.
#[derive(Clone, Debug)]
pub struct Image {
    sectors: u32,
    /// Empty where it has none.
    password: Vec<u8>,
    /// Each piece by its number, none where it is all zero.
    pieces: Vec<Option<Piece>>,
}

impl PartialEq for Image {
    fn eq(&self, other: &Image) -> bool {
        self.sectors == other.sectors && self.password == other.password && self.changed(other).next().is_none()
    }
}

impl Eq for Image {}

impl Image {
    /// An empty card of `sectors`, every byte zero.
    ///
    /// # Errors
    /// [`CardError::Size`] for one outside [`SECTORS_MIN`] to [`SECTORS_MAX`], or that no card's register can say.
    pub fn blank(sectors: u32) -> Result<Image, CardError> {
        let size = u64::from(sectors).saturating_mul(SECTOR as u64);
        if !(SECTORS_MIN..=SECTORS_MAX).contains(&sectors) || geometry(sectors).is_none() {
            return Err(CardError::Size(size));
        }
        let mut pieces = Vec::new();
        pieces.resize(sectors.div_ceil(PER_PIECE) as usize, None);
        Ok(Image {
            sectors,
            password: Vec::new(),
            pieces,
        })
    }

    /// The size, in bytes, of the card in a file of `len` bytes that begins with `head` (24 bytes are enough): without the rest
    /// read, so of a file whose end is damaged too. `None` where it is no card's.
    #[must_use]
    pub fn size_in(head: &[u8], len: u64) -> Option<u64> {
        let sectors = if head.starts_with(&MAGIC) {
            u64::from(le_u32(head, 12)?)
        } else {
            len.checked_div(SECTOR as u64)
                .filter(|_| len.is_multiple_of(SECTOR as u64))?
        };
        let ok = (u64::from(SECTORS_MIN)..=u64::from(SECTORS_MAX)).contains(&sectors);
        ok.then(|| sectors.saturating_mul(SECTOR as u64))
    }

    /// The card in `bytes`: its file, or a raw image.
    ///
    /// # Errors
    /// [`CardError`].
    pub fn open(bytes: &[u8]) -> Result<Image, CardError> {
        if bytes.starts_with(&MAGIC) {
            Image::from_file(bytes).map(|(card, _)| card)
        } else {
            Image::from_raw(bytes)
        }
    }

    /// The card in its file, with the additions that hold, and how far that is.
    fn from_file(bytes: &[u8]) -> Result<(Image, written::Read), CardError> {
        if !bytes.starts_with(&MAGIC) {
            return Err(CardError::Damaged);
        }
        let word = |at| le_u32(bytes, at).ok_or(CardError::Damaged);
        let version = word(8)?;
        if version != VERSION {
            return Err(CardError::Later(version));
        }
        let count = word(16)? as usize;
        let body = count.checked_mul(ENTRY).and_then(|n| n.checked_add(HEAD));
        let (held, check) = body
            .and_then(|n| Some((bytes.get(..n)?, le_u64(bytes, n)?)))
            .ok_or(CardError::Damaged)?;
        if fnv1a64_of(held) != check {
            return Err(CardError::Damaged);
        }
        let mut card = Image::blank(word(12)?)?;
        let password = bytes.get(24..HEAD).unwrap_or_default().get(..word(20)? as usize);
        card.set_password(password.ok_or(CardError::Damaged)?);
        let mut next = 0u32;
        for e in held.get(HEAD..).unwrap_or_default().chunks_exact(ENTRY) {
            let (n, piece) = e.split_first_chunk::<4>().ok_or(CardError::Damaged)?;
            let n = u32::from_le_bytes(*n);
            let slot = card.pieces.get_mut(n as usize).filter(|_| n >= next);
            let piece: &[u8; PIECE] = piece.try_into().map_err(|_| CardError::Damaged)?;
            *slot.ok_or(CardError::Damaged)? = held_piece(piece);
            next = n.saturating_add(1);
        }
        let read = written::take(&mut card, bytes, held.len().saturating_add(8), check);
        Ok((card, read))
    }

    /// The card a raw image holds, sector after sector. One of a size no card can say is made larger by empty sectors, to
    /// the next that can be said.
    ///
    /// # Errors
    /// [`CardError::Size`].
    pub fn from_raw(raw: &[u8]) -> Result<Image, CardError> {
        let size = CardError::Size(raw.len() as u64);
        let whole = u32::try_from(raw.len() / SECTOR).ok();
        let sectors = whole
            .filter(|n| raw.len().is_multiple_of(SECTOR) && (SECTORS_MIN..=SECTORS_MAX).contains(n))
            .ok_or(size)?;
        let fits = (2u32..10)
            .filter_map(|shift| {
                let unit = 1u32.checked_shl(shift)?;
                let n = sectors.checked_next_multiple_of(unit)?;
                (n.checked_shr(shift)? <= 4096).then_some(n)
            })
            .min();
        let mut card = Image::blank(fits.ok_or(size)?)?;
        for (slot, piece) in card.pieces.iter_mut().zip(raw.chunks(PIECE)) {
            let mut whole = [0; PIECE];
            if let Some(to) = whole.get_mut(..piece.len()) {
                to.copy_from_slice(piece);
            }
            *slot = held_piece(&whole);
        }
        Ok(card)
    }

    /// The card's sectors.
    #[must_use]
    pub fn sectors(&self) -> u32 {
        self.sectors
    }

    /// The card's password, empty where it has none.
    #[must_use]
    pub fn password(&self) -> &[u8] {
        &self.password
    }

    /// Gives the card a password, or takes it away with none; `false`, with nothing changed, for one longer than
    /// [`PASSWORD_MAX`].
    pub fn set_password(&mut self, password: &[u8]) -> bool {
        if password.len() > PASSWORD_MAX {
            return false;
        }
        self.password = password.to_vec();
        true
    }

    /// Whether every sector is empty.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.pieces.iter().all(Option::is_none)
    }

    /// Sector `n`; `None` past the card's end.
    #[must_use]
    pub fn sector(&self, n: u32) -> Option<&[u8; SECTOR]> {
        if n >= self.sectors {
            return None;
        }
        let piece = self.pieces.get((n / PER_PIECE) as usize)?;
        let at = (n % PER_PIECE) as usize;
        match piece {
            Some(p) => p.as_chunks::<SECTOR>().0.get(at),
            None => Some(&ZERO),
        }
    }

    /// Writes sector `n`; `false`, with nothing written, past the card's end.
    pub fn write(&mut self, n: u32, sector: &[u8; SECTOR]) -> bool {
        if n >= self.sectors {
            return false;
        }
        let Some(slot) = self.pieces.get_mut((n / PER_PIECE) as usize) else {
            return false;
        };
        if slot.is_none() && *sector == ZERO {
            return true;
        }
        let piece = Arc::make_mut(slot.get_or_insert_with(|| Arc::new([0; PIECE])));
        if let Some(to) = piece.as_chunks_mut::<SECTOR>().0.get_mut((n % PER_PIECE) as usize) {
            *to = *sector;
        }
        true
    }

    /// The pieces, by number, that differ from `other`'s, a piece only one of the two has among them.
    pub fn changed<'a>(&'a self, other: &'a Image) -> impl Iterator<Item = u32> + 'a {
        let n = self.pieces.len().max(other.pieces.len());
        (0..u32::try_from(n).unwrap_or(u32::MAX)).filter(move |i| {
            let of = |c: &'a Image| c.pieces.get(*i as usize).and_then(Option::as_ref);
            match (of(self), of(other)) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b) && a != b,
                (Some(p), None) | (None, Some(p)) => p.iter().any(|b| *b != 0),
                (None, None) => false,
            }
        })
    }

    /// Piece `n`'s bytes, all zero where it is not held.
    #[must_use]
    pub fn piece(&self, n: u32) -> [u8; PIECE] {
        match self.pieces.get(n as usize) {
            Some(Some(p)) => **p,
            _ => [0; PIECE],
        }
    }

    /// Lays piece `n`; `false`, with nothing laid, past the card's end.
    pub fn lay(&mut self, n: u32, piece: &[u8; PIECE]) -> bool {
        match self.pieces.get_mut(n as usize) {
            Some(slot) => {
                *slot = held_piece(piece);
                true
            }
            None => false,
        }
    }

    /// The card's digest: the sectors and the password, then each piece that is not all zero, by number and bytes.
    #[must_use]
    pub fn digest(&self) -> u64 {
        let start = fnv1a64(
            fnv1a64(FNV1A64_OFFSET, &self.sectors.to_le_bytes()),
            &self.padded_password(),
        );
        self.held()
            .fold(start, |h, (n, p)| fnv1a64(fnv1a64(h, &n.to_le_bytes()), p.as_slice()))
    }

    /// The password's length, then the password with zeros after it, as the file has them.
    fn padded_password(&self) -> [u8; 4 + PASSWORD_MAX] {
        let mut out = [0; 4 + PASSWORD_MAX];
        let len = u32::try_from(self.password.len()).unwrap_or(0).to_le_bytes();
        for (to, b) in out.iter_mut().zip(len.iter().chain(&self.password)) {
            *to = *b;
        }
        out
    }

    /// The pieces that are not all zero, by number.
    fn held(&self) -> impl Iterator<Item = (u32, &Piece)> {
        (0u32..)
            .zip(&self.pieces)
            .filter_map(|(n, p)| p.as_ref().map(|p| (n, p)))
            .filter(|(_, p)| p.iter().any(|b| *b != 0))
    }

    /// The card's file.
    #[must_use]
    pub fn to_file(&self) -> Vec<u8> {
        let count = self.held().count();
        let mut out = Vec::with_capacity(count.saturating_mul(ENTRY).saturating_add(HEAD).saturating_add(8));
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&self.sectors.to_le_bytes());
        out.extend_from_slice(&u32::try_from(count).unwrap_or(u32::MAX).to_le_bytes());
        out.extend_from_slice(&self.padded_password());
        for (n, p) in self.held() {
            out.extend_from_slice(&n.to_le_bytes());
            out.extend_from_slice(p.as_slice());
        }
        let check = fnv1a64_of(&out);
        out.extend_from_slice(&check.to_le_bytes());
        out
    }

    /// The card's bytes from its start to the end of the last piece that is not all zero: as [`Image::raw`], without the empty
    /// end.
    #[must_use]
    pub fn used(&self) -> Vec<u8> {
        let last = self.held().map(|(n, _)| n as usize).last();
        self.bytes_to(last.map_or(0, |n| n.saturating_add(1)))
    }

    /// The card as a raw image, every sector in order: what a card reader reads of a real one.
    #[must_use]
    pub fn raw(&self) -> Vec<u8> {
        self.bytes_to(self.pieces.len())
    }

    /// The bytes of the first `count` pieces, no more than the card has.
    fn bytes_to(&self, count: usize) -> Vec<u8> {
        let most = usize::try_from(self.len()).unwrap_or(0);
        let len = count.saturating_mul(PIECE).min(most);
        let mut out = Vec::with_capacity(count.saturating_mul(PIECE));
        for p in self.pieces.iter().take(count) {
            match p {
                Some(p) => out.extend_from_slice(p.as_slice()),
                None => out.resize(out.len().saturating_add(PIECE), 0),
            }
        }
        out.truncate(len);
        out
    }
}

/// The card's sectors in order, as [`Image::raw`] gives them whole.
impl ReadAt for Image {
    fn len(&self) -> u64 {
        u64::from(self.sectors).saturating_mul(SECTOR as u64)
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let part = |n: Option<u64>| usize::try_from(n?).ok();
        let (n, within) = (
            part(off.checked_div(SECTOR as u64)),
            part(off.checked_rem(SECTOR as u64)),
        );
        let sector = n.and_then(|n| self.sector(u32::try_from(n).ok()?));
        let from = sector.zip(within).and_then(|(s, at)| s.get(at..)).unwrap_or_default();
        let len = from.len().min(buf.len());
        for (to, b) in buf.iter_mut().zip(from) {
            *to = *b;
        }
        Ok(len)
    }
}

/// A piece as an image holds it: none where it is all zero.
fn held_piece(p: &[u8; PIECE]) -> Option<Piece> {
    p.iter().any(|b| *b != 0).then(|| Arc::new(*p))
}
