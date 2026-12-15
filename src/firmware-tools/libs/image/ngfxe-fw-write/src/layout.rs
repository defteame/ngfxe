// SPDX-License-Identifier: MPL-2.0

//! The die's layout: where the laying puts the language pack's window, a content image and the permanent memory
//! ([`DieLayout`]), and the NOR it lays them on ([`Nor`]).
//!
//! The layout comes from the image and its containers, not from a constant per product. The window's base is the
//! image's header `+0x8C` ([`DieLayout::of_image`]): `0x01800000` on the six registered builds and the 7250i (so their
//! dies do not move \[C:run\]), `0x01820000` on the 3220's 05.10 to 06.22, `0x01580000` on the 5100's 5.20 \[C:run\].
//! The window's, a content image's and the permanent memory's areas are their containers' erase areas
//! ([`DieLayout::with_areas`]). The reference implementation's fixed layout ([`DieLayout::RECORD`]) stays where the
//! header names no window on the die (a synthetic image, an S30 build's `FFFFFFFF`) and where no container is given
//! (`ngfxe run --ppm` takes a flat window). The image facts it reads (the header's PPM base, the MCU span) are
//! `ngfxe-fw-mcu`'s.
//!
//! An early build keeps its language pack enciphered, so the range its header has the phone read in the clear
//! (`+0x8C`) is the permanent memory's and names no window. Its window is where the pack's container lays it
//! ([`DieLayout::of_package`]).

use alloc::vec::Vec;

use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_mcu::span::mcu_bytes;

/// The UPP boards' default PPM window base (the reference implementation's), used when the image's header names no
/// window on the die ([`DieLayout::of_image`]).
pub const PPM_BASE: u32 = 0x0180_0000;

/// The UPP boards' default PPM window size: `0x01800000..=0x019FFFFF`.
pub const PPM_SIZE: u32 = 0x0020_0000;

/// Where the default permanent-memory area starts: RH-20's category 2, `--pmm`'s default base.
pub const PMM_BASE: u32 = 0x01A0_0000;

/// The default permanent-memory area: RH-20's category 2, 95 pages of 64 KiB to `0x01FEFFFF`.
const PMM_SIZE: u32 = 0x005F_0000;

/// The granule a window's base from the header must sit on: an erase block of the NOR's 64 KiB sectors \[D\].
const WINDOW_ALIGN: u32 = 0x1_0000;

/// The NOR a die is laid on: what the laying needs of a board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nor {
    /// Where chip select 0 decodes it.
    pub base: u32,
    /// Its size in bytes.
    pub size: u32,
}

impl Nor {
    /// The DCT-4 boards: 16 MiB at `0x01000000`, the image format's link base (both RH-20 boards and RM-37's;
    /// `ngfxe-products-upp`).
    pub const DCT4: Nor = Nor {
        base: ngfxe_fw_mcu::DCT4_LINK_BASE,
        size: 0x0100_0000,
    };
}

/// An area of the flash: `bytes` bytes from `base`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Area {
    /// Its first address.
    pub base: u32,
    /// Its length in bytes.
    pub bytes: u32,
}

impl Area {
    /// One past its last address (64-bit: an area may end at 4 GiB).
    #[must_use]
    pub const fn end(&self) -> u64 {
        (self.base as u64).saturating_add(self.bytes as u64)
    }

    /// Whether `[at, at + len)` lies inside it.
    #[must_use]
    pub const fn holds(&self, at: u32, len: u64) -> bool {
        at >= self.base && (at as u64).saturating_add(len) <= self.end()
    }

    /// Whether it and `o` share an address.
    #[must_use]
    pub const fn overlaps(&self, o: &Area) -> bool {
        (self.base as u64) < o.end() && (o.base as u64) < self.end()
    }
}

/// Where a part of a [`DieLayout`] was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayoutBasis {
    /// The reference implementation's fixed constants ([`PPM_BASE`], [`PMM_BASE`]).
    Record,
    /// The image's header (`+0x8C`).
    Header,
    /// A container's erase areas.
    Containers,
}

/// The die's layout: where the laying puts the language pack's window, a content image and, by default, the permanent
/// memory's store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DieLayout {
    /// The language pack's window: erased, then the pack laid at its base.
    pub window: Area,
    /// Where the window was read.
    pub window_basis: LayoutBasis,
    /// A content image's area, where the build's content is one (the 3220's `0x01A40000..=0x01E5FFFF`): erased, then
    /// the image laid at its own address. `None`: the content is a pack the phone extracts (the six builds').
    pub content: Option<Area>,
    /// The permanent memory's area the MCU's flashing erases (category 2): where a store is laid by default.
    pub pmm: Area,
    /// Where the permanent memory's area was read.
    pub pmm_basis: LayoutBasis,
}

