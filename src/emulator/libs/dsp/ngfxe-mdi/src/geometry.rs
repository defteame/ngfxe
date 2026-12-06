// SPDX-License-Identifier: MPL-2.0

//! The window's geometry: the first layout's constants, and [`Layout`], a DSP program's own.
//!
//! **The geometry closes exactly** \[D\]: m2d\[250\] u16 at `+0x000`, d2m\[250\] at `+0x1F4`, four u16 cursors at
//! `+0x3E8..+0x3EE`, the API RAM 0x7F0 bytes (the MDI descriptor's `+0x48` high half), the DSP's frame counter at
//! `+0x650/+0x652` [C code, D meaning] — three separately measured numbers (250 slots, the `0x1F4` stride and the
//! `0x3E8` cursor base) close to the byte. The order of the four cursors inside their block is **\[S\]** (only guest
//! firmware touching the cells can decide it). That is **the first layout** (the verified builds' programs'), the
//! constants below; a DSP program may lay its window out otherwise ([`Layout`]).

use crate::ring::Ring;

/// Slots per ring, 250 each way \[C\].
pub const SLOTS: u16 = 250;
/// The bytes of a ring of [`SLOTS`] elements: the longest record the first layout's rings, or the later layout's m2d
/// ring, can hold (a reader's destination).
pub const RECORD_BYTES: usize = SLOTS as usize * ELEM_BYTES as usize;
/// Usable m2d capacity: one slot reserved, or a full ring would alias to empty. `hw_mdi_m2d_space` (`0x013572B0`) ends
/// with a literal −1 \[C\].
pub const M2D_CAPACITY: u16 = SLOTS - 1;
/// Elements are 16-bit; an element's address is `base + index × 2` \[C\].
pub const ELEM_BYTES: u32 = 2;
/// The largest record in words: `M2D_CAPACITY − 1`, beyond which RH-20's send path asserts "MSG Too Big!" \[C\].
pub const MAX_MSG_WORDS: u16 = M2D_CAPACITY - 1;

/// The window's base \[D\].
pub const WIN_BASE: u32 = 0x0500_0000;
/// The rings and the cursors: 500 + 500 + 8 bytes, exactly.
pub const WIN_SIZE: u32 = 0x3F0;
/// MCU → DSP elements.
pub const M2D_BASE: u32 = 0x0500_0000;
/// DSP → MCU elements, where the m2d ring ends.
pub const D2M_BASE: u32 = 0x0500_01F4;
/// The m2d head: the MCU writes it (m2d producer) — \[S\] order within the block.
pub const M2D_HEAD: u32 = 0x0500_03E8;
/// The m2d tail: the DSP writes it (m2d consumer).
pub const M2D_TAIL: u32 = 0x0500_03EA;
/// The d2m head: the DSP writes it (d2m producer).
pub const D2M_HEAD: u32 = 0x0500_03EC;
/// The d2m tail: the MCU writes it (d2m consumer).
pub const D2M_TAIL: u32 = 0x0500_03EE;
/// The cursor block's first cell.
pub const CURSOR_BASE: u32 = 0x0500_03E8;
/// One past the cursor block.
pub const CURSOR_END: u32 = 0x0500_03F0;
/// The whole API RAM, the size the MDI descriptor's `+0x48` carries \[D\].
pub const API_SIZE: u32 = 0x7F0;
/// The DSP's TDMA frame counter, high half (API RAM `+0x650`; the MCU reads the two halves until they agree, 04.08
/// `0x0135715C`) [C code, "frame counter" D].
pub const DSP_FN_HI: u32 = 0x0500_0650;
/// The frame counter's low half (`+0x652`).
pub const DSP_FN_LO: u32 = 0x0500_0652;
/// The API RAM store's bytes in the first layout: 0x800, so the [`MACHINE_MASK`] fold is in bounds.
pub const STORE_BYTES: usize = 0x800;
/// The machine's fold mask over its 0x800-byte store (the first layout's, [`Layout::mask`]).
pub const MACHINE_MASK: u32 = 0x7FF;
/// The longest ring a layout may have: the later layout's d2m ring, 500 elements \[C\].
pub const MAX_SLOTS: u16 = 500;
/// The bytes of the longest ring a layout may have ([`MAX_SLOTS`] elements): the longest record any layout's ring can
/// hold (the tap's buffer, a transcript file's bound).
pub const MAX_RECORD_BYTES: usize = MAX_SLOTS as usize * ELEM_BYTES as usize;
/// The largest API RAM a layout may ask for: 4 KiB, the second window's size \[S\].
pub const MAX_API_BYTES: u32 = 0x1000;

// The frame counter's cells are inside the API RAM.
const _: () = assert!(DSP_FN_LO + 2 <= WIN_BASE + API_SIZE);
// The geometry closes: the m2d ring ends where the d2m ring starts, the d2m ring where the cursors start, and the four
// cursors where the window ends.
const _: () = assert!(M2D_BASE + SLOTS as u32 * ELEM_BYTES == D2M_BASE);
const _: () = assert!(D2M_BASE + SLOTS as u32 * ELEM_BYTES == CURSOR_BASE);
const _: () = assert!(CURSOR_BASE + 4 * ELEM_BYTES == CURSOR_END);
const _: () = assert!(WIN_BASE + WIN_SIZE == CURSOR_END);

