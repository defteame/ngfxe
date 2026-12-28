// SPDX-License-Identifier: MPL-2.0

//! The mailbox between the two processors (the MDI) as the MCU's own descriptor lays it out: a table of the API RAM's
//! cells that the MCU's MDI driver reads. The DSP's program of the same image uses the same cells, so the descriptor
//! says which of the layouts an image has, with no knowledge of its build.
//!
//! | Word | What it names | Evidence |
//! |---|---|---|
//! | 1 | the m2d ring: the API RAM's first byte | \[C\] |
//! | 2 | the d2m ring, where the m2d ring ends | \[C\] |
//! | 3 to 6 | the four cursors, two bytes apart, the first where the d2m ring ends | \[C\] |
//! | 13, 14 | the frame counter's two halves | \[C\] |
//!
//! Read on the reference dies of the UPP line and on the 9500's modem image: one descriptor in each, of 250 and 250
//! elements or of 250 and 500, as the build's DSP code uses them. The dies of the TIKU and WD2 lines hold none. The
//! sizes also stand in the table's halfwords, but not in the Series 30 builds, so they are taken from the addresses.
//!
//! Every value here is an address or a count (public).

/// The API RAM's first byte at the MCU \[C\].
pub const API_RAM: u32 = 0x0500_0000;
/// The descriptor's words this reader looks at.
const WORDS: usize = 15;
/// The bytes of a ring's element, and from one cursor to the next.
const ELEMENT: u32 = 2;
/// The largest API RAM a descriptor may name cells of.
const MAX_BYTES: u32 = 0x1000;
/// A piece of erased flash. A die is mostly that, and no descriptor's second word is there.
const ERASED: [u8; 4096] = [0xFF; 4096];

/// Where the mailbox's cells are, as byte offsets from [`API_RAM`]: the m2d ring at 0, the d2m ring after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mailbox {
    /// Elements of the ring to the DSP.
    pub m2d_slots: u16,
    /// Elements of the ring from the DSP.
    pub d2m_slots: u16,
    /// The first cursor (m2d head), the other three after it.
    pub cursors: u32,
    /// The frame counter's high half, the low half after it.
    pub frame_counter: u32,
}

/// The mailbox the image's MCU descriptor lays out, or `None` where no table, or more than one layout, reads as one.
/// `image` starts at an address that is a multiple of 4, so its words are aligned.
#[must_use]
pub fn mailbox(image: &[u8]) -> Option<Mailbox> {
    let words = image.as_chunks::<4>().0;
    let mut named = image
        .chunks(ERASED.len())
        .zip((0..).step_by(ERASED.len() / 4))
        .filter(|(piece, _)| ERASED.get(..piece.len()) != Some(*piece))
        .flat_map(|(piece, at): (_, usize)| at..at.saturating_add(piece.len() / 4))
        .filter_map(|second| {
            let at = second.checked_sub(1)?;
            descriptor(words.get(at..at.checked_add(WORDS)?)?)
        });
    let first = named.next()?;
    named.all(|m| m == first).then_some(first)
}

/// The mailbox of `table`, if its addresses close: the rings back to back from the API RAM's first byte, the cursors
/// right after them, the frame counter after the cursors. Where the first ring ends the table says once alone.
fn descriptor(table: &[[u8; 4]]) -> Option<Mailbox> {
    let at = |k: usize| {
        u32::from_be_bytes(*table.get(k)?)
            .checked_sub(API_RAM)
            .filter(|o| *o < MAX_BYTES)
    };
    if at(1)? != 0 {
        return None;
    }
    let (d2m, cursors, frame_counter) = (at(2)?, at(3)?, at(13)?);
    let after = |cell: u32, n: u32| cell.checked_add(ELEMENT.checked_mul(n)?);
    let close = d2m > 0
        && cursors > d2m
        && (d2m | cursors) % ELEMENT == 0
        && (1..4).zip(4..7).all(|(n, k)| at(k) == after(cursors, n))
        && after(cursors, 4).is_some_and(|end| frame_counter >= end)
        && at(14) == after(frame_counter, 1);
    if !close {
        return None;
    }
    Some(Mailbox {
        m2d_slots: u16::try_from(d2m / ELEMENT).ok()?,
        d2m_slots: u16::try_from(cursors.checked_sub(d2m)? / ELEMENT).ok()?,
        cursors,
        frame_counter,
    })
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)] // hand-made tables
mod tests {
    use alloc::vec::Vec;

    use super::{API_RAM, Mailbox, WORDS, mailbox};

    /// After `before` other words, a descriptor of rings of 250 and `d2m` elements with the frame counter at `frame`.
    fn image(before: usize, d2m: u32, frame: u32) -> Vec<u8> {
        let cursors = API_RAM + 500 + 2 * d2m;
        let mut w = [0x0001_0000; WORDS];
        w[1..7].copy_from_slice(&[API_RAM, API_RAM + 500, cursors, cursors + 2, cursors + 4, cursors + 6]);
        w[13..].copy_from_slice(&[API_RAM + frame, API_RAM + frame + 2]);
        let mut b = alloc::vec![0xFF; 4 * before];
        b.extend(w.iter().flat_map(|w| w.to_be_bytes()));
        b
    }

    #[test]
    fn both_layouts_are_read_wherever_they_stand() {
        for (before, d2m_slots, cursors, frame_counter) in [(1, 250, 0x3E8, 0x650), (77, 500, 0x5DC, 0x844)] {
            let want = Mailbox {
                m2d_slots: 250,
                d2m_slots,
                cursors,
                frame_counter,
            };
            let b = image(before, u32::from(d2m_slots), frame_counter);
            assert_eq!(mailbox(&b), Some(want));
        }
        // across the pieces of erased flash passed over
        for before in 1008..1026 {
            let mut b = image(before, 250, 0x650);
            b.resize(3 * 4096, 0xFF);
            assert!(mailbox(&b).is_some(), "after {before} words");
        }
    }

    #[test]
    fn a_table_that_does_not_close_is_none() {
        assert_eq!(mailbox(&[]), None);
        assert_eq!(mailbox(&image(0, 250, 0x650)[4..]), None, "no word before the ring's");
        assert_eq!(mailbox(&image(0, 250, 0x3EE)), None, "the frame counter over a cursor");
        let whole = image(3, 500, 0x844);
        for cut in 1..whole.len() {
            assert_eq!(mailbox(&whole[..cut]), None, "cut at {cut}");
        }
        // the second ring's start isn't among them: no other word says it
        for word in [1, 3, 4, 5, 6, 13, 14] {
            let mut b = whole.clone();
            b[4 * (3 + word) + 3] ^= 0x10;
            assert_eq!(mailbox(&b), None, "word {word}");
        }
    }

    #[test]
    fn two_layouts_are_none_and_one_named_twice_is_it() {
        let two = [image(0, 250, 0x650), image(0, 500, 0x844)].concat();
        assert_eq!(mailbox(&two), None);
        let same = [image(0, 250, 0x650), image(2, 250, 0x650)].concat();
        assert_eq!(mailbox(&same), mailbox(&image(0, 250, 0x650)));
        assert!(mailbox(&same).is_some());
    }
}