/// A container laid at its CPU base.
#[derive(Clone, Copy, Debug)]
pub struct Placed<'a> {
    /// Its CPU base.
    pub base: u32,
    /// Its flattened length.
    pub len: u32,
    /// Its erase areas, inclusive ends.
    pub areas: &'a [(u32, u32)],
}

/// The erase areas of a package's containers, as their readers give them (inclusive ends), with the bases the window
/// and the content image are laid at ([`DieLayout::with_areas`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct ContainerAreas<'a> {
    /// The MCU container's erase areas (the permanent memory's among them).
    pub mcu: &'a [(u32, u32)],
    /// The language pack's container.
    pub window: Option<Placed<'a>>,
    /// The content image's container.
    pub content: Option<Placed<'a>>,
}

/// Why a package's containers do not give a layout.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LayoutError {
    /// The window's container is not laid at the base the image's header names.
    WindowNotAtHeader {
        /// The container's base.
        container: u32,
        /// The layout's window base.
        window: u32,
    },
    /// No erase area of the window's container holds it.
    WindowArea {
        /// The container's base.
        base: u32,
    },
    /// The content image does not lie inside its container's erase areas.
    ContentArea {
        /// Its base.
        base: u32,
        /// Its length.
        len: u32,
    },
    /// Two of the layout's areas overlap.
    Overlap {
        /// The first's name.
        a: &'static str,
        /// The second's name.
        b: &'static str,
    },
}

impl core::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            LayoutError::WindowNotAtHeader { container, window } => write!(
                f,
                "the language pack's container is laid at 0x{container:08X}; the image's header names the window \
                 0x{window:08X}"
            ),
            LayoutError::WindowArea { base } => write!(
                f,
                "no erase area of the language pack's container (at 0x{base:08X}) holds it"
            ),
            LayoutError::ContentArea { base, len } => write!(
                f,
                "the content image (0x{base:08X} + {len} bytes) does not lie inside its container's erase areas"
            ),
            LayoutError::Overlap { a, b } => write!(f, "the layout's {a} and {b} overlap"),
        }
    }
}

impl core::error::Error for LayoutError {}

/// The first of `areas` (inclusive ends) that starts at or above `above`, joined with the areas adjacent to or
/// overlapping it after it: the MCU container's areas as listed, not joined across the window's end below it (the
/// 5140's container lists its window's area and its permanent memory's back to back) \[C:run\].
fn from_above(areas: &[(u32, u32)], above: u64) -> Option<Area> {
    let at_or_above: Vec<(u32, u32)> = areas
        .iter()
        .copied()
        .filter(|&(lo, _)| u64::from(lo) >= above)
        .collect();
    joined(&at_or_above).first().copied()
}