/// **A layout of the window**: where a DSP program puts the two rings (m2d from [`WIN_BASE`], d2m right after it), the
/// four cursors (the m2d head first, then the m2d tail, the d2m head, the d2m tail, two bytes apart: their order
/// \[S\]), its frame counter's two halves, and the API RAM's bytes its cells need. A fact of the program: the node
/// builds the window from the descriptor's `ngfxe_desc::MailboxLayout`. Inferred \[D\] from the cells the DSP's code
/// and the MCU's descriptor name.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Layout {
    /// The m2d ring's elements.
    pub m2d_slots: u16,
    /// The d2m ring's elements.
    pub d2m_slots: u16,
    /// The m2d head's cell, the cursors' first.
    pub cursors: u32,
    /// The frame counter's high half's cell; its low half is the next.
    pub frame: u32,
    /// The API RAM's bytes from [`WIN_BASE`]: the window's region.
    pub api_bytes: u32,
}

impl Layout {
    /// **The first layout**, the verified builds' programs': two rings of 250, the cursors at `+0x3E8`, the frame
    /// counter at `+0x650`, the API RAM `0x7F0` bytes — the constants of this module.
    pub const RINGS_250_250: Layout = Layout {
        m2d_slots: SLOTS,
        d2m_slots: SLOTS,
        cursors: CURSOR_BASE,
        frame: DSP_FN_HI,
        api_bytes: API_SIZE,
    };

    /// **The later layout**, the later DSP generation's programs': the d2m ring of 500, the cursors at `+0x5DC`, the
    /// frame counter at `+0x844`, the API RAM `0x9E4` bytes — the first layout's `0x7F0` with every cell after the
    /// rings 500 bytes on (\[C:fw\] for the cells, \[D\] for the size, the silicon's \[U\]).
    pub const RINGS_250_500: Layout = Layout {
        m2d_slots: SLOTS,
        d2m_slots: MAX_SLOTS,
        cursors: WIN_BASE + 0x5DC,
        frame: WIN_BASE + 0x844,
        api_bytes: 0x9E4,
    };

    /// The layout whose cells are these byte offsets from [`WIN_BASE`], checked: the rings back to back from the
    /// window's first byte, each of 1 to [`MAX_SLOTS`] elements; the cursors after them; the frame counter after the
    /// cursors; every cell inside an API RAM of at most [`MAX_API_BYTES`].
    ///
    /// # Errors
    ///
    /// What does not hold.
    pub fn of(
        m2d_slots: u16,
        d2m_slots: u16,
        cursors: u32,
        frame: u32,
        api_bytes: u32,
    ) -> Result<Layout, &'static str> {
        if m2d_slots == 0 || d2m_slots == 0 || m2d_slots > MAX_SLOTS || d2m_slots > MAX_SLOTS {
            return Err("a ring of no element, or longer than any layout read");
        }
        let rings_end = (u32::from(m2d_slots) + u32::from(d2m_slots)) * ELEM_BYTES;
        if cursors < rings_end || cursors & 1 == 1 || cursors > MAX_API_BYTES {
            return Err("the cursors are not after the rings, on an even byte");
        }
        if frame < cursors + 4 * ELEM_BYTES || frame & 1 == 1 || frame > MAX_API_BYTES {
            return Err("the frame counter is not after the cursors, on an even byte");
        }
        if api_bytes < frame + 2 * ELEM_BYTES || api_bytes > MAX_API_BYTES {
            return Err("the API RAM does not hold every cell, or is larger than any window");
        }
        Ok(Layout {
            m2d_slots,
            d2m_slots,
            cursors: WIN_BASE + cursors,
            frame: WIN_BASE + frame,
            api_bytes,
        })
    }

    /// The m2d ring.
    #[must_use]
    pub const fn m2d(&self) -> Ring {
        Ring {
            base: M2D_BASE,
            head_addr: self.cursors,
            tail_addr: self.cursors + ELEM_BYTES,
            slots: self.m2d_slots,
        }
    }

    /// The d2m ring, where the m2d ring ends.
    #[must_use]
    pub const fn d2m(&self) -> Ring {
        Ring {
            base: M2D_BASE + self.m2d_slots as u32 * ELEM_BYTES,
            head_addr: self.cursors + 2 * ELEM_BYTES,
            tail_addr: self.cursors + 3 * ELEM_BYTES,
            slots: self.d2m_slots,
        }
    }

    /// The API RAM store's bytes: [`Layout::api_bytes`] rounded up to a power of two, so the fold mask is in bounds
    /// (0x800 for the first layout, [`STORE_BYTES`]).
    #[must_use]
    pub const fn store_bytes(&self) -> usize {
        (self.api_bytes as usize).next_power_of_two()
    }

    /// The fold mask over the store ([`MACHINE_MASK`] for the first layout).
    #[must_use]
    pub const fn mask(&self) -> u32 {
        self.store_bytes() as u32 - 1
    }
}

// The first layout's store and mask are the machine's; the later layout's store fits the largest window.
const _: () = assert!(Layout::RINGS_250_250.store_bytes() == STORE_BYTES);
const _: () = assert!(Layout::RINGS_250_250.mask() == MACHINE_MASK);
const _: () = assert!(Layout::RINGS_250_500.store_bytes() <= MAX_API_BYTES as usize);
