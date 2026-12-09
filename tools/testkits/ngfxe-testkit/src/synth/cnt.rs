// SPDX-License-Identifier: MPL-2.0

//! The 3220's sector store, synthesised: 64 KiB blocks of 126 slots, each a status, a sector's number and its 512 bytes
//! (`ngfxe-fmt-cnt` has the layout). Validated by: the 3220's images, whose 43 blocks hold one live copy of each sector.

/// A block's bytes.
pub const BLOCK: usize = 0x1_0000;
/// A block's slots.
pub const SLOTS: usize = 126;
/// A live slot's status.
pub const LIVE: u16 = 0xFFF0;
/// The status of a copy that is being written, and of the one it replaces until it is live.
pub const WRITING: u16 = 0xFFFC;
/// The same, being replaced.
pub const REPLACED: u16 = 0xFFC0;
/// The status of a sector's copy that was replaced, and of one its volume gave up.
pub const DEAD: u16 = 0xFF00;
/// The same, given up by the volume.
pub const GIVEN_UP: u16 = 0xFF30;

/// The status of a block set aside for a clean-up, of one being filled, and of a full one while it is cleaned.
pub const SET_ASIDE: u16 = 0xFFF0;
/// The same, being filled.
pub const FILLING: u16 = 0xFFC0;
/// The same, being cleaned.
pub const CLEANED: u16 = 0xFC00;

/// A slot to write.
#[derive(Clone, Debug)]
pub struct SlotSpec {
    /// Its status.
    pub status: u16,
    /// Its sector's number.
    pub sector: u32,
    /// The sector's bytes, at most 512.
    pub data: Vec<u8>,
}

impl SlotSpec {
    /// A live copy of `sector`.
    #[must_use]
    pub fn live(sector: u32, data: &[u8]) -> SlotSpec {
        SlotSpec {
            status: LIVE,
            sector,
            data: data.to_vec(),
        }
    }
}

/// A block of `slots`, with its status and how often it was erased.
///
/// # Panics
/// For more slots than a block has.
#[must_use]
pub fn block(status: u16, erased: u16, slots: &[SlotSpec]) -> Vec<u8> {
    assert!(slots.len() <= SLOTS, "a block has {SLOTS} slots");
    let mut b = vec![0xFF; BLOCK];
    b[..4].copy_from_slice(&[0xF0, 0xF0, 0, 1]);
    b[4..6].copy_from_slice(&status.to_be_bytes());
    b[6..8].copy_from_slice(&erased.to_be_bytes());
    b[BLOCK - 2..].copy_from_slice(&[0xF0, 0xF0]);
    for (s, at) in slots.iter().zip((8..).step_by(520)) {
        b[at..at + 2].copy_from_slice(&s.status.to_be_bytes());
        b[at + 4..at + 8].copy_from_slice(&s.sector.to_be_bytes());
        b[at + 8..at + 8 + s.data.len()].copy_from_slice(&s.data);
    }
    b
}

/// `slots` over as many blocks as they need, the last one still being filled, and a formatted block after them.
#[must_use]
pub fn store(slots: &[SlotSpec]) -> Vec<u8> {
    let mut out: Vec<u8> = slots
        .chunks(SLOTS)
        .flat_map(|c| block(if c.len() == SLOTS { 0xFF00 } else { 0xFFC0 }, 1, c))
        .collect();
    out.extend(block(0xFFFC, 1, &[]));
    out
}

/// The slots of `volume`: a live copy of every sector that is not all zeros.
#[must_use]
pub fn slots_of(volume: &[u8]) -> Vec<SlotSpec> {
    volume
        .chunks(512)
        .zip(0u32..)
        .filter(|(s, _)| s.iter().any(|b| *b != 0))
        .map(|(s, n)| SlotSpec::live(n, s))
        .collect()
}