/// `areas` (inclusive ends) as [`Area`]s, adjacent and overlapping ones joined, in address order.
#[must_use]
pub(crate) fn joined(areas: &[(u32, u32)]) -> Vec<Area> {
    let mut v: Vec<(u64, u64)> = areas
        .iter()
        .filter(|(lo, hi)| lo <= hi)
        .map(|&(lo, hi)| (u64::from(lo), u64::from(hi).saturating_add(1)))
        .collect();
    v.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::new();
    for (s, e) in v {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out.into_iter()
        .filter_map(|(s, e)| {
            Some(Area {
                base: u32::try_from(s).ok()?,
                bytes: u32::try_from(e.saturating_sub(s)).ok()?,
            })
        })
        .collect()
}

impl DieLayout {
    /// The reference implementation's fixed layout: the window `0x01800000..=0x019FFFFF`, no content image, the
    /// permanent memory's category 2 from `0x01A00000`.
    pub const RECORD: DieLayout = DieLayout {
        window: Area {
            base: PPM_BASE,
            bytes: PPM_SIZE,
        },
        window_basis: LayoutBasis::Record,
        content: None,
        pmm: Area {
            base: PMM_BASE,
            bytes: PMM_SIZE,
        },
        pmm_basis: LayoutBasis::Record,
    };

    /// The layout an image gives laid on `nor`: the window at its header's `+0x8C` where that names a base on the die
    /// past the image's MCU span, on a 64 KiB boundary, with room for a default-size window ([`PPM_SIZE`]); else, and
    /// for the rest, [`DieLayout::RECORD`]. Every registered build's header names `0x01800000`, so their layout is
    /// [`DieLayout::RECORD`] \[C:run\].
    #[must_use]
    pub fn of_image(image: &[u8], nor: Nor) -> DieLayout {
        let Some(base) = McuHeader::parse(image).map(|h| h.ppm_base()) else {
            return DieLayout::RECORD;
        };
        let loaded = u32::try_from(image.len()).unwrap_or(u32::MAX);
        let span = mcu_bytes(image, nor.base, loaded).bytes;
        let die_end = u64::from(nor.base).saturating_add(u64::from(nor.size));
        let on_die = u64::from(base) >= u64::from(nor.base).saturating_add(u64::from(span))
            && u64::from(base).saturating_add(u64::from(PPM_SIZE)) <= die_end
            && base.is_multiple_of(WINDOW_ALIGN);
        if !on_die {
            return DieLayout::RECORD;
        }
        DieLayout {
            window: Area { base, bytes: PPM_SIZE },
            window_basis: if base == PPM_BASE {
                LayoutBasis::Record
            } else {
                LayoutBasis::Header
            },
            ..DieLayout::RECORD
        }
    }

    /// The layout a package gives laid on `nor`: its image's ([`DieLayout::of_image`]) with its containers' erase areas
    /// ([`DieLayout::with_areas`]). A language pack the image's header does not have the phone read in the clear
    /// (`McuHeader::reads_clear`) is an early build's, kept enciphered: the header names no window for it, and the
    /// window is where the pack's container lays it.
    ///
    /// # Errors
    /// [`LayoutError`], as [`DieLayout::with_areas`].
    pub fn of_package(image: &[u8], nor: Nor, c: &ContainerAreas<'_>) -> Result<DieLayout, LayoutError> {
        let mut own = DieLayout::of_image(image, nor);
        if let Some(pack) = c.window
            && McuHeader::parse(image).is_some_and(|h| !h.reads_clear(pack.base))
        {
            own.window.base = pack.base;
        }
        own.with_areas(c)
    }

    /// This layout with a package's containers' erase areas: the window's area is the erase area of its container that
    /// holds its base (which must be the window's base); the content image's area is its container's areas joined; the
    /// permanent memory's area is the MCU container's first erase area above the window and the content image, with the
    /// areas adjacent to it after it (category 2: the 3220's `0x01E60000..=0x01FDFFFF`; the 5140's
    /// `0x019B0000..=0x01FEFFFF`, listed right after the window's area \[C:run\]). A part the containers do not give
    /// stays as it was.
    ///
    /// # Errors
    /// [`LayoutError`]: the window's container laid elsewhere than the window, a base no area holds, a content image
    /// outside its areas, two areas that overlap.
    pub fn with_areas(self, c: &ContainerAreas<'_>) -> Result<DieLayout, LayoutError> {
        let mut out = self;
        if let Some(Placed { base, len, areas }) = c.window {
            if base != self.window.base {
                return Err(LayoutError::WindowNotAtHeader {
                    container: base,
                    window: self.window.base,
                });
            }
            let area = joined(areas)
                .into_iter()
                .find(|a| a.holds(base, u64::from(len).max(1)))
                .ok_or(LayoutError::WindowArea { base })?;
            out.window = Area {
                base,
                bytes: u32::try_from(area.end().saturating_sub(u64::from(base))).unwrap_or(u32::MAX),
            };
            out.window_basis = LayoutBasis::Containers;
        }
        if let Some(Placed { base, len, areas }) = c.content {
            let joined = joined(areas);
            let area = joined
                .iter()
                .find(|a| a.holds(base, u64::from(len)))
                .copied()
                .ok_or(LayoutError::ContentArea { base, len })?;
            out.content = Some(area);
        }
        let above = out.content.map_or(out.window.end(), |a| a.end().max(out.window.end()));
        if let Some(pmm) = from_above(c.mcu, above) {
            out.pmm = pmm;
            out.pmm_basis = LayoutBasis::Containers;
        }
        // the areas the containers give must not overlap (the default permanent-memory area is no container's: a
        // content image may lie in it when the MCU's areas are not given)
        let pmm_read = out.pmm_basis == LayoutBasis::Containers;
        if let Some(content) = &out.content {
            if content.overlaps(&out.window) {
                return Err(LayoutError::Overlap {
                    a: "window",
                    b: "content image",
                });
            }
            if pmm_read && content.overlaps(&out.pmm) {
                return Err(LayoutError::Overlap {
                    a: "content image",
                    b: "permanent memory",
                });
            }
        }
        if pmm_read && out.window.overlaps(&out.pmm) {
            return Err(LayoutError::Overlap {
                a: "window",
                b: "permanent memory",
            });
        }
        Ok(out)
    }
}

/// A die's size where no page table gives it: the smallest power of two from `flash_base` that holds every one of
/// `areas` \[D\] (the NOR parts come in powers of two); `None` without an area, or when one ends at or below the base.
#[must_use]
pub fn die_bytes(areas: &[Area], flash_base: u32) -> Option<u64> {
    let end = areas.iter().map(Area::end).max()?;
    end.checked_sub(u64::from(flash_base))?.checked_next_power_of_two()
}
