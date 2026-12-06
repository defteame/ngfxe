// SPDX-License-Identifier: MPL-2.0

//! Dies: the laid die (what `ngfxe run --firmware|--flash [--pmm F] [--ppm W]` puts on a board's NOR, and a content
//! image laid at its own address by the factory's procedure `dct4-image`; `ngfxe-fw-write::lay`), the static die the
//! tools assemble from an MCU image, a window and a PMM (`ngfxe-fw-write::die`), and a finished die inspected
//! ([`inspect()`], [`verify`]: its map, the die checks as they apply to it, its unit-data ranges; the studio's die
//! explorer).
//!
//! The tools know no board (the catalogue is the emulator's): [`Nor`] is what the laying needs of one, and
//! [`Nor::DCT4`] is the DCT-4 boards' (16 MiB at `0x01000000`).

pub use ngfxe_fw_write::die::{
    AssemblyRefused, Die, DieCheck, DieSize, DieSpec, McuInput, SizeBasis, UnitData, WindowInput, WindowMode, assemble,
};
pub use ngfxe_fw_write::lay::{Content, ContentLaid, ImageFlag, Input, Laid, Refusal, Refused, Spec, nor_out_line};

/// The die's layout (`ngfxe-fw-write`'s): where the window, a content image and the
/// permanent memory lie, from the image's header and its containers' erase areas.
pub use ngfxe_fw_write::layout::{Area, ContainerAreas, DieLayout, LayoutBasis, LayoutError, Nor, Placed};

mod inspect;

pub use inspect::{Inspection, P2Range, check_dto, inspect, verify};

/// Lays `spec` on `nor` as `ngfxe run` does (`--steps 0 --nor-out`'s die): the image at the base, the PMM at its base,
/// the PPM window erased and the window image laid. `board` names the board in the refusal of an image larger than the
/// NOR.
///
/// # Errors
/// The laying's refusal, with its words and exit status ([`Refused`]).
pub fn lay(board: &str, nor: Nor, spec: &Spec<'_>) -> Result<Laid, Refused> {
    ngfxe_fw_write::lay::lay(&ngfxe_fw_write::lay::DieBoard { id: board, nor }, spec)
}
