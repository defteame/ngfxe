// SPDX-License-Identifier: MPL-2.0

//! A card's file added to: what changed on the card since it was last written goes to the file's end, checked in a chain from the
//! file's own check, so a host that keeps a running phone's card writes a little and not the card again
//! (`docs/formats/memory-card.md#additions`). A write that was cut short leaves an addition that does not hold: it is left out, and
//! the card is as it was before.

use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u32, le_u64};
use ngfxe_digest::fnv::fnv1a64;

use super::{ENTRY, Image, PIECE};

/// An addition's head: the count of its pieces, then the password's length and the password.
const HEAD: usize = 8 + super::PASSWORD_MAX;
/// The check at the end of the file's first part, and of each addition.
const CHECK: usize = 8;
/// The most bytes that are added to a file before it is written whole again.
pub const ADDED_MAX: u64 = 4 << 20;

/// How far a file was read: the end of its first part, of all that holds, and the check there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Read {
    pub(super) first: usize,
    pub(super) end: usize,
    pub(super) check: u64,
}

/// Lays the additions in `file` over `card`, its first part ending at `first` with `check`, as far as they hold.
pub(super) fn take(card: &mut Image, file: &[u8], first: usize, check: u64) -> Read {
    let mut r = Read {
        first,
        end: first,
        check,
    };
    while let Some((len, check)) = take_one(card, file.get(r.end..).unwrap_or_default(), r.check) {
        r.end = r.end.saturating_add(len);
        r.check = check;
    }
    r
}

/// The addition `bytes` begin with, after a part with the check `after`: its length and its check, laid over `card` whole or not
/// at all.
fn take_one(card: &mut Image, bytes: &[u8], after: u64) -> Option<(usize, u64)> {
    let end = (le_u32(bytes, 0)? as usize).checked_mul(ENTRY)?.checked_add(HEAD)?;
    let held = bytes.get(..end)?;
    let check = le_u64(bytes, end)?;
    if fnv1a64(after, held) != check {
        return None;
    }
    let password = held.get(8..HEAD)?.get(..le_u32(held, 4)? as usize)?;
    let pieces = || {
        held.get(HEAD..)
            .unwrap_or_default()
            .chunks_exact(ENTRY)
            .filter_map(|e| e.split_first_chunk::<4>())
            .map(|(n, piece)| (u32::from_le_bytes(*n), piece))
    };
    if pieces().any(|(n, _)| n as usize >= card.pieces.len()) {
        return None;
    }
    card.set_password(password);
    for (n, piece) in pieces() {
        card.lay(n, piece.try_into().ok()?);
    }
    Some((end.checked_add(CHECK)?, check))
}

/// What goes to a file's end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addition {
    /// Where: the end of all that holds. What lies there already is the rest of a write that was cut short.
    pub at: u64,
    /// The check that lies before it.
    pub after: u64,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// A card's file as it was last written.
#[derive(Clone, Debug)]
pub struct Written {
    card: Image,
    end: u64,
    check: u64,
    added: u64,
}

impl Written {
    /// `card` as its file, whole.
    #[must_use]
    pub fn whole(card: &Image) -> (Written, Vec<u8>) {
        let file = card.to_file();
        let check = file.len().checked_sub(CHECK).and_then(|n| le_u64(&file, n));
        let w = Written {
            card: card.clone(),
            end: file.len() as u64,
            check: check.unwrap_or(0),
            added: 0,
        };
        (w, file)
    }

    /// The card's file `file`, as it lies there. `None` where it can't be added to, and is written whole: a raw image, no card's
    /// file, or one whose end does not hold.
    #[must_use]
    pub fn of(file: &[u8]) -> Option<Written> {
        let (card, r) = Image::from_file(file).ok()?;
        (r.end == file.len()).then(|| Written {
            card,
            end: r.end as u64,
            check: r.check,
            added: r.end.saturating_sub(r.first) as u64,
        })
    }

    /// What `now` adds to the file, which is taken as written; with no bytes where nothing changed. `None` where the file is better
    /// written whole: after [`ADDED_MAX`].
    pub fn add(&mut self, now: &Image) -> Option<Addition> {
        let mut out = Addition {
            at: self.end,
            after: self.check,
            bytes: Vec::new(),
        };
        let changed: Vec<u32> = now.changed(&self.card).collect();
        if changed.is_empty() && now.password() == self.card.password() {
            return Some(out);
        }
        let len = changed
            .len()
            .checked_mul(ENTRY)?
            .checked_add(HEAD)?
            .checked_add(CHECK)? as u64;
        let added = self.added.checked_add(len).filter(|n| *n <= ADDED_MAX)?;
        if now.sectors() != self.card.sectors() {
            return None;
        }
        out.bytes.reserve(usize::try_from(len).unwrap_or(0));
        out.bytes
            .extend_from_slice(&u32::try_from(changed.len()).ok()?.to_le_bytes());
        out.bytes.extend_from_slice(&now.padded_password());
        for n in changed {
            out.bytes.extend_from_slice(&n.to_le_bytes());
            let piece: [u8; PIECE] = now.piece(n);
            out.bytes.extend_from_slice(&piece);
        }
        let check = fnv1a64(out.after, &out.bytes);
        out.bytes.extend_from_slice(&check.to_le_bytes());
        *self = Written {
            card: now.clone(),
            end: self.end.saturating_add(len),
            check,
            added,
        };
        Some(out)
    }
}
